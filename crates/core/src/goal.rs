//! Proyectos personales: lo ahorrado, el plan de pagos y lo disponible en cada fecha.
use crate::{debts, invalid, month::parse_date, plan, Month, Result};
use chrono::Datelike;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct Installment {
    pub id: i64,
    pub label: String,
    pub due_date: String,
    pub planned: i64,
    pub paid: i64,
    /// La parte de `paid` que se escribió a mano, sin un movimiento en la app.
    pub paid_before: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Saving {
    pub id: Option<i64>,
    /// `None` si no es de ningún proyecto.
    #[serde(default)]
    pub goal_id: Option<i64>,
    pub label: String,
    pub source: String,
    pub amount: i64,
    pub saved: bool,
    pub available_from: Option<String>,
    /// Tasa y fecha de apertura de un CDT.
    #[serde(default)]
    pub rate_ea: Option<f64>,
    #[serde(default)]
    pub opened_on: Option<String>,
    /// Cajita de la que salió y a la que vuelve al vencer.
    #[serde(default)]
    pub box_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Upcoming {
    pub date: String,
    pub labels: Vec<String>,
    pub amount: i64,
    /// Ahorro que se puede usar en esa fecha, después de los pagos anteriores.
    pub available: i64,
    pub shortfall: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub id: i64,
    pub name: String,
    /// `home` si es una vivienda, `other` si no.
    pub kind: String,
    /// Cero si no se sabe cuánto cuesta.
    pub total: i64,
    pub closing_date: Option<String>,
    pub saves: bool,
    /// Tiene plan de pagos, como el de una cuota inicial.
    pub fee: bool,
    pub debt_id: Option<i64>,
    /// Donde se registran los pagos del plan.
    pub category_id: Option<i64>,
    pub paid: i64,
    pub saved: i64,
    pub pct: f64,
    /// Lo que se junta antes del crédito: el plan de pagos, o el valor total si no hay plan. Cero si solo es un crédito.
    pub target: i64,
    pub planned_left: i64,
    pub loan_projected: i64,
    pub locked_after_closing: i64,
    /// Lo que el banco guarda de la AFC hasta recibir la escritura.
    pub afc_reserved: i64,
    pub installments: Vec<Installment>,
    pub savings: Vec<Saving>,
    pub upcoming: Vec<Upcoming>,
}

/// Gastos en la categoría del proyecto: cubren los pagos pendientes por orden de vencimiento.
pub(crate) fn registered_payments(conn: &Connection, category_id: Option<i64>) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(t.amount), 0) FROM transactions t JOIN categories c ON c.id = t.category_id
         WHERE t.kind = 'expense' AND t.status <> 'ignored' AND (c.id = ?1 OR c.parent_id = ?1)",
        [category_id],
        |r| r.get(0),
    )?)
}

