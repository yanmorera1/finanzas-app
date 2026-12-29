//! Bancos de los que se leen avisos, y las cuentas a las que va cada uno.
use crate::{bills::Email, invalid, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bank {
    pub id: Option<i64>,
    pub name: String,
    /// Direcciones o dominios.
    pub senders: Vec<String>,
    /// Sin ella, la cuenta de ahorros principal.
    pub account_id: Option<i64>,
    /// Sin ella, la tarjeta cuyo nombre empieza por el del banco.
    pub card_id: Option<i64>,
    pub active: bool,
}

pub fn list(conn: &Connection) -> Result<Vec<Bank>> {
    let mut stmt = conn.prepare_cached("SELECT id, name, senders, account_id, card_id, active FROM banks ORDER BY active DESC, id")?;
    let rows = stmt.query_map([], |r| {
        Ok(Bank {
            id: r.get(0)?,
            name: r.get(1)?,
            senders: r.get::<_, String>(2)?.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            account_id: r.get(3)?,
            card_id: r.get(4)?,
            active: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Un dominio incluye sus subdominios.
pub(crate) fn sender_is(from: &str, rule: &str) -> bool {
    let (from, rule) = (from.to_lowercase(), rule.trim().to_lowercase());
    if rule.contains('@') {
        return from == rule;
    }
    from.rsplit('@').next().is_some_and(|d| d == rule || d.ends_with(&format!(".{rule}")))
}

/// El banco activo que envió un correo.
pub(crate) fn of(conn: &Connection, e: &Email) -> Result<Option<Bank>> {
    Ok(list(conn)?.into_iter().find(|b| b.active && b.senders.iter().any(|s| sender_is(&e.from, s))))
}

pub fn save(conn: &Connection, b: &Bank) -> Result<()> {
    let name = b.name.trim();
    if name.is_empty() {
        return invalid("Escribe el nombre del banco");
    }
    let senders: Vec<String> =
        b.senders.iter().map(|s| s.trim().trim_start_matches('@').to_lowercase()).filter(|s| !s.is_empty()).collect();
    if senders.is_empty() {
        return invalid("Escribe la dirección o el dominio desde el que el banco te avisa");
    }
    const SHARED: [&str; 7] = ["gmail.com", "googlemail.com", "hotmail.com", "outlook.com", "live.com", "yahoo.com", "icloud.com"];
    for s in &senders {
        let domain = s.rsplit('@').next().unwrap_or_default();
        let safe = s.chars().all(|c| c.is_ascii_alphanumeric() || "@.-_+".contains(c));
        // «com.co» no es de un banco: cualquiera puede registrar un dominio ahí.
        let suffix = matches!(domain, "com.co" | "net.co" | "org.co" | "edu.co" | "gov.co");
        if !safe || s.matches('@').count() > 1 || s.starts_with('@') || !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') || suffix {
            return invalid(format!("«{s}» no es una dirección ni un dominio. Por ejemplo: avisos@mibanco.com o mibanco.com"));
        }
        if SHARED.contains(&s.as_str()) {
            return invalid(format!("Cualquiera puede escribir desde {s}. Usa la dirección completa del banco"));
        }
    }
    for other in list(conn)?.into_iter().filter(|o| o.id != b.id) {
        if other.name.to_lowercase() == name.to_lowercase() {
            return invalid(format!("Ya está {}", other.name));
        }
        if let Some(s) = senders.iter().find(|s| other.senders.contains(s)) {
            return invalid(format!("{s} ya es de {}", other.name));
        }
    }
    let values = params![name, senders.join(", "), b.account_id, b.card_id, b.active, b.id];
    let changed = match b.id {
        Some(_) => conn.execute("UPDATE banks SET name = ?1, senders = ?2, account_id = ?3, card_id = ?4, active = ?5 WHERE id = ?6", values)?,
        None => conn.execute(
            "INSERT INTO banks (name, senders, account_id, card_id, active) SELECT ?1, ?2, ?3, ?4, ?5 WHERE ?6 IS NULL",
            values,
        )?,
    };
    if changed == 0 {
        return invalid("Ese banco ya no está");
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM banks WHERE id = ?", [id])?;
    Ok(())
}

/// La cuenta de una tarjeta: la que se eligió para su banco, o la que empieza por su nombre.
pub(crate) fn card_account(conn: &Connection, bank: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT a.id FROM accounts a LEFT JOIN banks b ON b.name = ?1
             WHERE a.active = 1 AND a.type = 'credit_card' AND (a.id = b.card_id OR (b.card_id IS NULL AND a.name LIKE ?1 || '%'))
             ORDER BY a.id LIMIT 1",
            [bank],
            |r| r.get(0),
        )
        .optional()?)
}
