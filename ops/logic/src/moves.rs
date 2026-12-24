//! Receiving, taking out, moving, returning, changing the cost, and how an article is kept.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::book::{About, Book, booked, check_location, free_unit, within_limit};
use crate::num::{self, Money, share};
use crate::{
    ARTICLE, Gate, Host, ITEM, PART, PRODUCT, SET_ITEM, UNIT, all_ends, bad, date, error,
    first_end, needed, part, quantity, require, text,
};

/// The object named in `concerns` must exist for the caller.
pub(crate) fn check_concerns(host: &dyn Host, p: &Value) -> Result<(), String> {
    match text(p, "concerns") {
        Some(id) => host.get(id).map(|_| ()),
        None => Ok(()),
    }
}

pub(crate) fn units_of(p: &Value) -> Result<Vec<String>, String> {
    let mut units: Vec<String> = p["units"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| u.as_str().map(String::from))
        .collect();
    let n = units.len();
    units.sort();
    units.dedup();
    if units.len() == n {
        Ok(units)
    } else {
        Err(bad("units", "Name each unit once."))
    }
}

/// Serialized articles are booked by unit, all others by quantity alone.
pub(crate) fn check_units(serialized: bool, q: i128, n: usize, what: &str) -> Result<(), String> {
    if serialized && q != n as i128 * 1000 {
        return Err(bad(what, "Name one for each piece of the quantity."));
    }
    if !serialized && n > 0 {
        return Err(bad(
            what,
            "The article is kept by quantity, without identifiers.",
        ));
    }
    Ok(())
}

/// The lines of a set. Only a product has that end; asking anything else for it is an error.
fn set_items(sys: &dyn Host, article: &str, view: &Value) -> Result<Vec<String>, String> {
    if part(view, PRODUCT).is_none() {
        return Ok(vec![]);
    }
    all_ends(sys, article, "setItems")
}

/// Whether the catalogue marks the article as kept in stock: a part that says so, or a variant whose
/// base article says so.
fn stocked(sys: &dyn Host, view: &Value) -> Result<bool, String> {
    let Some(own) = part(view, PART) else {
        return Ok(false);
    };
    if let Some(s) = own.get("stocked").and_then(Value::as_bool) {
        return Ok(s);
    }
    let Some(base) = first_end(view, "variantOf") else {
        return Ok(false);
    };
    let base = sys.get(&base)?;
    Ok(part(&base, PART).and_then(|a| a.get("stocked")) == Some(&json!(true)))
}

