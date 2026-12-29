//! Gastos sin categoría: a qué se parecen, recordar un comercio y dividir un pago.
use crate::{bills, db, invalid, money::format_cop, tx, Month, Result};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub category_id: i64,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Pending {
    pub tx: tx::Tx,
    pub suggestions: Vec<Suggestion>,
}

pub fn pending(conn: &Connection) -> Result<Vec<Pending>> {
    tx::list(conn, &tx::Filter { pending: true, ..Default::default() })?
        .into_iter()
        .map(|tx| Ok(Pending { suggestions: suggest(conn, &tx)?, tx }))
        .collect()
}

/// Hasta tres categorías, de la señal más fuerte a la más débil.
fn suggest(conn: &Connection, t: &tx::Tx) -> Result<Vec<Suggestion>> {
    let mut out: Vec<Suggestion> = Vec::new();
    let mut add = |category_id: i64, name: String, reason: String| {
        if out.len() < 3 && out.iter().all(|s| s.category_id != category_id) {
            out.push(Suggestion { category_id, name, reason });
        }
    };
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, c.name, COUNT(*) FROM transactions t JOIN categories c ON c.id = t.category_id JOIN merchants m ON m.id = t.merchant_id
         WHERE m.name = ?1 COLLATE NOCASE AND t.kind = 'expense' AND t.status = 'confirmed' GROUP BY c.id ORDER BY 3 DESC, MAX(t.date) DESC LIMIT 2",
    )?;
    let mut rows = stmt.query([&t.merchant])?;
    while let Some(r) = rows.next()? {
        let n: i64 = r.get(2)?;
        add(r.get(0)?, r.get(1)?, format!("Así clasificaste {n} {} de este comercio", if n == 1 { "pago" } else { "pagos" }));
    }
    // Un concepto fijo sin pagar ese mes y con un valor parecido.
    if let Ok(month) = t.date.get(..7).unwrap_or_default().parse::<Month>() {
        let s = crate::summary::month(conn, month)?;
        let mut near: Vec<_> = s.commitments.iter().filter(|c| (c.amount - t.amount).abs() * 10 <= c.amount).collect();
        near.sort_by_key(|c| (c.amount - t.amount).abs());
        for c in near {
            add(c.category_id, c.name.clone(), "Está sin pagar este mes y su valor se parece".into());
        }
    }
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, c.name FROM transactions t JOIN categories c ON c.id = t.category_id
         WHERE t.amount = ?1 AND t.id <> ?2 AND t.kind = 'expense' AND t.status = 'confirmed' GROUP BY c.id ORDER BY MAX(t.date) DESC LIMIT 1",
    )?;
    if let Some((id, name)) = stmt.query_row(params![t.amount, t.id], |r| Ok((r.get(0)?, r.get(1)?))).optional()? {
        add(id, name, "Otro pago tuyo por el mismo valor".into());
    }
    Ok(out)
}

/// Clasifica un gasto. Con `remember`, los demás pagos del comercio, pendientes y futuros, quedan en la misma categoría.
pub fn classify(conn: &mut Connection, id: i64, category_id: i64, remember: bool) -> Result<()> {
    let t = conn.transaction()?;
    tx::categorize(&t, id, category_id)?;
    let merchant: Option<String> = t.query_row(
        "SELECT m.name FROM transactions t LEFT JOIN merchants m ON m.id = t.merchant_id WHERE t.id = ?", [id], |r| r.get(0),
    )?;
    if let (true, Some(name)) = (remember, merchant) {
        remember_as(&t, &name, Some(category_id))?;
        let others: Vec<i64> = t
            .prepare("SELECT t.id FROM transactions t JOIN merchants m ON m.id = t.merchant_id WHERE t.status = 'pending' AND m.name = ? COLLATE NOCASE")?
            .query_map([&name], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for other in others {
            tx::categorize(&t, other, category_id)?;
        }
    }
    t.commit()?;
    Ok(())
}

/// Cambia la categoría recordada de un comercio, o la olvida.
pub(crate) fn remember_as(conn: &Connection, merchant: &str, category_id: Option<i64>) -> Result<()> {
    conn.execute("DELETE FROM rules WHERE match = 'exact' AND pattern = ? COLLATE NOCASE", [merchant])?;
    if let Some(id) = category_id {
        conn.execute("INSERT INTO rules (pattern, match, set_category_id) VALUES (?, 'exact', ?)", params![merchant, id])?;
    }
    Ok(())
}

/// La categoría recordada para un comercio.
pub(crate) fn remembered(conn: &Connection, merchant: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT set_category_id FROM rules WHERE enabled = 1 AND match = 'exact' AND pattern = ? COLLATE NOCASE ORDER BY priority LIMIT 1",
            [merchant],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// La categoría de un pago que se repite: mismo comercio, monto parecido y hace cerca de un mes.
pub(crate) fn recurring(conn: &Connection, merchant: &str, date: &str, amount: i64) -> Result<Option<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT t.category_id FROM transactions t JOIN merchants m ON m.id = t.merchant_id
         WHERE m.name = ?1 COLLATE NOCASE AND t.kind = 'expense' AND t.status = 'confirmed' AND t.category_id IS NOT NULL
           AND abs(t.amount - ?3) * 10 <= ?3 AND julianday(?2) - julianday(t.date) BETWEEN 25 AND 36",
    )?;
    let found: Vec<i64> = stmt.query_map(params![merchant, date, amount], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    // Si el mes pasado fueron dos cosas distintas, lo decide la persona.
    Ok(if let [one] = found[..] { Some(one) } else { None })
}

/// El pago no era un gasto: abonó a una tarjeta o pasó a otra cuenta.
pub fn transfer(conn: &mut Connection, id: i64, account_id: i64) -> Result<()> {
    let t = conn.transaction()?;
    to_account(&t, id, account_id)?;
    t.commit()?;
    Ok(())
}

pub(crate) fn to_account(conn: &Connection, id: i64, account_id: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE transactions SET kind = 'transfer', counter_account_id = ?1, category_id = NULL, status = 'confirmed'
         WHERE id = ?2 AND kind = 'expense' AND amount > 0 AND account_id <> ?1",
        params![account_id, id],
    )?;
    if changed == 0 {
        return invalid("Ese pago no puede ir a esa cuenta");
    }
    bills::adopt(conn, id)?;
    // Si la tarjeta ya estaba marcada a mano, este movimiento la reemplaza.
    conn.execute(
        "DELETE FROM bill_payments WHERE transaction_id IS NULL
           AND (bill_id, period) IN (SELECT bill_id, period FROM bill_payments WHERE transaction_id = ?)",
        [id],
    )?;
    Ok(())
}

