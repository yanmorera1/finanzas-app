// Los montos de prueba se escriben como pesos_centavos.
#![allow(clippy::inconsistent_digit_grouping)]

use finanzas_core::{
    bills::{self, Due, Email},
    banks::{self, Bank},
    boxes::{self, BoxInput, Real}, calendar,
    classify, conditions, db, debts, goal, import,
    month::today,
    payslip,
    plan::{self, PlanChange, Side},
    summary,
    tx::{self, TxInput},
    wealth,
    Connection, Month,
};
use std::path::Path;

const M: i64 = 100_000_000; // un millón de pesos, en centavos
const K: i64 = 100_000; // mil pesos

fn files(dir: &Path) -> Vec<import::File> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let path = e.unwrap().path();
            import::File { name: path.file_name().unwrap().to_string_lossy().into(), text: std::fs::read_to_string(path).unwrap() }
        })
        .collect();
    out.sort_by(|a, b| b.name.cmp(&a.name));
    out
}

fn fixtures() -> Vec<import::File> {
    files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/hojas"))
}

/// Sin calendario de pagos, para que las cuentas del mes no dependan del día en que corre la prueba.
fn imported() -> Connection {
    let conn = with_calendar();
    conn.execute("UPDATE bills SET active = 0", []).unwrap();
    conn
}

fn with_calendar() -> Connection {
    let mut conn = db::open_in_memory().unwrap();
    conn.execute_batch(include_str!("../../../fixtures/pagos.sql")).unwrap();
    let p = import::preview(&conn, &fixtures()).unwrap();
    import::commit(&mut conn, &p).unwrap();
    conn
}

fn home(conn: &Connection) -> goal::Progress {
    goal::list(conn).unwrap().remove(0)
}
fn item(conn: &Connection, name: &str) -> i64 {
    conn.query_row("SELECT id FROM plan_items WHERE name = ?", [name], |r| r.get(0)).unwrap()
}
fn cat(conn: &Connection, name: &str) -> i64 {
    conn.query_row("SELECT id FROM categories WHERE name = ?", [name], |r| r.get(0)).unwrap()
}
fn acc(conn: &Connection, name: &str) -> i64 {
    conn.query_row("SELECT id FROM accounts WHERE name = ?", [name], |r| r.get(0)).unwrap()
}
fn spend(conn: &Connection, date: &str, amount: i64, account: &str, category: Option<&str>) -> i64 {
    let t = TxInput {
        date: date.into(),
        kind: "expense".into(),
        amount,
        account_id: acc(conn, account),
        counter_account_id: None,
        category_id: category.map(|c| cat(conn, c)),
        merchant: None,
        note: None,
    };
    tx::add(conn, &t).unwrap()
}
fn set(conn: &mut Connection, name: &str, value: i64, from: Month, only_month: bool) -> plan::Change {
    let item_id = item(conn, name);
    plan::apply(conn, &[PlanChange::SetValue { item_id, value, from, only_month }], "app").unwrap()
}
fn value(conn: &Connection, name: &str, month: Month) -> Option<i64> {
    plan::month_plan(conn, month).unwrap().lines.into_iter().find(|l| l.name == name).map(|l| l.amount)
}

#[test]
fn import_reads_the_last_month_and_matches_the_sheet_totals() {
    let conn = db::open_in_memory().unwrap();
    let p = import::preview(&conn, &fixtures()).unwrap();
    assert!(p.missing.is_empty() && p.unknown_files.is_empty());
    for c in &p.checks {
        assert_eq!(c.sheet, c.read, "{}", c.label);
    }
    let dos = p.items.iter().find(|i| i.name == "Banco Dos").unwrap();
    assert!(!dos.include, "una deuda en cero no suma cuota");
    let crema = p.items.iter().find(|i| i.name == "Crema").unwrap();
    assert_eq!(crema.value, 50_001_00, "el peso de redondeo va al concepto mayor");
}

#[test]
fn import_fills_plan_debts_and_apartment() {
    let conn = imported();
    let now = Month::current();
    let plan = plan::month_plan(&conn, now).unwrap();
    // 4 % de 4.050.000 (salario + gimnasio) = 162.000, dos veces, más AFC.
    assert_eq!(plan.net, 4_050_000_00 - 2 * 162_000_00 - 400_000_00);
    assert_eq!(plan.expenses, 2_600_001_00 - 100_000_00);
    let d = &debts::list(&conn).unwrap()[0];
    assert_eq!((d.name.as_str(), d.balance, d.installment), ("Banco Uno", 5 * M, Some(250 * K)));
    let g = home(&conn);
    assert_eq!((g.paid, g.saved), (1_300_000_00, 3_400_000_00));
    assert_eq!(g.loan_projected, 44_100_000_00);
    assert_eq!(g.planned_left, 5_900_000_00 - 1_300_000_00 - 3_400_000_00);
    assert_eq!(g.locked_after_closing, 2 * M);
    assert_eq!(g.upcoming.len(), 2);
    // Febrero: 4,3M a pagar; hay 1,4M sin el CDT, menos 0,3M de enero y el 7 % de la AFC (400.000) que guarda el banco.
    assert_eq!((g.upcoming[1].amount, g.upcoming[1].available), (4_300_000_00, 1_072_000_00));
}

#[test]
fn importing_twice_changes_nothing() {
    let mut conn = imported();
    let now = Month::current();
    set(&mut conn, "Comida", 900 * K, now, false);
    spend(&conn, &today().to_string(), 300 * K, "Cuenta de ahorros", Some("Cuota apartamento"));
    let before = home(&conn);
    let mut p = import::preview(&conn, &fixtures()).unwrap();
    assert!(p.items.iter().filter(|i| i.name != "Banco Dos").all(|i| !i.include) && !p.include_debts && !p.include_goal);
    import::commit(&mut conn, &p).unwrap();
    assert_eq!(value(&conn, "Comida", now), Some(900 * K));
    // Aun marcando el apartamento, un pago registrado en la app que también está en la hoja no se suma dos veces.
    let goal = p.goal.as_mut().unwrap();
    goal.installments.iter_mut().find(|i| i.label == "Cuota 2").unwrap().paid = 300 * K;
    p.include_goal = true;
    import::commit(&mut conn, &p).unwrap();
    assert_eq!(home(&conn).paid, before.paid);
}

#[test]
fn import_says_which_sheet_is_missing_and_saves_nothing() {
    let mut conn = db::open_in_memory().unwrap();
    let mut f = fixtures();
    f.retain(|f| f.name != "Creditos.csv");
    f.push(import::File { name: "recetas.csv".into(), text: "plato,minutos\nsopa,30\n".into() });
    let p = import::preview(&conn, &f).unwrap();
    assert_eq!((p.missing.clone(), p.unknown_files.clone()), (vec!["Creditos".to_string()], vec!["recetas.csv".to_string()]));
    assert!(import::commit(&mut conn, &p).is_err());
    assert_eq!(plan::month_plan(&conn, Month::current()).unwrap().lines.len(), 0);
}

#[test]
fn values_change_by_month_without_touching_the_past() {
    let mut conn = imported();
    let now = Month::current();
    set(&mut conn, "Comida", 1_000 * K, now.plus(1), true);
    set(&mut conn, "Arriendo", 950 * K, now.plus(2), false);
    assert_eq!(value(&conn, "Comida", now), Some(800 * K));
    assert_eq!(value(&conn, "Comida", now.plus(1)), Some(1_000 * K));
    assert_eq!(value(&conn, "Comida", now.plus(2)), Some(800 * K));
    assert_eq!(value(&conn, "Arriendo", now.plus(1)), Some(900 * K));
    assert_eq!(value(&conn, "Arriendo", now.plus(5)), Some(950 * K));
    // Salud del 4 % al 5,5 % de 4.050.000 = 222.750, a la centena superior.
    set(&mut conn, "Salud", 550, now.plus(1), false);
    assert_eq!(value(&conn, "Salud", now.plus(1)), Some(222_800_00));
    // Un valor general del mismo mes reemplaza la excepción.
    set(&mut conn, "Comida", 850 * K, now.plus(1), false);
    assert_eq!(value(&conn, "Comida", now.plus(1)), Some(850 * K));
}

#[test]
fn items_end_and_changes_are_undone_in_order() {
    let mut conn = imported();
    let now = Month::current();
    let add = PlanChange::AddItem { name: "Cine".into(), side: Side::Expense, parent_id: None, value: 60 * K, from: now, stable: false };
    let added = plan::apply(&mut conn, std::slice::from_ref(&add), "app").unwrap();
    assert!(plan::apply(&mut conn, &[add], "app").is_err(), "no se repite un concepto");
    let item_id = item(&conn, "Cine");
    let ended = plan::apply(&mut conn, &[PlanChange::EndItem { item_id, last: now }], "app").unwrap();
    assert_eq!((value(&conn, "Cine", now), value(&conn, "Cine", now.plus(1))), (Some(60 * K), None));
    assert!(plan::undo(&mut conn, &added.id).is_err(), "hay un cambio posterior");
    plan::undo(&mut conn, &ended.id).unwrap();
    assert_eq!(value(&conn, "Cine", now.plus(1)), Some(60 * K));
    plan::undo(&mut conn, &added.id).unwrap();
    assert_eq!(value(&conn, "Cine", now), None);
    assert!(plan::undo(&mut conn, &added.id).is_err());
}

#[test]
fn available_reserves_only_what_is_still_unpaid() {
    let conn = imported();
    let date = today().to_string();
    let now = Month::current();
    let start = summary::month(&conn, now).unwrap();
    assert!(start.income_estimated);
    // Fijos: servicios 160, arriendo 900, cuota 300, crédito 250.
    assert_eq!(start.committed, 1_610 * K);
    assert_eq!(start.available, start.income - 1_610 * K);

    // La luz llegó por menos: se libera la diferencia.
    spend(&conn, &date, 70 * K, "Efectivo", Some("Luz"));
    assert_eq!(summary::month(&conn, now).unwrap().available, start.available + 30 * K);
    // Medio arriendo: el resto sigue reservado.
    spend(&conn, &date, 400 * K, "Efectivo", Some("Arriendo"));
    let s = summary::month(&conn, now).unwrap();
    assert_eq!(s.available, start.available + 30 * K);
    assert_eq!(s.commitments.iter().find(|c| c.name == "Arriendo").unwrap().amount, 500 * K);
    // Un gasto sin categoría también resta y queda pendiente.
    let id = spend(&conn, &date, 10 * K, "Efectivo", None);
    let s = summary::month(&conn, now).unwrap();
    assert_eq!((s.available, s.pending_count, s.uncategorized), (start.available + 20 * K, 1, 10 * K));
    tx::categorize(&conn, id, cat(&conn, "Compras")).unwrap();
    assert_eq!(summary::month(&conn, now).unwrap().pending_count, 0);
    // Una devolución suma de vuelta.
    spend(&conn, &date, -10 * K, "Efectivo", Some("Compras"));
    assert_eq!(summary::month(&conn, now).unwrap().available, start.available + 30 * K);
}

#[test]
fn received_salary_replaces_the_estimate_and_prima_does_not_count() {
    let conn = imported();
    let now = Month::current();
    let income = |amount, category: &str| {
        let t = TxInput {
            date: today().to_string(),
            kind: "income".into(),
            amount,
            account_id: acc(&conn, "Cuenta de ahorros"),
            counter_account_id: None,
            category_id: Some(cat(&conn, category)),
            merchant: None,
            note: None,
        };
        tx::add(&conn, &t).unwrap()
    };
    income(3 * M, "Prima");
    let s = summary::month(&conn, now).unwrap();
    assert!(s.income_estimated && s.income == 3_326_000_00);
    income(3 * M, "Salario");
    income(M, "Otros ingresos");
    let s = summary::month(&conn, now).unwrap();
    assert!(!s.income_estimated && s.income == 4 * M);
}

