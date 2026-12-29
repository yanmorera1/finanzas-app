//! Cajitas de la cuenta de ahorros: cuánto debería haber en cada una y cuánto hay de verdad.
use crate::{bills, goal::{self, Saving}, invalid, month::parse_date, Result};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub item_id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BoxState {
    pub id: i64,
    pub name: String,
    /// La plata que no está en ninguna cajita.
    pub main: bool,
    pub rate_ea: Option<f64>,
    pub items: Vec<Item>,
    /// Lo que debería haber, sin contar lo que se haya confirmado ese mismo día.
    pub expected: Option<i64>,
    pub balance: Option<i64>,
    /// Desde el último saldo confirmado.
    pub start: i64,
    pub income: i64,
    pub assigned: i64,
    pub spent: i64,
    pub yields: i64,
    /// Lo que volvió de los CDT, menos lo que salió hacia ellos.
    pub cdt: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Checked {
    pub name: String,
    pub expected: i64,
    pub real: i64,
}

/// Lo supuesto frente a lo real el día que se confirmaron los saldos.
#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub date: String,
    pub expected: i64,
    pub real: i64,
    pub boxes: Vec<Checked>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Cdt {
    pub saving: Saving,
    pub matured: bool,
    /// Rendimiento neto hasta la fecha y al vencer. `None` si falta la tasa o una fecha.
    pub earned: Option<i64>,
    pub at_maturity: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Savings {
    pub account: String,
    pub date: String,
    /// Fecha del último saldo confirmado.
    pub confirmed: Option<String>,
    pub balance: Option<i64>,
    pub boxes: Vec<BoxState>,
    pub cdts: Vec<Cdt>,
    /// Del más reciente al más antiguo.
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BoxInput {
    pub id: Option<i64>,
    pub name: String,
    pub rate_ea: Option<f64>,
    pub items: Vec<i64>,
    /// La tasa vale para todas las cajitas.
    #[serde(default)]
    pub all: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Real {
    pub id: i64,
    pub balance: i64,
}

#[derive(Debug, Clone, Copy, Default)]
struct Flow {
    start: i64,
    income: i64,
    assigned: i64,
    spent: i64,
    yields: i64,
    cdt: i64,
}

impl Flow {
    fn total(&self) -> i64 {
        self.start + self.income + self.assigned - self.spent + self.yields + self.cdt
    }

    fn add(&mut self, f: &Flow) {
        self.income += f.income;
        self.assigned += f.assigned;
        self.spent += f.spent;
        self.yields += f.yields;
        self.cdt += f.cdt;
    }
}

struct Meta {
    id: i64,
    name: String,
    main: bool,
    rates: BTreeMap<String, f64>,
}

impl Meta {
    /// La primera tasa vale también hacia atrás: antes de escribirla no se sabía.
    fn rate(&self, date: &str) -> Option<f64> {
        self.rates.range(..=date.to_string()).next_back().or_else(|| self.rates.iter().next()).map(|(_, r)| *r)
    }
}

/// Cómo quedó la cuenta un día.
pub(crate) struct DayState {
    pub(crate) balance: i64,
    pub(crate) yields: i64,
    pub(crate) adjustment: i64,
    expected: Vec<Option<i64>>,
    flows: Vec<Flow>,
}

pub(crate) struct Ledger {
    boxes: Vec<Meta>,
    main: usize,
    confirmed: BTreeMap<String, HashMap<i64, i64>>,
    /// Lo que entró o salió de cada cajita cada día.
    moves: BTreeMap<String, Vec<(usize, Flow)>>,
    /// Antes de esta fecha faltan movimientos y no se puede calcular hacia atrás.
    start: String,
    pub(crate) days: BTreeMap<String, DayState>,
}

impl Ledger {
    /// Calcula día por día, desde el primer saldo confirmado hasta `to`.
    pub(crate) fn load(conn: &Connection, account: i64, to: NaiveDate) -> Result<Self> {
        let mut rates: HashMap<i64, BTreeMap<String, f64>> = HashMap::new();
        for row in conn.prepare("SELECT box_id, date, rate_ea FROM box_rates")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            let (id, date, rate): (i64, String, f64) = row?;
            rates.entry(id).or_default().insert(date, rate);
        }
        let boxes: Vec<Meta> = conn
            .prepare("SELECT id, name, main FROM boxes ORDER BY main, id")?
            .query_map([], |r| {
                let id = r.get(0)?;
                Ok(Meta { id, name: r.get(1)?, main: r.get(2)?, rates: rates.remove(&id).unwrap_or_default() })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut confirmed: BTreeMap<String, HashMap<i64, i64>> = BTreeMap::new();
        for row in conn.prepare("SELECT date, box_id, balance FROM box_snapshots")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            let (date, id, balance): (String, i64, i64) = row?;
            confirmed.entry(date).or_default().insert(id, balance);
        }
        let mut ledger = Ledger {
            main: boxes.iter().position(|b| b.main).unwrap_or(0),
            moves: BTreeMap::new(),
            start: bills::start_month(conn)?.first().to_string(),
            days: BTreeMap::new(),
            boxes,
            confirmed,
        };
        ledger.load_moves(conn, account)?;
        ledger.run(to)?;
        Ok(ledger)
    }

    fn load_moves(&mut self, conn: &Connection, account: i64) -> Result<()> {
        let index: HashMap<i64, usize> = self.boxes.iter().enumerate().map(|(n, b)| (b.id, n)).collect();
        let by_category = BoxOf::load(conn)?;
        let main = self.main;
        let mut stmt = conn.prepare(
            "SELECT t.date, t.kind, t.amount, t.category_id, t.account_id = ?1,
                    (SELECT i.box_id FROM debts d JOIN plan_items i ON i.id = d.plan_item_id WHERE d.account_id = t.counter_account_id)
             FROM transactions t
             WHERE t.status <> 'ignored' AND (t.account_id = ?1 OR (t.kind = 'transfer' AND t.counter_account_id = ?1))",
        )?;
        let mut rows = stmt.query([account])?;
        while let Some(r) = rows.next()? {
            let (kind, amount, own): (String, i64, bool) = (r.get(1)?, r.get(2)?, r.get(4)?);
            let (id, flow) = if kind == "income" || !own {
                (None, Flow { income: amount, ..Flow::default() })
            } else {
                let id = if kind == "transfer" { r.get(5)? } else { r.get::<_, Option<i64>>(3)?.and_then(|c| by_category.find(c)) };
                (id, Flow { spent: amount, ..Flow::default() })
            };
            let to = id.map_or(main, |id| index[&id]);
            self.moves.entry(r.get(0)?).or_default().push((to, flow));
        }
        let mut stmt = conn.prepare(
            "SELECT a.date, i.box_id, a.amount FROM plan_assignments a JOIN plan_items i ON i.id = a.item_id
             WHERE a.date IS NOT NULL AND i.box_id IS NOT NULL",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let amount: i64 = r.get(2)?;
            let day = self.moves.entry(r.get(0)?).or_default();
            day.push((index[&r.get(1)?], Flow { assigned: amount, ..Flow::default() }));
            day.push((main, Flow { assigned: -amount, ..Flow::default() }));
        }
        for s in cdts(conn)? {
            let Some(to) = s.box_id.map(|id| index[&id]) else { continue };
            if let Some(date) = &s.opened_on {
                self.moves.entry(date.clone()).or_default().push((to, Flow { cdt: -s.amount, ..Flow::default() }));
            }
            if let Some(date) = &s.available_from {
                let back = s.amount + net_yield(&s, date)?.unwrap_or(0);
                self.moves.entry(date.clone()).or_default().push((to, Flow { cdt: back, ..Flow::default() }));
            }
        }
        Ok(())
    }

    fn run(&mut self, to: NaiveDate) -> Result<()> {
        let Some(first) = self.confirmed.keys().next().cloned() else { return Ok(()) };
        let mut flows = vec![Flow::default(); self.boxes.len()];
        for d in parse_date(&first)?.iter_days().take_while(|d| *d <= to) {
            let date = d.to_string();
            let mut yields = 0;
            if date > first {
                // Lo que se abona hoy lo rindió el saldo de ayer, con la tasa de ayer.
                let eve = d.pred_opt().unwrap().to_string();
                for (b, f) in self.boxes.iter().zip(&mut flows) {
                    let gain = daily_yield(f.total(), b.rate(&eve).unwrap_or(0.0));
                    f.yields += gain;
                    yields += gain;
                }
                for (n, f) in self.moves.get(&date).into_iter().flatten() {
                    flows[*n].add(f);
                }
            }
            let known = date > first;
            let mut expected: Vec<Option<i64>> = flows.iter().map(|f| known.then(|| f.total())).collect();
            let mut adjustment = 0;
            if let Some(real) = self.confirmed.get(&date) {
                if known {
                    adjustment = real.values().sum::<i64>() - flows.iter().map(Flow::total).sum::<i64>();
                    // Una cajita que se creó después estaba, ese día, fuera de cajitas.
                    for (n, b) in self.boxes.iter().enumerate().filter(|(_, b)| !real.contains_key(&b.id)) {
                        debug_assert!(!b.main);
                        let moved = expected[n].take().unwrap_or(0);
                        expected[self.main] = expected[self.main].map(|e| e + moved);
                    }
                }
                for (b, f) in self.boxes.iter().zip(&mut flows) {
                    *f = Flow { start: real.get(&b.id).copied().unwrap_or(0), ..Flow::default() };
                }
            }
            let balance = flows.iter().map(Flow::total).sum();
            self.days.insert(date, DayState { balance, yields, adjustment, expected, flows: flows.clone() });
        }
        Ok(())
    }

    pub(crate) fn confirmed(&self) -> Option<&String> {
        self.confirmed.keys().next_back()
    }

    pub(crate) fn cdt(&self, date: &str) -> i64 {
        self.moves.get(date).into_iter().flatten().map(|(_, f)| f.cdt).sum()
    }

    /// Saldo de toda la cuenta al terminar el día.
    pub(crate) fn at(&self, date: &str) -> Option<i64> {
        if let Some(d) = self.days.get(date) {
            return Some(d.balance);
        }
        let (first, real) = self.confirmed.iter().next()?;
        // El cierre del día anterior al arranque es el saldo inicial y sí se conoce.
        if date >= first.as_str() || parse_date(date).ok()?.succ_opt()?.to_string() < self.start {
            return None;
        }
        let since: i64 = self
            .moves
            .iter()
            .filter(|(d, _)| d.as_str() > date && *d <= first)
            .flat_map(|(_, m)| m)
            .map(|(_, f)| f.total())
            .sum();
        Some(real.values().sum::<i64>() - since)
    }

    fn checks(&self) -> Vec<Check> {
        self.confirmed
            .iter()
            .rev()
            .filter_map(|(date, real)| {
                let day = self.days.get(date)?;
                let boxes: Vec<Checked> = self
                    .boxes
                    .iter()
                    .zip(&day.expected)
                    .filter_map(|(b, e)| Some(Checked { name: b.name.clone(), expected: (*e)?, real: *real.get(&b.id)? }))
                    .collect();
                let (expected, real) = (boxes.iter().map(|b| b.expected).sum(), boxes.iter().map(|b| b.real).sum());
                (!boxes.is_empty()).then(|| Check { date: date.clone(), expected, real, boxes })
            })
            .collect()
    }
}

/// Lo que rinde un saldo en un día: la tasa efectiva anual llevada a diaria, antes de retención.
fn daily_yield(balance: i64, rate_ea: f64) -> i64 {
    if balance <= 0 {
        return 0;
    }
    (balance as f64 * ((1.0 + rate_ea).powf(1.0 / 365.0) - 1.0)).round() as i64
}

fn cdts(conn: &Connection) -> Result<Vec<Saving>> {
    Ok(goal::savings(conn)?.into_iter().filter(|s| s.source == "cdt" && s.saved).collect())
}

/// Rendimiento de un CDT hasta una fecha, con la retención en la fuente del 4 % ya descontada.
fn net_yield(s: &Saving, date: &str) -> Result<Option<i64>> {
    let (Some(rate), Some(opened)) = (s.rate_ea, &s.opened_on) else { return Ok(None) };
    let (from, to) = (parse_date(opened)?, parse_date(date)?);
    let months = (to.year() - from.year()) * 12 + to.month() as i32 - from.month() as i32;
    // Un plazo de meses completos cuenta por meses; uno en días, sobre 365.
    let years = if s.available_from.as_deref() == Some(date) && to.day() == from.day() && months > 0 {
        months as f64 / 12.0
    } else {
        (to - from).num_days().max(0) as f64 / 365.0
    };
    // Nu redondea el rendimiento bruto al peso.
    let gross = (s.amount as f64 / 100.0 * ((1.0 + rate).powf(years) - 1.0)).round() as i64 * 100;
    Ok(Some(gross - gross * 4 / 100))
}

/// De qué cajita sale el gasto de una categoría.
struct BoxOf {
    /// Categoría, su categoría principal y la cajita de cada concepto del presupuesto.
    items: Vec<(i64, i64, Option<i64>)>,
    parents: HashMap<i64, i64>,
}

impl BoxOf {
    fn load(conn: &Connection) -> Result<Self> {
        Ok(BoxOf {
            items: conn
                .prepare(
                    "SELECT c.id, COALESCE(c.parent_id, c.id), i.box_id FROM plan_items i JOIN categories c ON c.id = i.category_id
                     WHERE i.side IN ('expense','saving')",
                )?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?,
            parents: conn
                .prepare("SELECT id, COALESCE(parent_id, id) FROM categories")?
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?,
        })
    }

    fn find(&self, category: i64) -> Option<i64> {
        let mut own = self.items.iter().filter(|(c, _, _)| *c == category).peekable();
        if own.peek().is_some() {
            return own.find_map(|(_, _, b)| *b);
        }
        // Un gasto puesto en la categoría general solo tiene cajita si todos sus conceptos comparten la misma.
        let top = self.parents.get(&category)?;
        let mut boxes = self.items.iter().filter(|(_, p, _)| p == top).map(|(_, _, b)| *b);
        let first = boxes.next()??;
        boxes.all(|b| b == Some(first)).then_some(first)
    }
}

pub fn savings(conn: &Connection, date: NaiveDate) -> Result<Savings> {
    let account_id = bills::default_account(conn)?;
    let account = conn.query_row("SELECT name FROM accounts WHERE id = ?", [account_id], |r| r.get(0))?;
    let ledger = Ledger::load(conn, account_id, date)?;
    let key = date.to_string();
    let day = ledger.days.get(&key);
    let mut items: HashMap<i64, Vec<Item>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT box_id, id, name FROM plan_items WHERE box_id IS NOT NULL ORDER BY id")?;
    for row in stmt.query_map([], |r| Ok((r.get(0)?, Item { item_id: r.get(1)?, name: r.get(2)? })))? {
        let (id, item) = row?;
        items.entry(id).or_default().push(item);
    }
    let boxes = ledger
        .boxes
        .iter()
        .enumerate()
        .map(|(n, b)| {
            let flow = day.map(|d| d.flows[n]);
            let f = flow.unwrap_or_default();
            BoxState {
                id: b.id,
                name: b.name.clone(),
                main: b.main,
                rate_ea: b.rate(&key),
                items: items.remove(&b.id).unwrap_or_default(),
                expected: day.and_then(|d| d.expected[n]),
                balance: flow.map(|f| f.total()),
                start: f.start,
                income: f.income,
                assigned: f.assigned,
                spent: f.spent,
                yields: f.yields,
                cdt: f.cdt,
            }
        })
        .collect();
    let cdts = cdts(conn)?
        .into_iter()
        .map(|saving| {
            let end = saving.available_from.as_deref();
            let matured = end.is_some_and(|d| d <= key.as_str());
            Ok(Cdt {
                matured,
                earned: net_yield(&saving, end.filter(|_| matured).unwrap_or(&key))?,
                at_maturity: end.map_or(Ok(None), |d| net_yield(&saving, d))?,
                saving,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Savings {
        account,
        confirmed: ledger.confirmed.range(..=key.clone()).next_back().map(|(d, _)| d.clone()),
        balance: day.map(|d| d.balance),
        boxes,
        cdts,
        checks: ledger.checks(),
        date: key,
    })
}

/// Guarda cuánto había de verdad en cada cajita al terminar un día.
pub fn confirm(conn: &mut Connection, date: &str, real: &[Real], today: NaiveDate) -> Result<()> {
    if parse_date(date)? > today {
        return invalid("El saldo no puede ser de una fecha que no ha llegado");
    }
    if real.iter().any(|r| r.balance < 0) {
        return invalid("El saldo de una cajita no puede ser negativo");
    }
    let t = conn.transaction()?;
    let ids: Vec<i64> = t.prepare("SELECT id FROM boxes")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    // La suma es el saldo de la cuenta: si falta una, quedaría incompleto.
    if ids.len() != real.len() || ids.iter().any(|id| !real.iter().any(|r| r.id == *id)) {
        return invalid("Falta el saldo de alguna cajita. Vuelve a abrir esta ventana");
    }
    for r in real {
        t.execute(
            "INSERT INTO box_snapshots VALUES (?, ?, ?) ON CONFLICT (box_id, date) DO UPDATE SET balance = excluded.balance",
            params![r.id, date, r.balance],
        )?;
    }
    t.commit()?;
    Ok(())
}

/// Borra los saldos confirmados de un día.
pub fn unconfirm(conn: &Connection, date: &str) -> Result<()> {
    conn.execute("DELETE FROM box_snapshots WHERE date = ?", [date])?;
    Ok(())
}

/// Crea o cambia una cajita. Una tasa distinta vale desde hoy.
pub fn save(conn: &mut Connection, input: &BoxInput, today: NaiveDate) -> Result<()> {
    let name = input.name.trim();
    if name.is_empty() {
        return invalid("Escribe el nombre de la cajita");
    }
    if input.rate_ea.is_some_and(|r| !(0.0..1.0).contains(&r)) {
        return invalid("Escribe la tasa como un porcentaje anual, por ejemplo 9,25");
    }
    let t = conn.transaction()?;
    let taken: Option<i64> = t.query_row("SELECT id FROM boxes WHERE name = ?", [name], |r| r.get(0)).optional()?;
    if taken.is_some() && taken != input.id {
        return invalid(format!("Ya hay una cajita «{name}»"));
    }
    let id = match input.id {
        Some(id) => {
            if t.execute("UPDATE boxes SET name = ? WHERE id = ?", params![name, id])? == 0 {
                return invalid("Esa cajita ya no existe");
            }
            id
        }
        None => {
            t.execute("INSERT INTO boxes (name) VALUES (?)", [name])?;
            t.last_insert_rowid()
        }
    };
    let rated: Vec<i64> = t
        .prepare("SELECT id FROM boxes WHERE id = ?1 OR (?2 AND main = 0)")?
        .query_map(params![id, input.all], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in rated {
        let current: Option<f64> =
            t.query_row("SELECT rate_ea FROM box_rates WHERE box_id = ? ORDER BY date DESC LIMIT 1", [id], |r| r.get(0)).optional()?;
        if input.rate_ea.unwrap_or(0.0) != current.unwrap_or(0.0) {
            t.execute(
                "INSERT INTO box_rates VALUES (?, ?, ?) ON CONFLICT (box_id, date) DO UPDATE SET rate_ea = excluded.rate_ea",
                params![id, today.to_string(), input.rate_ea.unwrap_or(0.0)],
            )?;
        }
    }
    if !t.query_row("SELECT main FROM boxes WHERE id = ?", [id], |r| r.get::<_, bool>(0))? {
        t.execute("UPDATE plan_items SET box_id = NULL WHERE box_id = ?", [id])?;
        for item in &input.items {
            t.execute("UPDATE plan_items SET box_id = ? WHERE id = ?", params![id, item])?;
        }
    }
    t.commit()?;
    Ok(())
}

/// Borra una cajita. Su plata pasa a estar fuera de cajitas, así que el saldo de la cuenta no cambia.
pub fn delete(conn: &mut Connection, id: i64) -> Result<()> {
    let t = conn.transaction()?;
    t.execute(
        "UPDATE box_snapshots AS m SET balance = balance + COALESCE((SELECT balance FROM box_snapshots WHERE box_id = ?1 AND date = m.date), 0)
         WHERE box_id = (SELECT id FROM boxes WHERE main = 1)",
        [id],
    )?;
    if t.execute("DELETE FROM boxes WHERE id = ? AND main = 0", [id])? == 0 {
        return invalid("Esa cajita ya no existe");
    }
    t.commit()?;
    Ok(())
}
