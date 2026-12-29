use super::*;
use finanzas_core::{import, summary};
use serde_json::json;
use std::path::Path;

struct Case {
    server: Server,
    dir: PathBuf,
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn case(name: &str) -> Case {
    let dir = std::env::temp_dir().join(format!("finanzas-mcp-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let database = dir.join("finanzas.sqlite");
    let mut conn = db::open(&database).unwrap();
    let mut files: Vec<_> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/hojas"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| import::File { name: p.file_name().unwrap().to_string_lossy().into(), text: std::fs::read_to_string(p).unwrap() })
        .collect();
    files.sort_by(|a, b| b.name.cmp(&a.name));
    let preview = import::preview(&conn, &files).unwrap();
    import::commit(&mut conn, &preview).unwrap();
    Case { server: Server { database }, dir }
}

impl Case {
    fn read(&self, f: impl FnOnce(&mut Connection) -> CoreResult<Value>) -> Value {
        serde_json::from_str(&self.server.with(f).unwrap()).unwrap()
    }
    fn propose(&self, changes: Value) -> Reply {
        self.server.with(|c| changes::propose(c, serde_json::from_value(changes).unwrap()))
    }
    fn item(&self, name: &str) -> Value {
        self.read(|c| changes::plan(c, "2027-02".parse()?, Some(name)))["items"][0].clone()
    }
}

#[test]
fn figures_match_the_app() {
    let t = case("cifras");
    let app = db::open(&t.server.database).unwrap();
    let month: Month = "2027-02".parse().unwrap();
    let s = summary::month(&app, month).unwrap();
    let got = t.read(|c| queries::summary(c, month));
    assert_eq!((got["available"].as_i64(), got["income"].as_i64()), (Some(pesos(s.available)), Some(pesos(s.income))));

    let sim = t.read(|c| queries::simulate(c, 10_000_000, "COMIDA", 1));
    let (before, after) = (sim["category_left"]["before"].as_i64().unwrap(), sim["category_left"]["after"].as_i64().unwrap());
    assert_eq!(before - after, 100_000);
    // Simular no deja rastro.
    assert_eq!(t.read(|c| queries::search(c, &tx::Filter::default(), 20))["count"], json!(tx::list(&app, &tx::Filter::default()).unwrap().len()));
}

#[test]
fn a_change_needs_approval_and_can_be_undone() {
    let t = case("cambio");
    let afc = t.item("afc");
    let p: Value = serde_json::from_str(
        &t.propose(json!([
            { "op": "set_value", "item_id": afc["id"], "value": 1_000_000, "from": "2027-02" },
            { "op": "set_condition", "name": "Comida", "metric": "category_pct", "category": "comida", "when": ">", "value": 90 },
        ]))
        .unwrap(),
    )
    .unwrap();
    let less = afc["value"].as_i64().unwrap() - 1_000_000;
    let moved = |key: &str| p[key]["after"].as_i64().unwrap() - p[key]["before"].as_i64().unwrap();
    assert_eq!((moved("unbudgeted"), moved("available"), moved("projects_saving_per_month")), (less, less, -less));
    assert_eq!(t.item("afc")["value"], afc["value"]);

    let id = p["change_id"].as_str().unwrap();
    t.read(|c| changes::apply(c, id));
    assert_eq!(t.item("afc")["value"], json!(1_000_000));
    t.read(|c| changes::undo(c, id));
    assert_eq!(t.item("afc")["value"], afc["value"]);
}

#[test]
fn editing_an_alert_keeps_what_was_not_sent() {
    let t = case("aviso");
    let alert = t.read(|c| changes::plan(c, "2027-02".parse()?, None))["alerts"][0].clone();
    let p = t.propose(json!([{ "op": "set_condition", "id": alert[0], "value": 70 }])).unwrap();
    assert!(p.contains("cualquier categoría llega a 70 % (antes: cualquier categoría llega a 80 %)"), "{p}");
    assert!(t.propose(json!([{ "op": "set_condition", "name": "Sin límite", "metric": "available", "when": "<" }])).is_err());
    // Un límite en puntos no sirve para una métrica en pesos.
    assert!(t.propose(json!([{ "op": "set_condition", "id": alert[0], "metric": "available" }])).is_err());
}

#[test]
fn long_numbers_never_leave() {
    assert_eq!(queries::hide_numbers("Pago a 1234567890 ref 42"), "Pago a ••• ref 42");
    assert_eq!(queries::hide_numbers("Cuenta 98765"), "Cuenta •••");
}