/// `track` {article, tracking, serialized?, value?}: how an article is kept. The first time for a
/// keeper; changing it for a manager.
pub fn track(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let article = needed(p, "article")?;
    let valued = match text(p, "tracking") {
        Some("quantity") => false,
        Some("value") => true,
        _ => return Err(bad("tracking", "Pass \"quantity\" or \"value\".")),
    };
    let tracking = if valued { "value" } else { "quantity" };
    let sys = host.system()?;
    let sys = sys.as_ref();
    let view = sys.get(article)?;
    if part(&view, ARTICLE).is_none() {
        return Err(bad("article", "Pass the id of a catalog:Article."));
    }
    // pieces with an identifier have a cost of their own, which an average would hide
    let both = |serialized: bool| {
        if serialized && valued {
            return Err(error(
                "stock.serialized_value",
                422,
                "an article is kept with identifiers or with its value, not both",
                "Keep devices by quantity; each unit still names what it cost.",
                json!({ "article": article }),
            ));
        }
        Ok(())
    };
    if part(&view, ITEM).is_none() {
        both(p["serialized"] == true)?;
        let refuse = |why: &str| {
            Err(error(
                "stock.not_stockable",
                409,
                why,
                "Keep the articles that lie on the shelf.",
                json!({ "article": article }),
            ))
        };
        if !set_items(sys, article, &view)?.is_empty() {
            return refuse("a set has no stock of its own");
        }
        if !all_ends(sys, article, "variants")?.is_empty() {
            return refuse("the stock is kept at the variants of this article");
        }
        if !stocked(sys, &view)? {
            return refuse("the catalogue does not mark the article as kept in stock");
        }
        sys.order(
            &json!([{ "op": "attach", "id": article, "type": ITEM, "values": {
            "tracking": tracking, "serialized": p["serialized"] == true, "quantity": "0.000", "bookings": 0 } }]),
        )?;
        return Ok(json!({ "article": article, "tracking": tracking }));
    }
    require(host, Gate::Manager)?;
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    let (was, serialized, qty) = {
        let i = book.item(article);
        (i.valued, i.serialized, i.qty)
    };
    let want = p["serialized"].as_bool().unwrap_or(serialized);
    both(want)?;
    if want != serialized && qty != 0 {
        return Err(error(
            "stock.not_empty",
            409,
            "identifiers can be switched only while nothing is in stock",
            "Take the stock out first, or keep the article as it is.",
            json!({ "article": article }),
        ));
    }
    if !was && valued {
        let value = Money::parse(&p["value"]).filter(|m| m.cents >= 0);
        if qty > 0 && value.is_none() {
            return Err(bad(
                "value",
                "Say what the stock on hand is worth, as {amount, currency}.",
            ));
        }
        if let Some(v) = value.filter(|_| qty > 0) {
            book.currency(article, &v.currency)?;
            book.item(article).valued = true;
            book.total(article, 0, Some(v.cents));
            book.movement(
                "cost",
                article,
                0,
                About {
                    cents: Some(v.cents),
                    reason: text(p, "reason"),
                    ..About::default()
                },
            );
        }
    }
    let mut set = json!({ "tracking": tracking, "serialized": want });
    if was && !valued {
        let cents = book.item(article).cents;
        if cents != 0 {
            book.movement(
                "cost",
                article,
                0,
                About {
                    cents: Some(-cents),
                    expensed: Some(cents),
                    reason: text(p, "reason"),
                    ..About::default()
                },
            );
        }
        set["value"] = Value::Null;
    }
    book.push(json!({ "op": "update", "id": article, "types": { ITEM: set } }));
    book.close()?;
    Ok(json!({ "article": article, "tracking": tracking }))
}

