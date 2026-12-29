//! Desprendibles de nómina de Siigo: el salario real reemplaza al estimado del mes en que se usa.
use crate::{bills, bills::Email, money::parse_cop, month::MONTH_NAMES, plan, receipts::plain, tx, Month, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

pub(crate) const SENDER: &str = "noreply@transaccionesco.siigo.net";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Salary,
    Prima,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub concept: String,
    pub amount: i64,
}

struct Payslip {
    base: i64,
    net: i64,
    earnings: Vec<Item>,
    deductions: Vec<Item>,
}

/// Es un desprendible: lo que hay que leer es su PDF.
pub fn is_payslip(e: &Email) -> bool {
    e.from.eq_ignore_ascii_case(SENDER) && plain(&e.subject).starts_with("desprendible")
}

/// `DESPRENDIBLE DE NOMINA DICIEMBRE 2026 de …`
fn heading(subject: &str) -> Option<(Kind, Month)> {
    let subject = plain(subject);
    let words: Vec<&str> = subject.split(' ').collect();
    let at = words.iter().position(|w| MONTH_NAMES.contains(w))?;
    let year: i32 = words.get(at + 1)?.parse().ok()?;
    let number = MONTH_NAMES.iter().position(|m| *m == words[at])? + 1;
    let kind = match () {
        _ if words[..at].contains(&"prima") => Kind::Prima,
        _ if words[..at].contains(&"nomina") => Kind::Salary,
        _ => return None,
    };
    Some((kind, format!("{year}-{number:02}").parse().ok()?))
}

/// La nómina llega a fin de mes y paga el presupuesto del mes siguiente. La prima no entra al presupuesto.
fn used_in(kind: Kind, period: Month) -> Month {
    if kind == Kind::Salary { period.plus(1) } else { period }
}

pub(crate) fn wanted(conn: &Connection, e: &Email) -> Result<bool> {
    let month = heading(&e.subject).map_or(Month::of(e.date()), |(kind, period)| used_in(kind, period));
    Ok(is_payslip(e) && month >= bills::start_month(conn)?)
}

/// `CONCEPTO 1,00 $ 100,00`, una o dos veces por línea.
fn cells(line: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some((label, tail)) = rest.split_once('$') {
        let tail = tail.trim_start();
        let end = tail.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ','))).unwrap_or(tail.len());
        let label = label.trim();
        let label = match label.rsplit_once(' ') {
            Some((name, quantity)) if quantity.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',')) => name,
            _ => label,
        };
        if let Some(amount) = parse_cop(&tail[..end]) {
            out.push(Item { concept: label.trim().to_string(), amount });
        }
        rest = &tail[end..];
    }
    out
}

fn read(text: &str) -> Option<Payslip> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let amounts_of = |label: &str| -> Option<Vec<i64>> {
        let line = lines.iter().find(|l| plain(l).contains(label))?;
        let found: Vec<i64> = cells(line).into_iter().map(|c| c.amount).collect();
        (!found.is_empty()).then_some(found)
    };
    let net = *amounts_of("neto a pagar")?.first()?;
    let totals = amounts_of("total ingresos")?;
    let [earned, deducted] = totals[..] else { return None };
    // La cédula también son solo números, pero no lleva centavos.
    let base = lines
        .iter()
        .filter(|l| l.len() > 3 && l.as_bytes()[l.len() - 3] == b',' && l.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',')))
        .find_map(|l| parse_cop(l))?;

    let (mut earnings, mut deductions, mut single) = (Vec::new(), Vec::new(), Vec::new());
    for line in lines.iter().filter(|l| !["neto a pagar", "total ingresos"].iter().any(|w| plain(l).contains(w))) {
        match &cells(line)[..] {
            [one] => single.push(one.clone()),
            [earning, deduction] => {
                earnings.push(earning.clone());
                deductions.push(deduction.clone());
            }
            _ => {}
        }
    }
    // Cuando una columna es más larga, sus últimas filas llegan solas: los totales dicen de cuál son.
    let sum = |items: &[Item]| items.iter().map(|i| i.amount).sum::<i64>();
    if sum(&earnings) + sum(&single) == earned {
        earnings.extend(single);
    } else {
        deductions.extend(single);
    }
    let fits = sum(&earnings) == earned && sum(&deductions) == deducted && earned - deducted == net && net > 0;
    fits.then_some(Payslip { base, net, earnings, deductions })
}