#[test]
fn card_purchase_counts_once_and_its_payment_is_a_transfer() {
    let conn = imported();
    // Con un saldo confirmado de ayer, lo de hoy lo mueve.
    let yesterday = today().pred_opt().unwrap().to_string();
    conn.execute("UPDATE debt_snapshots SET date = ?", [yesterday]).unwrap();
    let now = Month::current();
    let date = today().to_string();
    let before = summary::month(&conn, now).unwrap().spent;
    let balance = || debts::list(&conn).unwrap().into_iter().find(|d| d.name == "Banco Dos").unwrap().balance;
    spend(&conn, &date, 200 * K, "Banco Dos", Some("Compras"));
    assert_eq!(balance(), 200 * K);
    let pay = TxInput {
        date: date.clone(),
        kind: "transfer".into(),
        amount: 200 * K,
        account_id: acc(&conn, "Cuenta de ahorros"),
        counter_account_id: Some(acc(&conn, "Banco Dos")),
        category_id: None,
        merchant: None,
        note: None,
    };
    tx::add(&conn, &pay).unwrap();
    assert_eq!(balance(), 0);
    assert_eq!(summary::month(&conn, now).unwrap().spent, before + 200 * K);
    // La cuota del crédito baja el saldo solo por la parte de capital.
    spend(&conn, &date, 250 * K, "Cuenta de ahorros", Some("Banco Uno"));
    let uno = debts::list(&conn).unwrap().remove(0);
    let interest = (5.0 * M as f64 * debts::monthly_rate(0.2)).round() as i64;
    assert_eq!(uno.balance, 5 * M - (250 * K - interest));
}

#[test]
fn debt_ends_only_when_the_installment_beats_interest() {
    assert_eq!(debts::months_left(12_000_000_00, 400_000_00, 0.2), Some(41));
    assert_eq!(debts::months_left(12_000_000_00, 150_000_00, 0.2), None);
    assert_eq!(debts::months_left(100, 30, 0.0), Some(4));
    // El seguro no va a la deuda: con la misma cuota se demora más.
    assert_eq!(debts::months_left(12_000_000_00, 400_000_00 - 40_000_00, 0.2), Some(47));
}

#[test]
fn alerts_fire_once_and_keep_the_strictest() {
    let conn = imported();
    let now = Month::current();
    let date = today().to_string();
    assert_eq!(conditions::fire(&conn, now).unwrap(), vec![]);
    spend(&conn, &date, 700 * K, "Efectivo", Some("Comida"));
    let a = conditions::fire(&conn, now).unwrap();
    assert_eq!(a.len(), 1);
    assert_eq!(a[0].text, "Comida va en 87 % del presupuesto");
    assert_eq!(conditions::fire(&conn, now).unwrap(), vec![]);
    spend(&conn, &date, 200 * K, "Efectivo", Some("Comida"));
    assert_eq!(conditions::fire(&conn, now).unwrap().len(), 1, "pasar del 100 % avisa otra vez");
    assert_eq!(conditions::active(&conn, now).unwrap().len(), 1);
    // Pagar el arriendo completo no es una alarma.
    spend(&conn, &date, 900 * K, "Efectivo", Some("Arriendo"));
    assert_eq!(conditions::active(&conn, now).unwrap().len(), 1);
}

#[test]
fn drift_needs_three_months_on_the_same_side() {
    let mut conn = imported();
    let now = Month::current();
    conn.execute("UPDATE plan_values SET valid_from = '2020-01-01'", []).unwrap();
    for n in 1..=2 {
        spend(&conn, &now.plus(-n).day(15).to_string(), 1_000 * K, "Efectivo", Some("Comida"));
    }
    assert!(plan::drift(&conn, now).unwrap().is_empty());
    spend(&conn, &now.plus(-3).day(15).to_string(), 1_100 * K, "Efectivo", Some("Comida"));
    let d = plan::drift(&conn, now).unwrap();
    assert_eq!((d.len(), d[0].suggested), (1, 1_033 * K));
    set(&mut conn, "Comida", 1_033 * K, now, false);
    assert!(plan::drift(&conn, now).unwrap().is_empty());
}

#[test]
fn search_filters_by_text_category_and_month() {
    let conn = imported();
    let now = Month::current();
    spend(&conn, &now.day(3).to_string(), 70 * K, "Efectivo", Some("Luz"));
    spend(&conn, &now.plus(-1).day(3).to_string(), 71 * K, "Efectivo", Some("Luz"));
    let find = |f: tx::Filter| tx::list(&conn, &f).unwrap().len();
    assert_eq!(find(tx::Filter { month: Some(now), ..Default::default() }), 1);
    assert_eq!(find(tx::Filter { category_id: Some(cat(&conn, "Servicios")), ..Default::default() }), 2);
    assert_eq!(find(tx::Filter { query: Some(" luz ".into()), ..Default::default() }), 2);
    assert_eq!(find(tx::Filter { query: Some("gasolina".into()), ..Default::default() }), 0);
}

#[test]
fn backup_keeps_recent_days_and_opens() {
    let dir = std::env::temp_dir().join(format!("finanzas-respaldo-{}", std::process::id()));
    finanzas_core::backup::daily(&db::open_in_memory().unwrap(), &dir).unwrap();
    for day in 1..=20 {
        std::fs::write(dir.join(format!("finanzas-2020-01-{day:02}.sqlite")), "").unwrap();
    }
    std::fs::write(dir.join("otro.sqlite"), "").unwrap();
    // La copia de hoy recoge lo importado después de la primera.
    finanzas_core::backup::daily(&imported(), &dir).unwrap();
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 14 + 1, "14 copias y el archivo ajeno");
    let copy = db::open(&dir.join(format!("finanzas-{}.sqlite", today()))).unwrap();
    assert_eq!(debts::list(&copy).unwrap()[0].balance, 5 * M);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Comprobación con las hojas reales, fuera del repositorio: `FINANZAS_HOJAS=/ruta cargo test -- --ignored`.
#[test]
#[ignore]
fn real_sheets_match() {
    let dir = std::env::var("FINANZAS_HOJAS").expect("FINANZAS_HOJAS");
    let mut conn = db::open_in_memory().unwrap();
    let p = import::preview(&conn, &files(Path::new(&dir))).unwrap();
    for c in &p.checks {
        println!("{}: hoja {} / leído {}", c.label, c.sheet / 100, c.read / 100);
        assert_eq!(c.sheet, c.read, "{}", c.label);
    }
    import::commit(&mut conn, &p).unwrap();
    let plan = plan::month_plan(&conn, Month::current()).unwrap();
    println!("neto {} egresos {} libre {}", plan.net / 100, plan.expenses / 100, plan.free / 100);
    println!("{:#?}", summary::month(&conn, Month::current()).unwrap());
    let g = home(&conn);
    println!("{} {} {} {} {} {:?}", g.paid / 100, g.saved / 100, g.pct, g.planned_left / 100, g.loan_projected / 100, g.upcoming);
    println!("bloqueado {} {:?}", g.locked_after_closing / 100, debts::list(&conn).unwrap());
}

fn day(s: &str) -> chrono::NaiveDate {
    s.parse().unwrap()
}
fn month(s: &str) -> Month {
    s.parse().unwrap()
}
fn due(conn: &Connection, name: &str, m: &str, now: &str) -> Option<Due> {
    bills::agenda(conn, month(m), month(m), day(now)).unwrap().into_iter().find(|d| d.name == name)
}
fn nu(id: &str, date: &str, subject: &str) -> Email {
    Email { id: id.into(), from: "nu@nu.com.co".into(), subject: subject.into(), at: day(date).and_hms_opt(12, 0, 0).unwrap(), verified: true }
}
const SERVICE: &str = "Tu comprobante de pago de servicio.";

#[test]
fn calendar_starts_in_january_and_skips_the_water_bill_every_other_month() {
    let conn = with_calendar();
    let names = |m: &str| -> Vec<String> {
        bills::agenda(&conn, month(m), month(m), day("2026-12-24")).unwrap().into_iter().map(|d| format!("{} {}", &d.due_date[8..], d.name)).collect()
    };
    let january = names("2027-01");
    assert_eq!(january[0], "01 Arriendo");
    assert_eq!(january.last().unwrap(), "30 TC Rappi");
    assert!(names("2026-12").iter().all(|n| n.ends_with("apartamento")), "{:?}", names("2026-12"));
    // El 30 no existe en febrero de 2027.
    assert_eq!(names("2027-02").last().unwrap(), "28 TC Rappi");
    assert_eq!(due(&conn, "TC Davivienda", "2027-01", "2026-12-24").unwrap().amount, None);
    assert_eq!(due(&conn, "Arriendo", "2027-01", "2027-01-02").unwrap().status, "late");

    conn.execute("UPDATE bills SET plan_item_id = (SELECT id FROM plan_items WHERE name = 'Luz') WHERE name = 'Acueducto'", []).unwrap();
    assert!(due(&conn, "Acueducto", "2027-01", "2027-01-01").is_some());
    assert!(due(&conn, "Acueducto", "2027-02", "2027-01-01").is_none());
    assert!(due(&conn, "Acueducto", "2027-03", "2027-01-01").is_some());
}

#[test]
fn a_receipt_marks_its_bill_once_and_counts_in_the_month_it_belongs_to() {
    let mut conn = with_calendar();
    let feb = month("2027-02");
    let before = summary::month(&conn, feb).unwrap();
    let e = nu("a", "2027-01-31", SERVICE);
    let body = "Detalle Monto: $97.210,00 Costo extra: $0 Empresa a la cual se realizará el pago: Enel Codensa Luz";
    conn.execute("UPDATE bills SET due_day = 4 WHERE name = 'Luz'", []).unwrap();
    assert_eq!(bills::from_email(&mut conn, &e, body).unwrap(), vec!["Luz"]);
    assert!(bills::from_email(&mut conn, &e, body).unwrap().is_empty(), "el mismo correo no se cuenta dos veces");
    let luz = due(&conn, "Luz", "2027-02", "2027-02-10").unwrap();
    assert_eq!((luz.status, luz.paid_amount, luz.from_mail), ("paid", Some(97_210_00), true));
    let after = summary::month(&conn, feb).unwrap();
    assert_eq!((after.spent, summary::month(&conn, month("2027-01")).unwrap().spent), (97_210_00, 0));
    // Se reservaban 100.000 y se pagaron 97.210.
    assert_eq!(after.available, before.available + 2_790_00);

    // Quitar la marca borra el gasto, y el mismo correo no la vuelve a poner.
    let id = luz.bill_id.unwrap();
    bills::unpay(&mut conn, id, feb).unwrap();
    assert_eq!(summary::month(&conn, feb).unwrap().spent, 0);
    assert!(bills::from_email(&mut conn, &e, body).unwrap().is_empty());
}

#[test]
fn only_the_listed_receipts_are_marked() {
    let mut conn = with_calendar();
    let mut no = |e: Email, body: &str| assert!(bills::from_email(&mut conn, &e, body).unwrap().is_empty(), "{e:?}");
    no(nu("1", "2027-01-05", "Faltan fondos para pagar en MERCADO PAGO*MAX"), "Tu compra por $19.900,00 se rechazó");
    no(nu("2", "2027-01-05", "Pagaste en TIENDA con Cuenta Nu"), "La cantidad de: $50.000,00");
    no(nu("3", "2027-01-02", "Tu dinero ya va en camino"), "Monto $200.000,00 Recibe Otra Persona");
    no(nu("4", "2026-12-05", SERVICE), "Monto: $90.000,00 Enel Codensa Luz");
    no(Email { verified: false, ..nu("5", "2027-01-09", SERVICE) }, "Monto: $90.000,00 Enel Codensa Luz");
    no(Email { from: "nu@nu.com.co.estafa.com".into(), ..nu("6", "2027-01-09", SERVICE) }, "Monto: $90.000,00 Enel Codensa Luz");
    let rent = nu("7", "2027-01-02", "Tu dinero ya va en camino");
    assert_eq!(bills::from_email(&mut conn, &rent, "Monto $900.000,00 Banco X").unwrap(), vec!["Arriendo"]);
}

#[test]
fn cards_are_marked_by_hand_without_adding_an_expense() {
    let mut conn = with_calendar();
    for (id, subject) in [("a", "Pagaste en Davivienda con Cuenta Nu"), ("b", "Pagaste en BANCO DAVIVIENDA SA con Cuenta Nu")] {
        let marked = bills::from_email(&mut conn, &nu(id, "2027-01-02", subject), "La cantidad de: $54.321,00").unwrap();
        assert!(marked.is_empty(), "ese aviso no dice qué se pagó");
    }
    let card = bills::list(&conn).unwrap().into_iter().find(|b| b.name == "TC Rappi").unwrap();
    bills::pay(&mut conn, card.id, month("2027-01"), "2027-01-23", Some(380_795_19), None).unwrap();
    // Los dos avisos cuentan como gasto hasta que se diga qué eran; la marca de la tarjeta no suma.
    assert_eq!(summary::month(&conn, month("2027-01")).unwrap().spent, 2 * 54_321_00);
    assert_eq!(due(&conn, "TC Rappi", "2027-01", "2027-01-24").unwrap().paid_amount, Some(380_795_19));
}

