//! Patrimonio frente a deudas, mes a mes.
use crate::{debts, goal, Month, Result};
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Wealth {
    pub month: Month,
    /// Ahorros guardados.
    pub saved: i64,
    /// Lo pagado de los planes de los proyectos.
    pub paid: i64,
    pub debt: i64,
}

/// Guarda cómo va el mes. La última foto de cada mes es la que queda.
pub fn record(conn: &Connection, month: Month) -> Result<()> {
    let saved: i64 = goal::savings(conn)?.iter().filter(|s| s.saved).map(|s| s.amount).sum();
    let paid: i64 = goal::list(conn)?.iter().map(|g| g.paid).sum();
    let debt: i64 = debts::list(conn)?.iter().map(|d| d.balance.max(0)).sum();
    if saved == 0 && paid == 0 && debt == 0 {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO wealth_months VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (month) DO UPDATE SET saved = ?2, paid = ?3, debt = ?4 WHERE (saved, paid, debt) IS NOT (?2, ?3, ?4)",
        params![month.to_string(), saved, paid, debt],
    )?;
    Ok(())
}

pub fn history(conn: &Connection) -> Result<Vec<Wealth>> {
    let mut stmt = conn.prepare_cached("SELECT month, saved, paid, debt FROM wealth_months ORDER BY month")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    rows.map(|row| {
        let (month, saved, paid, debt) = row?;
        Ok(Wealth { month: month.parse()?, saved, paid, debt })
    })
    .collect()
}