/// Guarda el desprendible y su ingreso. `None` si no se pudo leer.
pub(crate) fn register(conn: &Connection, e: &Email, text: &str) -> Result<Option<String>> {
    let (Some((kind, period)), Some(p)) = (heading(&e.subject), read(text)) else { return Ok(None) };
    bills::log(conn, e, "parsed", Some("nomina"), None)?;
    let (name, category) = match kind {
        Kind::Salary => ("salary", "Salario"),
        Kind::Prima => ("prima", "Prima"),
    };
    // Un desprendible corregido reemplaza al anterior.
    let old: Option<Option<String>> = conn
        .query_row("SELECT email_id FROM payslips WHERE period = ? AND type = ?", params![period.to_string(), name], |r| r.get(0))
        .optional()?;
    conn.execute("DELETE FROM payslips WHERE period = ? AND type = ?", params![period.to_string(), name])?;
    conn.execute(
        "INSERT INTO payslips (period, type, base_salary, net, email_id) VALUES (?, ?, ?, ?, ?)",
        params![period.to_string(), name, p.base, p.net, e.id],
    )?;
    let id = conn.last_insert_rowid();
    for (side, items) in [("earning", &p.earnings), ("deduction", &p.deductions)] {
        for i in items {
            conn.execute(
                "INSERT INTO payslip_items VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET amount = amount + excluded.amount",
                params![id, side, i.concept, i.amount],
            )?;
        }
    }

    let month = used_in(kind, period);
    let category_id: i64 = conn.query_row("SELECT id FROM categories WHERE name = ? AND kind = 'income'", [category], |r| r.get(0))?;
    let from_old: Option<i64> = match old.flatten() {
        Some(email) => conn.query_row("SELECT transaction_id FROM transaction_sources WHERE email_id = ?", [email], |r| r.get(0)).optional()?,
        None => None,
    };
    let by_hand: Option<i64> = conn
        .query_row(
            "SELECT id FROM transactions t WHERE kind = 'income' AND category_id = ?1 AND COALESCE(budget_month, substr(date, 1, 7)) = ?2
               AND (?1 <> (SELECT id FROM categories WHERE name = 'Prima' AND kind = 'income') OR amount = ?3)
               AND NOT EXISTS (SELECT 1 FROM transaction_sources s WHERE s.transaction_id = t.id) LIMIT 1",
            params![category_id, month.to_string(), p.net],
            |r| r.get(0),
        )
        .optional()?;
    let tx_id = match (from_old, by_hand) {
        (Some(id), _) => {
            conn.execute("UPDATE transactions SET amount = ? WHERE id = ?", params![p.net, id])?;
            id
        }
        (None, Some(id)) => id,
        (None, None) => {
            let input = tx::TxInput {
                date: e.date().to_string(),
                kind: "income".into(),
                amount: p.net,
                account_id: bills::default_account(conn)?,
                counter_account_id: None,
                category_id: Some(category_id),
                merchant: None,
                note: Some(format!("{} de {}", if kind == Kind::Salary { "Nómina" } else { "Prima" }, period.name())),
            };
            let id = tx::add(conn, &input)?;
            if kind == Kind::Salary {
                conn.execute("UPDATE transactions SET budget_month = ? WHERE id = ?", params![month.to_string(), id])?;
            }
            id
        }
    };
    conn.execute("INSERT INTO transaction_sources (transaction_id, email_id, raw_merchant) VALUES (?, ?, ?)", params![tx_id, e.id, "Siigo"])?;

    // El aporte ya estaba planeado para ese mes en los ahorros de un proyecto.
    if let Some(afc) = p.deductions.iter().find(|i| plain(&i.concept).contains("afc")) {
        conn.execute(
            "UPDATE goal_savings SET saved = 1 WHERE id = (
               SELECT id FROM goal_savings WHERE source = 'afc' AND saved = 0 AND amount = ? AND lower(label) = 'afc ' || ? LIMIT 1)",
            params![afc.amount, period.name().split(' ').next()],
        )?;
    }
    let name = period.name();
    let name = name.split(' ').next().unwrap_or_default();
    Ok(Some(format!("{} de {name}", if kind == Kind::Salary { "la nómina" } else { "la prima" })))
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    /// Mes trabajado; paga el presupuesto del siguiente.
    pub period: Month,
    pub net: i64,
    pub planned: i64,
    pub base: i64,
    pub earnings: Vec<Item>,
    pub deductions: Vec<Item>,
    /// El salario básico del presupuesto, si ya no es el del desprendible.
    pub outdated: Option<Outdated>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Outdated {
    pub item_id: i64,
    pub value: i64,
}

/// El desprendible que paga un mes del presupuesto.
pub fn for_month(conn: &Connection, month: Month) -> Result<Option<View>> {
    let period = month.plus(-1);
    let found: Option<(i64, i64, i64)> = conn
        .query_row("SELECT id, base_salary, net FROM payslips WHERE period = ? AND type = 'salary'", [period.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((id, base, net)) = found else { return Ok(None) };
    let items = |side: &str| -> Result<Vec<Item>> {
        let mut stmt = conn.prepare_cached("SELECT concept, amount FROM payslip_items WHERE payslip_id = ? AND side = ? ORDER BY amount DESC")?;
        let rows = stmt.query_map(params![id, side], |r| Ok(Item { concept: r.get(0)?, amount: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    };
    let plan = plan::month_plan(conn, month)?;
    let outdated = plan
        .lines
        .iter()
        .find(|l| l.side == plan::Side::Income && l.name == "Salario básico" && l.value != base)
        .map(|l| Outdated { item_id: l.item_id, value: l.value });
    Ok(Some(View { period, net, planned: plan.net, base, earnings: items("earning")?, deductions: items("deduction")?, outdated }))
}