#[test]
fn an_expense_registered_by_hand_pays_its_bill_and_the_receipt_only_confirms_it() {
    let mut conn = with_calendar();
    let id = spend(&conn, "2027-01-09", 90 * K, "Efectivo", Some("Luz"));
    assert_eq!(due(&conn, "Luz", "2027-01", "2027-01-12").unwrap().status, "paid");
    bills::from_email(&mut conn, &nu("a", "2027-01-09", SERVICE), "Monto: $90.000,00 Enel Codensa Luz").unwrap();
    assert_eq!(summary::month(&conn, month("2027-01")).unwrap().spent, 90 * K);
    assert!(due(&conn, "Luz", "2027-01", "2027-01-12").unwrap().from_mail);
    tx::delete(&conn, id).unwrap();
    assert_eq!(due(&conn, "Luz", "2027-01", "2027-01-12").unwrap().status, "late");
    // Un pago muy tarde es del recibo vencido, no del siguiente.
    spend(&conn, "2027-02-01", 90 * K, "Efectivo", Some("Luz"));
    assert_eq!(due(&conn, "Luz", "2027-01", "2027-02-02").unwrap().status, "paid");
}

#[test]
fn overdue_notice_comes_once_a_day_and_never_before_the_start() {
    let conn = with_calendar();
    assert_eq!(bills::notice(&conn, day("2026-12-31")).unwrap(), None);
    let text = bills::notice(&conn, day("2027-01-03")).unwrap().unwrap();
    assert!(text.contains("Vence hoy: TC Davivienda") && text.contains("Arriendo (venció el 1 de enero)"), "{text}");
    assert_eq!(bills::notice(&conn, day("2027-01-03")).unwrap(), None);
    assert!(bills::notice(&conn, day("2027-01-04")).unwrap().is_some());
}

fn buy(conn: &Connection, date: &str, amount: i64, merchant: &str) -> i64 {
    let t = TxInput {
        date: date.into(), kind: "expense".into(), amount, account_id: acc(conn, "Cuenta de ahorros"),
        counter_account_id: None, category_id: None, merchant: Some(merchant.into()), note: None,
    };
    tx::add(conn, &t).unwrap()
}

#[test]
fn a_remembered_merchant_classifies_the_rest() {
    let mut conn = imported();
    let first = buy(&conn, "2027-01-05", 40 * K, "Farmatodo");
    buy(&conn, "2027-01-06", 30 * K, "FARMATODO");
    buy(&conn, "2027-01-07", 20 * K, "Otro");
    let comida = cat(&conn, "Comida");
    classify::classify(&mut conn, first, comida, true).unwrap();
    assert_eq!(classify::pending(&conn).unwrap().len(), 1, "solo queda el otro comercio");
    buy(&conn, "2027-01-08", 10 * K, "Farmatodo");
    assert_eq!(classify::pending(&conn).unwrap().len(), 1);
    assert_eq!(summary::month(&conn, "2027-01".parse().unwrap()).unwrap().uncategorized, 20 * K);
    let rule = classify::rules(&conn).unwrap()[0].id;
    classify::forget(&conn, rule).unwrap();
    buy(&conn, "2027-01-09", 10 * K, "Farmatodo");
    let left = classify::pending(&conn).unwrap();
    assert_eq!(left.len(), 2);
    assert_eq!(left[0].suggestions[0].category_id, comida, "el historial sigue sugiriendo");
}

#[test]
fn splitting_a_payment_keeps_the_total() {
    let mut conn = imported();
    let id = buy(&conn, "2027-01-05", 100 * K, "Supermercado");
    let (comida, compras) = (cat(&conn, "Comida"), cat(&conn, "Compras"));
    let part = |category_id, amount| classify::Part { category_id, amount };
    assert!(classify::split(&mut conn, id, &[part(comida, 60 * K), part(compras, 30 * K)]).is_err());
    classify::split(&mut conn, id, &[part(comida, 70 * K), part(compras, 30 * K)]).unwrap();
    let s = summary::month(&conn, "2027-01".parse().unwrap()).unwrap();
    let spent = |id| s.categories.iter().find(|c| c.category_id == id).unwrap().spent;
    assert_eq!((s.spent, spent(comida), spent(compras), s.pending_count), (100 * K, 70 * K, 30 * K, 0));
}

#[test]
fn an_assignment_belongs_to_its_month_and_keeps_its_amount() {
    let mut conn = imported();
    let (jan, feb): (Month, Month) = ("2027-01".parse().unwrap(), "2027-02".parse().unwrap());
    let id = item(&conn, "Arriendo");
    let line = |conn: &Connection, m| plan::month_plan(conn, m).unwrap().lines.into_iter().find(|l| l.item_id == id).unwrap();
    let before = line(&conn, jan).amount;
    plan::assign(&mut conn, jan, &[id], true).unwrap();
    assert_eq!((line(&conn, jan).assigned, line(&conn, feb).assigned), (Some(before), None));
    set(&mut conn, "Arriendo", before + 50 * K, jan, false);
    assert_eq!(line(&conn, jan).assigned, Some(before));
    plan::assign(&mut conn, jan, &[id], false).unwrap();
    assert_eq!(line(&conn, jan).assigned, None);
}

fn pending(conn: &Connection) -> Vec<(String, i64)> {
    classify::pending(conn).unwrap().into_iter().map(|p| (p.tx.merchant.or(p.tx.note).unwrap(), p.tx.amount)).collect()
}

#[test]
fn other_payments_from_the_mail_wait_to_be_classified() {
    let mut conn = with_calendar();
    let e = nu("a", "2027-01-08", "Pagaste en PAN CON QUESO con Cuenta Nu");
    assert!(bills::from_email(&mut conn, &e, "La cantidad de:\n$18.500,00").unwrap().is_empty());
    bills::from_email(&mut conn, &e, "La cantidad de:\n$18.500,00").unwrap();
    bills::from_email(&mut conn, &nu("b", "2027-01-08", "Tu dinero ya va en camino"), "Monto\n$200.000,00\nRecibe\nOtra Persona\nBanco X").unwrap();
    bills::from_email(&mut conn, &nu("c", "2027-01-08", SERVICE), "Monto: $50.000,00\nEmpresa a la cual se realizará el pago: Claro Móvil").unwrap();
    bills::from_email(&mut conn, &nu("d", "2027-01-08", "Tu dinero ya va en camino"), "Monto $7.000,00").unwrap();
    // Ni compras de antes de enero ni avisos que no son un pago.
    bills::from_email(&mut conn, &nu("e", "2026-12-30", "Pagaste en TIENDA con Cuenta Nu"), "$9.000,00").unwrap();
    bills::from_email(&mut conn, &nu("f", "2027-01-08", "Faltan fondos para pagar en TIENDA"), "$9.000,00").unwrap();
    assert_eq!(bills::unread(&conn).unwrap().len(), 0);
    bills::from_email(&mut conn, &nu("g", "2027-01-08", "Pagaste en TIENDA con Cuenta Nu"), "sin monto").unwrap();
    assert_eq!(bills::unread(&conn).unwrap().len(), 1);
    let mut got = pending(&conn);
    got.sort_by_key(|p| p.1);
    let want = [("Transferencia desde Nu", 7_000), ("PAN CON QUESO", 18_500), ("Claro Móvil", 50_000), ("Otra Persona", 200_000)];
    assert_eq!(got, want.map(|(n, a)| (n.to_string(), a * 100)));

    // Borrarlo no hace que el mismo correo lo traiga de vuelta.
    let id = classify::pending(&conn).unwrap().iter().find(|p| p.tx.amount == 18_500_00).unwrap().tx.id;
    tx::delete(&conn, id).unwrap();
    bills::from_email(&mut conn, &e, "La cantidad de:\n$18.500,00").unwrap();
    assert_eq!(pending(&conn).len(), 3);
}

#[test]
fn a_payment_that_repeats_in_price_and_date_is_classified_alone() {
    let mut conn = with_calendar();
    let selfcare = cat(&conn, "Selfcare");
    let mut mail = |id: &str, date: &str, amount: &str| {
        let marked = bills::from_email(&mut conn, &nu(id, date, "Pagaste en PELUQUERIA con Cuenta Nu"), amount).unwrap();
        let left = classify::pending(&conn).unwrap();
        if let Some(p) = left.first() {
            classify::classify(&mut conn, p.tx.id, selfcare, false).unwrap();
        }
        (marked.len(), left.len())
    };
    assert_eq!(mail("a", "2027-01-12", "$40.000,00"), (0, 1), "la primera vez pregunta");
    assert_eq!(mail("b", "2027-01-20", "$40.000,00"), (0, 1), "otra fecha");
    assert_eq!(mail("c", "2027-02-11", "$90.000,00"), (0, 1), "otro precio");
    assert_eq!(mail("d", "2027-02-13", "$42.000,00"), (1, 0));
}

#[test]
fn rent_needs_its_usual_price_and_date() {
    let mut conn = with_calendar();
    let mut send = |id: &str, date: &str| bills::from_email(&mut conn, &nu(id, date, "Tu dinero ya va en camino"), "Monto $900.000,00").unwrap();
    assert!(send("a", "2027-01-15").is_empty(), "el mismo monto a mitad de mes puede ser otra cosa");
    assert_eq!(send("b", "2027-02-02"), vec!["Arriendo"]);
    assert!(send("c", "2027-02-02").is_empty(), "el arriendo se paga una vez");
    assert_eq!(pending(&conn).len(), 2);
}

#[test]
fn the_mail_confirms_what_was_registered_by_hand() {
    let mut conn = with_calendar();
    let id = buy(&conn, "2027-01-08", 42_000_00, "Farmatodo");
    let paid = |id: &str| nu(id, "2027-01-08", "Pagaste en FARMATODO CL 90 con Cuenta Nu");
    bills::from_email(&mut conn, &paid("a"), "$42.000,00").unwrap();
    assert_eq!(classify::pending(&conn).unwrap().iter().map(|p| p.tx.id).collect::<Vec<_>>(), [id]);
    bills::from_email(&mut conn, &paid("b"), "$42.000,00").unwrap();
    assert_eq!(pending(&conn).len(), 2, "un segundo correo es otra compra");
}

#[test]
fn a_card_payment_from_the_mail_is_not_an_expense() {
    let mut conn = with_calendar();
    let jan = month("2027-01");
    tx::save_account(&conn, None, "Davivienda", "credit_card").unwrap();
    bills::link(&conn).unwrap();
    let card = bills::list(&conn).unwrap().into_iter().find(|b| b.name == "TC Davivienda").unwrap();
    bills::pay(&mut conn, card.id, jan, "2027-01-02", Some(60_000_00), None).unwrap();
    bills::from_email(&mut conn, &nu("a", "2027-01-02", "Pagaste en Davivienda con Cuenta Nu"), "$54.321,00").unwrap();
    let id = classify::pending(&conn).unwrap()[0].tx.id;
    let account = acc(&conn, "Davivienda");
    classify::transfer(&mut conn, id, account).unwrap();
    assert!(pending(&conn).is_empty());
    assert_eq!(summary::month(&conn, jan).unwrap().spent, 0);
    assert_eq!(due(&conn, "TC Davivienda", "2027-01", "2027-01-24").unwrap().paid_amount, Some(54_321_00));
}

#[test]
fn the_reminder_to_classify_comes_once_a_day() {
    let conn = with_calendar();
    assert_eq!(classify::reminder(&conn, day("2027-01-07")).unwrap(), None, "nada pendiente");
    buy(&conn, "2027-01-07", 10_000_00, "A");
    buy(&conn, "2027-01-08", 20_000_00, "B");
    buy(&conn, "2027-01-08", 5_000_00, "C");
    let text = classify::reminder(&conn, day("2027-01-08")).unwrap().unwrap();
    assert!(text.starts_with("Tienes 2 pagos de hoy y 1 de días anteriores por clasificar") && text.contains("35.000"), "{text}");
    assert_eq!(classify::reminder(&conn, day("2027-01-08")).unwrap(), None);
}

