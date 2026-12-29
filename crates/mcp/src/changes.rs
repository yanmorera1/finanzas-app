//! Cambios: Claude propone, la persona acepta y todo se puede deshacer.
use crate::{category, invalid, pesos, queries::hide_numbers};
use finanzas_core::{
    bills, classify,
    conditions::{self, Condition},
    debts,
    import::plain,
    month::today,
    plan::{self, is_afc, Change, PlanChange, PlanLine, Side},
    summary, tx, Connection, Month, Result,
};
use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SideArg {
    Income,
    Deduction,
    Expense,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Disponible del mes
    Available,
    /// Porcentaje usado de una categoría
    CategoryPct,
    CategorySpent,
    DebtBalance,
    /// Lo que falta por aportar a un proyecto
    SavingsGap,
    /// Ingreso recibido en el mes
    Income,
}

#[derive(Deserialize, JsonSchema)]
pub enum Op {
    #[serde(rename = "<")]
    Below,
    #[serde(rename = "<=")]
    AtMost,
    #[serde(rename = ">")]
    Above,
    #[serde(rename = ">=")]
    AtLeast,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Input {
    /// Cambia el valor de un concepto existente.
    SetValue {
        item_id: i64,
        /// Pesos al mes, o el porcentaje si el concepto es un porcentaje.
        value: f64,
        /// Mes desde el que rige, YYYY-MM.
        from: String,
        /// true si es una excepción solo para ese mes.
        #[serde(default)]
        only_month: bool,
    },
    /// Agrega un ingreso, un descuento de nómina o un gasto mensual.
    AddItem {
        name: String,
        side: SideArg,
        value: f64,
        from: String,
        /// Categoría principal de un gasto. Sin ella se crea una con su nombre.
        category: Option<String>,
    },
    /// El concepto deja de contar después de ese mes.
    EndItem {
        item_id: i64,
        /// Último mes en que cuenta, YYYY-MM.
        last: String,
    },
    /// Los pagos nuevos de un comercio van a una categoría. Los que ya están por clasificar no cambian.
    SetRule {
        /// Nombre exacto del comercio, como sale en search_transactions.
        merchant: String,
        /// Sin ella, la regla se borra.
        category: Option<String>,
    },
    /// Crea un aviso. Con id, cambia solo los campos que envíes.
    SetCondition {
        id: Option<i64>,
        name: Option<String>,
        metric: Option<Metric>,
        /// Para category_pct y category_spent. En category_pct puede faltar: aplica a cualquiera.
        category: Option<String>,
        /// Nombre de la deuda para debt_balance. Sin ella, la suma de todas.
        debt: Option<String>,
        #[serde(rename = "when")]
        compare: Option<Op>,
        /// Pesos, o puntos enteros en category_pct.
        value: Option<f64>,
        /// Texto del aviso. Sin él, dice la cifra del momento.
        message: Option<String>,
        enabled: Option<bool>,
        /// true para eliminar el aviso con ese id.
        #[serde(default)]
        delete: bool,
    },
}

/// Centavos, o centésimas de punto si es un porcentaje.
fn hundredths(value: f64) -> Result<i64> {
    if !(0.0..1e12).contains(&value) {
        return invalid("El valor no puede ser negativo");
    }
    Ok((value * 100.0).round() as i64)
}

impl Input {
    fn resolve(self, conn: &Connection) -> Result<PlanChange> {
        Ok(match self {
            Input::SetValue { item_id, value, from, only_month } => {
                PlanChange::SetValue { item_id, value: hundredths(value)?, from: from.parse()?, only_month }
            }
            Input::AddItem { name, side, value, from, category: parent } => {
                let parent = parent.map(|n| category(conn, &n)).transpose()?;
                PlanChange::AddItem {
                    name,
                    side: match side {
                        SideArg::Income => Side::Income,
                        SideArg::Deduction => Side::Deduction,
                        SideArg::Expense => Side::Expense,
                    },
                    parent_id: parent.map(|c| c.parent_id.unwrap_or(c.id)),
                    value: hundredths(value)?,
                    from: from.parse()?,
                    stable: false,
                }
            }
            Input::EndItem { item_id, last } => PlanChange::EndItem { item_id, last: last.parse()? },
            Input::SetRule { merchant, category: name } => {
                PlanChange::SetRule { merchant, category_id: name.map(|n| category(conn, &n)).transpose()?.map(|c| c.id) }
            }
            Input::SetCondition { id: Some(id), delete: true, .. } => PlanChange::DeleteCondition { id },
            Input::SetCondition { delete: true, .. } => return invalid("Falta el id del aviso que se elimina"),
            Input::SetCondition { id, name, metric, category: cat, debt, compare, value, message, enabled, .. } => {
                let old = match id {
                    Some(id) => match conditions::list(conn)?.into_iter().find(|c| c.id == Some(id)) {
                        Some(c) => Some(c),
                        None => return invalid("Ese aviso no existe. Búscalo con get_plan"),
                    },
                    None => None,
                };
                let same_metric = metric.is_none();
                let metric = metric.map(|m| {
                    match m {
                        Metric::Available => "available",
                        Metric::CategoryPct => "category_pct",
                        Metric::CategorySpent => "category_spent",
                        Metric::DebtBalance => "debt_balance",
                        Metric::SavingsGap => "savings_gap",
                        Metric::Income => "income",
                    }
                    .to_string()
                });
                let compare = compare.map(|o| {
                    match o {
                        Op::Below => "<",
                        Op::AtMost => "<=",
                        Op::Above => ">",
                        Op::AtLeast => ">=",
                    }
                    .to_string()
                });
                let kept = old.as_ref().filter(|_| same_metric);
                let (Some(name), Some(metric), Some(op)) = (
                    name.or(old.as_ref().map(|c| c.name.clone())),
                    metric.or(old.as_ref().map(|c| c.metric.clone())),
                    compare.or(old.as_ref().map(|c| c.op.clone())),
                ) else {
                    return invalid("Un aviso nuevo necesita name, metric, when y value");
                };
                let value = match (value, kept) {
                    (Some(v), _) if metric == "category_pct" => hundredths(v)? / 100,
                    (Some(v), _) => hundredths(v)?,
                    (None, Some(c)) => c.value,
                    (None, None) => return invalid("Falta el límite del aviso"),
                };
                let by_category = metric.starts_with("category");
                if (cat.is_some() && !by_category) || (debt.is_some() && metric != "debt_balance") {
                    return invalid("La categoría va con category_pct o category_spent, y la deuda con debt_balance");
                }
                // Los avisos comparan categorías principales.
                let category_id = match cat.map(|n| category(conn, &n)).transpose()? {
                    Some(c) if c.parent_id.is_some() => return invalid("Los avisos solo miran categorías principales"),
                    Some(c) => Some(c.id),
                    None => kept.and_then(|c| c.category_id),
                };
                let debt_id = match debt {
                    Some(n) => Some(debt_named(conn, &n)?),
                    None => kept.and_then(|c| c.debt_id),
                };
                PlanChange::SetCondition {
                    condition: Condition {
                        id,
                        name,
                        metric,
                        category_id,
                        debt_id,
                        op,
                        value,
                        action: old.as_ref().map_or("notify".into(), |c| c.action.clone()),
                        message: message.or(old.as_ref().and_then(|c| c.message.clone())),
                        enabled: enabled.unwrap_or(old.as_ref().is_none_or(|c| c.enabled)),
                    },
                }
            }
        })
    }
}

fn debt_named(conn: &Connection, name: &str) -> Result<i64> {
    let all = debts::list(conn)?;
    match all.iter().find(|d| plain(&d.name) == plain(name.trim())) {
        Some(d) => Ok(d.id),
        None => invalid(format!("No hay una deuda «{name}». Son: {}", all.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", "))),
    }
}

