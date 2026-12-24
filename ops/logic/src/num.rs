//! Exact numbers: quantities in thousandths, money in cents, both as integers.

use serde_json::{Value, json};

/// Parse decimal text (or a JSON number) with at most `scale` decimals.
pub fn parse(v: &Value, scale: usize) -> Option<i128> {
    let text = match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let (neg, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    let frac = frac.trim_end_matches('0');
    let ok = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || whole.len() > 15 || frac.len() > scale || !ok(whole) || !ok(frac) {
        return None;
    }
    let n: i128 = format!("{whole}{frac:0<scale$}").parse().ok()?;
    Some(if neg { -n } else { n })
}

pub fn text(n: i128, scale: usize) -> String {
    let unit = 10i128.pow(scale as u32);
    let sign = if n < 0 { "-" } else { "" };
    let a = n.abs();
    format!("{sign}{}.{:0>scale$}", a / unit, a % unit)
}

pub fn qty(n: i128) -> Value {
    json!(text(n, 3))
}

/// An amount in cents with its currency.
#[derive(Clone, Debug, PartialEq)]
pub struct Money {
    pub cents: i128,
    pub currency: String,
}

impl Money {
    pub fn parse(v: &Value) -> Option<Money> {
        let currency = v["currency"].as_str().filter(|c| c.len() == 3)?;
        Some(Money {
            cents: parse(&v["amount"], 2)?,
            currency: currency.into(),
        })
    }
    pub fn json(&self) -> Value {
        json!({ "amount": text(self.cents, 2), "currency": self.currency })
    }
    pub fn with(&self, cents: i128) -> Money {
        Money {
            cents,
            currency: self.currency.clone(),
        }
    }
}

/// `a * b / c`, rounded half away from zero.
pub fn share(a: i128, b: i128, c: i128) -> i128 {
    let n = a * b;
    let half = c.abs() / 2;
    let r = (n.abs() + half) / c.abs();
    if (n < 0) != (c < 0) { -r } else { r }
}