fn food_alert(conn: &Connection, id: Option<i64>, value: i64) -> conditions::Condition {
    conditions::Condition {
        id,
        name: "Comida alta".into(),
        metric: "category_pct".into(),
        category_id: Some(cat(conn, "Comida")),
        debt_id: None,
        op: ">".into(),
        value,
        action: "notify".into(),
        message: None,
        enabled: true,
    }
}

fn free(conn: &Connection) -> finanzas_core::Result<i64> {
    Ok(plan::month_plan(conn, month("2027-02"))?.free)
}

#[test]
fn a_proposal_changes_nothing_until_it_is_confirmed_and_undoes_everything() {
    let mut conn = imported();
    let afc = item(&conn, "Aporte a la AFC");
    let was = value(&conn, "Aporte a la AFC", month("2027-02")).unwrap();
    let alerts = conditions::list(&conn).unwrap();
    let ops = [
        PlanChange::SetValue { item_id: afc, value: was - 100 * K, from: month("2027-02"), only_month: false },
        PlanChange::SetRule { merchant: "Farmatodo".into(), category_id: Some(cat(&conn, "Selfcare")) },
        PlanChange::SetCondition { condition: food_alert(&conn, None, 90) },
        PlanChange::AddItem { name: "Parqueadero".into(), side: Side::Expense, parent_id: None, value: 50 * K, from: month("2027-02"), stable: false },
    ];
    let (proposal, before, after) = plan::propose(&mut conn, &ops, "mcp", free).unwrap();
    assert_eq!(after - before, 50 * K);
    assert_eq!((proposal.status.as_str(), free(&conn).unwrap()), ("proposed", before));
    assert!(classify::rules(&conn).unwrap().is_empty() && plan::changes(&conn).unwrap().is_empty());

    let done = plan::confirm(&mut conn, &proposal.id).unwrap();
    assert_eq!((done.status.as_str(), done.origin.as_str(), free(&conn).unwrap()), ("applied", "mcp", after));
    assert_eq!(classify::rules(&conn).unwrap()[0].category, "Selfcare");
    assert_eq!(conditions::list(&conn).unwrap().len(), alerts.len() + 1);
    assert!(plan::confirm(&mut conn, &proposal.id).is_err());

    plan::undo(&mut conn, &proposal.id).unwrap();
    assert_eq!(free(&conn).unwrap(), before);
    assert_eq!(conditions::list(&conn).unwrap(), alerts);
    assert!(classify::rules(&conn).unwrap().is_empty() && value(&conn, "Parqueadero", month("2027-02")).is_none());
}

#[test]
fn a_proposal_expires_when_its_value_changes_first() {
    let mut conn = imported();
    let food = item(&conn, "Comida");
    let op = PlanChange::SetValue { item_id: food, value: 900 * K, from: month("2027-02"), only_month: false };
    let (proposal, ..) = plan::propose(&mut conn, &[op], "mcp", free).unwrap();
    set(&mut conn, "Comida", 700 * K, month("2027-01"), false);
    assert!(plan::confirm(&mut conn, &proposal.id).unwrap_err().to_string().contains("caducó"));
    assert!(plan::confirm(&mut conn, &proposal.id).is_err());
    assert_eq!(value(&conn, "Comida", month("2027-02")), Some(700 * K));
}

#[test]
fn an_alert_or_rule_changed_later_is_not_overwritten_by_undo() {
    let mut conn = imported();
    let ops = [PlanChange::SetCondition { condition: food_alert(&conn, None, 90) }];
    let change = plan::apply(&mut conn, &ops, "mcp").unwrap();
    let id = conditions::list(&conn).unwrap().last().unwrap().id;
    let ops = [PlanChange::SetCondition { condition: food_alert(&conn, id, 70) }];
    let edit = plan::apply(&mut conn, &ops, "mcp").unwrap();
    assert!(edit.summary.contains("antes: Comida pasa de 90 %"), "{}", edit.summary);
    assert!(plan::undo(&mut conn, &change.id).is_err());
    plan::undo(&mut conn, &edit.id).unwrap();
    plan::undo(&mut conn, &change.id).unwrap();
}

