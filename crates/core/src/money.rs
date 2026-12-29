/// Lee un monto en cualquiera de los formatos de las hojas y los bancos y lo devuelve en centavos.
pub fn parse_cop(text: &str) -> Option<i64> {
    let s: String = text.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-')).collect();
    let negative = s.starts_with('-');
    let s = s.trim_start_matches('-');
    if !s.contains(|c: char| c.is_ascii_digit()) || s.contains('-') {
        return None;
    }
    let decimal_at = match (s.rfind('.'), s.rfind(',')) {
        (Some(p), Some(c)) => Some(p.max(c)),
        // Un solo tipo de separador: es decimal si aparece una vez y no deja tres dígitos.
        (Some(i), None) | (None, Some(i)) => {
            let sep = s.as_bytes()[i];
            let once = s.bytes().filter(|b| *b == sep).count() == 1;
            (once && s.len() - i - 1 != 3).then_some(i)
        }
        (None, None) => None,
    };
    let (whole, frac) = match decimal_at {
        Some(i) => (&s[..i], &s[i + 1..]),
        None => (s, ""),
    };
    let digits: String = whole.chars().filter(char::is_ascii_digit).collect();
    let whole: i64 = if digits.is_empty() { 0 } else { digits.parse().ok()? };
    let cents: i64 = format!("{frac:0<2}")[..2].parse().ok()?;
    let value = whole.checked_mul(100)?.checked_add(cents)?;
    Some(if negative { -value } else { value })
}

/// Centavos a `$1.234.567`, para textos de avisos.
pub fn format_cop(cents: i64) -> String {
    let pesos = (cents.abs() + 50) / 100;
    let digits = pesos.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    format!("{}${out}", if cents < 0 { "-" } else { "" })
}

/// Versión corta para la barra de menús: `$ 640 mil`, `$ 1,3 M`.
pub fn compact_cop(cents: i64) -> String {
    let pesos = cents as f64 / 100.0;
    if pesos.abs() >= 999_500.0 {
        format!("$ {:.1} M", pesos / 1e6).replace('.', ",")
    } else {
        format!("$ {:.0} mil", pesos / 1e3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_format_seen_in_the_sources() {
        for (text, expected) in [
            ("$10,234,887", 1_023_488_700),
            (" $1,000,000", 100_000_000),
            ("-$921,140", -92_114_000),
            ("$1,963,987.0", 196_398_700),
            ("$ 312.345,67", 31_234_567),
            ("$312,345.67", 31_234_567),
            ("$71.250", 7_125_000),
            ("47400", 4_740_000),
            ("$0", 0),
        ] {
            assert_eq!(parse_cop(text), Some(expected), "{text}");
        }
        for text in ["", " ", "TRUE", "-", "20-12"] {
            assert_eq!(parse_cop(text), None, "{text}");
        }
    }

    #[test]
    fn formats_pesos() {
        assert_eq!(format_cop(131_518_000), "$1.315.180");
        assert_eq!(format_cop(-50_000), "-$500");
        assert_eq!(compact_cop(64_000_000), "$ 640 mil");
        assert_eq!(compact_cop(131_518_000), "$ 1,3 M");
        assert_eq!(compact_cop(99_980_000), "$ 1,0 M");
        assert_eq!(compact_cop(-12_000_000), "$ -120 mil");
    }
}
