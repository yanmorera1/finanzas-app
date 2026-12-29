//! Movimientos de cada día y saldo de la cuenta desde la que se paga.
use crate::{bills, boxes::Ledger, tx, Month, Result};
use chrono::NaiveDate;
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Day {
    pub date: String,
    pub income: i64,
    /// Gastos con cualquier cuenta. Pagar una tarjeta no suma: la compra ya contó.
    pub spent: i64,
    /// Saldo de la cuenta al terminar el día. `None` si aún no llega o no se puede saber.
    pub balance: Option<i64>,
    /// Rendimientos estimados de las cajitas.
    pub yields: i64,
    /// Lo que volvió de un CDT vencido, o salió hacia uno nuevo.
    pub cdt: i64,
    /// Lo que el saldo confirmado ese día corrigió frente al calculado.
    pub adjustment: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Calendar {
    pub account_id: i64,
    pub account: String,
    /// Fecha del último saldo confirmado.
    pub confirmed: Option<String>,
    /// Saldo con el que empieza el mes.
    pub opening: Option<i64>,
    pub days: Vec<Day>,
    pub movements: Vec<tx::Tx>,
}

pub fn month(conn: &Connection, month: Month, today: NaiveDate) -> Result<Calendar> {
    let account_id = bills::default_account(conn)?;
    let account = conn.query_row("SELECT name FROM accounts WHERE id = ?", [account_id], |r| r.get(0))?;
    let saldo = Ledger::load(conn, account_id, today.min(month.last()))?;
    let movements = tx::list(conn, &tx::Filter { dated: Some(month), ..Default::default() })?;
    let total = |date: &str, kind: &str| -> i64 {
        movements.iter().filter(|t| t.date == date && t.kind == kind && t.status != "ignored").map(|t| t.amount).sum()
    };
    let days = month
        .first()
        .iter_days()
        .take_while(|d| *d <= month.last())
        .map(|d| {
            let date = d.to_string();
            Day {
                income: total(&date, "income"),
                spent: total(&date, "expense"),
                balance: if d <= today { saldo.at(&date) } else { None },
                yields: saldo.days.get(&date).map_or(0, |d| d.yields),
                cdt: saldo.cdt(&date),
                adjustment: saldo.days.get(&date).map_or(0, |d| d.adjustment),
                date,
            }
        })
        .collect();
    let eve = month.first().pred_opt().unwrap();
    Ok(Calendar {
        account_id,
        account,
        confirmed: saldo.confirmed().cloned(),
        opening: if eve <= today { saldo.at(&eve.to_string()) } else { None },
        days,
        movements,
    })
}
