//! Calendario de pagos: qué vence, qué ya se pagó y qué comprobante lo demuestra.
use crate::{
    banks::{self, sender_is, Bank}, classify, db, goal, invalid, money::format_cop, month::parse_date, payslip, plan,
    receipts::{self, first_amount, letters, plain, Kind, Reading, Receipt},
    tx, Month, Result,
};
use chrono::{Datelike, NaiveDate, NaiveDateTime};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Un pago a pocos días del vencimiento es de ese mes, aunque haya otro anterior sin marcar.
const NEAR_DAYS: i64 = 5;
/// Solo se rellena hacia atrás un pago reciente.
const BACKFILL_DAYS: i64 = 45;
/// Una factura y su cobro en la tarjeta pueden llegar en días distintos.
const INVOICE_DAYS: i64 = 3;
/// Las reglas del calendario se escribieron con los asuntos de este banco.
const BANK: &str = receipts::NU;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bill {
    pub id: i64,
    pub name: String,
    pub plan_item_id: Option<i64>,
    /// Una tarjeta: la compra ya contó como gasto, así que su pago no genera movimiento.
    pub card: bool,
    pub debt_id: Option<i64>,
    pub account_id: Option<i64>,
    pub due_day: u32,
    pub every: i32,
    pub first_month: Month,
    pub mail_from: Option<String>,
    pub mail_subject: Option<String>,
    pub mail_text: Option<String>,
    pub mail_amount: bool,
    #[serde(default)]
    pub mail_usd: bool,
    pub hint: Option<String>,
    pub active: bool,
}

impl Bill {
    /// Un pago mensual que se marca a mano.
    pub(crate) fn simple(name: &str, plan_item_id: Option<i64>, debt_id: Option<i64>, due_day: u32) -> Self {
        Bill {
            id: 0,
            name: name.into(),
            plan_item_id,
            card: plan_item_id.is_none(),
            debt_id,
            account_id: None,
            due_day,
            every: 1,
            first_month: Month::current(),
            mail_from: None,
            mail_subject: None,
            mail_text: None,
            mail_amount: false,
            mail_usd: false,
            hint: None,
            active: true,
        }
    }
    fn on_phase(&self, m: Month) -> bool {
        let n = |m: Month| m.first().year() * 12 + m.first().month0() as i32;
        (n(m) - n(self.first_month)).rem_euclid(self.every) == 0
    }
    pub fn due_in(&self, m: Month) -> Option<NaiveDate> {
        (self.active && m >= self.first_month && self.on_phase(m)).then(|| m.day(self.due_day))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Due {
    /// `None` si sale del plan de un proyecto y no del calendario.
    pub bill_id: Option<i64>,
    /// Dónde se registra un pago sin `bill_id`.
    pub category_id: Option<i64>,
    pub name: String,
    pub group: String,
    pub period: Month,
    pub due_date: String,
    /// `None` si el monto cambia cada mes y no se conoce, como en una tarjeta.
    pub amount: Option<i64>,
    /// `paid`, `late`, `today` o `upcoming`.
    pub status: &'static str,
    pub paid_on: Option<String>,
    pub paid_amount: Option<i64>,
    pub from_mail: bool,
    pub hint: Option<String>,
}

/// Desde qué mes se llevan los gastos.
pub fn start_month(conn: &Connection) -> Result<Month> {
    match db::setting(conn, "start_month")? {
        Some(m) => m.parse(),
        None => Ok(Month::current()),
    }
}

/// El mes que se muestra: el actual, o el primero si el registro aún no empieza.
pub fn active_month(conn: &Connection, today: NaiveDate) -> Result<Month> {
    Ok(start_month(conn)?.max(Month::of(today)))
}

/// Enlaza cada pago con su concepto, su deuda y su cuenta cuando ya existen.
pub fn link(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE bills SET plan_item_id = (SELECT id FROM plan_items WHERE side = 'expense' AND name = plan_name COLLATE NOCASE)
           WHERE plan_item_id IS NULL AND plan_name IS NOT NULL;
         UPDATE bills SET debt_id = (SELECT d.id FROM debts d JOIN accounts a ON a.id = d.account_id WHERE a.name = debt_name COLLATE NOCASE AND a.active = 1)
           WHERE debt_id IS NULL AND debt_name IS NOT NULL;
         UPDATE bills SET account_id = (SELECT id FROM accounts WHERE type = 'credit_card' AND name = account_name COLLATE NOCASE AND active = 1)
           WHERE account_id IS NULL AND account_name IS NOT NULL;",
    )?;
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<Bill>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, plan_item_id, debt_id, account_id, due_day, every, first_month,
                mail_from, mail_subject, mail_text, mail_amount, hint, active, plan_name IS NULL, mail_usd FROM bills ORDER BY due_day, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(7)?,
            Bill {
                id: r.get(0)?,
                name: r.get(1)?,
                plan_item_id: r.get(2)?,
                card: r.get(14)?,
                debt_id: r.get(3)?,
                account_id: r.get(4)?,
                due_day: r.get(5)?,
                every: r.get(6)?,
                first_month: Month::current(),
                mail_from: r.get(8)?,
                mail_subject: r.get(9)?,
                mail_text: r.get(10)?,
                mail_amount: r.get(11)?,
                mail_usd: r.get(15)?,
                hint: r.get(12)?,
                active: r.get(13)?,
            },
        ))
    })?;
    rows.map(|row| {
        let (first, bill) = row?;
        Ok(Bill { first_month: first.parse()?, ..bill })
    })
    .collect()
}

