//! Resumen del mes: ingresos, gasto por categoría, compromisos y disponible.
use crate::{bills, plan, Month, Result};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct SubLine {
    pub category_id: i64,
    pub name: String,
    pub budget: i64,
    pub spent: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryLine {
    pub category_id: i64,
    pub name: String,
    pub kind: String,
    pub fixed: bool,
    pub budget: i64,
    pub spent: i64,
    /// Parte del presupuesto usada, en puntos enteros. `None` si no hay presupuesto.
    pub pct: Option<i64>,
    pub subs: Vec<SubLine>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Commitment {
    pub category_id: i64,
    pub name: String,
    pub amount: i64,
    pub due_date: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub month: Month,
    pub income: i64,
    /// El salario todavía es el estimado del presupuesto.
    pub income_estimated: bool,
    pub income_received: i64,
    pub spent: i64,
    pub committed: i64,
    pub available: i64,
    pub budget: i64,
    pub categories: Vec<CategoryLine>,
    pub uncategorized: i64,
    pub commitments: Vec<Commitment>,
    pub pending_count: i64,
}

pub fn month(conn: &Connection, month: Month) -> Result<Summary> {
    month_with(conn, month, None)
}

/// El resumen como quedaría con un gasto más, de `(categoría, monto)`.
pub fn month_with(conn: &Connection, month: Month, extra: Option<(i64, i64)>) -> Result<Summary> {
    let plan = plan::month_plan(conn, month)?;
    let key = month.to_string();
    let range = [month.first().to_string(), month.last().to_string()];

    let income_of = |filter: &str| -> Result<(i64, bool)> {
        Ok(conn.query_row(
            &format!(
                "SELECT COALESCE(SUM(t.amount), 0), COUNT(*) > 0 FROM transactions t JOIN categories c ON c.id = t.category_id
                 WHERE t.kind = 'income' AND t.status <> 'ignored' AND COALESCE(t.budget_month, substr(t.date, 1, 7)) = ? AND {filter}"
            ),
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    };
    let (salary, has_salary) = income_of("c.name = 'Salario'")?;
    // La prima se registra, pero no agranda el presupuesto del mes.
    let (other, _) = income_of("c.name NOT IN ('Salario', 'Prima')")?;
    let income = other + if has_salary { salary } else { plan.net };

    let mut spent_by: HashMap<Option<i64>, i64> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT category_id, SUM(amount) FROM transactions
         WHERE kind = 'expense' AND status <> 'ignored' AND COALESCE(budget_month, substr(date, 1, 7)) = ? GROUP BY category_id",
    )?;
    let mut rows = stmt.query([&key])?;
    while let Some(r) = rows.next()? {
        spent_by.insert(r.get(0)?, r.get(1)?);
    }
    if let Some((category, amount)) = extra {
        *spent_by.entry(Some(category)).or_default() += amount;
    }
    let spent: i64 = spent_by.values().sum();
    let uncategorized = spent_by.get(&None).copied().unwrap_or(0);

    let due = bills::item_dues(conn, month)?;
    let mut stmt = conn.prepare_cached(
        "SELECT g.category_id, MIN(i.due_date) FROM goal_installments i JOIN goals g ON g.id = i.goal_id
         WHERE i.label LIKE 'Cuota%' AND i.due_date BETWEEN ? AND ? AND g.category_id IS NOT NULL GROUP BY 1",
    )?;
    let cuotas: HashMap<i64, String> =
        stmt.query_map(params![range[0], range[1]], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;

    let mut stmt = conn.prepare_cached("SELECT id, parent_id, name, kind, fixed FROM categories WHERE kind <> 'income' ORDER BY sort, id")?;
    let all: Vec<(i64, Option<i64>, String, String, bool)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let spent_in = |id: i64| spent_by.get(&Some(id)).copied().unwrap_or(0);

    let (mut categories, mut commitments) = (Vec::new(), Vec::new());
    for (id, _, name, kind, fixed) in all.iter().filter(|c| c.1.is_none()) {
        let family: Vec<_> = all.iter().filter(|c| c.0 == *id || c.1 == Some(*id)).collect();
        let lines: Vec<_> = plan
            .lines
            .iter()
            .filter(|l| l.side == plan::Side::Expense && family.iter().any(|c| Some(c.0) == l.category_id))
            .collect();
        let budget: i64 = lines.iter().map(|l| l.amount).sum();
        let total: i64 = family.iter().map(|c| spent_in(c.0)).sum();
        if budget == 0 && total == 0 {
            continue;
        }
        if *fixed {
            // Lo registrado en la categoría general cubre sus conceptos en orden.
            let mut general = if lines.iter().any(|l| l.category_id == Some(*id)) { 0 } else { spent_in(*id).max(0) };
            for l in &lines {
                let category_id = l.category_id.unwrap();
                let paid = spent_in(category_id);
                let mut left = match (l.stable, paid > 0) {
                    (true, _) => (l.amount - paid).max(0),
                    // En un estimado, el cobro real reemplaza al estimado.
                    (false, true) => 0,
                    (false, false) => l.amount,
                };
                let bill = due.get(&l.item_id);
                // Un recibo bimestral no se reserva el mes en que no llega.
                if bill.is_some_and(|b| b.paid || b.date.is_none()) {
                    left = 0;
                }
                let covered = left.min(general);
                general -= covered;
                left -= covered;
                if left > 0 {
                    commitments.push(Commitment {
                        category_id,
                        name: l.name.clone(),
                        amount: left,
                        due_date: bill.and_then(|b| b.date.clone()).or_else(|| cuotas.get(id).cloned()),
                    });
                }
            }
        }
        let subs = family
            .iter()
            .filter(|c| c.1.is_some())
            .map(|c| SubLine {
                category_id: c.0,
                name: c.2.clone(),
                budget: lines.iter().filter(|l| l.category_id == Some(c.0)).map(|l| l.amount).sum(),
                spent: spent_in(c.0),
            })
            .filter(|s| s.budget != 0 || s.spent != 0)
            .collect();
        categories.push(CategoryLine {
            category_id: *id,
            name: name.clone(),
            kind: kind.clone(),
            fixed: *fixed,
            budget,
            spent: total,
            pct: (budget > 0).then(|| total * 100 / budget),
            subs,
        });
    }
    commitments.sort_by(|a, b| (a.due_date.is_none(), &a.due_date).cmp(&(b.due_date.is_none(), &b.due_date)));
    let committed: i64 = commitments.iter().map(|c| c.amount).sum();

    Ok(Summary {
        month,
        income,
        income_estimated: !has_salary,
        income_received: salary + other,
        spent,
        committed,
        available: income - spent - committed,
        budget: plan.expenses,
        categories,
        uncategorized,
        commitments,
        pending_count: conn.query_row("SELECT COUNT(*) FROM transactions WHERE status = 'pending'", [], |r| r.get(0))?,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct MonthTotal {
    pub month: Month,
    pub income: i64,
    pub spent: i64,
    pub budget: i64,
    /// Lo gastado en cada categoría, de mayor a menor.
    pub categories: Vec<CategoryTotal>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryTotal {
    pub name: String,
    pub spent: i64,
}

/// Ingreso y gasto de cada mes desde que empezó el registro, hasta doce.
pub fn trend(conn: &Connection, to: Month) -> Result<Vec<MonthTotal>> {
    let mut m = bills::start_month(conn)?.max(to.plus(-11));
    let mut out = Vec::new();
    while m <= to {
        let s = self::month(conn, m)?;
        let mut categories: Vec<_> = s.categories.into_iter().map(|c| CategoryTotal { name: c.name, spent: c.spent }).collect();
        categories.push(CategoryTotal { name: "Sin categoría".into(), spent: s.uncategorized });
        categories.retain(|c| c.spent > 0);
        categories.sort_by_key(|c| -c.spent);
        out.push(MonthTotal { month: m, income: s.income, spent: s.spent, budget: s.budget, categories });
        m = m.plus(1);
    }
    Ok(out)
}