#[test]
fn the_restricted_connection_only_writes_the_plan() {
    let dir = std::env::temp_dir().join(format!("finanzas-restringida-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("finanzas.sqlite");
    assert!(db::open_restricted(&path).is_err());
    {
        let mut conn = db::open(&path).unwrap();
        let p = import::preview(&conn, &fixtures()).unwrap();
        import::commit(&mut conn, &p).unwrap();
        spend(&conn, "2027-01-05", 10 * K, "Efectivo", Some("Comida"));
    }
    let mut conn = db::open_restricted(&path).unwrap();
    for sql in [
        "INSERT INTO transactions (date, kind, amount, account_id) VALUES ('2027-01-01', 'expense', 1, 1)",
        "UPDATE transactions SET amount = 1",
        "DELETE FROM transactions",
        "INSERT INTO debt_snapshots VALUES (1, '2027-01-01', 0, 'x')",
        "UPDATE debts SET rate_ea = 0",
        "UPDATE goal_installments SET paid = planned",
        "UPDATE goal_savings SET amount = 0",
        "DELETE FROM bill_payments",
        "UPDATE bills SET active = 0",
        "UPDATE settings SET value = ''",
        "UPDATE categories SET name = 'x'",
        "DROP TABLE changes",
        "CREATE TRIGGER t AFTER INSERT ON changes BEGIN DELETE FROM transactions; END",
        "PRAGMA writable_schema = ON",
        "ATTACH ':memory:' AS otra",
    ] {
        let e = conn.execute_batch(sql).unwrap_err().to_string();
        assert!(e.contains("not authorized"), "{sql}: {e}");
    }
    // Todo lo permitido, incluido borrar al deshacer un concepto con dinero ya apartado.
    let ops = [
        PlanChange::AddItem { name: "Parqueadero".into(), side: Side::Expense, parent_id: None, value: 50 * K, from: month("2027-02"), stable: false },
        PlanChange::SetRule { merchant: "Farmatodo".into(), category_id: Some(cat(&conn, "Selfcare")) },
        PlanChange::SetCondition { condition: food_alert(&conn, None, 90) },
    ];
    let (p, ..) = plan::propose(&mut conn, &ops, "mcp", free).unwrap();
    plan::confirm(&mut conn, &p.id).unwrap();
    let id = item(&conn, "Parqueadero");
    plan::assign(&mut db::open(&path).unwrap(), month("2027-02"), &[id], true).unwrap();
    plan::undo(&mut conn, &p.id).unwrap();
    drop(conn);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn paying_ahead_saves_months_and_interest() {
    let (months, interest) = debts::payoff_cost(10 * M, M, 0.2).unwrap();
    let (fewer, less) = debts::payoff_cost(8 * M, M, 0.2).unwrap();
    assert_eq!(Some(months), debts::months_left(10 * M, M, 0.2));
    assert!(fewer < months && less < interest);
    // Sin tasa no hay intereses, y una cuota que no los cubre no termina nunca.
    assert_eq!(debts::payoff_cost(10 * M, M, 0.0), Some((10, 0)));
    assert_eq!(debts::payoff_cost(100 * M, M, 0.3), None);
}

/// Un aviso de otro banco, `minutes` después de las 8.
fn bank(from: &str, date: &str, minutes: u32, subject: &str) -> Email {
    let at = day(date).and_hms_opt(8, minutes, 0).unwrap();
    Email { id: format!("{from}{date}{minutes}{subject}"), from: from.into(), subject: subject.into(), at, verified: true }
}
const PSE: &str = "serviciopse@achcolombia.com.co";
const RAPPI: &str = "noreply@rappicard.co";
const DAVI: &str = "banco_davivienda@davivienda.com";

fn pse(date: &str, minutes: u32, amount: &str, company: &str, cus: &str) -> (Email, String) {
    (
        bank(PSE, date, minutes, &format!("PSE - Transacción Aprobada ✅ CUS {cus}")),
        format!("¡Hola, Persona!\nValor: $ {amount}\nEmpresa: {company}\nDescripción: 152\nFecha de la transacción: 05/01/2027\nCUS: {cus}\nGracias"),
    )
}
fn rappi_buy(date: &str, minutes: u32, amount: &str, shop: &str) -> (Email, String) {
    (
        bank(RAPPI, date, minutes, "RappiCard - Resumen de transacción"),
        format!("¡Hola!\nRealizaste una compra con tu RappiCard.\nMonto\n{amount}\nMétodo de pago\n*0000\nNo. de autorización\n123456\nComercio\n{shop}\nFecha de la transacción\n2027-01-05 17:46:58"),
    )
}
fn davi(date: &str, product: &str, amount: &str, rest: &str) -> (Email, String) {
    let text = format!(
        "Apreciado(a): Le informamos que se ha registrado el siguiente movimiento de su {product} terminada en ****0000: Fecha: 2027/01/05 \
         Hora: 10:24:48 Valor Transacción: {amount} Clase de Movimiento: {rest} Atentamente, BANCO DAVIVIENDA S.A."
    );
    (bank(DAVI, date, 0, "DAVIVIENDA"), text)
}
fn read(conn: &mut Connection, (e, body): (Email, String)) -> Vec<String> {
    bills::from_email(conn, &e, &body).unwrap()
}
fn with_cards() -> Connection {
    let conn = with_calendar();
    for name in ["Rappi", "Davivienda", "Nu"] {
        let account = tx::save_account(&conn, None, name, "credit_card");
        account.unwrap();
        conn.execute("INSERT OR IGNORE INTO debts (account_id) SELECT id FROM accounts WHERE name = ?", [name]).unwrap();
    }
    bills::link(&conn).unwrap();
    conn
}
fn count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap()
}
fn balance(conn: &Connection, name: &str) -> i64 {
    debts::list(conn).unwrap().into_iter().find(|d| d.name == name).unwrap().balance
}

#[test]
fn three_notices_of_the_loan_are_one_payment_in_any_order() {
    let lulo = || {
        let e = bank("notificaciones@lulobank.com", "2027-01-02", 1, "Pago hecho");
        (e, "Pago hecho\nHiciste el pago de tu crédito No. 000 por $312,345.67.\nCUS 100000001\nMedio PSE\nFecha 2 de enero".to_string())
    };
    let nu = || (nu("n", "2027-01-02", "Pagaste en LULO BANK S A con Cuenta Nu"), "La cantidad de: $312.345,67".to_string());
    let pse = || pse("2027-01-02", 3, "312.345,67", "LULO BANK SA", "100000001");
    for order in [[0, 1, 2], [2, 1, 0], [1, 2, 0], [2, 0, 1]] {
        let mut conn = with_cards();
        // Las hojas de prueba no traen este crédito.
        conn.execute("UPDATE bills SET plan_item_id = (SELECT id FROM plan_items WHERE name = 'Luz') WHERE name = 'Crédito Lulo'", []).unwrap();
        conn.execute("UPDATE bills SET active = 0 WHERE name = 'Luz'", []).unwrap();
        let marked: Vec<String> = order.into_iter().flat_map(|n| read(&mut conn, [nu(), lulo(), pse()][n].clone())).collect();
        assert_eq!((marked, count(&conn)), (vec!["Crédito Lulo".to_string()], 1), "{order:?}");
        assert!(pending(&conn).is_empty());
    }
}

#[test]
fn a_card_receipt_says_which_card_was_paid() {
    let paid = |m| (bank(RAPPI, "2027-01-28", m, "Comprobante de pago"), "Recibimos el pago de tu tarjeta y lo estamos procesando.\nDestino de pago\n*0000\nMonto\n187.654,32\nCashback".to_string());
    let nu = |id: &str| (nu(id, "2027-01-28", "Pagaste en BANCO DAVIVIENDA SA con Cuenta Nu"), "La cantidad de: $187.654,32".to_string());
    let pse = |m, cus| pse("2027-01-28", m, "187.654,32", "BANCO DAVIVIENDA SA", cus);
    for card_first in [false, true] {
        let mut conn = with_cards();
        let mails = if card_first { [paid(1), nu("a"), pse(3, "1")] } else { [nu("a"), pse(3, "1"), paid(4)] };
        let marked: Vec<String> = mails.into_iter().flat_map(|m| read(&mut conn, m)).collect();
        assert_eq!((marked, count(&conn), pending(&conn).len()), (vec!["la tarjeta Rappi".to_string()], 1, 0));
        assert_eq!(balance(&conn, "Rappi"), -187_654_32);
        assert_eq!(summary::month(&conn, month("2027-01")).unwrap().spent, 0);
        assert_eq!(due(&conn, "TC Rappi", "2027-01", "2027-01-28").unwrap().status, "paid");
        // Otro pago igual el mismo día es otro pago.
        read(&mut conn, nu("b"));
        read(&mut conn, pse(9, "2"));
        read(&mut conn, paid(10));
        assert_eq!((count(&conn), balance(&conn, "Rappi")), (2, -2 * 187_654_32));
    }
    let mut conn = with_cards();
    // Lo que la persona ya puso en la tarjeta no se repite.
    read(&mut conn, nu("a"));
    let id = classify::pending(&conn).unwrap()[0].tx.id;
    let rappi = acc(&conn, "Rappi");
    classify::transfer(&mut conn, id, rappi).unwrap();
    read(&mut conn, paid(5));
    assert_eq!(count(&conn), 1);
    let online = "Pago exitoso Resumen de pago PSE-1 Concepto: Cartera Tarjeta Credito Pesos Valor total: $ 54,321.00 COP Fecha y hora";
    assert_eq!(read(&mut conn, (bank("pagosenlinea@davivienda.com", "2027-01-02", 0, "Pago exitoso"), online.into())), ["la tarjeta Davivienda"]);
    let body = "Recibimos el pago que hiciste de tu Tarjeta de crédito Nu. Tu pago fue de $143.210,98 Costo de transacción $0";
    assert_eq!(read(&mut conn, (bank("nu@nu.com.co", "2027-01-05", 0, "¡Ya entró tu pago!"), body.into())), ["la tarjeta Nu"]);
    assert_eq!((balance(&conn, "Davivienda"), balance(&conn, "Nu")), (-54_321_00, -143_210_98));
}

#[test]
fn card_purchases_wait_to_be_classified_and_raise_the_debt() {
    let mut conn = with_cards();
    read(&mut conn, rappi_buy("2027-01-05", 0, "$381.700", "JUGUETES SAS"));
    read(&mut conn, davi("2027-01-05", "Tarjeta Crédito", "331,700", "Compra . Respuesta: Aprobado(a) Lugar de Transacción: RAPYD*TIENDA"));
    assert_eq!(pending(&conn), [("RAPYD*TIENDA".to_string(), 331_700_00), ("JUGUETES SAS".to_string(), 381_700_00)]);
    assert_eq!((balance(&conn, "Rappi"), balance(&conn, "Davivienda")), (381_700_00, 331_700_00));
    let advance = "Te compartimos los detalles del avance\nMonto Solicitado\n$1.400.000,00\nFecha y hora\n2027-01-09\nTotal a pagar\n$1.520.597,40";
    read(&mut conn, (bank(RAPPI, "2027-01-09", 0, "¡Tu Avance Digital está listo!"), advance.into()));
    assert_eq!((pending(&conn).len(), balance(&conn, "Rappi")), (2, 1_781_700_00));
    let sent = "¡Tu transferencia fue enviada con éxito!\nMonto transferido\n$1.400.000,00\nBanco\nBanco Uno\nCosto de la transacción\nGratis";
    read(&mut conn, (bank("noreply@rappipay.co", "2027-01-09", 0, "¡Listo! Tu dinero está en camino"), sent.into()));
    assert!(pending(&conn).contains(&("Transferencia desde RappiCuenta a Banco Uno".to_string(), 1_400_000_00)));
}

#[test]
fn rejections_income_and_ads_are_not_payments() {
    let mut conn = with_cards();
    let mut no = |mail: (Email, String)| assert!(read(&mut conn, mail).is_empty());
    let (mut e, body) = pse("2027-01-05", 0, "187.654,32", "BANCO DAVIVIENDA SA", "7");
    e.subject = "PSE - Transacción Rechazada ❌ CUS 7".into();
    no((e, body));
    no(davi("2027-01-05", "Tarjeta Crédito", "47,400", "Compra . Respuesta: Declinada(o) Tarjeta Reexpedida Lugar de Transacción: CLINICA"));
    no(davi("2027-01-06", "Cta de Ahorros", "$2,000,000", "Abono Transferencia ACH, Lugar de Transacción: 0000"));
    no((bank("noreply@rappipay.co", "2027-01-05", 0, "Tu dinero ya está disponible."), "¡Recibiste una transferencia! Monto recibido $20.000".into()));
    no((bank("notificaciones@lulobank.com", "2027-01-05", 0, "¡Tarjeta de crédito pre-aprobado, recíbelo ya!"), "Hasta por $10200000 en todas tus compras".into()));
    no((bank("notificaciones@lulobank.com", "2027-01-05", 1, "Pago rechazado"), "No fue posible realizar el pago por $312,450.75".into()));
    assert_eq!((count(&conn), bills::unread(&conn).unwrap().len()), (0, 0));

    // Parece un movimiento y ninguna plantilla lo lee, o no trae la firma del banco: se muestra.
    read(&mut conn, (bank(RAPPI, "2027-01-05", 5, "Tu retiro"), "Realizaste un retiro por $50.000".into()));
    let fake = Email { verified: false, ..bank(PSE, "2027-01-06", 0, "PSE - Transacción Aprobada") };
    bills::doubt(&conn, &fake).unwrap();
    assert!(read(&mut conn, (fake, "Valor: $ 10.000,00".into())).is_empty());
    let left = bills::unread(&conn).unwrap();
    assert_eq!((count(&conn), left.len()), (0, 2));
    assert!(left[0].problem.starts_with("Sin la firma del banco"), "{left:?}");
    bills::dismiss(&conn, &left[0].id).unwrap();
    assert_eq!(bills::unread(&conn).unwrap().len(), 1);
}

#[test]
fn an_invoice_and_its_card_charge_are_one_expense() {
    // La factura en dólares no trae el valor exacto que cobra la tarjeta.
    let invoice = |date| {
        let e = Email { from: "no_reply@email.apple.com".into(), ..nu("apple", date, "Your receipt from Apple") };
        (e, "Apple Music Individual $100.000,00".to_string())
    };
    for charge_first in [true, false] {
        let mut conn = with_cards();
        conn.execute("UPDATE bills SET plan_item_id = (SELECT id FROM plan_items WHERE name = 'Luz') WHERE name = 'Apple Music'", []).unwrap();
        conn.execute("UPDATE bills SET active = 0 WHERE name = 'Luz'", []).unwrap();
        let charge = rappi_buy("2027-01-05", 0, "$101.500", "APPLE.COM/BILL");
        let mails = if charge_first { [charge, invoice("2027-01-06")] } else { [invoice("2027-01-06"), charge] };
        let marked: Vec<String> = mails.into_iter().flat_map(|m| read(&mut conn, m)).collect();
        assert_eq!((marked, count(&conn), pending(&conn).len()), (vec!["Apple Music".to_string()], 1, 0), "{charge_first}");
        assert_eq!(balance(&conn, "Rappi"), 101_500_00);
        assert_eq!(due(&conn, "Apple Music", "2027-01", "2027-01-06").unwrap().paid_amount, Some(101_500_00));
    }
}

const PAYSLIP: &str = "DEDUCCIONES\nEMPRESA SAS\nNit 900000000\n\nNETO A PAGAR $ 3.500.000,00Elaborado e Impreso\nPERSONA\n1.000.000.000\n\
    30/12/20261/12/2026\n4.200.000,00\nDesprendible de nómina\n Total Ingresos Total Deducciones$ 4.300.000,00 -$ 800.000,00\n\
    SUELDO 15,00 $ 2.100.000,00 APORTE SALUD 1.00 $ 160.000,00\nINCAPACIDAD EPS 66.67% $ 2.200.000,00 APORTE PENSION 1.00 $ 160.000,00\n\
    APORTE AFC 1.00 $ 400.000,00\nFONDO $ 80.000,00";
fn payslip_mail(id: &str, date: &str, what: &str) -> Email {
    Email { from: "noreply@transaccionesco.siigo.net".into(), ..nu(id, date, &format!("DESPRENDIBLE {what} de PERSONA, enviado por: EMPRESA")) }
}

#[test]
fn a_payslip_pays_the_next_month_and_replaces_the_estimate() {
    let mut conn = imported();
    let jan = month("2027-01");
    assert!(summary::month(&conn, jan).unwrap().income_estimated);
    let december = payslip_mail("p", "2026-12-24", "DE NOMINA DICIEMBRE 2026");
    assert!(!bills::wants(&conn, &payslip_mail("o", "2026-12-18", "DE NOMINA NOVIEMBRE 2026")).unwrap(), "esa pagó diciembre");
    assert!(!bills::wants(&conn, &payslip_mail("q", "2026-12-18", "PRIMA DE SERVICIOS DICIEMBRE 2026")).unwrap());
    assert_eq!(bills::from_email(&mut conn, &december, PAYSLIP).unwrap(), ["la nómina de diciembre"]);
    let s = summary::month(&conn, jan).unwrap();
    assert_eq!((s.income, s.income_estimated), (3_500_000_00, false));
    let v = payslip::for_month(&conn, jan).unwrap().unwrap();
    assert_eq!((v.net, v.base, v.earnings.len(), v.deductions.len()), (3_500_000_00, 4_200_000_00, 2, 4));
    assert_eq!(v.earnings[0].concept, "INCAPACIDAD EPS 66.67%");
    assert_eq!(v.outdated.unwrap().value, 4_000_000_00);

    // Un desprendible corregido reemplaza al anterior.
    let fixed = PAYSLIP.replace("FONDO $ 80.000,00", "FONDO $ 90.000,00").replace("800.000,00", "810.000,00").replace("3.500.000,00", "3.490.000,00");
    bills::from_email(&mut conn, &payslip_mail("r", "2026-12-28", "DE NOMINA DICIEMBRE 2026"), &fixed).unwrap();
    assert_eq!((summary::month(&conn, jan).unwrap().income, count(&conn)), (3_490_000_00, 1));
    // Si las cuentas no cuadran no se registra.
    bills::from_email(&mut conn, &payslip_mail("s", "2027-01-29", "DE NOMINA ENERO 2027"), &PAYSLIP.replace("2.100.000", "2.100.001")).unwrap();
    assert_eq!((count(&conn), bills::unread(&conn).unwrap().len()), (1, 1));

    // El aporte de enero estaba planeado y sin guardar.
    let saved = |conn: &Connection| home(conn).saved;
    let before = saved(&conn);
    conn.execute("UPDATE goal_savings SET saved = 0 WHERE label = 'AFC enero'", []).unwrap();
    bills::from_email(&mut conn, &payslip_mail("t", "2027-01-29", "DE NOMINA ENERO 2027"), PAYSLIP).unwrap();
    assert_eq!(saved(&conn), before);
}

/// Un concepto del presupuesto que las hojas de prueba no traen.
fn planned(conn: &Connection, name: &str, value: i64) {
    conn.execute("INSERT INTO categories (parent_id, name, kind, fixed) SELECT id, ?, 'expense', 1 FROM categories WHERE name = 'Suscripciones'", [name])
        .unwrap();
    conn.execute("INSERT INTO plan_items (name, side, category_id) VALUES (?1, 'expense', ?2)", (name, conn.last_insert_rowid())).unwrap();
    conn.execute("INSERT INTO plan_values (item_id, valid_from, value) VALUES (?, '2026-12-01', ?)", [conn.last_insert_rowid(), value]).unwrap();
    bills::link(conn).unwrap();
}

fn shop_invoice(id: &str, date: &str, value: &str) -> (Email, String) {
    let e = Email { from: "facturactscolombia@cen.biz".into(), ..nu(id, date, "830067394;MercadoLibre Colombia Ltda;1;01;MercadoLibre Colombia Ltda") };
    (e, format!("RESUMEN DEL DOCUMENTO\nEMISOR\nMercadoLibre Colombia Ltda\nFECHA DE EMISIÓN\n{date}\nVALOR\n$  {value}\nINFORMACIÓN ADICIONAL"))
}

#[test]
fn the_shop_invoice_with_the_usual_value_is_the_streaming_payment() {
    for date in ["2027-01-21", "2027-01-24", "2027-01-27"] {
        let mut conn = with_cards();
        planned(&conn, "Mercadolibre (Max)", 19_900_00);
        assert!(read(&mut conn, shop_invoice("otra", date, "89900.00")).is_empty(), "otra compra");
        assert!(read(&mut conn, shop_invoice("lejos", "2027-01-10", "19900.00")).is_empty(), "lejos del 24");
        assert_eq!(read(&mut conn, shop_invoice("max", date, "19900.00")), ["HBO Max"], "{date}");
        assert!(read(&mut conn, shop_invoice("igual", date, "19900.00")).is_empty(), "una vez al mes");
        let paid = due(&conn, "HBO Max", "2027-01", date).unwrap();
        assert_eq!((paid.status, paid.paid_amount, count(&conn)), ("paid", Some(19_900_00), 1));
    }
    let charge = || rappi_buy("2027-01-23", 0, "$19.900", "Mercado Pago MAX");
    for mails in [[charge(), shop_invoice("max", "2027-01-24", "19900.00")], [shop_invoice("max", "2027-01-24", "19900.00"), charge()]] {
        let mut conn = with_cards();
        planned(&conn, "Mercadolibre (Max)", 19_900_00);
        for m in mails {
            read(&mut conn, m);
        }
        assert_eq!((count(&conn), pending(&conn).len(), balance(&conn, "Rappi")), (1, 0, 19_900_00));
    }
    // Otra compra parecida en el mismo sitio sigue siendo otra compra.
    let mut conn = with_cards();
    planned(&conn, "Mercadolibre (Max)", 19_900_00);
    read(&mut conn, shop_invoice("max", "2027-01-24", "19900.00"));
    read(&mut conn, rappi_buy("2027-01-24", 0, "$25.000", "MAXIMARKET"));
    assert_eq!((count(&conn), pending(&conn).len()), (2, 1));
}

#[test]
fn a_receipt_in_dollars_waits_for_the_rate_of_its_day() {
    let mut conn = with_cards();
    planned(&conn, "Claude", 80_000_00);
    let e = Email { from: "invoice+statements@mail.anthropic.com".into(), ..nu("c", "2027-01-04", "Your receipt from Anthropic, PBC #1234") };
    let body = "Receipt from Anthropic, PBC\n$23.80\nPaid January 4, 2027\nClaude Pro\nQty 1\n$20.00\nTax\n$3.80\nAmount paid\n$23.80";
    assert_eq!(bills::needs_rate(&conn, &e, body).unwrap(), Some(day("2027-01-04")));
    assert_eq!(bills::needs_rate(&conn, &e, "Credit purchase $5.00").unwrap(), None);
    bills::set_rate(&conn, day("2027-01-03"), 5_000_00).unwrap();
    assert!(bills::from_email(&mut conn, &e, body).unwrap().is_empty());
    assert_eq!((count(&conn), bills::unread(&conn).unwrap().len()), (0, 0));

    bills::set_rate(&conn, day("2027-01-04"), 3_897_45).unwrap();
    assert_eq!(bills::needs_rate(&conn, &e, body).unwrap(), None);
    assert_eq!(bills::from_email(&mut conn, &e, body).unwrap(), ["Claude Pro"]);
    // 23,80 × 3.897,45 = 92.759,31
    assert_eq!(due(&conn, "Claude Pro", "2027-01", "2027-01-04").unwrap().paid_amount, Some(92_759_31));
    let note: String = conn.query_row("SELECT note FROM transactions", [], |r| r.get(0)).unwrap();
    assert_eq!(note, "US$23,80 a la TRM de $3.897");
    assert!(bills::from_email(&mut conn, &e, body).unwrap().is_empty());
    assert_eq!(count(&conn), 1);
}

#[test]
fn a_calendar_receipt_without_a_signature_is_shown() {
    let conn = with_calendar();
    for (id, date) in [("a", "2026-12-24"), ("b", "2027-01-27")] {
        bills::doubt(&conn, &Email { verified: false, ..shop_invoice(id, date, "").0 }).unwrap();
    }
    let left = bills::unread(&conn).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].problem.starts_with("Sin la firma del remitente"), "{left:?}");
}