fn one(conn: &Connection, id: i64) -> Result<Bill> {
    match list(conn)?.into_iter().find(|b| b.id == id) {
        Some(b) => Ok(b),
        None => invalid("Ese pago ya no existe"),
    }
}

/// Pone en el calendario un concepto del presupuesto o una tarjeta que aún no estén.
pub fn create(conn: &Connection, b: &Bill) -> Result<()> {
    let plan_name: Option<String> = conn
        .query_row("SELECT name FROM plan_items WHERE side = 'expense' AND id IS ?", [b.plan_item_id], |r| r.get(0))
        .optional()?;
    let debt_name: Option<String> = conn
        .query_row("SELECT a.name FROM debts d JOIN accounts a ON a.id = d.account_id WHERE d.id IS ?", [b.debt_id], |r| r.get(0))
        .optional()?;
    if plan_name.is_none() && debt_name.is_none() {
        return invalid("Elige qué gasto del presupuesto o qué tarjeta se paga");
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM bills WHERE plan_item_id = ?1 OR (?1 IS NULL AND plan_name IS NULL AND debt_id = ?2))",
        params![b.plan_item_id, b.debt_id],
        |r| r.get(0),
    )?;
    if taken {
        return invalid("Ese pago ya está en el calendario");
    }
    conn.execute(
        "INSERT INTO bills (name, plan_name, debt_name, plan_item_id, debt_id, due_day, first_month) VALUES ('', ?, ?, ?, ?, 1, '')",
        params![plan_name, debt_name, b.plan_item_id, b.debt_id],
    )?;
    update(conn, &Bill { id: conn.last_insert_rowid(), ..b.clone() })
}

pub fn update(conn: &Connection, b: &Bill) -> Result<()> {
    if b.name.trim().is_empty() {
        return invalid("Escribe el nombre del pago");
    }
    if !(1..=31).contains(&b.due_day) || !(1..=12).contains(&b.every) {
        return invalid("El día va de 1 a 31 y la frecuencia de 1 a 12 meses");
    }
    let clean = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    if clean(&b.mail_from).is_some() && clean(&b.mail_subject).is_none() && clean(&b.mail_text).is_none() {
        return invalid("Escribe el asunto o un texto del comprobante. Con solo el remitente se marcarían otros correos");
    }
    conn.execute(
        "UPDATE bills SET name = ?, account_id = ?, due_day = ?, every = ?, first_month = ?, mail_from = ?, mail_subject = ?,
           mail_text = ?, mail_amount = ?, hint = ?, active = ? WHERE id = ?",
        params![
            b.name.trim(), b.account_id, b.due_day, b.every, b.first_month.to_string(), clean(&b.mail_from),
            clean(&b.mail_subject), clean(&b.mail_text), b.mail_amount, clean(&b.hint), b.active, b.id
        ],
    )?;
    Ok(())
}

/// Pagos de un rango de meses, por fecha.
pub fn agenda(conn: &Connection, from: Month, to: Month, today: NaiveDate) -> Result<Vec<Due>> {
    let goals = goal::list(conn)?;
    let is_quota = |label: &str| label.to_lowercase().starts_with("cuota");
    let mut paid: HashMap<(i64, String), (String, i64, bool)> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT bill_id, period, MAX(paid_on), COALESCE(SUM(amount), 0), MAX(message_id IS NOT NULL) FROM bill_payments GROUP BY 1, 2",
    )?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        paid.insert((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?, r.get(4)?));
    }
    let bills = list(conn)?;
    // La categoría general de cada pago dice a qué proyecto abona.
    let mut top: HashMap<i64, i64> = HashMap::new();
    for b in &bills {
        let found: Option<i64> = conn
            .query_row(
                "SELECT COALESCE(c.parent_id, c.id) FROM plan_items i JOIN categories c ON c.id = i.category_id WHERE i.id IS ?",
                [b.plan_item_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = found {
            top.insert(b.id, id);
        }
    }
    let goal_of = |b: &Bill| top.get(&b.id).and_then(|c| goals.iter().find(|g| g.category_id == Some(*c)));
    // Las cuotas de un proyecto con su propio pago en el calendario ya salen ahí.
    let billed: HashSet<i64> = bills.iter().filter_map(goal_of).map(|g| g.id).collect();
    let mut out = Vec::new();
    let mut m = from;
    while m <= to {
        let plan: HashMap<i64, plan::PlanLine> = plan::month_plan(conn, m)?.lines.into_iter().map(|l| (l.item_id, l)).collect();
        let quotas = |g: &goal::Progress| -> (i64, i64) {
            g.installments
                .iter()
                .filter(|i| is_quota(&i.label) && i.due_date.starts_with(&m.to_string()))
                .fold((0, 0), |(p, q), i| (p + i.planned, q + i.paid))
        };
        for b in &bills {
            let Some(due) = b.due_in(m) else { continue };
            let line = b.plan_item_id.and_then(|id| plan.get(&id));
            // El concepto terminó o aún no se importa.
            if !b.card && line.is_none() {
                continue;
            }
            let group: Option<String> = match line.and_then(|l| l.category_id) {
                Some(id) => conn
                    .query_row(
                        "SELECT COALESCE(p.name, c.name) FROM categories c LEFT JOIN categories p ON p.id = c.parent_id WHERE c.id = ?",
                        [id],
                        |r| r.get(0),
                    )
                    .optional()?,
                None => None,
            };
            let quota = goal_of(b).map(quotas).filter(|(planned, _)| *planned > 0);
            let amount = quota.map(|q| q.0).or(line.map(|l| l.amount));
            let payment = paid.get(&(b.id, m.to_string()));
            let done = match (quota, payment) {
                (Some((planned, covered)), _) => covered * 10 >= planned * 9,
                (None, Some((_, total, _))) => match (line, amount) {
                    // Un valor fijo pagado a medias sigue pendiente.
                    (Some(l), Some(expected)) if l.stable => total * 10 >= expected * 9,
                    _ => true,
                },
                _ => false,
            };
            out.push(Due {
                bill_id: Some(b.id),
                category_id: line.and_then(|l| l.category_id),
                name: b.name.clone(),
                group: group.unwrap_or_else(|| "Tarjetas".into()),
                period: m,
                due_date: due.to_string(),
                amount,
                status: status(done, due, today),
                paid_on: payment.map(|p| p.0.clone()),
                paid_amount: payment.map(|p| p.1).filter(|a| *a > 0),
                from_mail: payment.is_some_and(|p| p.2),
                hint: b.hint.clone(),
            });
        }
        for (g, i) in goals.iter().filter(|g| g.fee).flat_map(|g| g.installments.iter().map(move |i| (g, i))) {
            if (is_quota(&i.label) && billed.contains(&g.id)) || !i.due_date.starts_with(&m.to_string()) {
                continue;
            }
            out.push(Due {
                bill_id: None,
                category_id: g.category_id,
                name: if goals.len() > 1 { format!("{} de {}", i.label, g.name) } else { i.label.clone() },
                group: g.name.clone(),
                period: m,
                due_date: i.due_date.clone(),
                amount: Some(i.planned),
                status: status(i.paid >= i.planned, parse_date(&i.due_date)?, today),
                paid_on: None,
                paid_amount: None,
                from_mail: false,
                hint: None,
            });
        }
        m = m.plus(1);
    }
    out.sort_by(|a, b| a.due_date.cmp(&b.due_date));
    Ok(out)
}

fn status(paid: bool, due: NaiveDate, today: NaiveDate) -> &'static str {
    match due.cmp(&today) {
        _ if paid => "paid",
        std::cmp::Ordering::Less => "late",
        std::cmp::Ordering::Equal => "today",
        std::cmp::Ordering::Greater => "upcoming",
    }
}

