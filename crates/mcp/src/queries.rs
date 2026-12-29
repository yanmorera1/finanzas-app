//! Consultas. Los cálculos son los del núcleo, los mismos que muestra la app.
use crate::{category, invalid, pesos};
use finanzas_core::{
    bills, conditions, debts, goal,
    month::today,
    summary::{self, CategoryLine},
    tx, Connection, Month, Result,
};
use serde_json::{json, Value};
use std::collections::HashMap;

pub fn summary(conn: &Connection, month: Month) -> Result<Value> {
    let s = summary::month(conn, month)?;
    let alerts: Vec<_> = conditions::active(conn, month)?.into_iter().map(|a| a.text).collect();
    let due: Vec<_> = s.commitments.iter().take(3).map(|c| json!([c.name, pesos(c.amount), c.due_date])).collect();
    Ok(json!({
        "month": month, "income": pesos(s.income), "income_is_estimate": s.income_estimated,
        "budget": pesos(s.budget), "spent": pesos(s.spent), "committed": pesos(s.committed), "available": pesos(s.available),
        "next_commitments": due, "commitments_count": s.commitments.len(), "alerts": alerts, "to_classify": s.pending_count,
    }))
}

pub fn breakdown(conn: &Connection, month: Month, name: Option<&str>) -> Result<Value> {
    let s = summary::month(conn, month)?;
    let row = |name: &str, budget: i64, spent: i64| json!([name, pesos(budget), pesos(spent), pesos(budget - spent)]);
    let columns = json!(["name", "budget", "spent", "left"]);
    let Some(name) = name else {
        let rows: Vec<_> = s.categories.iter().map(|c| row(&c.name, c.budget, c.spent)).collect();
        return Ok(json!({ "month": month, "columns": columns, "rows": rows, "uncategorized": pesos(s.uncategorized) }));
    };
    let wanted = category(conn, name)?;
    let Some(line) = line_of(&s.categories, &wanted) else {
        return Ok(json!({ "month": month, "columns": columns, "rows": [row(&wanted.name, 0, 0)] }));
    };
    let rows: Vec<_> = if wanted.parent_id.is_some() {
        line.subs.iter().filter(|x| x.category_id == wanted.id).map(|x| row(&x.name, x.budget, x.spent)).collect()
    } else {
        line.subs.iter().map(|x| row(&x.name, x.budget, x.spent)).collect()
    };
    Ok(json!({ "month": month, "category": row(&line.name, line.budget, line.spent), "columns": columns, "rows": rows }))
}

fn line_of<'a>(lines: &'a [CategoryLine], c: &tx::Category) -> Option<&'a CategoryLine> {
    lines.iter().find(|l| l.category_id == c.parent_id.unwrap_or(c.id))
}

pub fn debts(conn: &Connection) -> Result<Value> {
    let now = today();
    let mut next: HashMap<i64, String> = HashMap::new();
    let owner: HashMap<i64, i64> = bills::list(conn)?.into_iter().filter_map(|b| Some((b.id, b.debt_id?))).collect();
    for d in bills::unpaid(conn, bills::active_month(conn, now)?.plus(1), now)? {
        if let Some(debt) = d.bill_id.and_then(|id| owner.get(&id)) {
            let date = next.entry(*debt).or_insert_with(|| d.due_date.clone());
            if d.due_date < *date {
                *date = d.due_date;
            }
        }
    }
    let debts = debts::list(conn)?;
    let rows: Vec<_> = debts
        .iter()
        .map(|d| {
            let mut row = json!({
                "name": d.name, "balance": pesos(d.balance), "rate_ea_pct": d.rate_ea.map(percent),
                "installment": d.installment.map(pesos), "installment_charges": (d.charges > 0).then(|| pesos(d.charges)), "next_payment": next.get(&d.id),
                "month_interest": d.month_interest.map(pesos), "months_left": d.months_left,
            });
            row.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            row
        })
        .collect();
    Ok(json!({ "total": pesos(debts.iter().map(|d| d.balance).sum()), "debts": rows }))
}

fn percent(rate: f64) -> f64 {
    (rate * 10_000.0).round() / 100.0
}

pub fn projects(conn: &Connection) -> Result<Value> {
    let debts = debts::list(conn)?;
    let rows: Vec<_> = goal::list(conn)?
        .into_iter()
        .map(|p| {
            let next: Vec<_> = p
                .upcoming
                .iter()
                .take(4)
                .map(|u| json!({ "date": u.date, "amount": pesos(u.amount), "available": pesos(u.available), "shortfall": pesos(u.shortfall) }))
                .collect();
            let mut row = json!({
                "name": p.name, "total": pesos(p.total), "paid": pesos(p.paid), "saved": pesos(p.saved), "pct": p.pct,
                "planned_left": pesos(p.planned_left), "loan_projected": pesos(p.loan_projected), "closing": p.closing_date,
                "locked_after_closing": pesos(p.locked_after_closing), "afc_reserved_until_deed": pesos(p.afc_reserved), "next": next,
            });
            if let Some(d) = debts.iter().find(|d| Some(d.id) == p.debt_id) {
                row["loan"] = json!({ "name": d.name, "balance": pesos(d.balance), "months_left": d.months_left });
            }
            row
        })
        .collect();
    Ok(json!({ "as_of": today().to_string(), "projects": rows }))
}