#[test]
fn subscriptions_go_to_the_card_and_are_not_set_aside() {
    let mut conn = with_calendar();
    planned(&conn, "Claude", 70 * K);
    tx::save_account(&conn, None, "Nu", "credit_card").unwrap();
    bills::link(&conn).unwrap();
    let jan = month("2027-01");
    // Una suscripción nueva, todavía sin pago en el calendario.
    let parent = conn.query_row("SELECT c.parent_id FROM plan_items i JOIN categories c ON c.id = i.category_id WHERE i.name = 'Claude'", [], |r| r.get(0)).unwrap();
    let new = PlanChange::AddItem { name: "Revista".into(), side: Side::Expense, parent_id: parent, value: 20 * K, from: jan, stable: true };
    plan::apply(&mut conn, &[new], "app").unwrap();
    let line = |conn: &Connection, name: &str| plan::month_plan(conn, jan).unwrap().lines.into_iter().find(|l| l.name == name).unwrap();
    for name in ["Claude", "Revista"] {
        assert_eq!(line(&conn, name).card.as_deref(), Some("Nu"), "{name}");
    }
    assert_eq!(line(&conn, "Arriendo").card, None);
    let ids = [item(&conn, "Claude"), item(&conn, "Arriendo")];
    plan::assign(&mut conn, jan, &ids, true).unwrap();
    assert!(line(&conn, "Claude").assigned.is_none() && line(&conn, "Arriendo").assigned.is_some());

    let bill = bills::list(&conn).unwrap().into_iter().find(|b| b.name == "Claude Pro").unwrap();
    bills::pay(&mut conn, bill.id, jan, "2027-01-04", Some(70 * K), None).unwrap();
    assert_eq!((balance(&conn, "Nu"), summary::month(&conn, jan).unwrap().spent), (70 * K, 70 * K));
}

#[test]
fn the_calendar_follows_the_account_balance() {
    let mut conn = imported();
    let (nu, savings) = (acc(&conn, "Banco Dos"), acc(&conn, "Cuenta de ahorros"));
    let look = |conn: &Connection, m: &str| calendar::month(conn, month(m), day("2027-02-03")).unwrap();
    assert!(look(&conn, "2027-01").days.iter().all(|d| d.balance.is_none()));

    confirm(&mut conn, "2027-01-10", &[("Fuera de cajitas", M)], "2027-02-03").unwrap();
    spend(&conn, "2027-01-05", 100 * K, "Cuenta de ahorros", Some("Comida"));
    spend(&conn, "2027-01-12", 300 * K, "Banco Dos", Some("Compras"));
    spend(&conn, "2027-01-12", 50 * K, "Cuenta de ahorros", Some("Comida"));
    let pay = TxInput {
        date: "2027-01-28".into(), kind: "transfer".into(), amount: 300 * K, account_id: savings, counter_account_id: Some(nu),
        category_id: None, merchant: None, note: None,
    };
    tx::add(&conn, &pay).unwrap();
    let jan = look(&conn, "2027-01");
    let on = |n: usize| (jan.days[n - 1].spent, jan.days[n - 1].balance);
    assert_eq!(jan.opening, Some(M + 100 * K), "hacia atrás se devuelve lo que salió");
    assert_eq!((on(4), on(5)), ((0, Some(M + 100 * K)), (100 * K, Some(M))));
    // La compra con tarjeta se ve, pero el saldo baja cuando se paga la tarjeta.
    assert_eq!((on(12), on(28)), ((350 * K, Some(M - 50 * K)), (0, Some(M - 350 * K))));
    assert_eq!(jan.movements.len(), 4);

    let feb = look(&conn, "2027-02");
    assert_eq!((feb.days[2].balance, feb.days[3].balance), (Some(M - 350 * K), None));
    confirm(&mut conn, "2027-02-02", &[("Fuera de cajitas", M - 400 * K)], "2027-02-03").unwrap();
    assert_eq!((look(&conn, "2027-02").days[1].adjustment, look(&conn, "2027-01").days[30].balance), (-50 * K, Some(M - 350 * K)));
    assert!(confirm(&mut conn, "2027-02-04", &[("Fuera de cajitas", M)], "2027-02-03").is_err());
    assert_eq!(look(&conn, "2026-12").days[29].balance, None);
}

#[test]
fn each_month_keeps_its_last_picture_of_debts_and_savings() {
    let conn = with_calendar();
    let (dec, jan) = (month("2026-12"), month("2027-01"));
    wealth::record(&conn, dec).unwrap();
    let first = wealth::history(&conn).unwrap();
    assert!(first.len() == 1 && first[0].debt > 0 && first[0].paid > 0);
    spend(&conn, &today().succ_opt().unwrap().to_string(), 30 * K, "Banco Dos", Some("Compras"));
    wealth::record(&conn, jan).unwrap();
    let now = wealth::history(&conn).unwrap();
    assert_eq!((now[0].clone(), now[1].debt), (first[0].clone(), first[0].debt + 30 * K));
}

/// Las cajitas que no se nombran quedan en cero.
fn confirm(conn: &mut Connection, date: &str, real: &[(&str, i64)], today: &str) -> finanzas_core::Result<()> {
    let all: Vec<Real> = boxes::savings(conn, day(date))?
        .boxes
        .iter()
        .map(|b| Real { id: b.id, balance: real.iter().find(|(n, _)| *n == b.name).map_or(0, |(_, v)| *v) })
        .collect();
    boxes::confirm(conn, date, &all, day(today))
}
fn in_box(conn: &Connection, date: &str, name: &str) -> boxes::BoxState {
    boxes::savings(conn, day(date)).unwrap().boxes.into_iter().find(|b| b.name == name).unwrap()
}
fn new_box(conn: &mut Connection, name: &str, rate_ea: Option<f64>, items: &[&str]) {
    let items = items.iter().map(|i| item(conn, i)).collect();
    boxes::save(conn, &BoxInput { id: None, name: name.into(), rate_ea, items, all: false }, day("2026-12-24")).unwrap();
}