/// Lo pendiente desde que empezó el calendario hasta el final de `to`.
pub fn unpaid(conn: &Connection, to: Month, today: NaiveDate) -> Result<Vec<Due>> {
    let from = list(conn)?.iter().filter(|b| b.active).map(|b| b.first_month).fold(start_month(conn)?, Month::min);
    Ok(agenda(conn, from.max(to.plus(-12)), to, today)?.into_iter().filter(|d| d.status != "paid").collect())
}

/// Conceptos del presupuesto con calendario: `Some(fecha)` si vencen en el mes, `None` si ese mes no toca.
pub(crate) struct ItemDue {
    pub date: Option<String>,
    pub paid: bool,
}
pub(crate) fn item_dues(conn: &Connection, month: Month) -> Result<HashMap<i64, ItemDue>> {
    let done: HashSet<i64> =
        agenda(conn, month, month, month.first())?.into_iter().filter(|d| d.status == "paid").filter_map(|d| d.bill_id).collect();
    Ok(list(conn)?
        .into_iter()
        .filter(|b| b.active && month >= b.first_month)
        .filter_map(|b| Some((b.plan_item_id?, ItemDue { date: b.due_in(month).map(|d| d.to_string()), paid: done.contains(&b.id) })))
        .collect())
}

/// A qué mes corresponde un pago hecho en `date`. `None` si es anterior al calendario.
fn period_for(conn: &Connection, b: &Bill, date: NaiveDate) -> Result<Option<Month>> {
    let around = Month::of(date);
    let near = (-b.every..=b.every)
        .map(|n| around.plus(n))
        .filter(|m| b.on_phase(*m))
        .min_by_key(|m| (m.day(b.due_day) - date).num_days().abs())
        .unwrap();
    if near < b.first_month {
        return Ok(None);
    }
    if (near.day(b.due_day) - date).num_days().abs() > NEAR_DAYS {
        let old = agenda(conn, near.plus(-3).max(b.first_month), near, date)?
            .into_iter()
            .find(|d| d.bill_id == Some(b.id) && d.status == "late" && parse_date(&d.due_date).is_ok_and(|due| (date - due).num_days() <= BACKFILL_DAYS));
        if let Some(old) = old {
            return Ok(Some(old.period));
        }
    }
    Ok(Some(near))
}