pub fn simulate(conn: &Connection, amount: i64, name: &str, installments: u32) -> Result<Value> {
    if !(1..=48).contains(&installments) {
        return invalid("Las cuotas van de 1 a 48");
    }
    let month = bills::active_month(conn, today())?;
    let wanted = category(conn, name)?;
    let monthly = amount / installments as i64;
    let before = summary::month(conn, month)?;
    let after = summary::month_with(conn, month, Some((wanted.id, monthly)))?;
    let left = |s: &summary::Summary| line_of(&s.categories, &wanted).map_or(0, |l| pesos(l.budget - l.spent));
    let mut out = json!({
        "month": month, "charge_this_month": pesos(monthly),
        "available": { "before": pesos(before.available), "after": pesos(after.available) },
        "category_left": { "name": line_of(&after.categories, &wanted).map(|l| &l.name), "before": left(&before), "after": left(&after) },
    });
    let mut projects = Vec::new();
    for p in goal::list(conn)? {
        let Some(next) = p.upcoming.first() else { continue };
        // El disponible ya descuenta la cuota del mes: solo peligra si queda en rojo.
        projects.push(json!({
            "name": p.name, "at_risk": after.available < 0, "missing": pesos((-after.available).max(0)),
            "next_payment": { "date": next.date, "amount": pesos(next.amount) },
            "first_shortfall": p.upcoming.iter().find(|u| u.shortfall > 0).map(|u| json!({ "date": u.date, "missing": pesos(u.shortfall) })),
        }));
    }
    if !projects.is_empty() {
        out["projects"] = json!(projects);
    }
    if installments > 1 {
        out["note"] = json!(format!("Se repite {installments} meses. No incluye los intereses de la tarjeta"));
    }
    Ok(out)
}

pub fn compare(conn: &Connection, amount: i64) -> Result<Value> {
    let mut rows = Vec::new();
    for d in debts::list(conn)?.into_iter().filter(|d| d.balance > 0) {
        let paid = amount.min(d.balance);
        let costs = d.rate_ea.zip(d.to_debt()).and_then(|(ea, cuota)| {
            debts::payoff_cost(d.balance, cuota, ea).zip(debts::payoff_cost(d.balance - paid, cuota, ea))
        });
        rows.push(match costs {
            Some(((months, interest), (fewer, less))) => json!({
                "name": d.name, "paid": pesos(paid), "rate_ea_pct": d.rate_ea.map(percent), "interest_saved": pesos(interest - less),
                "months_saved": months - fewer, "months_left_after": fewer,
            }),
            None => json!({ "name": d.name, "paid": pesos(paid), "missing": "Falta la tasa o una cuota que cubra los intereses" }),
        });
    }
    let mut out = json!({ "debts": rows, "assumes": "Misma cuota y tasa; sin compras nuevas" });
    let left: Vec<_> = goal::list(conn)?
        .into_iter()
        .filter(|p| p.planned_left > 0)
        .map(|p| json!({ "name": p.name, "if_paid_to_debt": pesos(p.planned_left), "if_saved": pesos((p.planned_left - amount).max(0)) }))
        .collect();
    if !left.is_empty() {
        out["projects_planned_left"] = json!(left);
    }
    Ok(out)
}

pub fn search(conn: &Connection, filter: &tx::Filter, limit: usize) -> Result<Value> {
    let found = tx::list(conn, filter)?;
    let spent: i64 = found.iter().filter(|t| t.kind == "expense").map(|t| t.amount).sum();
    let rows: Vec<_> = found
        .iter()
        .take(limit)
        .map(|t| {
            let name = t.merchant.as_deref().or(t.note.as_deref()).map(hide_numbers);
            let what = match t.kind.as_str() {
                "transfer" => Some("traslado"),
                "adjustment" => Some("ajuste"),
                _ => t.category.as_deref(),
            };
            json!([t.date, name, what, pesos(if t.kind == "income" { t.amount } else { -t.amount })])
        })
        .collect();
    Ok(json!({ "count": found.len(), "total_spent": pesos(spent), "columns": ["date", "name", "category", "amount"], "rows": rows }))
}

/// Tapa los números largos, que pueden ser de una cuenta, una tarjeta o un documento.
pub fn hide_numbers(text: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in text.chars().chain(['\0']) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        out.push_str(if digits.len() > 4 { "•••" } else { &digits });
        digits.clear();
        if c != '\0' {
            out.push(c);
        }
    }
    out
}