#[test]
fn each_box_is_followed_and_compared_with_the_real_balance() {
    let mut conn = imported();
    new_box(&mut conn, "Mercado", Some(0.09), &["Comida"]);
    let id = in_box(&conn, "2026-12-31", "Mercado").id;
    assert!(boxes::save(&mut conn, &BoxInput { id: None, name: "mercado".into(), rate_ea: None, items: vec![], all: false }, day("2026-12-24")).is_err());
    confirm(&mut conn, "2026-12-31", &[("Mercado", M), ("Fuera de cajitas", 2 * M)], "2026-12-31").unwrap();
    assert!(boxes::confirm(&mut conn, "2026-12-31", &[Real { id, balance: M }], day("2026-12-31")).is_err(), "faltan cajitas");
    let s = boxes::savings(&conn, day("2026-12-31")).unwrap();
    assert_eq!((s.balance, s.checks.len(), s.boxes[0].expected), (Some(3 * M), 0, None));

    // Un año al 9 % efectivo rinde el 9 %.
    let year = in_box(&conn, "2027-12-31", "Mercado").yields;
    assert!((year - 90 * K).abs() < 400, "{year}");
    assert_eq!(in_box(&conn, "2027-12-31", "Fuera de cajitas").yields, 0);

    spend(&conn, "2027-01-03", 200 * K, "Cuenta de ahorros", Some("Comida"));
    spend(&conn, "2027-01-03", 70 * K, "Cuenta de ahorros", None);
    spend(&conn, "2027-01-03", 90 * K, "Banco Dos", Some("Comida"));
    conn.execute("INSERT INTO plan_assignments (item_id, month, amount, date) VALUES (?, '2027-02', ?, '2027-01-04')", (item(&conn, "Comida"), 500 * K)).unwrap();
    let (food, rest) = (in_box(&conn, "2027-01-05", "Mercado"), in_box(&conn, "2027-01-05", "Fuera de cajitas"));
    assert_eq!((food.assigned, food.spent, rest.assigned, rest.spent), (500 * K, 200 * K, -500 * K, 70 * K));
    assert_eq!(food.balance, Some(M + 300 * K + food.yields));
    let total = boxes::savings(&conn, day("2027-01-05")).unwrap().balance;
    let cal = calendar::month(&conn, month("2027-01"), day("2027-01-05")).unwrap();
    assert_eq!((cal.days[4].balance, cal.opening), (total, Some(3 * M)));
    assert_eq!(cal.days[2].yields, food_yield(&conn, "2027-01-03") - food_yield(&conn, "2027-01-02"));

    confirm(&mut conn, "2027-01-05", &[("Mercado", M), ("Fuera de cajitas", rest.balance.unwrap())], "2027-01-05").unwrap();
    let s = boxes::savings(&conn, day("2027-01-05")).unwrap();
    let check = &s.checks[0];
    assert_eq!((check.real - check.expected, s.checks.len()), (-300 * K - food.yields, 1));
    assert_eq!(calendar::month(&conn, month("2027-01"), day("2027-01-05")).unwrap().days[4].adjustment, check.real - check.expected);

    // Una tasa nueva vale desde ese día para todas, sin tocar la plata que está fuera.
    let items = vec![item(&conn, "Comida")];
    boxes::save(&mut conn, &BoxInput { id: Some(id), name: "Mercado".into(), rate_ea: Some(0.08), items, all: true }, day("2027-01-05")).unwrap();
    let rate = |d: &str, name: &str| in_box(&conn, d, name).rate_ea;
    assert_eq!((rate("2027-01-04", "Ahorro"), rate("2027-01-05", "Ahorro"), rate("2027-01-05", "Fuera de cajitas")), (Some(0.09), Some(0.08), None));

    // Una cajita nueva no cambia el total, ni borrarla.
    new_box(&mut conn, "Viajes", None, &["Luz"]);
    assert_eq!(boxes::savings(&conn, day("2027-01-05")).unwrap().checks[0].expected, check.expected);
    boxes::delete(&mut conn, id).unwrap();
    let s = boxes::savings(&conn, day("2027-01-05")).unwrap();
    assert_eq!((s.balance, s.boxes.iter().any(|b| b.id == id)), (Some(check.real), false));
    let main = s.boxes.iter().find(|b| b.main).unwrap().id;
    assert!(boxes::delete(&mut conn, main).is_err());
}
fn food_yield(conn: &Connection, date: &str) -> i64 {
    in_box(conn, date, "Mercado").yields
}

#[test]
fn a_cdt_is_apart_until_it_matures_into_its_box() {
    let mut conn = imported();
    let ahorro = in_box(&conn, "2026-12-24", "Ahorro").id;
    let cdt = goal::Saving {
        id: None, goal_id: Some(home(&conn).id), label: "Prima".into(), source: "cdt".into(), amount: M, saved: true, available_from: Some("2027-02-08".into()),
        rate_ea: Some(0.09), opened_on: Some("2026-12-10".into()), box_id: Some(ahorro),
    };
    goal::save_saving(&conn, &cdt).unwrap();
    let find = |conn: &Connection, date: &str| boxes::savings(conn, day(date)).unwrap().cdts.into_iter().find(|c| c.saving.label == "Prima").unwrap();
    // Catorce días de rendimiento: 3.311 menos 132,44 de retención.
    let now = find(&conn, "2026-12-24");
    assert_eq!((now.earned, now.matured), (Some(3_178_56), false));
    let end = now.at_maturity.unwrap();
    confirm(&mut conn, "2026-12-31", &[("Fuera de cajitas", M)], "2026-12-31").unwrap();
    let total = |d: &str| boxes::savings(&conn, day(d)).unwrap().balance.unwrap();
    assert_eq!((total("2027-02-07"), total("2027-02-08")), (M, 2 * M + end));
    assert_eq!(calendar::month(&conn, month("2027-02"), day("2027-02-20")).unwrap().days[7].cdt, M + end);
    assert!(find(&conn, "2027-02-08").matured);

    // Un plazo en meses completos, menos la retención: 162.679,26 y 244.224.
    for (rate, from, to, net) in [(0.11, "2025-11-10", "2027-05-10", 162_679_26_i64), (0.12, "2025-11-05", "2027-11-05", 244_224_00)] {
        let long = goal::Saving {
            label: to.into(), amount: M, rate_ea: Some(rate), opened_on: Some(from.into()), available_from: Some(to.into()), box_id: None, ..cdt.clone()
        };
        goal::save_saving(&conn, &long).unwrap();
        let got = boxes::savings(&conn, day("2026-12-24")).unwrap().cdts.into_iter().find(|c| c.saving.label == to).unwrap();
        assert!((got.at_maturity.unwrap() - net).abs() < 100, "{:?}", got.at_maturity);
    }

    // Sin vencimiento no cuenta para las cuotas, y volver a importar las hojas no borra lo que no traen.
    let available = |conn: &Connection| home(conn).upcoming[1].available;
    let before = available(&conn);
    let id = find(&conn, "2027-01-01").saving.id;
    goal::save_saving(&conn, &goal::Saving { id, available_from: None, ..cdt.clone() }).unwrap();
    assert_eq!((available(&conn), home(&conn).locked_after_closing), (before - M, 2 * M));
    let sheet = import::preview(&conn, &fixtures()).unwrap().goal.unwrap().savings.into_iter().find(|s| s.source != "cdt").unwrap();
    goal::delete_saving(&conn, id.unwrap()).unwrap();
    let id = home(&conn).savings.into_iter().find(|s| s.label == sheet.label).unwrap().id;
    goal::save_saving(&conn, &goal::Saving { id, label: sheet.label.clone(), ..cdt }).unwrap();
    let mut p = import::preview(&conn, &fixtures()).unwrap();
    p.include_goal = true;
    import::commit(&mut conn, &p).unwrap();
    let kept = boxes::savings(&conn, day("2027-01-01")).unwrap().cdts.into_iter().find(|c| c.saving.label == sheet.label).unwrap().saving;
    assert_eq!((kept.rate_ea, kept.available_from.as_deref(), kept.box_id), (Some(0.09), Some("2027-02-08"), Some(ahorro)));
}

#[test]
fn the_insurance_in_a_loan_payment_does_not_lower_the_debt() {
    let conn = imported();
    let debt = |conn: &Connection| debts::list(conn).unwrap().into_iter().find(|d| d.name == "Banco Uno").unwrap();
    let before = debt(&conn);
    let edit = |charges| debts::DebtEdit { id: before.id, balance: None, credit_limit: None, rate_ea: Some(0.2), due_day: None, charges, installment: None };
    debts::update(&conn, &edit(Some(30 * K))).unwrap();
    debts::update(&conn, &edit(None)).unwrap();
    let with = debt(&conn);
    assert_eq!((with.charges, with.months_left), (30 * K, debts::months_left(before.balance, 220 * K, 0.2)));
    let category = with.category_id.unwrap();
    conn.execute("INSERT INTO transactions (date, kind, amount, account_id, category_id, status) VALUES ('2099-01-02', 'expense', ?, ?, ?, 'confirmed')",
        (250 * K, acc(&conn, "Cuenta de ahorros"), category)).unwrap();
    assert_eq!(debt(&conn).balance, with.balance + with.month_interest.unwrap() - 220 * K);
}

fn project(name: &str, saves: bool, fee: bool) -> goal::ProjectInput {
    goal::ProjectInput { id: None, name: name.into(), kind: "other".into(), total: 0, closing_date: None, saves, fee, debt_id: None, new_loan: None }
}
fn saving(goal_id: Option<i64>, label: &str, amount: i64) -> goal::Saving {
    goal::Saving {
        id: None, goal_id, label: label.into(), source: "other".into(), amount, saved: true, available_from: None, rate_ea: None, opened_on: None, box_id: None,
    }
}
fn loan(name: &str) -> debts::NewDebt {
    debts::NewDebt {
        name: name.into(), r#type: "loan".into(), balance: 10 * M, credit_limit: None, rate_ea: Some(0.2), installment: Some(M), charges: 0, due_day: Some(12),
    }
}

#[test]
fn a_new_database_brings_nobody_elses_data() {
    let conn = db::open_in_memory().unwrap();
    assert!(goal::list(&conn).unwrap().is_empty() && bills::list(&conn).unwrap().is_empty() && debts::list(&conn).unwrap().is_empty());
    assert_eq!(bills::start_month(&conn).unwrap(), Month::current());
    assert_eq!(boxes::savings(&conn, today()).unwrap().boxes.len(), 1);
    assert!(!summary::month(&conn, Month::current()).unwrap().categories.iter().any(|c| c.kind == "goal"));
}

#[test]
fn a_database_from_a_lost_version_is_not_touched() {
    let path = std::env::temp_dir().join(format!("finanzas-vieja-{}.sqlite", std::process::id()));
    let old = Connection::open(&path).unwrap();
    old.pragma_update(None, "user_version", 5).unwrap();
    assert!(db::open(&path).is_err());
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 5);
    drop(old);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}

#[test]
fn each_project_keeps_its_own_savings_and_payments() {
    let mut conn = imported();
    let before = home(&conn);
    let trip = goal::save(&mut conn, &goal::ProjectInput { total: 5 * M, ..project("Viaje", true, false) }).unwrap();
    let car = goal::save(&mut conn, &goal::ProjectInput { total: 40 * M, ..project("Carro", true, true) }).unwrap();
    assert!(goal::save(&mut conn, &project("viaje", true, false)).is_err(), "nombre repetido");
    assert!(goal::save(&mut conn, &project("Nada", false, false)).is_err());
    goal::save_saving(&conn, &saving(Some(trip), "Vuelos", 2 * M)).unwrap();
    let first = today().succ_opt().unwrap();
    goal::add_series(&mut conn, car, &goal::Series { amount: M, count: 3, first_date: first.to_string(), budget: true }).unwrap();
    spend(&conn, &today().to_string(), M + 200 * K, "Cuenta de ahorros", Some("Cuota carro"));

    let all = goal::list(&conn).unwrap();
    assert_eq!((all[0].paid, all[0].saved, all[0].planned_left), (before.paid, before.saved, before.planned_left), "el otro no cambia");
    assert_eq!((all[1].saved, all[1].target, all[1].planned_left, all[1].pct), (2 * M, 5 * M, 3 * M, 40.0));
    let paid: Vec<_> = all[2].installments.iter().map(|i| (i.label.as_str(), i.paid, i.paid_before)).collect();
    assert_eq!(paid, [("Cuota 1", M, 0), ("Cuota 2", 200 * K, 0), ("Cuota 3", 0, 0)]);
    assert_eq!((all[2].target, all[2].loan_projected), (3 * M, 37 * M));
    assert_eq!(value(&conn, "Cuota carro", Month::of(first)), Some(M));
    let last = Month::of(first).plus(2);
    assert_eq!((value(&conn, "Cuota carro", last), value(&conn, "Cuota carro", last.plus(1))), (Some(M), None));
    let dues = bills::agenda(&conn, Month::of(first).plus(1), Month::of(first).plus(1), today()).unwrap();
    let due = dues.iter().find(|d| d.group == "Carro").unwrap();
    assert_eq!((due.bill_id, due.category_id), (None, all[2].category_id));

    // Borrar el proyecto conserva lo ahorrado y lo gastado.
    let spent = count(&conn);
    goal::delete(&mut conn, trip).unwrap();
    goal::delete(&mut conn, car).unwrap();
    assert_eq!((goal::list(&conn).unwrap().len(), count(&conn)), (1, spent));
    let loose = goal::savings(&conn).unwrap().into_iter().find(|s| s.label == "Vuelos").unwrap();
    assert_eq!((loose.goal_id, loose.amount), (None, 2 * M));
}