/// Un gasto de un concepto con calendario, o un traslado a una tarjeta, cuenta como su pago.
pub(crate) fn adopt(conn: &Connection, tx_id: i64) -> Result<()> {
    conn.execute("DELETE FROM bill_payments WHERE transaction_id = ?", [tx_id])?;
    conn.execute("UPDATE transactions SET budget_month = NULL WHERE id = ? AND kind <> 'income'", [tx_id])?;
    let found: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT b.id, t.date, t.amount FROM transactions t
             LEFT JOIN plan_items i ON i.category_id = t.category_id AND t.kind = 'expense'
             LEFT JOIN debts d ON d.account_id = t.counter_account_id AND t.kind = 'transfer'
             JOIN bills b ON b.active = 1 AND (b.plan_item_id = i.id OR (b.plan_name IS NULL AND b.debt_id = d.id))
             WHERE t.id = ? AND t.amount > 0 LIMIT 1",
            [tx_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((bill_id, date, amount)) = found else { return Ok(()) };
    let b = one(conn, bill_id)?;
    if let Some(period) = period_for(conn, &b, parse_date(&date)?)? {
        attach(conn, &b, period, &date, Some(amount), Some(tx_id), None)?;
    }
    Ok(())
}

fn attach(
    conn: &Connection, b: &Bill, period: Month, date: &str, amount: Option<i64>, tx_id: Option<i64>, message: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO bill_payments (bill_id, period, paid_on, amount, transaction_id, message_id) VALUES (?, ?, ?, ?, ?, ?)",
        params![b.id, period.to_string(), date, amount, tx_id, message],
    )?;
    if let Some(id) = tx_id {
        conn.execute("UPDATE transactions SET budget_month = ? WHERE id = ?", params![period.to_string(), id])?;
    }
    Ok(())
}

/// Marca un pago. Crea el movimiento, salvo en una tarjeta.
pub fn pay(conn: &mut Connection, bill_id: i64, period: Month, date: &str, amount: Option<i64>, account_id: Option<i64>) -> Result<()> {
    parse_date(date)?;
    let t = conn.transaction()?;
    let b = one(&t, bill_id)?;
    record(&t, &b, period, date, amount, account_id, None)?;
    t.commit()?;
    Ok(())
}

/// Devuelve el movimiento que creó.
fn record(
    conn: &Connection, b: &Bill, period: Month, date: &str, amount: Option<i64>, account_id: Option<i64>, message: Option<&str>,
) -> Result<Option<i64>> {
    if b.card {
        attach(conn, b, period, date, amount.filter(|a| *a > 0), None, message)?;
        return Ok(None);
    }
    let category: Option<i64> = conn
        .query_row("SELECT category_id FROM plan_items WHERE id IS ?", [b.plan_item_id], |r| r.get(0))
        .optional()?
        .flatten();
    let (Some(category_id), Some(amount)) = (category, amount.filter(|a| *a > 0)) else {
        return invalid(format!("«{}» no tiene un monto o un concepto en el presupuesto", b.name));
    };
    let account_id = match account_id.or(b.account_id) {
        Some(id) => id,
        None => default_account(conn)?,
    };
    let input = tx::TxInput {
        date: date.into(),
        kind: "expense".into(),
        amount,
        account_id,
        counter_account_id: None,
        category_id: Some(category_id),
        merchant: Some(b.name.clone()),
        note: message.map(|_| "Marcado por el correo".into()),
    };
    let id = tx::insert(conn, &input)?;
    attach(conn, b, period, date, Some(amount), Some(id), message)?;
    Ok(Some(id))
}

pub(crate) fn default_account(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT id FROM accounts WHERE active = 1 ORDER BY type <> 'savings', id LIMIT 1", [], |r| r.get(0))?)
}

/// Quita la marca de pagado y los movimientos que la sustentan.
pub fn unpay(conn: &mut Connection, bill_id: i64, period: Month) -> Result<()> {
    let t = conn.transaction()?;
    let key = params![bill_id, period.to_string()];
    t.execute("DELETE FROM transactions WHERE id IN (SELECT transaction_id FROM bill_payments WHERE bill_id = ? AND period = ?)", key)?;
    t.execute("DELETE FROM bill_payments WHERE bill_id = ? AND period = ?", key)?;
    t.commit()?;
    Ok(())
}

/// Aviso del día: lo que vence hoy y lo que sigue sin marcar. Una vez al día y solo desde que empieza el registro.
pub fn notice(conn: &Connection, today: NaiveDate) -> Result<Option<String>> {
    let day = today.to_string();
    if Month::of(today) < start_month(conn)? || db::setting(conn, "bills_notified")?.as_deref() == Some(&day) {
        return Ok(None);
    }
    let due = unpaid(conn, Month::of(today), today)?;
    let names = |status: &str| -> Vec<String> {
        due.iter()
            .filter(|d| d.status == status)
            .map(|d| match (status, d.amount) {
                ("today", Some(a)) => format!("{} ({})", d.name, format_cop(a)),
                ("today", None) => d.name.clone(),
                _ => format!("{} (venció el {} de {})", d.name, d.due_date[8..].trim_start_matches('0'), d.period.name().split(' ').next().unwrap()),
            })
            .collect()
    };
    let (now, late) = (names("today"), names("late"));
    let mut parts = Vec::new();
    if !now.is_empty() {
        parts.push(format!("Vence hoy: {}.", now.join(", ")));
    }
    if !late.is_empty() {
        parts.push(format!("Sin marcar como pagado: {}.", late.join(", ")));
    }
    if parts.is_empty() {
        return Ok(None);
    }
    db::set_setting(conn, "bills_notified", &day)?;
    Ok(Some(parts.join(" ")))
}

/// Un correo ya leído. `verified`: Gmail confirmó la firma del dominio del remitente.
#[derive(Debug, Clone)]
pub struct Email {
    pub id: String,
    pub from: String,
    pub subject: String,
    /// Cuándo llegó, en hora de Bogotá. La hora escrita en el correo no sirve: algunos bancos la corren.
    pub at: NaiveDateTime,
    pub verified: bool,
}

impl Email {
    pub fn date(&self) -> NaiveDate {
        self.at.date()
    }
}