/// `receive` {article, location, quantity, cost? or unitCost?, serials?, condition?, concerns?, reason?, day?,
/// key?}.
pub fn receive(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (article, location) = (needed(p, "article")?, needed(p, "location")?);
    let q = quantity(p, "quantity")?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    if let Some(id) = booked(sys, text(p, "key"), "receipt")? {
        return Ok(json!({ "movement": id, "repeated": true }));
    }
    check_location(sys, location, true)?;
    let serials: Vec<&str> = p["serials"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    check_units(book.item(article).serialized, q, serials.len(), "serials")?;
    // `cost` is what the whole line cost; a price per base unit rarely comes out even in cents
    let cost = match (&p["cost"], &p["unitCost"]) {
        (Value::Null, Value::Null) => None,
        (Value::Null, v) => {
            let (n, currency) = unit_cost(v)?;
            Some(Money {
                cents: share(n, q, 100_000),
                currency,
            })
        }
        (v, _) => Some(
            Money::parse(v)
                .filter(|m| m.cents >= 0)
                .ok_or_else(|| bad("cost", "Pass {amount, currency}, not below zero."))?,
        ),
    };
    let mut cents = None;
    if book.item(article).valued {
        let Some(cost) = &cost else {
            return Err(bad(
                "cost",
                "The article is kept with its value: pass what the line cost, or `unitCost` for one base unit.",
            ));
        };
        book.currency(article, &cost.currency)?;
        cents = Some(cost.cents);
    }
    book.put(article, location, q)?;
    book.total(article, q, cents);
    let key = text(p, "key");
    let reason = text(p, "reason");
    let mut movements = vec![];
    if serials.is_empty() {
        movements.push(book.movement(
            "receipt",
            article,
            q,
            About {
                to: Some(location),
                cents,
                key: key.map(String::from),
                reason,
                ..About::default()
            },
        ));
    }
    let mut refs = vec![];
    for (n, s) in serials.iter().enumerate() {
        let r = book.local("unit");
        let mut v = json!({ "identifier": s, "state": "available", "acquiredOn": book.day });
        if let Some(c) = &cost {
            v["cost"] = c.with(share(c.cents, 1000, q)).json();
        }
        if let Some(c) = text(p, "condition") {
            v["condition"] = json!(c);
        }
        let room = book.room.clone();
        book.push(json!({ "op": "create", "ref": r, "room": room, "types": { UNIT: v } }));
        book.push(
            json!({ "op": "link", "reference": format!("{UNIT}.item"), "from": r, "to": article }),
        );
        book.push(json!({ "op": "link", "reference": format!("{UNIT}.location"), "from": r, "to": location }));
        // each piece has a movement of its own, so its history starts with its receipt
        let key = key.map(|k| {
            if n == 0 {
                k.to_string()
            } else {
                format!("{k}:{s}")
            }
        });
        movements.push(book.movement(
            "receipt",
            article,
            1000,
            About {
                to: Some(location),
                unit: Some(&r),
                key,
                reason,
                ..About::default()
            },
        ));
        refs.push(r);
    }
    let done = book.close()?;
    let ids = |refs: &[String]| {
        refs.iter()
            .map(|r| done[r.as_str()].clone())
            .collect::<Vec<_>>()
    };
    Ok(json!({ "movement": done[movements[0].as_str()], "units": ids(&refs) }))
}

/// The cost of one base unit in hundredths of a cent: an order unit divided into base units rarely
/// comes out even in cents.
fn unit_cost(v: &Value) -> Result<(i128, String), String> {
    let hint = "Pass {amount, currency} with at most four decimals, not below zero.";
    let currency = v["currency"]
        .as_str()
        .filter(|c| c.len() == 3)
        .ok_or_else(|| bad("unitCost", hint))?;
    let n = num::parse(&v["amount"], 4)
        .filter(|n| *n >= 0)
        .ok_or_else(|| bad("unitCost", hint))?;
    Ok((n, currency.to_string()))
}

/// What a set is made of, or the article itself: base quantities per article to take out.
pub(crate) fn dissolve(
    sys: &dyn Host,
    article: &str,
    q: i128,
) -> Result<BTreeMap<String, i128>, String> {
    let lines = set_items(sys, article, &sys.get(article)?)?;
    if lines.is_empty() {
        return Ok(BTreeMap::from([(article.to_string(), q)]));
    }
    let mut out = BTreeMap::new();
    for line in lines {
        let view = sys.get(&line)?;
        let (Some(piece), Some(n)) = (
            first_end(&view, "article"),
            part(&view, SET_ITEM).and_then(|s| num::parse(s.get("quantity")?, 3)),
        ) else {
            continue;
        };
        // a service in a set has no stock; an article that should be kept but is not is refused later
        let pv = sys.get(&piece)?;
        if part(&pv, ITEM).is_none() && !stocked(sys, &pv)? {
            continue;
        }
        if q * n % 1000 != 0 {
            return Err(bad(
                "quantity",
                "A part of the set would be taken in less than a thousandth.",
            ));
        }
        *out.entry(piece).or_insert(0) += q * n / 1000;
    }
    Ok(out)
}

/// `issue` {article, location, quantity, units?, left?, concerns?, reason?, day?, key?}: takes out,
/// a set by its parts. `left`: what remains on the shelf afterwards; the difference to the stock is
/// booked first.
pub fn issue(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::User)?;
    let (article, location) = (needed(p, "article")?, needed(p, "location")?);
    let q = quantity(p, "quantity")?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let pieces = dissolve(sys, article, q)?;
    if pieces.is_empty() {
        return Ok(json!({ "movements": [] }));
    }
    let ids: Vec<String> = pieces.keys().cloned().collect();
    let mut book = Book::open(sys, p, &ids)?;
    if let Some(id) = booked(sys, text(p, "key"), "issue")? {
        return Ok(json!({ "movements": [id], "repeated": true }));
    }
    check_location(sys, location, false)?;
    let units = units_of(p)?;
    if let left @ (Value::String(_) | Value::Number(_)) = &p["left"] {
        let left = num::parse(left, 3)
            .filter(|l| *l >= 0)
            .ok_or_else(|| bad("left", "Pass a quantity of zero or more, as text."))?;
        if !pieces.contains_key(article) || book.item(article).serialized {
            return Err(bad(
                "left",
                "It goes only with a single article kept by quantity.",
            ));
        }
        let diff = left + q - book.at(article, location)?;
        let worth = book.correct(article, location, diff, Some("found when taking out"))?;
        within_limit(host, sys, &[worth])?;
    }
    let mut refs = vec![];
    for (piece, q) in &pieces {
        let serialized = book.item(piece).serialized;
        if serialized && piece != article {
            return Err(error(
                "stock.set_with_units",
                409,
                "a part of the set is kept by identifiers",
                "Take the parts of the set out one by one and name the units.",
                json!({ "article": piece }),
            ));
        }
        check_units(
            serialized,
            *q,
            if piece == article { units.len() } else { 0 },
            "units",
        )?;
        let key = text(p, "key").map(|k| {
            if refs.is_empty() {
                k.to_string()
            } else {
                format!("{k}:{piece}")
            }
        });
        if serialized {
            for (n, unit) in units.iter().enumerate() {
                let key = key.as_ref().map(|k| {
                    if n == 0 {
                        k.clone()
                    } else {
                        format!("{k}:{unit}")
                    }
                });
                refs.push(unit_gone(
                    &mut book,
                    unit,
                    piece,
                    location,
                    key,
                    text(p, "reason"),
                )?);
            }
            continue;
        }
        let cents = book.worth(piece, *q).map(|c| -c);
        book.take(piece, location, *q)?;
        book.total(piece, -q, cents);
        refs.push(book.movement(
            "issue",
            piece,
            *q,
            About {
                from: Some(location),
                cents,
                key,
                reason: text(p, "reason"),
                ..About::default()
            },
        ));
    }
    let done = book.close()?;
    Ok(json!({ "movements": refs.iter().map(|r| &done[r.as_str()]).collect::<Vec<_>>() }))
}

