//! Avisos que dependen de una métrica. Nunca mueven dinero.
use crate::{debts, goal, invalid, money::format_cop, summary, Month, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Condition {
    pub id: Option<i64>,
    pub name: String,
    pub metric: String,
    pub category_id: Option<i64>,
    pub debt_id: Option<i64>,
    pub op: String,
    /// Centavos, o puntos enteros en `category_pct`.
    pub value: i64,
    pub action: String,
    pub message: Option<String>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Alert {
    pub condition_id: i64,
    /// Categoría que lo disparó, cuando la condición aplica a todas.
    pub subject: String,
    pub text: String,
    pub action: String,
}

pub fn list(conn: &Connection) -> Result<Vec<Condition>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, metric, category_id, debt_id, op, value, action, message, enabled FROM conditions ORDER BY id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Condition {
            id: r.get(0)?,
            name: r.get(1)?,
            metric: r.get(2)?,
            category_id: r.get(3)?,
            debt_id: r.get(4)?,
            op: r.get(5)?,
            value: r.get(6)?,
            action: r.get(7)?,
            message: r.get(8)?,
            enabled: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn save(conn: &Connection, c: &Condition) -> Result<()> {
    if c.name.trim().is_empty() {
        return invalid("Escribe un nombre para el aviso");
    }
    if c.metric == "category_spent" && c.category_id.is_none() {
        return invalid("Elige la categoría del aviso");
    }
    conn.execute(
        "INSERT INTO conditions (id, name, metric, category_id, debt_id, op, value, action, message, enabled)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (id) DO UPDATE SET name = ?2, metric = ?3, category_id = ?4, debt_id = ?5, op = ?6,
           value = ?7, action = ?8, message = ?9, enabled = ?10",
        params![c.id, c.name.trim(), c.metric, c.category_id, c.debt_id, c.op, c.value, c.action, c.message, c.enabled],
    )?;
    if let Some(id) = c.id {
        // Con otro límite, el aviso vuelve a contar desde cero.
        conn.execute("DELETE FROM condition_fires WHERE condition_id = ?", [id])?;
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM conditions WHERE id = ?", [id])?;
    Ok(())
}

/// `Comida pasa de 90 %`
pub fn describe(conn: &Connection, c: &Condition) -> Result<String> {
    let name_of = |sql: &str, id: Option<i64>| -> Result<Option<String>> {
        Ok(id.map(|id| conn.query_row(sql, [id], |r| r.get(0))).transpose()?)
    };
    let category = "SELECT name FROM categories WHERE id = ?";
    let debt = "SELECT a.name FROM debts d JOIN accounts a ON a.id = d.account_id WHERE d.id = ?";
    let subject = match c.metric.as_str() {
        "available" => "el disponible del mes".into(),
        "income" => "el ingreso recibido".into(),
        "category_pct" | "category_spent" => name_of(category, c.category_id)?.unwrap_or("cualquier categoría".into()),
        "debt_balance" => format!("el saldo de {}", name_of(debt, c.debt_id)?.unwrap_or("todas las deudas".into())),
        _ => "lo que falta por aportar a un proyecto".into(),
    };
    let op = match c.op.as_str() {
        "<" => "baja de",
        "<=" => "baja hasta",
        ">" => "pasa de",
        _ => "llega a",
    };
    let limit = if c.metric == "category_pct" { format!("{} %", c.value) } else { format_cop(c.value) };
    Ok(format!("{subject} {op} {limit}{}", if c.enabled { "" } else { ", apagado" }))
}

/// Condiciones que se cumplen ahora. Si varias miran lo mismo, queda la más exigente.
pub fn active(conn: &Connection, month: Month) -> Result<Vec<Alert>> {
    let summary = summary::month(conn, month)?;
    let mut hits: Vec<(Condition, String, i64)> = Vec::new();
    for c in list(conn)?.into_iter().filter(|c| c.enabled) {
        let values: Vec<(String, i64)> = match c.metric.as_str() {
            "available" => vec![(String::new(), summary.available)],
            "income" => vec![(String::new(), summary.income_received)],
            "category_pct" | "category_spent" => summary
                .categories
                .iter()
                // Un compromiso fijo llega al 100 % por diseño; solo interesa si se pasa.
                .filter(|l| c.category_id == Some(l.category_id) || (c.category_id.is_none() && (!l.fixed || l.pct > Some(100))))
                .filter_map(|l| Some((l.name.clone(), if c.metric == "category_pct" { l.pct? } else { l.spent })))
                .collect(),
            "debt_balance" => {
                let debts = debts::list(conn)?;
                match c.debt_id {
                    Some(id) => debts.into_iter().filter(|d| d.id == id).map(|d| (d.name, d.balance)).collect(),
                    None => vec![(String::new(), debts.iter().map(|d| d.balance).sum())],
                }
            }
            _ => goal::list(conn)?.into_iter().filter(|p| p.target > 0).map(|p| (p.name, p.planned_left)).collect(),
        };
        for (subject, value) in values {
            let hit = match c.op.as_str() {
                "<" => value < c.value,
                "<=" => value <= c.value,
                ">" => value > c.value,
                _ => value >= c.value,
            };
            if hit {
                hits.push((c.clone(), subject, value));
            }
        }
    }
    let mut alerts = Vec::new();
    for (c, subject, value) in &hits {
        let stricter = |o: &Condition| match (c.op.starts_with('<'), o.op.starts_with('<')) {
            (true, true) => o.value < c.value,
            (false, false) => o.value > c.value,
            _ => false,
        };
        if hits.iter().any(|(o, s, _)| o.metric == c.metric && s == subject && o.action == c.action && stricter(o)) {
            continue;
        }
        let text = c.message.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| match c.metric.as_str() {
            "available" => format!("Tienes {} disponibles este mes", format_cop(*value)),
            "income" => format!("Has recibido {} este mes", format_cop(*value)),
            "category_pct" => format!("{subject} va en {value} % del presupuesto"),
            "category_spent" => format!("Llevas {} en {subject}", format_cop(*value)),
            "debt_balance" if subject.is_empty() => format!("Debes {} en total", format_cop(*value)),
            "debt_balance" => format!("Debes {} en {subject}", format_cop(*value)),
            _ => format!("Faltan {} por aportar a {subject}", format_cop(*value)),
        });
        alerts.push(Alert { condition_id: c.id.unwrap(), subject: subject.clone(), text, action: c.action.clone() });
    }
    Ok(alerts)
}

/// Los avisos activos que aún no se han mostrado este mes. Los marca como mostrados.
pub fn fire(conn: &Connection, month: Month) -> Result<Vec<Alert>> {
    let mut fresh = Vec::new();
    for a in active(conn, month)? {
        let new = conn.execute(
            "INSERT OR IGNORE INTO condition_fires VALUES (?, ?, ?)",
            params![a.condition_id, month.to_string(), a.subject],
        )?;
        if new > 0 {
            fresh.push(a);
        }
    }
    Ok(fresh)
}