/// Remitentes que hay que buscar.
pub fn senders(conn: &Connection) -> Result<Vec<String>> {
    let mut out: Vec<String> = list(conn)?.into_iter().filter(|b| b.active).filter_map(|b| b.mail_from).collect();
    out.extend(banks::list(conn)?.into_iter().filter(|b| b.active).flat_map(|b| b.senders));
    out.push(payslip::SENDER.into());
    out.sort();
    out.dedup();
    Ok(out)
}

fn candidates(conn: &Connection, e: &Email) -> Result<Vec<Bill>> {
    let subject = plain(&e.subject);
    Ok(list(conn)?
        .into_iter()
        .filter(|b| b.active && b.mail_from.as_deref().is_some_and(|f| sender_is(&e.from, f)))
        .filter(|b| b.mail_subject.as_deref().is_none_or(|s| subject.contains(&plain(s))))
        .collect())
}

/// Importa aunque no esté en el calendario: un banco conocido, desde que empieza el registro, o una nómina.
fn relevant(conn: &Connection, e: &Email) -> Result<bool> {
    Ok(payslip::wanted(conn, e)? || (!receipts::dull(e) && banks::of(conn, e)?.is_some() && Month::of(e.date()) >= start_month(conn)?))
}

fn seen(conn: &Connection, e: &Email) -> Result<bool> {
    Ok(conn.query_row("SELECT EXISTS (SELECT 1 FROM emails WHERE message_id = ?)", [&e.id], |r| r.get(0))?)
}

/// ¿Vale la pena bajar el cuerpo de este correo?
pub fn wants(conn: &Connection, e: &Email) -> Result<bool> {
    Ok(e.verified && !seen(conn, e)? && (relevant(conn, e)? || !candidates(conn, e)?.is_empty()))
}

/// Un correo que parece un comprobante y no trae la firma del remitente no se registra, pero se muestra.
pub fn doubt(conn: &Connection, e: &Email) -> Result<()> {
    if e.verified || seen(conn, e)? {
        return Ok(());
    }
    if relevant(conn, e)? {
        log(conn, e, "failed", None, Some("Sin la firma del banco"))?;
    } else if Month::of(e.date()) >= start_month(conn)? && !candidates(conn, e)?.is_empty() {
        log(conn, e, "failed", None, Some("Sin la firma del remitente"))?;
    }
    Ok(())
}

const RATE: &str = "usd_rate";

/// La TRM guardada, en centavos por dólar, si es la de ese día.
fn rate_on(conn: &Connection, date: NaiveDate) -> Result<Option<i64>> {
    let saved = db::setting(conn, RATE)?;
    Ok(saved.as_deref().and_then(|s| s.split_once(' ')).filter(|(day, _)| *day == date.to_string()).and_then(|(_, rate)| rate.parse().ok()))
}

/// El día cuya TRM hace falta para registrar este correo, si aún no se tiene.
pub fn needs_rate(conn: &Connection, e: &Email, body: &str) -> Result<Option<NaiveDate>> {
    if !wants(conn, e)? || rate_on(conn, e.date())?.is_some() {
        return Ok(None);
    }
    let text = plain(body);
    let usd = candidates(conn, e)?.iter().any(|b| b.mail_usd && b.mail_text.as_deref().is_none_or(|t| text.contains(&plain(t))));
    Ok(usd.then(|| e.date()))
}

pub fn set_rate(conn: &Connection, date: NaiveDate, rate: i64) -> Result<()> {
    db::set_setting(conn, RATE, &format!("{date} {rate}"))
}

/// Lo que cobró un recibo en dólares: el monto, en centavos de peso, y cómo se convirtió.
fn from_usd(text: &str, at: usize, rate: i64) -> Option<(i64, String)> {
    const PAID: &str = "amount paid";
    let usd = text.find(PAID).and_then(|n| first_amount(&text[n + PAID.len()..])).or_else(|| first_amount(&text[at..]))?;
    let cop = (usd * rate + 50) / 100;
    Some((cop, format!("US${},{:02} a la TRM de {}", usd / 100, usd % 100, format_cop(rate))))
}

/// Un correo anotado no se vuelve a leer, aunque después se borre lo que registró.
pub(crate) fn log(conn: &Connection, e: &Email, status: &str, template: Option<&str>, problem: Option<&str>) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO emails (message_id, sender, received_at, status, template, error) VALUES (?, ?, ?, ?, ?, ?)",
        params![e.id, e.from, e.at.to_string(), status, template, problem.map(|p| format!("{p}: {}", e.subject.trim()))],
    )?;
    Ok(())
}

/// Qué otros avisos pueden hablar del mismo pago.
fn template(r: Option<&Receipt>) -> &'static str {
    match r.map(|r| &r.kind) {
        None => "factura",
        Some(Kind::Payment | Kind::CardPayment(_)) => "pago",
        Some(Kind::Purchase(_)) => "compra",
        Some(Kind::Transfer | Kind::Advance(_)) => "traslado",
    }
}

fn source(conn: &Connection, id: i64, e: &Email, r: Option<&Receipt>) -> Result<()> {
    let name = r.and_then(|r| r.counterpart().or(r.merchant.as_deref())).unwrap_or(&e.subject);
    conn.execute("INSERT INTO transaction_sources (transaction_id, email_id, raw_merchant) VALUES (?, ?, ?)", params![id, e.id, name])?;
    if let Some((issuer, kind, number)) = r.and_then(|r| r.key.as_ref()) {
        conn.execute("INSERT OR IGNORE INTO transaction_refs VALUES (?, ?, ?, ?)", params![issuer, kind, number, id])?;
    }
    Ok(())
}

