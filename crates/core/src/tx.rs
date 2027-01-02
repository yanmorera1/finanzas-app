//! Movimientos, cuentas y categorías.
use crate::{bills, classify, invalid, month::parse_date, Month, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TxInput {
    pub date: String,
    /// `expense`, `income` o `transfer`.
    pub kind: String,
    /// Centavos. Negativo solo en un gasto devuelto.
    pub amount: i64,
    pub account_id: i64,
    #[serde(default)]
    pub counter_account_id: Option<i64>,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub merchant: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tx {
    pub id: i64,
    pub date: String,
    pub kind: String,
    pub amount: i64,
    pub account_id: i64,
    pub account: String,
    pub account_type: String,
    pub counter_account_id: Option<i64>,
    pub counter_account: Option<String>,
    pub counter_account_type: Option<String>,
    pub category_id: Option<i64>,
    pub category: Option<String>,
    pub merchant: Option<String>,
    pub note: Option<String>,
    pub status: String,
}

struct Checked {
    category_id: Option<i64>,
    counter: Option<i64>,
    merchant_id: Option<i64>,
    note: Option<String>,
    status: &'static str,
}

fn check(conn: &Connection, t: &TxInput) -> Result<Checked> {
    parse_date(&t.date)?;
    if t.amount == 0 || (t.amount < 0 && t.kind != "expense") {
        return invalid("Escribe un monto mayor que cero");
    }
    let mut out = Checked { category_id: None, counter: None, merchant_id: None, note: None, status: "confirmed" };
    let category_kind: Option<String> = match t.category_id {
        Some(id) => conn.query_row("SELECT kind FROM categories WHERE id = ?", [id], |r| r.get(0)).optional()?,
        None => None,
    };
    match t.kind.as_str() {
        "transfer" => {
            if t.counter_account_id.is_none() || t.counter_account_id == Some(t.account_id) {
                return invalid("Elige una cuenta de destino distinta a la de origen");
            }
            out.counter = t.counter_account_id;
        }
        "income" if category_kind.as_deref() == Some("income") => out.category_id = t.category_id,
        "income" => return invalid("Elige qué tipo de ingreso es"),
        "expense" => {
            if category_kind.as_deref() == Some("income") {
                return invalid("Esa categoría es de ingresos");
            }
            out.category_id = category_kind.and(t.category_id);
            if out.category_id.is_none() {
                out.status = "pending";
            }
        }
        _ => return invalid("Tipo de movimiento desconocido"),
    }
    let clean = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    out.note = clean(&t.note);
    if let Some(name) = clean(&t.merchant) {
        conn.execute("INSERT OR IGNORE INTO merchants (name) VALUES (?)", [&name])?;
        out.merchant_id = Some(conn.query_row("SELECT id FROM merchants WHERE name = ?", [&name], |r| r.get(0))?);
    }
    Ok(out)
}

pub fn add(conn: &Connection, t: &TxInput) -> Result<i64> {
    let id = insert(conn, t)?;
    bills::adopt(conn, id)?;
    Ok(id)
}

/// Guarda sin buscar a qué pago del calendario corresponde.
pub(crate) fn insert(conn: &Connection, t: &TxInput) -> Result<i64> {
    let mut c = check(conn, t)?;
    if let ("pending", Some(name)) = (c.status, &t.merchant) {
        if let Some(category) = classify::remembered(conn, name.trim())? {
            (c.category_id, c.status) = (Some(category), "confirmed");
        }
    }
    conn.execute(
        "INSERT INTO transactions (date, kind, amount, account_id, counter_account_id, category_id, merchant_id, note, status)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![t.date, t.kind, t.amount, t.account_id, c.counter, c.category_id, c.merchant_id, c.note, c.status],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn update(conn: &Connection, id: i64, t: &TxInput) -> Result<()> {
    let c = check(conn, t)?;
    let changed = conn.execute(
        "UPDATE transactions SET date = ?, kind = ?, amount = ?, account_id = ?, counter_account_id = ?,
                category_id = ?, merchant_id = ?, note = ?, status = ? WHERE id = ?",
        params![t.date, t.kind, t.amount, t.account_id, c.counter, c.category_id, c.merchant_id, c.note, c.status, id],
    )?;
    if changed == 0 {
        return invalid("Ese movimiento ya no existe");
    }
    bills::adopt(conn, id)
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM transactions WHERE id = ?", [id])?;
    Ok(())
}

pub fn count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?)
}

/// Asigna categoría a un movimiento pendiente.
pub fn categorize(conn: &Connection, id: i64, category_id: i64) -> Result<()> {
    let changed = conn.execute(
        "UPDATE transactions SET category_id = ?1, status = 'confirmed'
         WHERE id = ?2 AND kind = 'expense' AND (SELECT kind FROM categories WHERE id = ?1) <> 'income'",
        params![category_id, id],
    )?;
    if changed == 0 {
        return invalid("Ese movimiento no se puede clasificar así");
    }
    bills::adopt(conn, id)
}

#[derive(Debug, Default, Deserialize)]
pub struct Filter {
    /// Mes del presupuesto, que puede no ser el de la fecha.
    pub month: Option<Month>,
    /// Mes de la fecha.
    pub dated: Option<Month>,
    pub query: Option<String>,
    pub category_id: Option<i64>,
    #[serde(default)]
    pub pending: bool,
}

pub fn list(conn: &Connection, f: &Filter) -> Result<Vec<Tx>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.date, t.kind, t.amount, t.account_id, a.name, t.counter_account_id, b.name,
                t.category_id, COALESCE(p.name || ' / ', '') || c.name, m.name, t.note, t.status, a.type, b.type
         FROM transactions t JOIN accounts a ON a.id = t.account_id
         LEFT JOIN accounts b ON b.id = t.counter_account_id
         LEFT JOIN categories c ON c.id = t.category_id LEFT JOIN categories p ON p.id = c.parent_id
         LEFT JOIN merchants m ON m.id = t.merchant_id
         WHERE (?1 IS NULL OR COALESCE(t.budget_month, substr(t.date, 1, 7)) = ?1)
           AND (?2 IS NULL OR instr(lower(concat_ws(' ', m.name, t.note, p.name, c.name, a.name)), lower(?2)))
           AND (?3 IS NULL OR c.id = ?3 OR c.parent_id = ?3)
           AND (NOT ?4 OR t.status = 'pending')
           AND (?5 IS NULL OR substr(t.date, 1, 7) = ?5)
         ORDER BY t.date DESC, t.id DESC",
    )?;
    let rows = stmt.query_map(
        params![
            f.month.map(|m| m.to_string()),
            f.query.as_deref().map(str::trim).filter(|q| !q.is_empty()),
            f.category_id,
            f.pending,
            f.dated.map(|m| m.to_string())
        ],
        |r| {
            Ok(Tx {
                id: r.get(0)?,
                date: r.get(1)?,
                kind: r.get(2)?,
                amount: r.get(3)?,
                account_id: r.get(4)?,
                account: r.get(5)?,
                counter_account_id: r.get(6)?,
                counter_account: r.get(7)?,
                category_id: r.get(8)?,
                category: r.get(9)?,
                merchant: r.get(10)?,
                note: r.get(11)?,
                status: r.get(12)?,
                account_type: r.get(13)?,
                counter_account_type: r.get(14)?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub r#type: String,
}

pub fn accounts(conn: &Connection) -> Result<Vec<Account>> {
    let mut stmt = conn.prepare_cached("SELECT id, name, type FROM accounts WHERE active = 1 ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok(Account { id: r.get(0)?, name: r.get(1)?, r#type: r.get(2)? }))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn save_account(conn: &Connection, id: Option<i64>, name: &str, kind: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        return invalid("Escribe el nombre de la cuenta");
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM accounts WHERE name = ? COLLATE NOCASE AND id IS NOT ? AND active = 1)",
        params![name, id],
        |r| r.get(0),
    )?;
    if taken {
        return invalid(format!("Ya existe una cuenta llamada «{name}»"));
    }
    match id {
        Some(id) => conn.execute("UPDATE accounts SET name = ?, type = ? WHERE id = ?", params![name, kind, id])?,
        None => conn.execute("INSERT INTO accounts (name, type) VALUES (?, ?)", params![name, kind])?,
    };
    // Una tarjeta o un crédito siempre tiene su ficha de deuda.
    conn.execute(
        "INSERT INTO debts (account_id) SELECT id FROM accounts
         WHERE type IN ('credit_card','loan') AND id NOT IN (SELECT account_id FROM debts)",
        [],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub kind: String,
}

pub fn categories(conn: &Connection) -> Result<Vec<Category>> {
    let mut stmt = conn.prepare_cached("SELECT id, parent_id, name, kind FROM categories ORDER BY sort, id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Category { id: r.get(0)?, parent_id: r.get(1)?, name: r.get(2)?, kind: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
