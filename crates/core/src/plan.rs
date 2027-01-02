//! Valores del presupuesto con fecha de vigencia, y cambios que se pueden deshacer.
use crate::{classify, conditions::{self, Condition}, invalid, month::today, receipts::plain, tax, Month, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Income,
    Deduction,
    Expense,
}
impl Side {
    pub fn sql(self) -> &'static str {
        match self {
            Side::Income => "income",
            Side::Deduction => "deduction",
            Side::Expense => "expense",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanLine {
    pub item_id: i64,
    pub name: String,
    pub side: Side,
    pub category_id: Option<i64>,
    pub unit: String,
    /// Centavos, o centésimas de punto si `unit` es `percent`.
    pub value: i64,
    /// Lo que representa en el mes, siempre en centavos.
    pub amount: i64,
    pub valid_from: String,
    pub one_off: bool,
    /// La app calcula el valor.
    pub auto: bool,
    pub stable: bool,
    /// Lo que ya se apartó para este concepto en el mes.
    pub assigned: Option<i64>,
    /// La tarjeta que lo paga. Se liquida con la nómina, así que su plata no se aparta.
    pub card: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MonthPlan {
    pub month: Month,
    pub lines: Vec<PlanLine>,
    pub gross: i64,
    pub deductions: i64,
    pub net: i64,
    pub expenses: i64,
    pub free: i64,
}

pub fn month_plan(conn: &Connection, month: Month) -> Result<MonthPlan> {
    let mut stmt = conn.prepare_cached(
        "SELECT i.id, i.name, i.side, i.category_id, i.unit, i.stable, i.contributes, i.base_item_id,
                v.value, v.valid_from, v.one_off,
                (SELECT amount FROM plan_assignments WHERE item_id = i.id AND month = substr(?1, 1, 7)),
                -- Un concepto sin pago en el calendario sigue a los demás de su categoría.
                (SELECT a.name FROM bills b JOIN accounts a ON a.id = b.account_id JOIN plan_items x ON x.id = b.plan_item_id
                   LEFT JOIN categories y ON y.id = x.category_id
                 WHERE a.type = 'credit_card' AND (x.id = i.id OR (
                   y.parent_id = c.parent_id AND NOT EXISTS (SELECT 1 FROM bills WHERE plan_item_id = i.id))) LIMIT 1),
                v.auto
         FROM plan_items i JOIN plan_values v ON v.rowid = (
           SELECT rowid FROM plan_values WHERE item_id = i.id AND valid_from <= ?1
             AND (valid_to IS NULL OR valid_to >= ?1)
           ORDER BY one_off DESC, valid_from DESC LIMIT 1)
         LEFT JOIN categories c ON c.id = i.category_id
         LEFT JOIN categories p ON p.id = c.parent_id
         ORDER BY COALESCE(p.sort, c.sort), i.id",
    )?;
    let mut contributing = 0;
    let mut rows = Vec::new();
    let mut q = stmt.query([month.first().to_string()])?;
    while let Some(r) = q.next()? {
        let side = match r.get::<_, String>(2)?.as_str() {
            "income" => Side::Income,
            "deduction" => Side::Deduction,
            _ => Side::Expense,
        };
        let value: i64 = r.get(8)?;
        let line = PlanLine {
            item_id: r.get(0)?,
            name: r.get(1)?,
            side,
            category_id: r.get(3)?,
            unit: r.get(4)?,
            value,
            amount: value,
            valid_from: r.get(9)?,
            one_off: r.get(10)?,
            auto: r.get(13)?,
            stable: r.get(5)?,
            assigned: r.get(11)?,
            card: r.get(12)?,
        };
        if r.get::<_, bool>(6)? {
            contributing += value;
        }
        rows.push((line, r.get::<_, Option<i64>>(7)?));
    }
    let base_of = |id: i64| rows.iter().find(|(l, _)| l.item_id == id).map_or(0, |(l, _)| l.value);
    let mut lines: Vec<PlanLine> = rows
        .iter()
        .map(|(line, base)| {
            let mut line = line.clone();
            if let Some(base) = base {
                // Los aportes de nómina se liquidan a la centena de pesos superior.
                let exact = (base_of(*base) + contributing) * line.value;
                line.amount = (exact + 10_000 * 10_000 - 1) / (10_000 * 10_000) * 10_000;
            }
            line
        })
        .collect();
    if let Some(at) = lines.iter().position(|l| l.auto) {
        let income = rows.iter().find_map(|(_, base)| *base).map_or(0, base_of) + contributing;
        let of = |f: fn(&PlanLine) -> bool| lines.iter().filter(|l| f(l)).map(|l| l.amount).sum::<i64>();
        let tax = tax::withholding(income, of(|l| l.unit == "percent"), of(is_afc));
        (lines[at].value, lines[at].amount) = (tax, tax);
    }
    let sum = |side| lines.iter().filter(|l| l.side == side).map(|l| l.amount).sum::<i64>();
    let (gross, deductions, expenses) = (sum(Side::Income), sum(Side::Deduction), sum(Side::Expense));
    let net = gross - deductions;
    Ok(MonthPlan { month, lines, gross, deductions, net, expenses, free: net - expenses })
}

/// La AFC es un descuento de nómina, pero es ahorro para el apartamento.
pub fn is_afc(l: &PlanLine) -> bool {
    l.side == Side::Deduction && plain(&l.name).split(' ').any(|w| w == "afc")
}

/// Marca o desmarca la plata de unos gastos como ya apartada en el mes, por su valor de hoy.
pub fn assign(conn: &mut Connection, month: Month, items: &[i64], on: bool) -> Result<()> {
    let lines = month_plan(conn, month)?.lines;
    let t = conn.transaction()?;
    for l in lines.iter().filter(|l| l.side == Side::Expense && l.card.is_none() && items.contains(&l.item_id)) {
        t.execute("DELETE FROM plan_assignments WHERE item_id = ? AND month = ?", params![l.item_id, month.to_string()])?;
        if on {
            t.execute("INSERT INTO plan_assignments (item_id, month, amount, date) VALUES (?, ?, ?, ?)", params![l.item_id, month.to_string(), l.amount, today().to_string()])?;
        }
    }
    t.commit()?;
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanValue {
    pub valid_from: String,
    pub valid_to: Option<String>,
    pub one_off: bool,
    pub value: i64,
    #[serde(default)]
    pub auto: bool,
}

pub fn history(conn: &Connection, item_id: i64) -> Result<Vec<PlanValue>> {
    let mut stmt = conn.prepare_cached(
        "SELECT valid_from, valid_to, one_off, value, auto FROM plan_values WHERE item_id = ? ORDER BY valid_from, one_off",
    )?;
    let rows = stmt.query_map([item_id], |r| {
        Ok(PlanValue { valid_from: r.get(0)?, valid_to: r.get(1)?, one_off: r.get(2)?, value: r.get(3)?, auto: r.get(4)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PlanChange {
    SetValue { item_id: i64, value: i64, from: Month, #[serde(default)] only_month: bool },
    AddItem {
        name: String,
        side: Side,
        /// Categoría a la que pertenece un gasto. Sin ella se crea una categoría nueva.
        #[serde(default)]
        parent_id: Option<i64>,
        value: i64,
        from: Month,
        #[serde(default)]
        stable: bool,
    },
    /// El concepto deja de contar después de `last`.
    EndItem { item_id: i64, last: Month },
    /// Los pagos nuevos del comercio van a esa categoría. Sin categoría, la regla se borra.
    SetRule { merchant: String, category_id: Option<i64> },
    /// Crea el aviso, o lo cambia si trae `id`.
    SetCondition { condition: Condition },
    DeleteCondition { id: i64 },
}

#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub id: String,
    pub created_at: String,
    pub origin: String,
    pub status: String,
    pub summary: String,
}

/// Cómo estaba algo antes o después de un cambio. Se guarda en el historial.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum State {
    Item { item_id: i64, exists: bool, values: Vec<PlanValue> },
    Rule { merchant: String, category_id: Option<i64> },
    Condition { condition_id: i64, saved: Option<Condition> },
}

fn item_state(conn: &Connection, item_id: i64) -> Result<State> {
    let exists = conn.query_row("SELECT EXISTS (SELECT 1 FROM plan_items WHERE id = ?)", [item_id], |r| r.get(0))?;
    Ok(State::Item { item_id, exists, values: history(conn, item_id)? })
}

fn rule_state(conn: &Connection, merchant: &str) -> Result<State> {
    Ok(State::Rule { merchant: merchant.into(), category_id: classify::remembered(conn, merchant)? })
}

fn condition_state(conn: &Connection, id: i64) -> Result<State> {
    Ok(State::Condition { condition_id: id, saved: conditions::list(conn)?.into_iter().find(|c| c.id == Some(id)) })
}

impl State {
    /// Lo mismo, como está ahora.
    fn now(&self, conn: &Connection) -> Result<State> {
        match self {
            State::Item { item_id, .. } => item_state(conn, *item_id),
            State::Rule { merchant, .. } => rule_state(conn, merchant),
            State::Condition { condition_id, .. } => condition_state(conn, *condition_id),
        }
    }

    fn restore(&self, conn: &Connection) -> Result<()> {
        match self {
            State::Item { item_id, exists, values } => {
                conn.execute("DELETE FROM plan_values WHERE item_id = ?", [item_id])?;
                for v in values {
                    conn.execute(
                        "INSERT INTO plan_values (item_id, valid_from, valid_to, one_off, value, auto) VALUES (?, ?, ?, ?, ?, ?)",
                        params![item_id, v.valid_from, v.valid_to, v.one_off, v.value, v.auto],
                    )?;
                }
                if !exists {
                    conn.execute("DELETE FROM plan_items WHERE id = ?", [item_id])?;
                }
                Ok(())
            }
            State::Rule { merchant, category_id } => classify::remember_as(conn, merchant, *category_id),
            State::Condition { saved: Some(c), .. } => conditions::save(conn, c),
            State::Condition { condition_id, .. } => conditions::delete(conn, *condition_id),
        }
    }
}

fn describe(value: i64, unit: &str) -> String {
    if unit == "percent" {
        format!("{} %", (value as f64 / 100.0).to_string().replace('.', ","))
    } else {
        crate::money::format_cop(value)
    }
}

/// Lo que hicieron unos cambios.
struct Done {
    before: Vec<State>,
    after: Vec<State>,
    summary: String,
}

fn run(tx: &Connection, changes: &[PlanChange]) -> Result<Done> {
    let (mut before, mut summary) = (Vec::<State>::new(), Vec::new());
    for change in changes {
        // Si varios cambios tocan lo mismo, cuenta el estado anterior al primero.
        let mut touch = |s: State| -> Result<()> {
            let seen = before.iter().any(|b| match (b, &s) {
                (State::Item { item_id: a, .. }, State::Item { item_id: b, .. }) => a == b,
                (State::Rule { merchant: a, .. }, State::Rule { merchant: b, .. }) => a.to_lowercase() == b.to_lowercase(),
                (State::Condition { condition_id: a, .. }, State::Condition { condition_id: b, .. }) => a == b,
                _ => false,
            });
            if !seen {
                before.push(s);
            }
            Ok(())
        };
        match change {
            PlanChange::SetValue { item_id, value, from, only_month } => {
                touch(item_state(tx, *item_id)?)?;
                let (name, unit) = item(tx, *item_id)?;
                check_value(*value, &unit)?;
                let old = value_at(tx, *item_id, *from)?;
                put_value(tx, *item_id, *value, *from, *only_month)?;
                summary.push(format!(
                    "{name}: {} {} {}",
                    match old {
                        Some(old) => format!("de {} a {}", describe(old, &unit), describe(*value, &unit)),
                        None => describe(*value, &unit),
                    },
                    if *only_month { "solo en" } else { "desde" },
                    from.name()
                ));
            }
            PlanChange::AddItem { name, side, parent_id, value, from, stable } => {
                let name = name.trim();
                if name.is_empty() {
                    return invalid("Escribe un nombre para el concepto");
                }
                check_value(*value, "cop")?;
                let found: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM plan_items WHERE side = ? AND name = ? COLLATE NOCASE",
                        params![side.sql(), name],
                        |r| r.get(0),
                    )
                    .optional()?;
                let id = match found {
                    Some(id) if value_at(tx, id, *from)?.is_some() => {
                        return invalid(format!("Ya existe un concepto llamado «{name}»"))
                    }
                    Some(id) => {
                        touch(item_state(tx, id)?)?;
                        id
                    }
                    None => {
                        let category = match side {
                            Side::Expense => Some(category(tx, name, *parent_id)?),
                            _ => None,
                        };
                        tx.execute(
                            "INSERT INTO plan_items (name, side, category_id, stable) VALUES (?, ?, ?, ?)",
                            params![name, side.sql(), category, stable],
                        )?;
                        let id = tx.last_insert_rowid();
                        touch(State::Item { item_id: id, exists: false, values: vec![] })?;
                        id
                    }
                };
                put_value(tx, id, *value, *from, false)?;
                summary.push(format!("{name}: nuevo, {} desde {}", describe(*value, "cop"), from.name()));
            }
            PlanChange::EndItem { item_id, last } => {
                touch(item_state(tx, *item_id)?)?;
                let (name, _) = item(tx, *item_id)?;
                let end = last.last().to_string();
                tx.execute("DELETE FROM plan_values WHERE item_id = ? AND valid_from > ?", params![item_id, end])?;
                tx.execute(
                    "UPDATE plan_values SET valid_to = ?2 WHERE item_id = ?1 AND (valid_to IS NULL OR valid_to > ?2)",
                    params![item_id, end],
                )?;
                summary.push(format!("{name}: termina en {}", last.name()));
            }
            PlanChange::SetRule { merchant, category_id } => {
                let merchant = merchant.trim();
                if merchant.is_empty() {
                    return invalid("Escribe el nombre del comercio");
                }
                let old = classify::remembered(tx, merchant)?;
                touch(rule_state(tx, merchant)?)?;
                classify::remember_as(tx, merchant, *category_id)?;
                summary.push(match (category_id, old) {
                    (Some(id), None) => format!("{merchant}: sus pagos van a {}", spending(tx, *id)?),
                    (Some(id), Some(old)) => format!("{merchant}: sus pagos pasan de {} a {}", spending(tx, old)?, spending(tx, *id)?),
                    (None, Some(_)) => format!("{merchant}: sus pagos ya no se clasifican solos"),
                    (None, None) => return invalid(format!("No hay una regla para «{merchant}»")),
                });
            }
            PlanChange::SetCondition { condition: c } => {
                let old = match c.id {
                    Some(id) => Some(condition(tx, id)?),
                    None => None,
                };
                conditions::save(tx, c)?;
                let id = c.id.unwrap_or_else(|| tx.last_insert_rowid());
                let now = conditions::describe(tx, c)?;
                summary.push(match &old {
                    Some(old) => format!("Aviso «{}»: {now} (antes: {})", c.name.trim(), conditions::describe(tx, old)?),
                    None => format!("Aviso nuevo «{}»: {now}", c.name.trim()),
                });
                touch(State::Condition { condition_id: id, saved: old })?;
            }
            PlanChange::DeleteCondition { id } => {
                let old = condition(tx, *id)?;
                summary.push(format!("Aviso «{}»: eliminado", old.name));
                conditions::delete(tx, *id)?;
                touch(State::Condition { condition_id: *id, saved: Some(old) })?;
            }
        }
    }
    let after = before.iter().map(|s| s.now(tx)).collect::<Result<Vec<_>>>()?;
    Ok(Done { before, after, summary: summary.join("; ") })
}

/// Aplica los cambios en una sola transacción y los deja en el historial.
pub fn apply(conn: &mut Connection, changes: &[PlanChange], origin: &str) -> Result<Change> {
    let tx = conn.transaction()?;
    let id = apply_in(&tx, changes, origin)?;
    tx.commit()?;
    change(conn, &id)
}

pub(crate) fn apply_in(conn: &Connection, changes: &[PlanChange], origin: &str) -> Result<String> {
    let done = run(conn, changes)?;
    record(conn, origin, "applied", &done.summary, &done.before, &serde_json::to_string(&done.after)?)
}

/// Guarda los cambios como propuesta, sin tocar el plan. `measure` se evalúa antes y después de aplicarlos.
pub fn propose<T>(
    conn: &mut Connection,
    changes: &[PlanChange],
    origin: &str,
    measure: impl Fn(&Connection) -> Result<T>,
) -> Result<(Change, T, T)> {
    if changes.is_empty() {
        return invalid("La propuesta no trae cambios");
    }
    let was = measure(conn)?;
    let trial = conn.transaction()?;
    let done = run(&trial, changes)?;
    let would = measure(&trial)?;
    trial.rollback()?;
    let id = record(conn, origin, "proposed", &done.summary, &done.before, &serde_json::to_string(changes)?)?;
    Ok((change(conn, &id)?, was, would))
}

/// Aplica una propuesta. Si algo de lo que toca cambió desde entonces, la propuesta caduca.
pub fn confirm(conn: &mut Connection, change_id: &str) -> Result<Change> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let found: Option<(String, String)> = tx
        .query_row(
            "SELECT before_json, after_json FROM changes WHERE id = ? AND status = 'proposed'",
            [change_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((before, changes)) = found else {
        return invalid("Esa propuesta ya se aplicó, caducó o no existe");
    };
    for s in serde_json::from_str::<Vec<State>>(&before)? {
        if s.now(&tx)? != s {
            tx.execute("UPDATE changes SET status = 'expired' WHERE id = ?", [change_id])?;
            tx.commit()?;
            return invalid("La propuesta caducó porque un valor cambió después. Haz una nueva");
        }
    }
    let done = run(&tx, &serde_json::from_str::<Vec<PlanChange>>(&changes)?)?;
    tx.execute(
        "UPDATE changes SET status = 'applied', summary = ?, before_json = ?, after_json = ?, applied_at = datetime('now','-5 hours') WHERE id = ?",
        params![done.summary, serde_json::to_string(&done.before)?, serde_json::to_string(&done.after)?, change_id],
    )?;
    tx.commit()?;
    change(conn, change_id)
}

fn record(conn: &Connection, origin: &str, status: &str, summary: &str, before: &[State], after: &str) -> Result<String> {
    let id: String = conn.query_row("SELECT lower(hex(randomblob(6)))", [], |r| r.get(0))?;
    conn.execute(
        "INSERT INTO changes (id, created_at, origin, status, summary, before_json, after_json, applied_at)
         VALUES (?1, datetime('now','-5 hours'), ?2, ?3, ?4, ?5, ?6, iif(?3 = 'applied', datetime('now','-5 hours'), NULL))",
        params![id, origin, status, summary, serde_json::to_string(before)?, after],
    )?;
    Ok(id)
}

pub fn undo(conn: &mut Connection, change_id: &str) -> Result<Change> {
    let tx = conn.transaction()?;
    let found: Option<(String, String)> = tx
        .query_row(
            "SELECT before_json, after_json FROM changes WHERE id = ? AND status = 'applied'",
            [change_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((before, after)) = found else {
        return invalid("Ese cambio ya se deshizo o no existe");
    };
    for s in serde_json::from_str::<Vec<State>>(&after)? {
        if s.now(&tx)? != s {
            return invalid("Ese valor cambió después. Deshaz primero el cambio más reciente");
        }
    }
    for s in serde_json::from_str::<Vec<State>>(&before)? {
        s.restore(&tx)?;
    }
    tx.execute("UPDATE changes SET status = 'undone' WHERE id = ?", [change_id])?;
    tx.commit()?;
    change(conn, change_id)
}

pub fn changes(conn: &Connection) -> Result<Vec<Change>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, created_at, origin, status, summary FROM changes WHERE status IN ('applied','undone')
         ORDER BY applied_at DESC, rowid DESC LIMIT 30",
    )?;
    let rows = stmt.query_map([], read_change)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn change(conn: &Connection, id: &str) -> Result<Change> {
    Ok(conn.query_row("SELECT id, created_at, origin, status, summary FROM changes WHERE id = ?", [id], read_change)?)
}

fn read_change(r: &rusqlite::Row) -> rusqlite::Result<Change> {
    Ok(Change { id: r.get(0)?, created_at: r.get(1)?, origin: r.get(2)?, status: r.get(3)?, summary: r.get(4)? })
}

fn item(conn: &Connection, id: i64) -> Result<(String, String)> {
    match conn
        .query_row("SELECT name, unit FROM plan_items WHERE id = ?", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
    {
        Some(found) => Ok(found),
        None => invalid("Ese concepto no existe"),
    }
}

/// El nombre de una categoría de gasto.
fn spending(conn: &Connection, id: i64) -> Result<String> {
    match conn.query_row("SELECT name FROM categories WHERE id = ? AND kind <> 'income'", [id], |r| r.get(0)).optional()? {
        Some(name) => Ok(name),
        None => invalid("Esa categoría no existe o es de ingresos"),
    }
}

fn condition(conn: &Connection, id: i64) -> Result<Condition> {
    match conditions::list(conn)?.into_iter().find(|c| c.id == Some(id)) {
        Some(c) => Ok(c),
        None => invalid("Ese aviso no existe"),
    }
}

fn check_value(value: i64, unit: &str) -> Result<()> {
    if value < 0 || (unit == "percent" && value > 10_000) {
        return invalid(if unit == "percent" { "El porcentaje debe estar entre 0 y 100" } else { "El valor no puede ser negativo" });
    }
    Ok(())
}

pub(crate) fn value_at(conn: &Connection, item_id: i64, month: Month) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT value FROM plan_values WHERE item_id = ?1 AND valid_from <= ?2 AND (valid_to IS NULL OR valid_to >= ?2)
             ORDER BY one_off DESC, valid_from DESC LIMIT 1",
            params![item_id, month.first().to_string()],
            |r| r.get(0),
        )
        .optional()?)
}

pub(crate) fn put_value(conn: &Connection, item_id: i64, value: i64, from: Month, only_month: bool) -> Result<()> {
    if !only_month {
        // Una excepción del mismo mes taparía el valor nuevo.
        conn.execute(
            "DELETE FROM plan_values WHERE item_id = ? AND one_off = 1 AND valid_from = ?",
            params![item_id, from.first().to_string()],
        )?;
    }
    let to = only_month.then(|| from.last().to_string());
    conn.execute(
        "INSERT INTO plan_values (item_id, valid_from, valid_to, one_off, value) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (item_id, valid_from, one_off) DO UPDATE SET value = excluded.value, valid_to = excluded.valid_to, auto = 0",
        params![item_id, from.first().to_string(), to, only_month, value],
    )?;
    Ok(())
}

/// Un valor que rige de un mes a otro. Después vuelve el que regía antes, si había.
pub(crate) fn put_range(conn: &Connection, item_id: i64, value: i64, from: Month, last: Month) -> Result<()> {
    conn.execute(
        "INSERT INTO plan_values (item_id, valid_from, valid_to, one_off, value) VALUES (?, ?, ?, 0, ?)
         ON CONFLICT (item_id, valid_from, one_off) DO UPDATE SET value = excluded.value, valid_to = excluded.valid_to",
        params![item_id, from.first().to_string(), last.last().to_string(), value],
    )?;
    Ok(())
}

/// El concepto de gasto de una categoría. Lo crea con su nombre si falta.
pub(crate) fn category_item(conn: &Connection, category_id: i64, stable: bool) -> Result<i64> {
    let found: Option<i64> = conn
        .query_row("SELECT id FROM plan_items WHERE side = 'expense' AND category_id = ? ORDER BY id LIMIT 1", [category_id], |r| r.get(0))
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    let name: String = conn.query_row("SELECT name FROM categories WHERE id = ?", [category_id], |r| r.get(0))?;
    let taken: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM plan_items WHERE side = 'expense' AND name = ? COLLATE NOCASE)", [&name], |r| r.get(0))?;
    if taken {
        return invalid(format!("Ya existe un concepto llamado «{name}» en el presupuesto"));
    }
    conn.execute("INSERT INTO plan_items (name, side, category_id, stable) VALUES (?, 'expense', ?, ?)", params![name, category_id, stable])?;
    Ok(conn.last_insert_rowid())
}

/// Busca la categoría de un gasto y la crea si falta.
pub(crate) fn category(conn: &Connection, name: &str, parent: Option<i64>) -> Result<i64> {
    let found = conn
        .query_row(
            "SELECT id FROM categories WHERE name = ? COLLATE NOCASE AND parent_id IS ? AND kind <> 'income'",
            params![name, parent],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = found {
        return Ok(id);
    }
    conn.execute(
        "INSERT INTO categories (parent_id, name, kind, fixed, sort)
         SELECT ?1, ?2, COALESCE((SELECT kind FROM categories WHERE id = ?1), 'expense'),
                COALESCE((SELECT fixed FROM categories WHERE id = ?1), 0), 50",
        params![parent, name],
    )?;
    Ok(conn.last_insert_rowid())
}

#[derive(Debug, Clone, Serialize)]
pub struct Drift {
    pub item_id: i64,
    pub name: String,
    pub current: i64,
    pub suggested: i64,
}

/// Conceptos cuyo gasto real se alejó más de 10 % del estimado, hacia el mismo lado, los tres meses anteriores.
pub fn drift(conn: &Connection, month: Month) -> Result<Vec<Drift>> {
    let months: Vec<Month> = (1..=3).map(|n| month.plus(-n)).collect();
    let mut out = Vec::new();
    for line in month_plan(conn, month)?.lines {
        let (Side::Expense, false, Some(category)) = (line.side, line.stable, line.category_id) else { continue };
        let mut pairs = Vec::new();
        for m in &months {
            let spent: i64 = conn.query_row(
                "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE kind = 'expense' AND status <> 'ignored'
                 AND category_id = ? AND COALESCE(budget_month, substr(date, 1, 7)) = ?",
                params![category, m.to_string()],
                |r| r.get(0),
            )?;
            if let (Some(planned), true) = (value_at(conn, line.item_id, *m)?, spent > 0) {
                pairs.push((planned, spent));
            }
        }
        let over = |f: fn(i64, i64) -> bool| pairs.len() == 3 && pairs.iter().all(|(p, s)| f(*p, *s));
        if over(|p, s| s * 10 > p * 11) || over(|p, s| s * 10 < p * 9) {
            let mean = pairs.iter().map(|(_, s)| s).sum::<i64>() / 3;
            // Se propone en miles de pesos: es un estimado.
            let suggested = (mean + 50_000) / 100_000 * 100_000;
            if suggested != line.value {
                out.push(Drift { item_id: line.item_id, name: line.name, current: line.value, suggested });
            }
        }
    }
    Ok(out)
}
