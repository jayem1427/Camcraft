//! Numbers as they are typed while drawing: `25`, `1/2`, `10+2.5`, `1in`, `12mm`.
//! Provenance: our own reader; see the crate root.

/// Can this letter be part of a number?
pub(crate) fn allowed(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '.' | ',' | '/' | '+' | '-' | '*' | '(' | ')')
}

/// The number that `text` says: in mm for a length whose unit is `unit` mm, as
/// it stands for an angle. `None` when it is no number.
pub fn number(text: &str, unit: f64, angle: bool) -> Option<f64> {
    let t = text.trim().replace(',', ".").to_ascii_lowercase();
    let (t, unit) = [("mm", 1.0), ("in", 25.4), ("\"", 25.4)]
        .into_iter()
        .find_map(|(end, u)| t.strip_suffix(end).filter(|_| !angle).map(|t| (t.to_owned(), u)))
        .unwrap_or((t, unit));
    let all: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
    let mut at = 0;
    let v = sum(&all, &mut at, 0)?;
    (at == all.len() && v.is_finite()).then_some(if angle { v } else { v * unit })
}

fn sum(t: &[char], at: &mut usize, deep: usize) -> Option<f64> {
    let mut v = product(t, at, deep)?;
    while let Some(op) = t.get(*at).filter(|c| matches!(c, '+' | '-')) {
        *at += 1;
        let w = product(t, at, deep)?;
        v += if *op == '+' { w } else { -w };
    }
    Some(v)
}

fn product(t: &[char], at: &mut usize, deep: usize) -> Option<f64> {
    let mut v = one(t, at, deep)?;
    while let Some(op) = t.get(*at).filter(|c| matches!(c, '*' | '/')) {
        *at += 1;
        let w = one(t, at, deep)?;
        v = if *op == '*' { v * w } else { v / w };
    }
    Some(v)
}

fn one(t: &[char], at: &mut usize, deep: usize) -> Option<f64> {
    match t.get(*at)? {
        _ if deep > 20 => None,
        '-' => {
            *at += 1;
            one(t, at, deep + 1).map(|v| -v)
        }
        '(' => {
            *at += 1;
            let v = sum(t, at, deep + 1)?;
            (t.get(*at) == Some(&')')).then(|| *at += 1)?;
            Some(v)
        }
        _ => {
            let from = *at;
            while t.get(*at).is_some_and(|c| c.is_ascii_digit() || *c == '.') {
                *at += 1;
            }
            t[from..*at].iter().collect::<String>().parse().ok()
        }
    }
}

/// A number without the zeros at its end.
#[must_use]
pub fn shown(v: f64, places: usize) -> String {
    let t = format!("{v:.places$}");
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_owned() } else { t };
    if t == "-0" { "0".into() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_they_are_typed() {
        for (text, unit, want) in
            [("25", 1.0, 25.0), ("1/2", 25.4, 12.7), ("10+2.5", 1.0, 12.5), ("1in", 1.0, 25.4), ("12 mm", 25.4, 12.0), ("2*(3+1)", 1.0, 8.0), ("0,5", 1.0, 0.5)]
        {
            assert!((number(text, unit, false).unwrap() - want).abs() < 1e-9, "{text}");
        }
        for text in ["", "abc", "1/0", "1+", "(2", "1.2.3", "--", "4 4)"] {
            assert_eq!(number(text, 1.0, false), None, "{text}");
        }
        assert_eq!((shown(25.0, 3), shown(-0.00001, 3), shown(12.3456, 3)), ("25".into(), "0".into(), "12.346".into()));
    }
}