/// Recordatorio para clasificar los pagos. Una vez al día y solo desde que empieza el registro.
pub fn reminder(conn: &Connection, today: NaiveDate) -> Result<Option<String>> {
    let day = today.to_string();
    if Month::of(today) < bills::start_month(conn)? || db::setting(conn, "classify_reminded")?.as_deref() == Some(&day) {
        return Ok(None);
    }
    db::set_setting(conn, "classify_reminded", &day)?;
    let (all, new, total): (i64, i64, i64) = conn.query_row(
        "SELECT COUNT(*), COUNT(*) FILTER (WHERE date = ?), COALESCE(SUM(amount), 0) FROM transactions WHERE status = 'pending'",
        [&day],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let payments = |n: i64| if n == 1 { "1 pago".to_string() } else { format!("{n} pagos") };
    Ok(match (new, all - new) {
        (0, 0) => None,
        (n, 0) => Some(format!("Tienes {} de hoy por clasificar: {}.", payments(n), format_cop(total))),
        (0, n) => Some(format!("Tienes {} de días anteriores por clasificar: {}.", payments(n), format_cop(total))),
        (n, old) => Some(format!("Tienes {} de hoy y {old} de días anteriores por clasificar: {}.", payments(n), format_cop(total))),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Rule {
    pub id: i64,
    pub merchant: String,
    pub category: String,
}

pub fn rules(conn: &Connection) -> Result<Vec<Rule>> {
    let mut stmt = conn.prepare_cached(
        "SELECT r.id, r.pattern, c.name FROM rules r JOIN categories c ON c.id = r.set_category_id WHERE r.match = 'exact' ORDER BY r.pattern COLLATE NOCASE",
    )?;
    let rows = stmt.query_map([], |r| Ok(Rule { id: r.get(0)?, merchant: r.get(1)?, category: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn forget(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM rules WHERE id = ?", [id])?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct Part {
    pub category_id: i64,
    pub amount: i64,
}

/// Reparte un gasto entre varias categorías. La suma no cambia.
pub fn split(conn: &mut Connection, id: i64, parts: &[Part]) -> Result<()> {
    let t = conn.transaction()?;
    let amount: Option<i64> =
        t.query_row("SELECT amount FROM transactions WHERE id = ? AND kind = 'expense'", [id], |r| r.get(0)).optional()?;
    let Some(amount) = amount else { return invalid("Ese movimiento no se puede dividir") };
    if parts.len() < 2 || parts.iter().any(|p| p.amount <= 0) {
        return invalid("Escribe al menos dos partes con monto mayor que cero");
    }
    if parts.iter().map(|p| p.amount).sum::<i64>() != amount {
        return invalid("Las partes deben sumar el total del pago");
    }
    for p in &parts[1..] {
        t.execute(
            "INSERT INTO transactions (date, occurred_at, kind, amount, account_id, merchant_id, note, status)
             SELECT date, occurred_at, kind, ?2, account_id, merchant_id, note, 'pending' FROM transactions WHERE id = ?1",
            params![id, p.amount],
        )?;
        tx::categorize(&t, t.last_insert_rowid(), p.category_id)?;
    }
    t.execute("UPDATE transactions SET amount = ? WHERE id = ?", params![parts[0].amount, id])?;
    tx::categorize(&t, id, parts[0].category_id)?;
    t.commit()?;
    Ok(())
}