/// Valor en pesos, o en puntos si es un porcentaje.
fn shown(l: &PlanLine) -> Value {
    if l.unit == "percent" { json!(format!("{} %", l.value as f64 / 100.0)) } else { json!(pesos(l.value)) }
}

pub fn plan(conn: &Connection, month: Month, query: Option<&str>) -> Result<Value> {
    let wanted = query.map(|q| plain(q.trim())).filter(|q| !q.is_empty());
    let matches = |texts: &[&str]| wanted.as_ref().is_none_or(|q| texts.iter().any(|t| plain(t).contains(q)));
    let categories = tx::categories(conn)?;
    let category_name = |id: Option<i64>| categories.iter().find(|c| Some(c.id) == id).map_or("", |c| c.name.as_str());

    let month_plan = plan::month_plan(conn, month)?;
    let lines: Vec<_> = month_plan
        .lines
        .iter()
        .filter(|l| {
            let own = categories.iter().find(|c| Some(c.id) == l.category_id);
            matches(&[&l.name, category_name(own.and_then(|c| c.parent_id))])
        })
        .collect();
    let rules: Vec<_> = classify::rules(conn)?.into_iter().filter(|r| matches(&[&r.merchant, &r.category])).collect();
    let mut alerts = Vec::new();
    for c in conditions::list(conn)? {
        if matches(&[&c.name, category_name(c.category_id)]) {
            alerts.push(json!([c.id, c.name, conditions::describe(conn, &c)?]));
        }
    }
    let mut out = json!({ "month": month });
    if wanted.is_some() {
        out["items"] = lines
            .iter()
            .map(|l| {
                let side = match l.side {
                    Side::Income => "income",
                    Side::Deduction => "deduction",
                    Side::Expense => "expense",
                };
                json!({ "id": l.item_id, "name": l.name, "side": side, "value": shown(l), "since": &l.valid_from[..7], "only_month": l.one_off })
            })
            .collect();
    } else {
        for (key, side) in [("income", Side::Income), ("deductions", Side::Deduction), ("expenses", Side::Expense)] {
            let group: Map<String, Value> =
                lines.iter().filter(|l| l.side == side).map(|l| (format!("{} {}", l.item_id, l.name), shown(l))).collect();
            out[key] = Value::Object(group);
        }
        out["net"] = json!(pesos(month_plan.net));
        out["free"] = json!(pesos(month_plan.free));
    }
    out["rules_count"] = json!(rules.len());
    out["rules"] = rules.iter().take(10).map(|r| json!([hide_numbers(&r.merchant), r.category])).collect();
    out["alerts"] = json!(alerts);
    let recent = plan::changes(conn)?.into_iter().filter(|c| c.status == "applied").take(2);
    out["last_changes"] = recent.map(|c| json!([c.id, c.summary])).collect();
    Ok(out)
}