/// Registra lo que demuestra un correo y devuelve lo que se clasificó solo. Lo demás queda por clasificar.
pub fn from_email(conn: &mut Connection, e: &Email, body: &str) -> Result<Vec<String>> {
    if !wants(conn, e)? {
        return Ok(vec![]);
    }
    let t = conn.transaction()?;
    let bank = banks::of(&t, e)?;
    let marked = if payslip::is_payslip(e) {
        let read = payslip::register(&t, e, body)?;
        if read.is_none() {
            log(&t, e, "failed", None, Some("No pude leer el desprendible"))?;
        }
        read.into_iter().collect()
    } else if let Some(bank) = &bank {
        match receipts::read(e, body, &bank.name) {
            Reading::Movement(r) => from_receipt(&t, e, bank, &r, body)?,
            other => {
                // Una regla propia del calendario puede reconocer un asunto sin plantilla.
                let marked = match_calendar(&t, e, e, None, body)?;
                if marked.is_empty() && relevant(&t, e)? {
                    match other {
                        Reading::Unknown => log(&t, e, "failed", None, Some("No pude leer este movimiento"))?,
                        _ => log(&t, e, "skipped", None, None)?,
                    }
                }
                marked
            }
        }
    } else {
        match_calendar(&t, e, e, None, body)?
    };
    t.commit()?;
    Ok(marked)
}

fn from_receipt(conn: &Connection, e: &Email, bank: &Bank, r: &Receipt, body: &str) -> Result<Vec<String>> {
    let registered = Month::of(e.date()) >= start_month(conn)?;
    if let Some(id) = twin(conn, e, r)? {
        log(conn, e, "parsed", Some(template(Some(r))), None)?;
        source(conn, id, e, Some(r))?;
        return Ok(settle(conn, id, r)?.into_iter().collect());
    }
    // Las reglas del calendario están escritas con el asunto de Nu; el aviso de PSE del mismo pago vale igual.
    let as_nu = match (&r.kind, &r.merchant) {
        (Kind::Payment, Some(name)) if e.from != BANK => {
            Email { from: BANK.into(), subject: format!("Pagaste en {name} con Cuenta Nu"), ..e.clone() }
        }
        _ => e.clone(),
    };
    let marked = match_calendar(conn, e, &as_nu, Some(r), body)?;
    if !marked.is_empty() || !registered {
        return Ok(marked);
    }
    log(conn, e, "parsed", Some(template(Some(r))), None)?;
    Ok(register(conn, e, bank, r)?.into_iter().collect())
}

/// El movimiento que ya creó otro aviso del mismo pago: por su número, o por el monto y a quién se le pagó.
fn twin(conn: &Connection, e: &Email, r: &Receipt) -> Result<Option<i64>> {
    if let Some((issuer, kind, number)) = &r.key {
        let same: Option<i64> = conn
            .query_row("SELECT transaction_id FROM transaction_refs WHERE issuer = ? AND ref_type = ? AND ref = ?", params![issuer, kind, number], |r| {
                r.get(0)
            })
            .optional()?;
        if same.is_some() {
            return Ok(same);
        }
    }
    let Some(name) = r.counterpart().map(letters) else { return Ok(None) };
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, s.raw_merchant FROM transactions t
         JOIN transaction_sources s ON s.transaction_id = t.id JOIN emails m ON m.message_id = s.email_id
         WHERE t.amount = ?1 AND m.template = 'pago' AND abs(julianday(m.received_at) - julianday(?2)) <= 1
           AND NOT EXISTS (SELECT 1 FROM transaction_sources o JOIN emails x ON x.message_id = o.email_id
                           WHERE o.transaction_id = t.id AND x.sender = ?3)
           AND NOT (?4 AND EXISTS (SELECT 1 FROM transaction_refs f WHERE f.transaction_id = t.id AND f.ref_type = 'cus'))
           AND NOT (?5 IS NOT NULL AND t.kind = 'transfer' AND t.counter_account_id <> ?5)
         ORDER BY abs(julianday(m.received_at) - julianday(?2)), t.id",
    )?;
    let card = match &r.kind {
        Kind::CardPayment(card) => banks::card_account(conn, card)?,
        _ => None,
    };
    let has_cus = r.key.as_ref().is_some_and(|k| k.1 == "cus");
    let rows: Vec<(i64, String)> = stmt
        .query_map(params![r.amount, e.at.to_string(), e.from, has_cus, card], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .find(|(_, other)| {
            let other = letters(other);
            other.contains(&name) || name.contains(&other)
        })
        .map(|(id, _)| id))
}

/// El comprobante dice qué tarjeta se pagó: deja de ser un gasto. Lo que ya clasificó la persona no se toca.
fn settle(conn: &Connection, id: i64, r: &Receipt) -> Result<Option<String>> {
    let Kind::CardPayment(card) = &r.kind else { return Ok(None) };
    let pending: bool = conn.query_row("SELECT status = 'pending' FROM transactions WHERE id = ?", [id], |r| r.get(0))?;
    match banks::card_account(conn, card)? {
        Some(account) if pending => {
            classify::to_account(conn, id, account)?;
            Ok(Some(format!("la tarjeta {card}")))
        }
        _ => Ok(None),
    }
}

