//! Nómina de 2027 según la Ley 2646 de 2026: aporte a salud por rangos y retención en la fuente sobre salarios.
use crate::{plan, Month, Result};
use rusqlite::{params, Connection};

const MINIMUM_WAGE: i64 = 1_927_746_00;
const UVT: i64 = 55_673_00;
/// La nómina de enero de 2027 paga el presupuesto de febrero.
const SINCE: &str = "2027-02";
const OLD_HEALTH: i64 = 400;

/// Aporte del trabajador, en centésimas de punto. La tarifa del rango cubre todo el ingreso base (art. 25).
fn health_rate(base: i64) -> i64 {
    match base {
        b if b <= 3 * MINIMUM_WAGE => OLD_HEALTH,
        b if b <= 4 * MINIMUM_WAGE => 450,
        b if b <= 10 * MINIMUM_WAGE => 550,
        b if b <= 20 * MINIMUM_WAGE => 600,
        _ => 650,
    }
}

/// Retención mensual por el procedimiento 1, sin dependientes, intereses de vivienda ni medicina prepagada.
pub(crate) fn withholding(income: i64, contributions: i64, afc: i64) -> i64 {
    let uvt = UVT as f64;
    let net = (income - contributions).max(0) as f64;
    // Arts. 47 y 51: topes anuales de 630 UVT para el 25 % y de 1.180 UVT para el conjunto.
    let afc = (afc as f64).min(income as f64 * 0.30);
    let labor = ((net - afc).max(0.0) * 0.25).min(630.0 / 12.0 * uvt);
    let exempt = (afc + labor).min(net * 0.40).min(1180.0 / 12.0 * uvt);
    let base = (net - exempt) / uvt;
    // Art. 53: desde, tarifa y UVT que se suman.
    const TABLE: [(f64, f64, f64); 7] = [
        (2300.0, 0.39, 772.0), (945.0, 0.37, 271.0), (640.0, 0.35, 164.0), (360.0, 0.33, 72.0),
        (150.0, 0.28, 13.0), (95.0, 0.19, 3.0), (65.0, 0.09, 0.0),
    ];
    let tax = TABLE.iter().find(|(from, ..)| base > *from).map_or(0.0, |(from, rate, plus)| (base - from) * rate + plus);
    // Se retiene en miles de pesos.
    (tax * uvt / 100_000.0).round() as i64 * 100_000
}

/// Pone en el presupuesto la tarifa nueva de salud y la retención, sin tocar lo que la persona ya cambió.
pub(crate) fn reform(conn: &Connection, from: Month) -> Result<()> {
    let from = from.max(SINCE.parse()?);
    let lines = plan::month_plan(conn, from)?.lines;
    if let Some(l) = lines.iter().find(|l| l.name == "Salud" && l.unit == "percent" && l.value == OLD_HEALTH) {
        // El salario y los demás ingresos que cotizan.
        let base = conn.query_row(
            "SELECT COALESCE(SUM(v.value), 0) FROM plan_items i JOIN plan_values v ON v.rowid = (
               SELECT rowid FROM plan_values WHERE item_id = i.id AND valid_from <= ?1 AND (valid_to IS NULL OR valid_to >= ?1)
               ORDER BY one_off DESC, valid_from DESC LIMIT 1)
             WHERE i.contributes OR i.id IN (SELECT base_item_id FROM plan_items)",
            [from.first().to_string()],
            |r| r.get(0),
        )?;
        let rate = health_rate(base);
        if rate != OLD_HEALTH {
            plan::put_value(conn, l.item_id, rate, from, false)?;
        }
    }
    if lines.iter().any(|l| l.unit == "percent") {
        let added = conn.execute("INSERT INTO plan_items (name, side) VALUES ('Retención en la fuente', 'deduction') ON CONFLICT DO NOTHING", [])?;
        if added > 0 {
            conn.execute(
                "INSERT INTO plan_values (item_id, valid_from, value, auto) VALUES (?, ?, 0, 1)",
                params![conn.last_insert_rowid(), from.first().to_string()],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_covers_the_whole_base() {
        let rates = [3, 4, 10, 20, 25].map(|n| (health_rate(n * MINIMUM_WAGE), health_rate(n * MINIMUM_WAGE + 1)));
        assert_eq!(rates, [(400, 450), (450, 550), (550, 600), (600, 650), (650, 650)]);
    }

    #[test]
    fn withholding_matches_published_and_hand_made_cases() {
        // Cuatro salarios mínimos: 145.358 según Bitákora, que no redondea a miles.
        let four = 4 * MINIMUM_WAGE;
        assert_eq!(withholding(four, four * 95 / 1000, 0), 145_000_00);
        // 7.160.000 netos, 40 % exento: 4.296.000 de base, 77,17 UVT.
        assert_eq!(withholding(8_000_000_00, 840_000_00, 1_800_000_00), 61_000_00);
        // El tope del 40 % ya se alcanza: aportar más a la AFC no baja la retención.
        assert_eq!(withholding(8_000_000_00, 840_000_00, 2_300_000_00), 61_000_00);
        // Sin AFC: 5.370.000 de base, 96,46 UVT.
        assert_eq!(withholding(8_000_000_00, 840_000_00, 0), 182_000_00);
        assert_eq!(withholding(4_000_000_00, 320_000_00, 0), 0);
    }
}