/// Todos los ahorros, sean o no de un proyecto.
pub fn savings(conn: &Connection) -> Result<Vec<Saving>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, goal_id, label, source, amount, saved, available_from, rate_ea, opened_on, box_id FROM goal_savings
         ORDER BY source <> 'afc', id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Saving {
            id: r.get(0)?,
            goal_id: r.get(1)?,
            label: r.get(2)?,
            source: r.get(3)?,
            amount: r.get(4)?,
            saved: r.get(5)?,
            available_from: r.get(6)?,
            rate_ea: r.get(7)?,
            opened_on: r.get(8)?,
            box_id: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Los proyectos, del más antiguo al más nuevo.
pub fn list(conn: &Connection) -> Result<Vec<Progress>> {
    let mut savings = savings(conn)?;
    let mut stmt = conn.prepare_cached("SELECT id, name, kind, total, closing_date, saves, fee, debt_id, category_id FROM goals ORDER BY id")?;
    let goals: Vec<Goal> = stmt
        .query_map([], |r| {
            Ok(Goal {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                total: r.get(3)?,
                closing_date: r.get(4)?,
                saves: r.get(5)?,
                fee: r.get(6)?,
                debt_id: r.get(7)?,
                category_id: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    goals
        .into_iter()
        .map(|g| {
            let own = savings.extract_if(.., |s| s.goal_id == Some(g.id)).collect();
            progress(conn, g, own)
        })
        .collect()
}

struct Goal {
    id: i64,
    name: String,
    kind: String,
    total: i64,
    closing_date: Option<String>,
    saves: bool,
    fee: bool,
    debt_id: Option<i64>,
    category_id: Option<i64>,
}

fn progress(conn: &Connection, g: Goal, savings: Vec<Saving>) -> Result<Progress> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, label, due_date, planned, paid FROM goal_installments WHERE goal_id = ? ORDER BY due_date, id",
    )?;
    let mut installments: Vec<Installment> = stmt
        .query_map([g.id], |r| {
            Ok(Installment { id: r.get(0)?, label: r.get(1)?, due_date: r.get(2)?, planned: r.get(3)?, paid: r.get(4)?, paid_before: r.get(4)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut registered = registered_payments(conn, g.category_id)?;
    let paid = registered + installments.iter().map(|i| i.paid).sum::<i64>();
    for i in &mut installments {
        let part = (i.planned - i.paid).clamp(0, registered.max(0));
        i.paid += part;
        registered -= part;
    }

    // Antes de la escritura el banco reserva la retención contingente: el 7 % de los aportes.
    let afc_reserved = savings.iter().filter(|s| s.saved && s.source == "afc").map(|s| s.amount).sum::<i64>() * 7 / 100;
    let saved_by = |date: Option<&str>| -> i64 {
        savings
            .iter()
            .filter(|s| s.saved && date.is_none_or(|d| match &s.available_from {
                Some(from) => from.as_str() <= d,
                // Sin vencimiento no se sabe si el CDT alcanza a estar libre: no se cuenta.
                None => s.source != "cdt",
            }))
            .map(|s| s.amount)
            .sum()
    };
    let reserved = |date: &str| if g.closing_date.as_deref().is_some_and(|c| date >= c) { 0 } else { afc_reserved };
    let saved = saved_by(None);
    let planned: i64 = installments.iter().map(|i| i.planned).sum();

    let mut upcoming: Vec<Upcoming> = Vec::new();
    let mut used = 0;
    for i in installments.iter().filter(|i| i.planned > i.paid) {
        let left = i.planned - i.paid;
        match upcoming.last_mut() {
            Some(u) if u.date == i.due_date => {
                u.amount += left;
                u.labels.push(i.label.clone());
            }
            _ => {
                used += upcoming.last().map_or(0, |u| u.amount);
                upcoming.push(Upcoming {
                    date: i.due_date.clone(),
                    labels: vec![i.label.clone()],
                    amount: left,
                    available: (saved_by(Some(&i.due_date)) - reserved(&i.due_date) - used).max(0),
                    shortfall: 0,
                });
            }
        }
    }
    for u in &mut upcoming {
        u.shortfall = (u.amount - u.available).max(0);
    }

    let target = match planned {
        // Con el crédito andando, el valor total ya no es lo que falta por juntar.
        0 if g.debt_id.is_some() || !g.saves => 0,
        0 => g.total,
        planned => planned,
    };
    let whole = if g.total > 0 { g.total } else { target };
    Ok(Progress {
        paid,
        saved,
        pct: if whole > 0 { ((paid + saved) as f64 / whole as f64 * 1000.0).round() / 10.0 } else { 0.0 },
        target,
        planned_left: (target - paid - saved).max(0),
        loan_projected: if planned > 0 { (g.total - planned).max(0) } else { 0 },
        locked_after_closing: g.closing_date.as_deref().map_or(0, |c| {
            savings.iter().filter(|s| s.saved && s.available_from.as_deref().is_some_and(|from| from > c)).map(|s| s.amount).sum()
        }),
        afc_reserved,
        installments,
        savings,
        upcoming,
        id: g.id,
        name: g.name,
        kind: g.kind,
        total: g.total,
        closing_date: g.closing_date,
        saves: g.saves,
        fee: g.fee,
        debt_id: g.debt_id,
        category_id: g.category_id,
    })
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProjectInput {
    pub id: Option<i64>,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub total: i64,
    #[serde(default)]
    pub closing_date: Option<String>,
    pub saves: bool,
    pub fee: bool,
    /// Un crédito que ya está en Deudas.
    #[serde(default)]
    pub debt_id: Option<i64>,
    /// O uno nuevo, que además queda en Deudas y en el presupuesto.
    #[serde(default)]
    pub new_loan: Option<debts::NewDebt>,
}

/// Crea o cambia un proyecto. Quitarle una parte la oculta, pero no borra lo que tenía.
pub fn save(conn: &mut Connection, p: &ProjectInput) -> Result<i64> {
    let name = p.name.trim();
    if name.is_empty() {
        return invalid("Escribe el nombre del proyecto");
    }
    if p.total < 0 {
        return invalid("El valor no puede ser negativo");
    }
    if !p.saves && !p.fee && p.debt_id.is_none() && p.new_loan.is_none() {
        return invalid("Marca al menos una: ahorros, cuota inicial o crédito");
    }
    if let Some(date) = &p.closing_date {
        parse_date(date)?;
    }
    let t = conn.transaction()?;
    let taken: bool =
        t.query_row("SELECT EXISTS (SELECT 1 FROM goals WHERE name = ? COLLATE NOCASE AND id IS NOT ?)", params![name, p.id], |r| r.get(0))?;
    if taken {
        return invalid(format!("Ya hay un proyecto llamado «{name}»"));
    }
    let debt_id = match &p.new_loan {
        Some(loan) => Some(debts::create_in(&t, loan)?),
        None => p.debt_id,
    };
    let values = params![name, p.kind, p.total, p.closing_date, p.saves, p.fee, debt_id, p.id];
    let id = match p.id {
        Some(id) => {
            let changed = t.execute(
                "UPDATE goals SET name = ?1, kind = ?2, total = ?3, closing_date = ?4, saves = ?5, fee = ?6, debt_id = ?7 WHERE id = ?8",
                values,
            )?;
            if changed == 0 {
                return invalid("Ese proyecto ya no existe");
            }
            id
        }
        None => {
            t.execute(
                "INSERT INTO goals (name, kind, total, closing_date, saves, fee, debt_id) SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7 WHERE ?8 IS NULL",
                values,
            )?;
            t.last_insert_rowid()
        }
    };
    if p.fee {
        ensure_category(&t, id, &format!("Cuota {}", name.to_lowercase()))?;
    }
    t.commit()?;
    Ok(id)
}

/// Cada plan de pagos tiene su categoría: así un gasto sabe a qué proyecto abona.
pub(crate) fn ensure_category(conn: &Connection, goal_id: i64, name: &str) -> Result<i64> {
    let current: Option<i64> = conn.query_row("SELECT category_id FROM goals WHERE id = ?", [goal_id], |r| r.get(0))?;
    if let Some(id) = current {
        return Ok(id);
    }
    let id = free_category(conn, name)?;
    conn.execute("UPDATE goals SET category_id = ? WHERE id = ?", [id, goal_id])?;
    Ok(id)
}

/// Una categoría de proyecto con ese nombre que nadie más use. La crea si falta.
pub(crate) fn free_category(conn: &Connection, name: &str) -> Result<i64> {
    let mut n = 1;
    loop {
        let name = if n == 1 { name.to_string() } else { format!("{name} {n}") };
        let found: Option<(i64, bool)> = conn
            .query_row(
                "SELECT id, kind = 'goal' AND id NOT IN (SELECT category_id FROM goals WHERE category_id IS NOT NULL)
                 FROM categories WHERE parent_id IS NULL AND name = ? COLLATE NOCASE",
                [&name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match found {
            Some((id, true)) => return Ok(id),
            Some(_) => n += 1,
            None => {
                conn.execute("INSERT INTO categories (name, kind, fixed, sort) VALUES (?, 'goal', 1, 6)", [&name])?;
                return Ok(conn.last_insert_rowid());
            }
        }
    }
}

/// Borra el proyecto y su plan de pagos. Los ahorros, los movimientos y el crédito se conservan.
pub fn delete(conn: &mut Connection, id: i64) -> Result<()> {
    let t = conn.transaction()?;
    let category: Option<i64> = t.query_row("SELECT category_id FROM goals WHERE id = ?", [id], |r| r.get(0)).optional()?.flatten();
    t.execute("DELETE FROM goal_installments WHERE goal_id = ?", [id])?;
    if t.execute("DELETE FROM goals WHERE id = ?", [id])? == 0 {
        return invalid("Ese proyecto ya no existe");
    }
    if let Some(category) = category {
        t.execute(
            "DELETE FROM categories WHERE id = ?1
               AND NOT EXISTS (SELECT 1 FROM transactions WHERE category_id = ?1) AND NOT EXISTS (SELECT 1 FROM plan_items WHERE category_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM rules WHERE set_category_id = ?1) AND NOT EXISTS (SELECT 1 FROM conditions WHERE category_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM categories WHERE parent_id = ?1)",
            [category],
        )?;
        // Lo ya pagado sigue siendo un gasto, pero de un proyecto que no existe.
        t.execute("UPDATE categories SET kind = 'expense' WHERE id = ?1 OR parent_id = ?1", [category])?;
    }
    t.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct InstallmentInput {
    pub id: Option<i64>,
    pub label: String,
    pub due_date: String,
    pub planned: i64,
    /// Lo pagado sin un movimiento en la app.
    #[serde(default)]
    pub paid_before: i64,
}

pub fn save_installment(conn: &Connection, goal_id: i64, i: &InstallmentInput) -> Result<()> {
    parse_date(&i.due_date)?;
    if i.label.trim().is_empty() || i.planned <= 0 {
        return invalid("Escribe un nombre y un monto mayor que cero");
    }
    if i.paid_before < 0 {
        return invalid("Lo pagado no puede ser negativo");
    }
    let values = params![goal_id, i.label.trim(), i.due_date, i.planned, i.paid_before, i.id];
    let changed = match i.id {
        Some(_) => conn.execute(
            "UPDATE goal_installments SET label = ?2, due_date = ?3, planned = ?4, paid = ?5 WHERE id = ?6 AND goal_id = ?1",
            values,
        )?,
        None => conn.execute(
            "INSERT INTO goal_installments (goal_id, label, due_date, planned, paid) SELECT id, ?2, ?3, ?4, ?5 FROM goals WHERE id = ?1 AND ?6 IS NULL",
            values,
        )?,
    };
    if changed == 0 {
        return invalid("Ese pago ya no existe");
    }
    Ok(())
}

pub fn delete_installment(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM goal_installments WHERE id = ?", [id])?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct Series {
    pub amount: i64,
    pub count: u32,
    pub first_date: String,
    /// Reserva la cuota cada mes en el presupuesto.
    pub budget: bool,
}

/// Agrega cuotas mensuales iguales a un plan de pagos.
pub fn add_series(conn: &mut Connection, goal_id: i64, s: &Series) -> Result<()> {
    let first = parse_date(&s.first_date)?;
    if s.amount <= 0 || !(1..=360).contains(&s.count) {
        return invalid("Escribe el valor de la cuota y entre 1 y 360 cuotas");
    }
    let t = conn.transaction()?;
    let Some(name): Option<String> = t.query_row("SELECT name FROM goals WHERE id = ? AND fee = 1", [goal_id], |r| r.get(0)).optional()? else {
        return invalid("Ese proyecto no lleva cuota inicial");
    };
    let done: u32 = t.query_row("SELECT COUNT(*) FROM goal_installments WHERE goal_id = ? AND label LIKE 'Cuota%'", [goal_id], |r| r.get(0))?;
    let month = Month::of(first);
    for n in 0..s.count {
        let due = month.plus(n as i32).day(first.day());
        t.execute(
            "INSERT INTO goal_installments (goal_id, label, due_date, planned) VALUES (?, ?, ?, ?)",
            params![goal_id, format!("Cuota {}", done + n + 1), due.to_string(), s.amount],
        )?;
    }
    if s.budget {
        let category = ensure_category(&t, goal_id, &format!("Cuota {}", name.to_lowercase()))?;
        let item = plan::category_item(&t, category, true)?;
        let (from, last) = (month.max(Month::current()), month.plus(s.count as i32 - 1));
        if from <= last {
            plan::put_range(&t, item, s.amount, from, last)?;
        }
    }
    t.commit()?;
    Ok(())
}

pub fn save_saving(conn: &Connection, s: &Saving) -> Result<()> {
    if s.label.trim().is_empty() || s.amount <= 0 {
        return invalid("Escribe un nombre y un monto mayor que cero");
    }
    for date in [&s.available_from, &s.opened_on].into_iter().flatten() {
        parse_date(date)?;
    }
    if s.rate_ea.is_some_and(|r| !(0.0..1.0).contains(&r)) {
        return invalid("Escribe la tasa como un porcentaje anual, por ejemplo 9,25");
    }
    if let (Some(from), Some(to)) = (&s.opened_on, &s.available_from) {
        if from >= to {
            return invalid("El CDT tiene que vencer después de abrirlo");
        }
    }
    let values = params![s.label.trim(), s.source, s.amount, s.saved, s.available_from, s.id, s.rate_ea, s.opened_on, s.box_id, s.goal_id];
    let changed = if s.id.is_some() {
        conn.execute(
            "UPDATE goal_savings SET label = ?1, source = ?2, amount = ?3, saved = ?4, available_from = ?5, rate_ea = ?7, opened_on = ?8,
               box_id = ?9, goal_id = ?10 WHERE id = ?6",
            values,
        )?
    } else {
        conn.execute(
            "INSERT INTO goal_savings (goal_id, label, source, amount, saved, available_from, rate_ea, opened_on, box_id)
             SELECT ?10, ?1, ?2, ?3, ?4, ?5, ?7, ?8, ?9 WHERE ?6 IS NULL",
            values,
        )?
    };
    if changed == 0 {
        return invalid("Ese ahorro ya no existe");
    }
    Ok(())
}

pub fn delete_saving(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM goal_savings WHERE id = ?", [id])?;
    Ok(())
}