/// Marca los pagos del calendario que demuestra un correo. `seen_as` es el correo que comparan las reglas.
fn match_calendar(conn: &Connection, e: &Email, seen_as: &Email, receipt: Option<&Receipt>, body: &str) -> Result<Vec<String>> {
    let text = plain(body);
    let mut marked = Vec::new();
    for b in candidates(conn, seen_as)? {
        let needle = b.mail_text.as_deref().map(plain).filter(|n| !n.is_empty());
        let at = match &needle {
            Some(n) => match text.find(n.as_str()) {
                Some(at) => at + n.len(),
                None => continue,
            },
            None => 0,
        };
        let Some(period) = period_for(conn, &b, e.date())? else { continue };
        let expected = match b.plan_item_id {
            Some(id) => plan::value_at(conn, id, period)?,
            None => None,
        };
        // Un correo del banco trae un solo monto; una factura puede listar varios servicios.
        let from_bank = banks::of(conn, e)?.is_some();
        let mut converted = None;
        if b.mail_usd {
            // Sin la TRM no se registra ni se anota: se vuelve a intentar en la próxima revisión.
            let Some(rate) = rate_on(conn, e.date())? else { continue };
            converted = from_usd(&text, at, rate);
        }
        let read = match receipt {
            _ if b.mail_usd => converted.as_ref().map(|c| c.0),
            Some(r) => Some(r.amount),
            None => first_amount(if from_bank { &text } else { &text[at..] }),
        };
        let close = |a: i64, times: i64| expected.is_none_or(|x| a <= x * times && a * times >= x);
        let amount = if from_bank || converted.is_some() { read } else { read.filter(|a| close(*a, 3)).or(expected) };
        if b.mail_amount {
            // El aviso no dice qué se pagó: solo vale por el monto y la fecha de siempre, y una vez.
            let same_amount = read.is_some_and(|a| expected.is_some_and(|x| (a - x).abs() * 100 <= x * 15));
            let on_time = (period.day(b.due_day) - e.date()).num_days().abs() <= NEAR_DAYS;
            let proven: bool = conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM bill_payments WHERE bill_id = ? AND period = ? AND message_id IS NOT NULL)",
                params![b.id, period.to_string()],
                |r| r.get(0),
            )?;
            if !same_amount || !on_time || proven {
                continue;
            }
        }
        if !b.card && (b.plan_item_id.is_none() || amount.is_none()) {
            continue;
        }
        if marked.is_empty() {
            log(conn, e, "parsed", Some(template(receipt)), None)?;
        }
        if let (None, Some(amount)) = (receipt, amount) {
            charge_of(conn, &b, amount, e.date())?;
        }
        // Ya estaba marcado, a mano o por el cobro en la tarjeta: el comprobante lo confirma y no se repite el gasto.
        let manual: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT id, transaction_id FROM bill_payments WHERE bill_id = ? AND period = ? AND message_id IS NULL LIMIT 1",
                params![b.id, period.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        // Un correo puede probar dos cobros; la llave guarda el del primero.
        let key = if marked.is_empty() { e.id.clone() } else { format!("{}#{}", e.id, b.id) };
        let tx_id = match manual {
            Some((id, tx_id)) => {
                conn.execute("UPDATE bill_payments SET message_id = ? WHERE id = ?", params![key, id])?;
                tx_id
            }
            None => {
                let tx_id = record(conn, &b, period, &e.date().to_string(), amount, None, Some(&key))?;
                if let Some((_, note)) = &converted {
                    conn.execute("UPDATE transactions SET note = ? WHERE id IS ?", params![note, tx_id])?;
                }
                tx_id
            }
        };
        if let Some(id) = tx_id {
            source(conn, id, e, receipt)?;
        }
        marked.push(b.name.clone());
    }
    Ok(marked)
}