struct Effect {
    /// Lo que queda sin presupuestar.
    free: i64,
    available: i64,
    projects: i64,
}

fn effect(conn: &Connection, month: Month) -> Result<Effect> {
    let categories = tx::categories(conn)?;
    let to_goal = |l: &&PlanLine| categories.iter().any(|c| Some(c.id) == l.category_id && c.kind == "goal") || is_afc(l);
    let plan = plan::month_plan(conn, month)?;
    Ok(Effect {
        free: plan.free,
        available: summary::month(conn, month)?.available,
        projects: plan.lines.iter().filter(to_goal).map(|l| l.amount).sum(),
    })
}

pub fn propose(conn: &mut Connection, inputs: Vec<Input>) -> Result<Value> {
    let changes = inputs.into_iter().map(|i| i.resolve(conn)).collect::<Result<Vec<_>>>()?;
    let first = changes
        .iter()
        .filter_map(|c| match c {
            PlanChange::SetValue { from, .. } | PlanChange::AddItem { from, .. } => Some(*from),
            PlanChange::EndItem { last, .. } => Some(last.plus(1)),
            _ => None,
        })
        .min();
    let month = first.unwrap_or(Month::current()).max(bills::active_month(conn, today())?);
    let (change, was, would) = plan::propose(conn, &changes, "mcp", |c| effect(c, month))?;
    let mut out = json!({ "change_id": change.id, "changes": change.summary.split("; ").collect::<Vec<_>>() });
    if first.is_some() {
        out["month"] = json!(month);
        out["unbudgeted"] = json!({ "before": pesos(was.free), "after": pesos(would.free) });
        out["available"] = json!({ "before": pesos(was.available), "after": pesos(would.available) });
        out["projects_saving_per_month"] = json!({ "before": pesos(was.projects), "after": pesos(would.projects) });
    }
    let lines = plan::month_plan(conn, month)?.lines;
    let afc: Vec<i64> = lines.iter().filter(|l| is_afc(l)).map(|l| l.item_id).collect();
    if !lines.iter().any(|l| l.auto) && changes.iter().any(|c| matches!(c, PlanChange::SetValue { item_id, .. } | PlanChange::EndItem { item_id, .. } if afc.contains(item_id))) {
        out["note"] = json!("La AFC baja la retención en la fuente y la app no la recalcula en ese mes: el neto real puede variar");
    }
    out["status"] = json!("Sin aplicar: espera la aprobación de la persona");
    Ok(out)
}

fn result(c: Change) -> Value {
    json!({ "change_id": c.id, "status": c.status, "summary": c.summary })
}

pub fn apply(conn: &mut Connection, id: &str) -> Result<Value> {
    plan::confirm(conn, id).map(result)
}

pub fn undo(conn: &mut Connection, id: &str) -> Result<Value> {
    plan::undo(conn, id).map(result)
}