/// One unit leaves for good.
pub(crate) fn unit_gone(
    book: &mut Book,
    unit: &str,
    item: &str,
    location: &str,
    key: Option<String>,
    reason: Option<&str>,
) -> Result<String, String> {
    free_unit(book.sys, unit, item, location)?;
    let cents = book.worth(item, 1000).map(|c| -c);
    book.take(item, location, 1000)?;
    book.total(item, -1000, cents);
    let mut v = json!({ "state": "gone", "goneOn": book.day });
    if let Some(r) = reason {
        v["goneReason"] = json!(r);
    }
    book.push(json!({ "op": "update", "id": unit, "types": { UNIT: v } }));
    book.push(json!({ "op": "unlink", "id": unit, "end": "location" }));
    Ok(book.movement(
        "issue",
        item,
        1000,
        About {
            from: Some(location),
            unit: Some(unit),
            cents,
            key,
            reason,
            ..About::default()
        },
    ))
}

/// `retire` {unit, reason}: a unit that is on hand is no longer used.
pub fn retire(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (unit, reason) = (needed(p, "unit")?, needed(p, "reason")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let view = sys.get(unit)?;
    let (Some(item), Some(location)) = (first_end(&view, "item"), first_end(&view, "location"))
    else {
        return Err(error(
            "stock.unit_not_there",
            409,
            "the unit is lent or already gone",
            "Take it back first, or write the loan off.",
            json!({ "unit": unit }),
        ));
    };
    let mut book = Book::open(sys, p, std::slice::from_ref(&item))?;
    let r = unit_gone(&mut book, unit, &item, &location, None, Some(reason))?;
    let done = book.close()?;
    Ok(json!({ "movement": done[r.as_str()] }))
}

/// `transfer` {article, from, to, quantity, units?, reason?, day?}: value and totals stay.
pub fn transfer(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (article, from, to) = (needed(p, "article")?, needed(p, "from")?, needed(p, "to")?);
    if from == to {
        return Err(bad("to", "Name another location."));
    }
    let q = quantity(p, "quantity")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    check_location(sys, from, false)?;
    check_location(sys, to, true)?;
    let units = units_of(p)?;
    check_units(book.item(article).serialized, q, units.len(), "units")?;
    book.take(article, from, q)?;
    book.put(article, to, q)?;
    let about = |unit| About {
        from: Some(from),
        to: Some(to),
        unit,
        reason: text(p, "reason"),
        ..About::default()
    };
    let mut refs = vec![];
    if units.is_empty() {
        refs.push(book.movement("transfer", article, q, about(None)));
    }
    for unit in &units {
        free_unit(sys, unit, article, from)?;
        book.push(json!({ "op": "unlink", "id": unit, "end": "location" }));
        book.push(json!({ "op": "link", "reference": format!("{UNIT}.location"), "from": unit, "to": to }));
        refs.push(book.movement("transfer", article, 1000, about(Some(unit.as_str()))));
    }
    let done = book.close()?;
    Ok(json!({ "movements": refs.iter().map(|r| &done[r.as_str()]).collect::<Vec<_>>() }))
}

/// `returnToSupplier` {article, location, quantity, concerns?, reason?, day?, key?}: leaves at the
/// average cost. Units go back with `issue`.
pub fn return_to_supplier(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (article, location) = (needed(p, "article")?, needed(p, "location")?);
    let q = quantity(p, "quantity")?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    if let Some(id) = booked(sys, text(p, "key"), "return")? {
        return Ok(json!({ "movement": id, "repeated": true }));
    }
    if book.item(article).serialized {
        return Err(bad(
            "article",
            "Its pieces have identifiers: use issue and name the units.",
        ));
    }
    check_location(sys, location, false)?;
    let cents = book.worth(article, q).map(|c| -c);
    book.take(article, location, q)?;
    book.total(article, -q, cents);
    let r = book.movement(
        "return",
        article,
        q,
        About {
            from: Some(location),
            cents,
            key: text(p, "key").map(String::from),
            reason: text(p, "reason"),
            ..About::default()
        },
    );
    let done = book.close()?;
    Ok(json!({ "movement": done[r.as_str()] }))
}

/// `adjustCost` {article, quantity, difference, concerns?, reason?, day?, key?}: the invoice for
/// `quantity` pieces differs by `difference`. What is still there changes its value, the rest is an
/// expense.
pub fn adjust_cost(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Manager)?;
    let article = needed(p, "article")?;
    let q = quantity(p, "quantity")?;
    let difference = Money::parse(&p["difference"]).ok_or_else(|| {
        bad(
            "difference",
            "Pass {amount, currency}; below zero when the invoice is lower.",
        )
    })?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    if let Some(id) = booked(sys, text(p, "key"), "cost")? {
        return Ok(json!({ "movement": id, "repeated": true }));
    }
    if !book.item(article).valued {
        return Err(error(
            "stock.not_valued",
            409,
            "the article is kept without a value",
            "Its purchases are expensed; book the difference there.",
            json!({ "article": article }),
        ));
    }
    book.currency(article, &difference.currency)?;
    let (there, value) = (book.item(article).qty, book.item(article).cents);
    // a value never falls below zero
    let kept = share(difference.cents, there.min(q), q).max(-value);
    let expensed = difference.cents - kept;
    book.total(article, 0, Some(kept));
    let r = book.movement(
        "cost",
        article,
        0,
        About {
            cents: Some(kept),
            expensed: Some(expensed),
            key: text(p, "key").map(String::from),
            reason: text(p, "reason"),
            ..About::default()
        },
    );
    let done = book.close()?;
    Ok(
        json!({ "movement": done[r.as_str()], "kept": difference.with(kept).json(), "expensed": difference.with(expensed).json() }),
    )
}

/// `setMinimum` {article, location, minimum}: without a minimum it is taken away.
pub fn set_minimum(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (article, location) = (needed(p, "article")?, needed(p, "location")?);
    let minimum = match &p["minimum"] {
        Value::Null => None,
        _ => Some(quantity(p, "minimum")?),
    };
    date(p, "day")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    check_location(sys, location, true)?;
    book.set_minimum(article, location, minimum)?;
    book.close()?;
    Ok(json!({ "article": article, "location": location, "minimum": minimum.map(num::qty) }))
}