#[test]
fn a_project_already_on_credit_shares_its_debt() {
    let mut conn = db::open_in_memory().unwrap();
    let id = goal::save(&mut conn, &goal::ProjectInput { new_loan: Some(loan("Crédito moto")), ..project("Moto", false, false) }).unwrap();
    let debt = debts::list(&conn).unwrap().remove(0);
    let p = goal::list(&conn).unwrap().remove(0);
    assert_eq!((p.id, p.debt_id, p.target), (id, Some(debt.id), 0));
    assert_eq!((debt.balance, debt.installment, debt.months_left), (10 * M, Some(M), debts::months_left(10 * M, M, 0.2)));
    let bill = bills::list(&conn).unwrap().remove(0);
    assert_eq!((bill.debt_id, bill.due_day, bill.plan_item_id), (Some(debt.id), 12, debt.item_id));
    assert!(bill.due_in(bill.first_month).unwrap() >= today(), "no nace vencido");
    assert!(debts::create(&mut conn, &debts::NewDebt { balance: 0, ..loan("Otro") }).is_err());
    assert_eq!(debts::list(&conn).unwrap().len(), 1, "un crédito inválido no deja su cuenta");
    goal::delete(&mut conn, id).unwrap();
    assert_eq!(debts::list(&conn).unwrap().len(), 1);
}

#[test]
fn deleting_a_loan_keeps_what_was_paid_and_frees_its_name() {
    let mut conn = db::open_in_memory().unwrap();
    let project = goal::save(&mut conn, &goal::ProjectInput { new_loan: Some(loan("Crédito moto")), ..project("Moto", true, false) }).unwrap();
    let debt = debts::list(&conn).unwrap().remove(0);
    let now = Month::current();
    let category = Some("Crédito moto");
    conn.execute("INSERT INTO conditions (name, metric, debt_id, op, value, action) VALUES ('Moto', 'debt_balance', ?, '>', 1, 'notify')", [debt.id]).unwrap();
    set(&mut conn, "Crédito moto", M, now.plus(-2), false);
    let old = spend(&conn, &now.plus(-1).day(5).to_string(), M, "Cuenta de ahorros", category);

    debts::delete(&mut conn, debt.id).unwrap();
    assert!(debts::list(&conn).unwrap().is_empty() && bills::list(&conn).unwrap().is_empty());
    assert!(!tx::accounts(&conn).unwrap().iter().any(|a| a.name == "Crédito moto"));
    assert!(!conditions::list(&conn).unwrap().iter().any(|c| c.debt_id.is_some()));
    assert_eq!((goal::list(&conn).unwrap()[0].id, goal::list(&conn).unwrap()[0].debt_id), (project, None));
    assert_eq!((value(&conn, "Crédito moto", now.plus(-1)), value(&conn, "Crédito moto", now)), (Some(M), None));
    assert!(tx::list(&conn, &Default::default()).unwrap().iter().any(|t| t.id == old));
    assert!(debts::delete(&mut conn, debt.id).is_err(), "ya no existe");

    // Otra con el mismo nombre empieza de cero. Si su cuota de este mes ya se pagó, el mes la conserva.
    let again = debts::create(&mut conn, &loan("Crédito moto")).unwrap();
    assert_ne!(again, debt.id);
    assert_eq!((balance(&conn, "Crédito moto"), bills::list(&conn).unwrap().len()), (10 * M, 1));
    spend(&conn, &today().to_string(), M, "Cuenta de ahorros", category);
    debts::delete(&mut conn, again).unwrap();
    assert_eq!((value(&conn, "Crédito moto", now), value(&conn, "Crédito moto", now.plus(1))), (Some(M), None));
}

#[test]
fn deleting_a_card_keeps_its_purchases() {
    let mut conn = with_cards();
    let card = acc(&conn, "Rappi");
    let bought = spend(&conn, &today().to_string(), 50 * K, "Rappi", None);
    conn.execute("UPDATE banks SET card_id = ?1 WHERE name = 'Rappi'", [card]).unwrap();
    conn.execute("UPDATE bills SET account_id = ?1, account_name = 'Rappi' WHERE id = (SELECT MIN(id) FROM bills WHERE debt_id IS NULL)", [card]).unwrap();
    let id = debts::list(&conn).unwrap().into_iter().find(|d| d.name == "Rappi").unwrap().id;
    debts::delete(&mut conn, id).unwrap();
    bills::link(&conn).unwrap();

    assert!(!debts::list(&conn).unwrap().iter().any(|d| d.name == "Rappi"));
    assert!(!bills::list(&conn).unwrap().iter().any(|b| b.debt_id == Some(id) || b.account_id == Some(card)), "tampoco al volver a abrir");
    assert!(!banks::list(&conn).unwrap().iter().any(|b| b.card_id == Some(card)));
    let kept = tx::list(&conn, &Default::default()).unwrap().into_iter().find(|t| t.id == bought).unwrap();
    assert_eq!((kept.account.as_str(), kept.amount), ("Rappi", 50 * K));
}

const BANCOLOMBIA: &str = "alertasynotificaciones@an.notificacionesbancolombia.com";

#[test]
fn a_bank_without_a_template_is_read_by_its_sentence() {
    let mut conn = with_calendar();
    let mail = |n: u32, text: &str| (bank(BANCOLOMBIA, "2027-01-08", n, "Alertas y Notificaciones"), format!("{text} Si tienes dudas, llámanos."));
    assert!(!bills::wants(&conn, &mail(0, "").0).unwrap(), "llega apagado");
    let mut b = banks::list(&conn).unwrap().into_iter().find(|b| b.name == "Bancolombia").unwrap();
    tx::save_account(&conn, None, "Ahorros Bancolombia", "savings").unwrap();
    tx::save_account(&conn, None, "Visa", "credit_card").unwrap();
    (b.active, b.account_id, b.card_id) = (true, Some(acc(&conn, "Ahorros Bancolombia")), Some(acc(&conn, "Visa")));
    banks::save(&conn, &b).unwrap();
    assert!(bills::wants(&conn, &mail(0, "").0).unwrap());

    let cases = [
        ("Bancolombia: Compraste COP19.917,00 en UBER*RIDES con tu T.Cred *0000, el 08/01/2027 a las 20:43.", 19_917_00, Some("UBER*RIDES"), "Visa"),
        ("Bancolombia: Compraste $7.800,00 en TIENDA UNO con tu T.Deb *0000, el 08/01/2027 a las 10:00.", 7_800_00, Some("TIENDA UNO"), "Ahorros Bancolombia"),
        ("Bancolombia: Transferiste $5,600.00 desde tu cuenta *0000 a la cuenta *1111111111 el 08/01/27 a las 16:38.", 5_600_00, None, "Ahorros Bancolombia"),
        ("Bancolombia: Pagaste $116,040.00 a EMPRESA SAS desde tu producto 0000 el 08/01/2027.", 116_040_00, Some("EMPRESA SAS"), "Ahorros Bancolombia"),
        ("PERSONA, transferiste $160,000.00 a la llave 000 desde tu cuenta *0000 a OTRA PERSONA el 08/01/27.", 160_000_00, Some("OTRA PERSONA"), "Ahorros Bancolombia"),
        ("Bancolombia: Transferiste $49,900.00 por Boton Bancolombia a COMERCIO desde producto *0000.", 49_900_00, Some("COMERCIO"), "Ahorros Bancolombia"),
        ("Bancolombia: Retiraste $170,000 en nuestro corresponsal X en MEDELLÍN, el 08/01/27.", 170_000_00, None, "Ahorros Bancolombia"),
        ("Bancolombia le informa Recarga de Tarjeta Civica por $10,000.00 desde cta *0000.", 10_000_00, Some("Tarjeta Civica"), "Ahorros Bancolombia"),
    ];
    for (n, (text, amount, shop, account)) in cases.into_iter().enumerate() {
        read(&mut conn, mail(n as u32 + 1, text));
        let found = classify::pending(&conn).unwrap().into_iter().map(|p| p.tx).find(|t| t.amount == amount).unwrap_or_else(|| panic!("{text}"));
        assert_eq!(found.account, account, "{text}");
        if let Some(shop) = shop {
            assert_eq!(found.merchant.as_deref(), Some(shop), "{text}");
        }
    }
    let before = count(&conn);
    for (n, text) in [
        "Bancolombia: Recibiste una transferencia por $20,000 de PERSONA en tu cuenta **0000, el 08/01/27.",
        "Bancolombia: Tu compra por $30.000 en TIENDA fue rechazada.",
        "Conoce tu nuevo cupo y compra lo que quieras.",
    ].into_iter().enumerate() {
        read(&mut conn, mail(n as u32 + 30, text));
    }
    assert_eq!(count(&conn), before);
}

#[test]
fn a_bank_needs_senders_that_only_it_can_use() {
    let conn = db::open_in_memory().unwrap();
    let new = |name: &str, sender: &str| Bank { id: None, name: name.into(), senders: vec![sender.into()], account_id: None, card_id: None, active: true };
    for (name, sender) in [("", "banco.com"), ("X", ""), ("X", "gmail.com"), ("X", "com.co"), ("X", "banco"), ("X", "a@b@c.com"), ("X", "x.com\" OR ALL"), ("nu", "otro.com"), ("X", "nu@nu.com.co")] {
        assert!(banks::save(&conn, &new(name, sender)).is_err(), "{name} {sender}");
    }
    banks::save(&conn, &new("Mi banco", "@MiBanco.com")).unwrap();
    assert!(bills::senders(&conn).unwrap().contains(&"mibanco.com".to_string()));
    let from = |s: &str| bills::wants(&conn, &Email { at: today().and_hms_opt(8, 0, 0).unwrap(), ..bank(s, "2027-01-01", 0, "Pago") }).unwrap();
    assert!(from("avisos@correo.mibanco.com") && !from("avisos@otromibanco.com") && !from("mibanco.com@otro.com"));
}

#[test]
fn the_2027_reform_starts_with_the_january_payroll() {
    let conn = imported();
    // La nómina de diciembre paga enero con las reglas viejas.
    assert_eq!((value(&conn, "Salud", month("2027-01")), value(&conn, "Retención en la fuente", month("2027-01"))), (Some(162_000_00), None));
    let feb = month("2027-02");
    // 4.050.000 no llega a tres salarios mínimos ni a 65 UVT.
    assert_eq!((value(&conn, "Salud", feb), value(&conn, "Retención en la fuente", feb)), (Some(162_000_00), Some(0)));

    // Un presupuesto anterior a la reforma, con un salario de más de cuatro mínimos.
    let dir = std::env::temp_dir().join(format!("finanzas-reforma-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.sqlite");
    let mut old = db::open(&path).unwrap();
    let mut p = import::preview(&old, &fixtures()).unwrap();
    p.items.iter_mut().find(|i| i.name == "Salario básico").unwrap().value = 8_000_000_00;
    p.items.iter_mut().find(|i| i.name == "Aporte a la AFC").unwrap().value = 1_800_000_00;
    import::commit(&mut old, &p).unwrap();
    old.execute_batch(
        "DELETE FROM plan_values WHERE item_id IN (SELECT id FROM plan_items WHERE name = 'Retención en la fuente');
         DELETE FROM plan_items WHERE name = 'Retención en la fuente';
         DELETE FROM plan_values WHERE valid_from = '2027-02-01';
         UPDATE plan_values SET value = 400 WHERE item_id = (SELECT id FROM plan_items WHERE name = 'Salud');
         ALTER TABLE plan_values DROP COLUMN auto; DROP TABLE banks;
          ALTER TABLE goals DROP COLUMN kind; ALTER TABLE goals DROP COLUMN saves; ALTER TABLE goals DROP COLUMN fee;
          ALTER TABLE goals DROP COLUMN debt_id; ALTER TABLE goals DROP COLUMN category_id; PRAGMA user_version = 9;",
    )
    .unwrap();
    drop(old);
    let mut old = db::open(&path).unwrap();
    // 5,5 % de 8.050.000, a la centena superior. Las hojas de prueba no traen fondo de solidaridad.
    assert_eq!(value(&old, "Salud", feb), Some(442_800_00));
    let tax = value(&old, "Retención en la fuente", feb).unwrap();
    assert!(tax > 0);

    // Se recalcula si cambia la AFC, y un valor puesto a mano la reemplaza hasta que se deshace.
    set(&mut old, "Aporte a la AFC", 0, feb, false);
    assert!(value(&old, "Retención en la fuente", feb).unwrap() > tax);
    let fixed = set(&mut old, "Retención en la fuente", 50 * K, feb, false);
    assert_eq!(value(&old, "Retención en la fuente", feb), Some(50 * K));
    plan::undo(&mut old, &fixed.id).unwrap();
    assert!(value(&old, "Retención en la fuente", feb).unwrap() > tax);
    drop(old);
    std::fs::remove_dir_all(dir).unwrap();
}