/// ¿El comercio de un cobro es el de este pago del calendario?
fn same_shop(b: &Bill, merchant: &str) -> bool {
    const COMMON: [&str; 10] = ["from", "receipt", "email", "mail", "facture", "pago", "valor", "com", "biz", "pro"];
    let words = |s: &str| plain(s).split(|c: char| !c.is_alphanumeric()).map(String::from).collect::<Vec<_>>();
    let (joined, apart) = (letters(merchant), words(merchant));
    [Some(&b.name), b.mail_from.as_ref(), b.mail_subject.as_ref(), b.mail_text.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(|s| words(s))
        // Una palabra corta, como «Max», solo vale completa.
        .any(|w| !COMMON.contains(&w.as_str()) && ((w.len() >= 4 && joined.contains(&w)) || (w.len() == 3 && apart.contains(&w))))
}

/// Llegó la factura de algo que ya se cobró en la tarjeta: ese cobro es el pago.
fn charge_of(conn: &Connection, b: &Bill, amount: i64, date: NaiveDate) -> Result<()> {
    let category: Option<i64> =
        conn.query_row("SELECT category_id FROM plan_items WHERE id IS ?", [b.plan_item_id], |r| r.get(0)).optional()?.flatten();
    let Some(category) = category else { return Ok(()) };
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, m.name FROM transactions t JOIN merchants m ON m.id = t.merchant_id
         WHERE t.status = 'pending' AND t.kind = 'expense' AND abs(t.amount - ?1) * 5 <= ?1
           AND abs(julianday(t.date) - julianday(?2)) <= ?3
           AND EXISTS (SELECT 1 FROM transaction_sources s WHERE s.transaction_id = t.id)
         ORDER BY abs(t.amount - ?1)",
    )?;
    let rows: Vec<(i64, String)> = stmt
        .query_map(params![amount, date.to_string(), INVOICE_DAYS], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    match rows.into_iter().find(|(_, shop)| same_shop(b, shop)) {
        Some((id, _)) => tx::categorize(conn, id, category),
        None => Ok(()),
    }
}

/// Llegó el cobro en la tarjeta de algo que ya registró su factura: se corrigen el monto y la cuenta.
fn invoice_of(conn: &Connection, e: &Email, bank: &Bank, r: &Receipt) -> Result<Option<i64>> {
    let (Some(shop), Kind::Payment | Kind::Purchase(_)) = (&r.merchant, &r.kind) else { return Ok(None) };
    let bills = list(conn)?;
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, p.bill_id FROM bill_payments p JOIN transactions t ON t.id = p.transaction_id
         WHERE p.message_id IS NOT NULL AND abs(t.amount - ?1) * 5 <= t.amount AND abs(julianday(t.date) - julianday(?2)) <= ?3
           AND EXISTS (SELECT 1 FROM transaction_sources s WHERE s.transaction_id = t.id)
           AND NOT EXISTS (SELECT 1 FROM transaction_sources s JOIN emails m ON m.message_id = s.email_id
                           WHERE s.transaction_id = t.id AND m.template <> 'factura')
         ORDER BY abs(t.amount - ?1)",
    )?;
    let rows: Vec<(i64, i64)> = stmt
        .query_map(params![r.amount, e.date().to_string(), INVOICE_DAYS], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let found = rows.into_iter().find(|(_, bill)| bills.iter().any(|b| b.id == *bill && same_shop(b, shop)));
    let Some((id, _)) = found else { return Ok(None) };
    conn.execute("UPDATE transactions SET amount = ?, account_id = ? WHERE id = ?", params![r.amount, account_for(conn, bank, r)?, id])?;
    conn.execute("UPDATE bill_payments SET amount = ? WHERE transaction_id = ?", params![r.amount, id])?;
    Ok(Some(id))
}

fn account_for(conn: &Connection, bank: &Bank, r: &Receipt) -> Result<i64> {
    let account = match &r.kind {
        Kind::Purchase(card) | Kind::Advance(card) => banks::card_account(conn, card)?,
        Kind::CardPayment(_) => None,
        Kind::Payment | Kind::Transfer => bank.account_id,
    };
    account.map_or_else(|| default_account(conn), Ok)
}

/// Anota un movimiento que no está en el calendario. Devuelve su nombre si se pudo clasificar solo.
fn register(conn: &Connection, e: &Email, bank: &Bank, r: &Receipt) -> Result<Option<String>> {
    if let Some(id) = invoice_of(conn, e, bank, r)? {
        source(conn, id, e, Some(r))?;
        return Ok(None);
    }
    let date = e.date().to_string();
    // Ya lo habían registrado a mano: el correo lo confirma y no se repite.
    let known: Option<i64> = conn
        .query_row(
            "SELECT t.id FROM transactions t JOIN accounts a ON a.id = t.account_id
             WHERE t.amount = ?1 AND t.kind IN ('expense','transfer') AND a.type <> 'cash' AND abs(julianday(t.date) - julianday(?2)) <= 1
               AND NOT EXISTS (SELECT 1 FROM transaction_sources s WHERE s.transaction_id = t.id)
               AND NOT EXISTS (SELECT 1 FROM bill_payments b WHERE b.transaction_id = t.id AND b.message_id IS NOT NULL)
             ORDER BY abs(julianday(t.date) - julianday(?2)) LIMIT 1",
            params![r.amount, date],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = known {
        source(conn, id, e, Some(r))?;
        return settle(conn, id, r);
    }
    let account_id = account_for(conn, bank, r)?;
    let mut input = tx::TxInput {
        date: date.clone(),
        kind: "expense".into(),
        amount: r.amount,
        account_id,
        counter_account_id: None,
        category_id: None,
        note: r.merchant.is_none().then(|| r.what.clone()),
        merchant: r.merchant.clone(),
    };
    if let Kind::Advance(_) = r.kind {
        let to = default_account(conn)?;
        if to != account_id {
            (input.kind, input.counter_account_id) = ("transfer".into(), Some(to));
        }
    } else if let Some(name) = &r.merchant {
        input.category_id = classify::recurring(conn, name, &date, r.amount)?;
    }
    let id = tx::add(conn, &input)?;
    source(conn, id, e, Some(r))?;
    if let Some(card) = settle(conn, id, r)? {
        return Ok(Some(card));
    }
    let done: bool = conn.query_row("SELECT status = 'confirmed' FROM transactions WHERE id = ?", [id], |r| r.get(0))?;
    Ok(r.merchant.clone().filter(|_| done))
}

#[derive(Debug, Clone, Serialize)]
pub struct Unread {
    pub id: String,
    pub sender: String,
    pub date: String,
    /// Qué pasó y el asunto del correo.
    pub problem: String,
}

/// Correos que parecen un movimiento y no se registraron.
pub fn unread(conn: &Connection) -> Result<Vec<Unread>> {
    let mut stmt = conn.prepare_cached(
        "SELECT message_id, sender, substr(received_at, 1, 10), COALESCE(error, 'No pude leer este movimiento') FROM emails
         WHERE status = 'failed' ORDER BY received_at DESC",
    )?;
    let rows = stmt.query_map([], |r| Ok(Unread { id: r.get(0)?, sender: r.get(1)?, date: r.get(2)?, problem: r.get(3)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn dismiss(conn: &Connection, id: &str) -> Result<()> {
    conn.execute("UPDATE emails SET status = 'skipped' WHERE message_id = ?", [id])?;
    Ok(())
}
