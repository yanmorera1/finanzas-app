//! La tasa de cambio oficial (TRM), de los datos abiertos del Gobierno. La consulta solo lleva la fecha.
use chrono::{Duration, NaiveDate};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const URL: &str = "https://www.datos.gov.co/resource/32sa-8pi3.json";
/// En festivos rige la anterior; si es más vieja, la fuente está desactualizada.
const MAX_AGE: i64 = 7;

/// Centavos de peso por dólar en esa fecha.
pub fn fetch(date: NaiveDate) -> Result<i64, String> {
    let failed = |e: &dyn std::fmt::Display| format!("No pude consultar la TRM para pasar un cobro de dólares a pesos: {e}");
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(std::time::Duration::from_secs(20))).build().new_agent();
    let body = agent
        .get(URL)
        .query("$where", format!("vigenciadesde <= '{date}T00:00:00'"))
        .query("$order", "vigenciadesde DESC")
        .query("$limit", "1")
        .call()
        .and_then(|mut r| r.body_mut().read_to_string())
        .map_err(|e| failed(&e))?;
    read(&body, date).ok_or_else(|| failed(&"la respuesta no trae la tasa de ese día"))
}

fn read(body: &str, date: NaiveDate) -> Option<i64> {
    let rows: serde_json::Value = serde_json::from_str(body).ok()?;
    let row = rows.get(0)?;
    let since: NaiveDate = row["vigenciadesde"].as_str()?.get(..10)?.parse().ok()?;
    let rate: f64 = row["valor"].as_str()?.parse().ok()?;
    let current = since <= date && date - since <= Duration::days(MAX_AGE);
    (current && (1_000.0..20_000.0).contains(&rate)).then(|| (rate * 100.0).round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_rate_of_the_day_and_refuses_an_old_one() {
        let body = r#"[{"valor":"3897.45","unidad":"COP","vigenciadesde":"2027-01-01T00:00:00.000","vigenciahasta":"2027-01-04T00:00:00.000"}]"#;
        assert_eq!(read(body, "2027-01-04".parse().unwrap()), Some(389_745));
        assert_eq!(read(body, "2027-01-20".parse().unwrap()), None);
        assert_eq!(read("[]", "2027-01-04".parse().unwrap()), None);
    }

    #[test]
    #[ignore = "usa la red"]
    fn the_official_source_answers() {
        println!("{:?}", fetch(finanzas_core::month::today()));
        assert!(fetch(finanzas_core::month::today()).is_ok());
    }
}
