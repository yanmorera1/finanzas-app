//! Carga inicial desde los CSV de las hojas de cálculo.
use crate::{
    debts, goal, invalid,
    money::parse_cop,
    month::{today, Month, MONTH_NAMES},
    plan::{self, Side},
    Result,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Deserialize)]
pub struct File {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewItem {
    pub name: String,
    pub side: Side,
    /// Categoría general de un gasto.
    pub category: Option<String>,
    pub percent: bool,
    pub value: i64,
    pub stable: bool,
    pub contributes: bool,
    pub include: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewDebt {
    pub name: String,
    pub balance: i64,
    pub credit_limit: Option<i64>,
    pub rate_ea: Option<f64>,
    /// Concepto del presupuesto con su cuota.
    pub installment_item: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewInstallment {
    pub label: String,
    pub due_date: String,
    pub planned: i64,
    pub builder_planned: Option<i64>,
    pub paid: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewGoal {
    pub total: i64,
    pub closing_date: Option<String>,
    pub installments: Vec<PreviewInstallment>,
    pub savings: Vec<goal::Saving>,
}

/// Un total de la hoja contra lo que leyó la app.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub label: String,
    pub sheet: i64,
    pub read: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Preview {
    pub month: Option<Month>,
    pub items: Vec<PreviewItem>,
    pub debts: Vec<PreviewDebt>,
    pub include_debts: bool,
    pub goal: Option<PreviewGoal>,
    pub include_goal: bool,
    pub checks: Vec<Check>,
    /// Hojas que faltan. Mientras haya alguna no se puede guardar.
    pub missing: Vec<String>,
    pub unknown_files: Vec<String>,
}

type Grid = Vec<Vec<String>>;

fn grid(text: &str) -> Result<Grid> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let mut out = Vec::new();
    for record in reader.records() {
        match record {
            Ok(r) => out.push(r.iter().map(|c| c.split_whitespace().collect::<Vec<_>>().join(" ")).collect()),
            Err(_) => return invalid("El archivo no es un CSV válido"),
        }
    }
    Ok(out)
}

fn cell(g: &Grid, r: usize, c: usize) -> &str {
    g.get(r).and_then(|row| row.get(c)).map_or("", String::as_str)
}

/// Minúsculas y sin tildes, para comparar nombres.
pub fn plain(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            c => c,
        })
        .collect()
}

fn header_has(g: &Grid, words: &[&str]) -> bool {
    let rows = g.iter().take(2).flatten().map(|c| plain(c)).collect::<Vec<_>>();
    words.iter().all(|w| rows.iter().any(|c| c.contains(w)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Sheet {
    Budget,
    Tables,
    Debts,
    Plan,
    Savings,
    Afc,
    Extra,
}

const REQUIRED: [(Sheet, &str); 6] = [
    (Sheet::Budget, "Presupuestos"),
    (Sheet::Tables, "Tablas"),
    (Sheet::Debts, "Creditos"),
    (Sheet::Plan, "Tabla con propuestas"),
    (Sheet::Savings, "Ahorros"),
    (Sheet::Afc, "Ahorros Cuenta AFC"),
];

/// Reconoce cada hoja por su contenido, no por el nombre del archivo.
fn identify(g: &Grid) -> Option<Sheet> {
    let labels = || g.iter().map(|r| plain(r.get(1).map_or("", String::as_str)));
    if header_has(g, &["saldo usado", "tasa ea"]) {
        Some(Sheet::Debts)
    } else if header_has(g, &["vr. pagado", "vr. planteado"]) {
        Some(Sheet::Plan)
    } else if header_has(g, &["mes", "monto", "depositado"]) {
        Some(Sheet::Afc)
    } else if header_has(g, &["ahorros", "valor", "depositado"]) {
        Some(Sheet::Savings)
    } else if header_has(g, &["concepto", "tipo", "valor"]) {
        Some(Sheet::Extra)
    } else if labels().any(|l| l == "salario bruto") {
        Some(Sheet::Budget)
    } else if header_has(g, &["concepto", "valor"]) {
        Some(Sheet::Tables)
    } else {
        None
    }
}

/// Bloque «Concepto, Valor» dentro de la hoja Tablas.
struct Block {
    rows: Vec<(String, String)>,
    total: Option<i64>,
}

fn blocks(g: &Grid) -> Vec<Block> {
    let is_header = |r: usize, c: usize| {
        plain(cell(g, r, c)).starts_with("concep") && matches!(plain(cell(g, r, c + 1)).as_str(), "valor" | "porcentaje")
    };
    let mut out = Vec::new();
    for r in 0..g.len() {
        for c in 0..g[r].len() {
            if !is_header(r, c) {
                continue;
            }
            let mut block = Block { rows: vec![], total: None };
            for below in r + 1..g.len() {
                let name = cell(g, below, c);
                if name.is_empty() || is_header(below, c) {
                    break;
                }
                let value = cell(g, below, c + 1);
                if plain(name) == "total" {
                    block.total = parse_cop(value);
                    break;
                }
                block.rows.push((name.to_string(), value.to_string()));
            }
            out.push(block);
        }
    }
    out
}

/// Lee «13 de Diciembre 2027» o «Julio 2027» dentro de un texto.
fn spanish_date(text: &str) -> Option<String> {
    let text = plain(text);
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let at = words.iter().position(|w| MONTH_NAMES.contains(w))?;
    let month = MONTH_NAMES.iter().position(|m| *m == words[at])? + 1;
    let year: u32 = words[at + 1..].iter().find_map(|w| w.parse().ok().filter(|y| (2000..2100).contains(y)))?;
    let day: u32 = words[..at].iter().rev().find_map(|w| w.parse().ok().filter(|d| (1..=31).contains(d))).unwrap_or(1);
    chrono::NaiveDate::from_ymd_opt(year as i32, month as u32, day).map(|d| d.to_string())
}

/// `10/03/2025` a ISO.
fn slash_date(text: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(text, "%d/%m/%Y").ok().map(|d| d.to_string())
}

fn same_bank(a: &str, b: &str) -> bool {
    let first = |s: &str| plain(s).split_whitespace().next().unwrap_or("").to_string();
    let (a, b) = (first(a), first(b));
    !a.is_empty() && !b.is_empty() && (a.starts_with(&b) || b.starts_with(&a))
}

pub fn preview(conn: &Connection, files: &[File]) -> Result<Preview> {
    let mut sheets: HashMap<Sheet, Grid> = HashMap::new();
    let mut p = Preview { month: Some(Month::current()), ..Default::default() };
    for f in files {
        match grid(&f.text).ok().and_then(|g| identify(&g).map(|s| (s, g))) {
            Some((sheet, g)) => {
                sheets.insert(sheet, g);
            }
            None => p.unknown_files.push(f.name.clone()),
        }
    }
    p.missing = REQUIRED.iter().filter(|(s, _)| !sheets.contains_key(s)).map(|(_, n)| n.to_string()).collect();
    if !p.missing.is_empty() {
        return Ok(p);
    }

    read_debts(&sheets[&Sheet::Debts], &mut p);
    read_budget(&sheets[&Sheet::Budget], &blocks(&sheets[&Sheet::Tables]), &mut p)?;
    read_goal(&sheets, &mut p)?;
    if let Some(g) = sheets.get(&Sheet::Extra) {
        read_extra(g, &mut p)?;
    }

    // Lo que ya está en la app no se pisa, salvo que se marque en la vista previa.
    let month = p.month.unwrap();
    for i in &mut p.items {
        let existing: Option<i64> = conn
            .query_row(
                "SELECT id FROM plan_items WHERE side = ? AND name = ? COLLATE NOCASE",
                params![i.side.sql(), i.name],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existing {
            i.include = false;
            i.note = match plan::value_at(conn, id, month)? {
                Some(v) if v == i.value => Some("Ya está en la app".into()),
                Some(_) => Some("En la app tiene otro valor".into()),
                None => Some("En la app ya terminó".into()),
            };
        }
    }
    let empty = |table: &str| -> Result<bool> {
        Ok(conn.query_row(&format!("SELECT NOT EXISTS (SELECT 1 FROM {table})"), [], |r| r.get(0))?)
    };
    p.include_debts = empty("debt_snapshots")?;
    p.include_goal = sheet_goal(conn)?.is_none();
    Ok(p)
}

fn read_debts(g: &Grid, p: &mut Preview) {
    for r in 1..g.len() {
        let name = cell(g, r, 0);
        let balance = parse_cop(cell(g, r, 1)).unwrap_or(0);
        if plain(name) == "total" {
            p.checks.push(Check {
                label: "Deudas".into(),
                sheet: balance,
                read: p.debts.iter().map(|d| d.balance).sum(),
            });
            break;
        }
        if name.is_empty() {
            continue;
        }
        let rate = cell(g, r, 4).trim_end_matches('%').trim().replace(',', ".");
        p.debts.push(PreviewDebt {
            name: name.to_string(),
            balance,
            credit_limit: parse_cop(cell(g, r, 2)),
            rate_ea: rate.parse::<f64>().ok().map(|v| (v * 100.0).round() / 10_000.0),
            installment_item: None,
        });
    }
}

fn read_budget(g: &Grid, tables: &[Block], p: &mut Preview) -> Result<()> {
    // La última columna con encabezado en la primera fila es el mes vigente.
    let Some(col) = g[0].iter().rposition(|c| !c.is_empty()).filter(|c| *c >= 2) else {
        return invalid("La hoja Presupuestos no tiene columnas de meses");
    };
    let income = |name: &str, side, percent: bool, value, contributes| PreviewItem {
        name: name.into(),
        side,
        category: None,
        percent,
        value,
        stable: false,
        contributes,
        include: true,
        note: None,
    };
    let param = |needle: &str| tables.iter().flat_map(|b| &b.rows).find(|(n, _)| plain(n) == needle);
    let Some(salary) = param("sueldo basico").and_then(|(_, v)| parse_cop(v)) else {
        return invalid("La hoja Tablas no tiene el «Sueldo Básico»");
    };
    p.items.push(income("Salario básico", Side::Income, false, salary, false));
    if let Some(v) = param("subsidio gimnasio").and_then(|(_, v)| parse_cop(v)) {
        p.items.push(income("Subsidio de gimnasio", Side::Income, false, v, true));
    }
    for (needle, name) in [("salud", "Salud"), ("pension", "Pensión"), ("fondo solidario", "Fondo de solidaridad")] {
        let percent = param(needle).and_then(|(_, v)| v.trim_end_matches('%').trim().replace(',', ".").parse::<f64>().ok());
        if let Some(v) = percent {
            p.items.push(income(name, Side::Deduction, true, (v * 100.0).round() as i64, false));
        }
    }

    let (mut in_expenses, mut read) = (false, 0);
    for r in 1..g.len() {
        let (section, label) = (plain(cell(g, r, 0)), cell(g, r, 1));
        let value = parse_cop(cell(g, r, col)).unwrap_or(0).abs();
        if section.starts_with("total egresos") {
            p.checks.push(Check { label: "Egresos del mes".into(), sheet: value, read });
            break;
        }
        in_expenses |= section.starts_with("egresos");
        if plain(label) == "aporte a afc" && value > 0 {
            p.items.push(income("Aporte a la AFC", Side::Deduction, false, value, false));
        }
        if !in_expenses {
            continue;
        }
        let label = if label.is_empty() { cell(g, r, 0) } else { label };
        if value == 0 {
            continue;
        }
        read += value;
        let category = match plain(label).as_str() {
            "creditos" => "Créditos",
            "otros presupuestos" => "Otros",
            _ => label,
        };
        let stable = matches!(plain(label).as_str(), "arriendo" | "cuota apartamento");
        let item = |name: &str, value| PreviewItem {
            name: name.into(),
            side: Side::Expense,
            category: Some(category.to_string()),
            percent: false,
            value,
            stable,
            contributes: false,
            include: true,
            note: None,
        };
        // El desglose es el bloque de Tablas con el mismo total. La hoja oculta decimales, así que se tolera un redondeo.
        let detail = tables.iter().find(|b| b.total.is_some_and(|t| (t - value).abs() <= 200) && !b.rows.is_empty());
        let Some(detail) = detail else {
            p.items.push(item(category, value));
            continue;
        };
        let mut parts: Vec<(String, i64)> =
            detail.rows.iter().filter_map(|(n, v)| parse_cop(v).filter(|v| *v > 0).map(|v| (n.clone(), v))).collect();
        let rounding = value - parts.iter().map(|(_, v)| v).sum::<i64>();
        if let Some(biggest) = parts.iter_mut().max_by_key(|(_, v)| *v) {
            biggest.1 += rounding;
        }
        for (name, v) in parts {
            let mut i = item(&name, v);
            if category == "Créditos" {
                let exact = p.debts.iter().position(|d| plain(&d.name) == plain(&name));
                let at = exact.or_else(|| p.debts.iter().position(|d| same_bank(&d.name, &name)));
                if let Some(d) = at.map(|at| &mut p.debts[at]) {
                    if d.balance == 0 {
                        i.include = false;
                        i.note = Some("Saldo en cero: no se incluye la cuota".into());
                    } else {
                        d.installment_item = Some(name.clone());
                    }
                }
            }
            p.items.push(i);
        }
    }
    Ok(())
}

fn read_goal(sheets: &HashMap<Sheet, Grid>, p: &mut Preview) -> Result<()> {
    let g = &sheets[&Sheet::Plan];
    let constant = g.iter().find_map(|row| {
        let at = row.iter().position(|c| plain(c).starts_with("valor total"))?;
        parse_cop(row.get(at + 1)?)
    });
    let Some(total) = constant else {
        return invalid("La hoja «Tabla con propuestas» no tiene el valor total del apartamento");
    };
    let column = |needle: &str| g.iter().take(2).find_map(|row| row.iter().position(|c| plain(c).contains(needle)));
    let (Some(paid_col), Some(builder_col), Some(plan_col)) = (column("vr. pagado"), column("planteado 1"), column("(actual)")) else {
        return invalid("La hoja «Tabla con propuestas» no tiene las columnas esperadas");
    };
    let mut goal = PreviewGoal { total, closing_date: None, installments: vec![], savings: vec![] };
    let now = today().to_string();
    let mut sheet_total = 0;
    for r in 1..g.len() {
        let label = cell(g, r, 0);
        let kind = plain(label);
        if kind.starts_with("totales") {
            continue;
        }
        if kind.starts_with("total cuota inicial") {
            sheet_total = parse_cop(cell(g, r, paid_col)).unwrap_or(0);
            break;
        }
        let Some(date) = slash_date(cell(g, r, 1)) else { continue };
        if kind.contains("credito") {
            goal.closing_date = Some(date);
            continue;
        }
        let planned = parse_cop(cell(g, r, plan_col)).unwrap_or(0);
        if planned == 0 {
            continue;
        }
        // En una fecha futura, «Vr. Pagado» es dinero ahorrado: ya viene en las hojas de ahorro.
        let paid = if date <= now { parse_cop(cell(g, r, paid_col)).unwrap_or(0) } else { 0 };
        goal.installments.push(PreviewInstallment {
            label: label.to_string(),
            due_date: date,
            planned,
            builder_planned: parse_cop(cell(g, r, builder_col)),
            paid,
        });
    }

    for (sheet, prefix) in [(Sheet::Afc, "AFC "), (Sheet::Savings, "")] {
        let g = &sheets[&sheet];
        for r in 1..g.len() {
            let label = cell(g, r, 0);
            if plain(label) == "total" {
                break;
            }
            let Some(amount) = parse_cop(cell(g, r, 1)).filter(|v| *v > 0) else { continue };
            let kind = plain(label);
            let source = match () {
                _ if sheet == Sheet::Afc => "afc",
                _ if kind.contains("cdt") => "cdt",
                _ if kind.contains("cesantia") => "cesantias",
                _ if kind.contains("prima") => "prima",
                _ => "other",
            };
            goal.savings.push(goal::Saving {
                id: None,
                goal_id: None,
                label: format!("{prefix}{label}"),
                source: source.into(),
                amount,
                saved: cell(g, r, 2).eq_ignore_ascii_case("true"),
                available_from: spanish_date(cell(g, r, 3)).or_else(|| spanish_date(label)),
                rate_ea: None,
                opened_on: None,
                box_id: None,
            });
        }
    }
    let saved: i64 = goal.savings.iter().filter(|s| s.saved).map(|s| s.amount).sum();
    let paid: i64 = goal.installments.iter().map(|i| i.paid).sum();
    p.checks.push(Check { label: "Apartamento: pagado y ahorrado".into(), sheet: sheet_total, read: paid + saved });
    p.goal = Some(goal);
    Ok(())
}

/// Datos que no están en las hojas. Tipos: ingreso, ingreso base (suma a la base de salud), descuento, fecha.
fn read_extra(g: &Grid, p: &mut Preview) -> Result<()> {
    for r in 1..g.len() {
        let (name, kind, value) = (cell(g, r, 0), plain(cell(g, r, 1)), cell(g, r, 2));
        if name.is_empty() {
            continue;
        }
        if kind == "fecha" {
            crate::month::parse_date(value)?;
            if let Some(goal) = &mut p.goal {
                goal.closing_date = Some(value.into());
            }
            continue;
        }
        let Some(value) = parse_cop(value) else { return invalid(format!("«{name}» no tiene un valor válido")) };
        p.items.push(PreviewItem {
            name: name.into(),
            side: if kind == "descuento" { Side::Deduction } else { Side::Income },
            category: None,
            percent: false,
            value,
            stable: false,
            contributes: kind == "ingreso base",
            include: true,
            note: None,
        });
    }
    Ok(())
}

/// Guarda todo o nada.
pub fn commit(conn: &mut Connection, p: &Preview) -> Result<()> {
    let (Some(month), true) = (p.month, p.missing.is_empty()) else {
        return invalid(format!("Faltan hojas: {}", p.missing.join(", ")));
    };
    let tx = conn.transaction()?;
    if p.include_goal && p.goal.is_some() {
        home_category(&tx)?;
    }
    let find = |side: Side, name: &str| -> Result<Option<i64>> {
        Ok(tx
            .query_row(
                "SELECT id FROM plan_items WHERE side = ? AND name = ? COLLATE NOCASE",
                params![side.sql(), name],
                |r| r.get(0),
            )
            .optional()?)
    };
    for i in p.items.iter().filter(|i| i.include) {
        if i.value < 0 {
            return invalid(format!("«{}» no puede ser negativo", i.name));
        }
        let id = match find(i.side, &i.name)? {
            Some(id) => id,
            None => {
                let category = match &i.category {
                    Some(parent) => {
                        let parent_id = plan::category(&tx, parent, None)?;
                        Some(if *parent == i.name { parent_id } else { plan::category(&tx, &i.name, Some(parent_id))? })
                    }
                    None => None,
                };
                let base = if i.percent { find(Side::Income, "Salario básico")? } else { None };
                if i.percent && base.is_none() {
                    return invalid(format!("«{}» necesita el salario básico", i.name));
                }
                tx.execute(
                    "INSERT INTO plan_items (name, side, category_id, unit, base_item_id, stable, contributes)
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                    params![i.name, i.side.sql(), category, if i.percent { "percent" } else { "cop" }, base, i.stable, i.contributes],
                )?;
                tx.last_insert_rowid()
            }
        };
        plan::put_value(&tx, id, i.value, month, false)?;
    }
    crate::tax::reform(&tx, month)?;

    if p.include_debts {
        let date = today().to_string();
        for d in &p.debts {
            let kind = if d.installment_item.is_some() { "loan" } else { "credit_card" };
            tx.execute(
                "INSERT INTO accounts (name, institution, type) SELECT ?1, ?1, ?2
                 WHERE NOT EXISTS (SELECT 1 FROM accounts WHERE name = ?1 COLLATE NOCASE AND active = 1)",
                params![d.name, kind],
            )?;
            let item = match &d.installment_item {
                Some(name) => find(Side::Expense, name)?,
                None => None,
            };
            let debt_id: i64 = tx.query_row(
                "INSERT INTO debts (account_id, credit_limit, rate_ea, plan_item_id)
                 SELECT id, ?2, ?3, ?4 FROM accounts WHERE name = ?1 COLLATE NOCASE AND active = 1
                 ON CONFLICT (account_id) DO UPDATE SET credit_limit = excluded.credit_limit,
                   rate_ea = excluded.rate_ea, plan_item_id = COALESCE(excluded.plan_item_id, plan_item_id)
                 RETURNING id",
                params![d.name, d.credit_limit, d.rate_ea, item],
                |r| r.get(0),
            )?;
            debts::set_balance(&tx, debt_id, &date, d.balance, "hoja")?;
        }
    }

    if let (Some(g), true) = (&p.goal, p.include_goal) {
        save_goal(&tx, g, month)?;
    }
    crate::bills::link(&tx)?;
    tx.commit()?;
    Ok(())
}

/// Las hojas solo traen un proyecto: el primero de vivienda con plan de pagos.
fn sheet_goal(conn: &Connection) -> Result<Option<goal::Progress>> {
    Ok(goal::list(conn)?.into_iter().find(|g| g.kind == "home" && g.fee))
}

/// Donde la hoja Presupuestos pone la cuota. Tiene que existir antes que sus conceptos.
fn home_category(conn: &Connection) -> Result<i64> {
    match sheet_goal(conn)?.and_then(|g| g.category_id) {
        Some(id) => Ok(id),
        None => goal::free_category(conn, "Cuota apartamento"),
    }
}

fn save_goal(tx: &Connection, g: &PreviewGoal, month: Month) -> Result<()> {
    let old = sheet_goal(tx)?;
    let category = home_category(tx)?;
    let goal_id = match &old {
        Some(o) => {
            tx.execute("UPDATE goals SET total = ?, closing_date = ?, category_id = ? WHERE id = ?", params![g.total, g.closing_date, category, o.id])?;
            o.id
        }
        None => {
            tx.execute(
                "INSERT INTO goals (name, kind, fee, total, closing_date, category_id) VALUES ('Apartamento', 'home', 1, ?, ?, ?)",
                params![g.total, g.closing_date, category],
            )?;
            tx.last_insert_rowid()
        }
    };
    let before = old.map_or(Vec::new(), |p| p.savings);
    tx.execute("DELETE FROM goal_installments WHERE goal_id = ?", [goal_id])?;
    tx.execute("DELETE FROM goal_savings WHERE goal_id = ?", [goal_id])?;

    // La cuota de este mes entra como movimiento, para que el gasto del mes la cuente.
    let (from, to) = (month.first().to_string(), month.last().to_string());
    let already: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM transactions t JOIN categories c ON c.id = t.category_id
           WHERE (c.id = ?1 OR c.parent_id = ?1) AND t.date BETWEEN ?2 AND ?3)",
        params![category, from, to],
        |r| r.get(0),
    )?;
    if !already {
        for i in g.installments.iter().filter(|i| i.paid > 0 && i.due_date >= from && i.due_date <= to) {
            tx.execute(
                "INSERT INTO transactions (date, kind, amount, account_id, category_id, note, status)
                 SELECT ?1, 'expense', ?2, (SELECT MIN(id) FROM accounts WHERE type = 'savings'), ?4, ?3, 'confirmed'",
                params![i.due_date, i.paid, format!("{} (de la hoja)", i.label), category],
            )?;
        }
    }
    // Los pagos registrados en la app también están en la hoja: se descuentan de las últimas cuotas pagadas.
    let mut registered = goal::registered_payments(tx, Some(category))?;
    let mut paid: Vec<i64> = g.installments.iter().map(|i| i.paid).collect();
    for p in paid.iter_mut().rev() {
        let part = registered.clamp(0, *p);
        *p -= part;
        registered -= part;
    }
    for (i, paid) in g.installments.iter().zip(paid) {
        tx.execute(
            "INSERT INTO goal_installments (goal_id, label, due_date, planned, builder_planned, paid) VALUES (?, ?, ?, ?, ?, ?)",
            params![goal_id, i.label, i.due_date, i.planned, i.builder_planned, paid],
        )?;
    }
    for s in &g.savings {
        let mut s = goal::Saving { id: None, goal_id: Some(goal_id), ..s.clone() };
        // Las hojas no traen la tasa ni saben si una prima se puso en un CDT.
        if let Some(old) = before.iter().find(|o| o.label.to_lowercase() == s.label.to_lowercase()) {
            (s.rate_ea, s.opened_on, s.box_id) = (old.rate_ea, old.opened_on.clone(), old.box_id);
            if old.source == "cdt" && s.source != "cdt" {
                (s.source, s.available_from) = (old.source.clone(), old.available_from.clone());
            }
        }
        goal::save_saving(tx, &s)?;
    }
    Ok(())
}
