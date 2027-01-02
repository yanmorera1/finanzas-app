//! Saldos, intereses y fecha de salida de cada deuda.
use crate::{bills, invalid, month::{parse_date, today}, plan, tx, Month, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Debt {
    pub id: i64,
    pub account_id: i64,
    pub name: String,
    /// `loan` o `credit_card`.
    pub r#type: String,
    pub balance: i64,
    /// Fecha del último saldo confirmado; después de ella se suman los movimientos.
    pub balance_date: Option<String>,
    pub credit_limit: Option<i64>,
    pub rate_ea: Option<f64>,
    pub item_id: Option<i64>,
    pub category_id: Option<i64>,
    pub installment: Option<i64>,
    /// Lo que la cuota cobra además de la deuda: seguro y otros cargos.
    pub charges: i64,
    /// Los cargos se dedujeron del plazo; falta el valor del banco.
    pub charges_estimated: bool,
    pub due_day: Option<u32>,
    pub month_interest: Option<i64>,
    pub months_left: Option<i32>,
    pub payoff: Option<Month>,
}

impl Debt {
    /// La parte de la cuota que paga intereses y capital.
    pub fn to_debt(&self) -> Option<i64> {
        Some(self.installment? - self.charges)
    }
}

pub fn monthly_rate(rate_ea: f64) -> f64 {
    (1.0 + rate_ea).powf(1.0 / 12.0) - 1.0
}

/// Meses para terminar de pagar. `None` si la cuota no alcanza a cubrir los intereses.
pub fn months_left(balance: i64, installment: i64, rate_ea: f64) -> Option<i32> {
    let (b, c, r) = (balance as f64, installment as f64, monthly_rate(rate_ea));
    if balance <= 0 {
        return Some(0);
    }
    if installment <= 0 || b * r >= c {
        return None;
    }
    let n = if r == 0.0 { b / c } else { -(1.0 - b * r / c).ln() / (1.0 + r).ln() };
    Some(n.ceil() as i32)
}

/// Meses e intereses que faltan hasta saldar la deuda. `None` si la cuota no alcanza a cubrir los intereses.
pub fn payoff_cost(balance: i64, installment: i64, rate_ea: f64) -> Option<(i32, i64)> {
    let months = months_left(balance, installment, rate_ea)?;
    let rate = monthly_rate(rate_ea);
    let (mut left, mut interest) = (balance as f64, 0.0);
    for _ in 0..months {
        let due = left * rate;
        interest += due;
        left = (left + due - installment as f64).max(0.0);
    }
    Some((months, interest.round() as i64))
}

pub fn list(conn: &Connection) -> Result<Vec<Debt>> {
    let mut stmt = conn.prepare_cached(
        "SELECT d.id, d.account_id, a.name, a.type, d.credit_limit, d.rate_ea, d.plan_item_id, i.category_id,
                COALESCE((SELECT due_day FROM bills WHERE debt_id = d.id AND active = 1), d.due_day),
                s.date, COALESCE(s.balance, 0), d.charges, d.charges_estimated
         FROM debts d JOIN accounts a ON a.id = d.account_id LEFT JOIN plan_items i ON i.id = d.plan_item_id
         LEFT JOIN debt_snapshots s ON s.debt_id = d.id
           AND s.date = (SELECT MAX(date) FROM debt_snapshots WHERE debt_id = d.id)
         WHERE a.active = 1 AND a.type IN ('loan','credit_card')",
    )?;
    let mut debts: Vec<Debt> = stmt
        .query_map([], |r| {
            Ok(Debt {
                id: r.get(0)?,
                account_id: r.get(1)?,
                name: r.get(2)?,
                r#type: r.get(3)?,
                credit_limit: r.get(4)?,
                rate_ea: r.get(5)?,
                item_id: r.get(6)?,
                category_id: r.get(7)?,
                due_day: r.get(8)?,
                balance_date: r.get(9)?,
                balance: r.get(10)?,
                charges: r.get(11)?,
                charges_estimated: r.get(12)?,
                installment: None,
                month_interest: None,
                months_left: None,
                payoff: None,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let now = Month::current();
    for d in &mut debts {
        let rate = d.rate_ea.map(monthly_rate);
        let mut stmt = conn.prepare_cached(
            "SELECT kind, amount, account_id = ?1 FROM transactions
             WHERE status <> 'ignored' AND date > ?2
               AND (account_id = ?1 OR counter_account_id = ?1 OR (kind = 'expense' AND category_id = ?3))
             ORDER BY date, id",
        )?;
        let mut rows = stmt.query(params![d.account_id, d.balance_date.as_deref().unwrap_or(""), d.category_id])?;
        while let Some(r) = rows.next()? {
            let (kind, amount, from_debt): (String, i64, bool) = (r.get(0)?, r.get(1)?, r.get(2)?);
            d.balance += match (kind.as_str(), from_debt) {
                ("expense", true) | ("transfer", true) => amount,
                ("income", true) => -amount,
                // La cuota paga primero los cargos y los intereses del mes.
                ("expense", false) if d.r#type == "loan" => {
                    let interest = (d.balance as f64 * rate.unwrap_or(0.0)).round() as i64;
                    -(amount - d.charges - interest).max(0)
                }
                _ => -amount,
            };
        }
        if let Some(item) = d.item_id {
            d.installment = plan::value_at(conn, item, now)?;
        }
        if let (Some(ea), Some(rate)) = (d.rate_ea, rate) {
            d.month_interest = Some((d.balance.max(0) as f64 * rate).round() as i64);
            if let (Some(cuota), true) = (d.to_debt(), d.balance > 0) {
                d.months_left = months_left(d.balance, cuota, ea);
                d.payoff = d.months_left.map(|n| now.plus(n));
            }
        }
    }
    debts.sort_by_key(|d| -d.balance);
    Ok(debts)
}

#[derive(Debug, Deserialize)]
pub struct DebtEdit {
    pub id: i64,
    /// Si cambia, queda como saldo confirmado de hoy.
    pub balance: Option<i64>,
    pub credit_limit: Option<i64>,
    pub rate_ea: Option<f64>,
    pub due_day: Option<u32>,
    /// `None` deja los cargos como están.
    #[serde(default)]
    pub charges: Option<i64>,
    /// Cuota de un crédito que aún no está en el presupuesto.
    #[serde(default)]
    pub installment: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewDebt {
    pub name: String,
    /// `loan` o `credit_card`.
    pub r#type: String,
    pub balance: i64,
    #[serde(default)]
    pub credit_limit: Option<i64>,
    pub rate_ea: Option<f64>,
    #[serde(default)]
    pub installment: Option<i64>,
    #[serde(default)]
    pub charges: i64,
    pub due_day: Option<u32>,
}

/// Crea una deuda con su cuenta, su cuota en el presupuesto y su pago en el calendario.
pub fn create(conn: &mut Connection, d: &NewDebt) -> Result<i64> {
    let t = conn.transaction()?;
    let id = create_in(&t, d)?;
    t.commit()?;
    Ok(id)
}

pub(crate) fn create_in(conn: &Connection, d: &NewDebt) -> Result<i64> {
    if !["loan", "credit_card"].contains(&d.r#type.as_str()) {
        return invalid("Elige si es un crédito o una tarjeta");
    }
    if d.balance < 0 || (d.r#type == "loan" && d.balance == 0) {
        return invalid("Escribe cuánto debes hoy");
    }
    if d.charges < 0 || d.installment.is_some_and(|c| c <= d.charges) {
        return invalid("La cuota tiene que ser mayor que el seguro y los otros cargos");
    }
    tx::save_account(conn, None, &d.name, &d.r#type)?;
    let name = d.name.trim();
    let id: i64 = conn.query_row(
        "SELECT d.id FROM debts d JOIN accounts a ON a.id = d.account_id WHERE a.name = ? AND a.active = 1",
        [name],
        |r| r.get(0),
    )?;
    update(
        conn,
        &DebtEdit {
            id,
            balance: Some(d.balance),
            credit_limit: d.credit_limit,
            rate_ea: d.rate_ea,
            due_day: d.due_day,
            charges: Some(d.charges),
            installment: d.installment,
        },
    )?;
    if let Some(day) = d.due_day {
        let item: Option<i64> = conn.query_row("SELECT plan_item_id FROM debts WHERE id = ?", [id], |r| r.get(0))?;
        if d.r#type == "credit_card" || item.is_some() {
            let bill = bills::Bill::simple(name, item, Some(id), day);
            // El saldo de hoy ya cuenta con la cuota de este mes si su día pasó.
            let first_month = if Month::current().day(day) < today() { Month::current().plus(1) } else { Month::current() };
            bills::create(conn, &bills::Bill { first_month, ..bill })?;
        }
    }
    Ok(id)
}

/// Pone la cuota de un crédito en el presupuesto, desde este mes.
fn budget(conn: &Connection, debt_id: i64, installment: i64) -> Result<()> {
    let (name, item): (String, Option<i64>) = conn.query_row(
        "SELECT a.name, d.plan_item_id FROM debts d JOIN accounts a ON a.id = d.account_id WHERE d.id = ?",
        [debt_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if installment <= 0 {
        return invalid("Escribe una cuota mayor que cero");
    }
    let item = match item {
        Some(id) => id,
        None => {
            let parent: Option<i64> = conn
                .query_row("SELECT id FROM categories WHERE kind = 'debt' AND parent_id IS NULL ORDER BY id LIMIT 1", [], |r| r.get(0))
                .optional()?;
            let category = plan::category(conn, &name, parent)?;
            let id = plan::category_item(conn, category, true)?;
            conn.execute("UPDATE debts SET plan_item_id = ? WHERE id = ?", params![id, debt_id])?;
            id
        }
    };
    plan::put_value(conn, item, installment, Month::current(), false)
}

pub fn update(conn: &Connection, e: &DebtEdit) -> Result<()> {
    if e.due_day.is_some_and(|d| !(1..=31).contains(&d)) {
        return invalid("El día de pago va de 1 a 31");
    }
    if e.rate_ea.is_some_and(|r| !(0.0..=1.0).contains(&r)) {
        return invalid("La tasa anual debe estar entre 0 % y 100 %");
    }
    conn.execute(
        "UPDATE debts SET credit_limit = ?, rate_ea = ?, due_day = ? WHERE id = ?",
        params![e.credit_limit, e.rate_ea, e.due_day, e.id],
    )?;
    if let Some(charges) = e.charges {
        if charges < 0 {
            return invalid("Los cargos no pueden ser negativos");
        }
        conn.execute("UPDATE debts SET charges = ?, charges_estimated = 0 WHERE id = ?", params![charges, e.id])?;
    }
    if let Some(installment) = e.installment {
        budget(conn, e.id, installment)?;
    }
    if let Some(day) = e.due_day {
        conn.execute("UPDATE bills SET due_day = ? WHERE debt_id = ?", params![day, e.id])?;
    }
    if let Some(balance) = e.balance {
        set_balance(conn, e.id, &today().to_string(), balance, "manual")?;
    }
    Ok(())
}

/// Quita la deuda, su pago del calendario y su cuota del presupuesto. Los movimientos se conservan, y con ellos su cuenta.
pub fn delete(conn: &mut Connection, id: i64) -> Result<()> {
    let t = conn.transaction()?;
    let found: Option<(i64, Option<i64>)> = t
        .query_row(
            "SELECT d.account_id, d.plan_item_id FROM debts d JOIN accounts a ON a.id = d.account_id WHERE d.id = ? AND a.active = 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((account, item)) = found else { return invalid("Esa deuda ya no existe") };
    if let Some(item) = item {
        let now = Month::current();
        // Si la cuota de este mes ya se pagó, el presupuesto del mes la conserva.
        let paid: bool = t.query_row(
            "SELECT EXISTS (SELECT 1 FROM transactions t JOIN plan_items i ON i.category_id = t.category_id
               WHERE i.id = ? AND t.kind = 'expense' AND t.status <> 'ignored' AND COALESCE(t.budget_month, substr(t.date, 1, 7)) = ?)",
            params![item, now.to_string()],
            |r| r.get(0),
        )?;
        plan::apply_in(&t, &[plan::PlanChange::EndItem { item_id: item, last: if paid { now } else { now.plus(-1) } }], "app")?;
    }
    t.execute("DELETE FROM bills WHERE debt_id = ?1 OR plan_item_id = ?2", params![id, item])?;
    t.execute("DELETE FROM conditions WHERE debt_id = ?", [id])?;
    t.execute("UPDATE goals SET debt_id = NULL WHERE debt_id = ?", [id])?;
    t.execute("UPDATE bills SET account_id = NULL WHERE account_id = ?", [account])?;
    t.execute("UPDATE banks SET card_id = NULL WHERE card_id = ?", [account])?;
    t.execute("UPDATE accounts SET active = 0 WHERE id = ?", [account])?;
    t.commit()?;
    Ok(())
}

pub fn set_balance(conn: &Connection, debt_id: i64, date: &str, balance: i64, source: &str) -> Result<()> {
    parse_date(date)?;
    conn.execute(
        "INSERT INTO debt_snapshots VALUES (?, ?, ?, ?)
         ON CONFLICT (debt_id, date) DO UPDATE SET balance = excluded.balance, source = excluded.source",
        params![debt_id, date, balance, source],
    )?;
    Ok(())
}
