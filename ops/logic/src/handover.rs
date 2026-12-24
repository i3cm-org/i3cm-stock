//! Goods that were sold and are still to be handed out. Another module, such as invoicing, asks for
//! it in its own order; what is handed out leaves the stock then, not with the invoice.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::book::{About, Book, check_location};
use crate::moves::{check_concerns, check_units, dissolve, unit_gone, units_of};
use crate::{
    Gate, HAND_OVER, HAND_OVER_LINE, Host, ITEM, all_ends, bad, error, first_end, needed, num,
    part, quantity, require, text,
};

fn take(book: &mut Book, item: &str, location: &str, q: i128) -> Result<(), String> {
    let cents = book.worth(item, q).map(|c| -c);
    book.take(item, location, q)?;
    book.total(item, -q, cents);
    book.movement(
        "issue",
        item,
        q,
        About {
            from: Some(location),
            cents,
            reason: Some("handed out"),
            ..About::default()
        },
    );
    Ok(())
}

/// `handOver` {concerns, lines: [{article, quantity}], now?, location?, day?, key?}: what is to be
/// handed out for an invoice. With `now`, what is there leaves `location` at once and only the rest
/// stays open: an invoice does not fail because the shelf is empty. Without `now` nothing leaves the
/// stock, so anyone who can read `concerns` may ask: who writes invoices need not know the stock.
pub fn hand_over(host: &dyn Host, p: &Value) -> Result<Value, String> {
    if p["now"] == true {
        require(host, Gate::User)?;
    }
    let concerns = needed(p, "concerns")?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    if let Some(key) = text(p, "key") {
        let found = sys.query(HAND_OVER, &json!({ "equals": { "key": key } }))?;
        if let Some(id) = found[0]["id"].as_str() {
            return Ok(json!({ "handOver": id, "repeated": true }));
        }
    }
    let mut pieces: BTreeMap<String, i128> = BTreeMap::new();
    for line in p["lines"].as_array().into_iter().flatten() {
        for (piece, q) in dissolve(sys, needed(line, "article")?, quantity(line, "quantity")?)? {
            // what is not kept in stock is nobody's task here
            if part(&sys.get(&piece)?, ITEM).is_some() {
                *pieces.entry(piece).or_insert(0) += q;
            }
        }
    }
    if pieces.is_empty() {
        return Ok(json!({ "handOver": null, "open": [] }));
    }
    let now = if p["now"] == true {
        Some(needed(p, "location")?)
    } else {
        None
    };
    if let Some(l) = now {
        check_location(sys, l, false)?;
    }
    let ids: Vec<String> = pieces.keys().cloned().collect();
    let mut book = Book::open(sys, p, &ids)?;
    let mut handed: BTreeMap<&str, i128> = BTreeMap::new();
    if let Some(location) = now {
        for (item, q) in &pieces {
            // a piece with an identifier has to be named, so it stays open
            let there = if book.item(item).serialized {
                0
            } else {
                book.at(item, location)?.min(*q)
            };
            if there > 0 {
                take(&mut book, item, location, there)?;
                handed.insert(item, there);
            }
        }
    }
    let rest = |item: &str, q: i128| q - handed.get(item).copied().unwrap_or(0);
    let open: Vec<Value> = pieces
        .iter()
        .filter(|(i, q)| rest(i, **q) > 0)
        .map(|(i, q)| json!({ "article": i, "quantity": num::text(rest(i, *q), 3) }))
        .collect();
    let r = book.local("hand-over");
    let mut v = json!({ "day": book.day, "concerns": concerns, "state": if open.is_empty() { "done" } else { "open" } });
    if let Some(key) = text(p, "key") {
        v["key"] = json!(key);
    }
    let room = book.room.clone();
    book.push(json!({ "op": "create", "ref": r, "room": room, "types": { HAND_OVER: v } }));
    for (item, q) in &pieces {
        let line = book.local("hand-over-line");
        let h = handed.get(item.as_str()).copied().unwrap_or(0);
        book.push(json!({ "op": "create", "ref": line, "room": room, "types": { HAND_OVER_LINE: { "quantity": num::qty(*q), "handed": num::qty(h) } } }));
        book.push(json!({ "op": "link", "reference": format!("{HAND_OVER_LINE}.handOver"), "from": line, "to": r }));
        book.push(json!({ "op": "link", "reference": format!("{HAND_OVER_LINE}.item"), "from": line, "to": item }));
    }
    let done = book.close()?;
    Ok(json!({ "handOver": done[r.as_str()], "open": open }))
}

fn line_rest(view: &Value) -> i128 {
    let n = |k: &str| {
        part(view, HAND_OVER_LINE)
            .and_then(|l| num::parse(l.get(k)?, 3))
            .unwrap_or(0)
    };
    n("quantity") - n("handed")
}

/// `handOut` {line, location, quantity?, units?, day?}: a line leaves the stock, as a whole or in
/// part.
pub fn hand_out(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::User)?;
    let (line, location) = (needed(p, "line")?, needed(p, "location")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let view = sys.get(line)?;
    let (Some(item), Some(whole)) = (first_end(&view, "item"), first_end(&view, "handOver")) else {
        return Err(bad("line", "Pass the id of a stock:HandOverLine."));
    };
    check_location(sys, location, false)?;
    let mut book = Book::open(sys, p, std::slice::from_ref(&item))?;
    // read again: another booking may have changed it before the article was held
    let view = sys.get(line)?;
    let head = sys.get(&whole)?;
    let head = part(&head, HAND_OVER);
    let rest = line_rest(&view);
    let q = if p["quantity"].is_null() {
        rest
    } else {
        quantity(p, "quantity")?
    };
    let open = head.and_then(|h| h.get("state")) == Some(&json!("open"));
    if !open || q > rest || rest == 0 {
        return Err(error(
            "stock.not_to_hand_out",
            409,
            "less is still to be handed out",
            "Look at what is still open.",
            json!({ "line": line, "open": num::text(if open { rest } else { 0 }, 3) }),
        ));
    }
    book.concerns = head
        .and_then(|h| h.get("concerns"))
        .and_then(Value::as_str)
        .map(String::from);
    let units = units_of(p)?;
    check_units(book.item(&item).serialized, q, units.len(), "units")?;
    if units.is_empty() {
        take(&mut book, &item, location, q)?;
    }
    for unit in &units {
        unit_gone(&mut book, unit, &item, location, None, Some("handed out"))?;
    }
    let handed = part(&view, HAND_OVER_LINE)
        .and_then(|l| num::parse(l.get("handed")?, 3))
        .unwrap_or(0)
        + q;
    book.push(json!({ "op": "update", "id": line, "types": { HAND_OVER_LINE: { "handed": num::qty(handed) } } }));
    let mut others = 0;
    for other in all_ends(sys, &whole, "lines")?
        .iter()
        .filter(|l| *l != line)
    {
        others += line_rest(&sys.get(other)?);
    }
    if others == 0 && q == rest {
        book.push(
            json!({ "op": "update", "id": whole, "types": { HAND_OVER: { "state": "done" } } }),
        );
    }
    book.close()?;
    Ok(json!({ "line": line, "open": num::text(rest - q, 3) }))
}

/// `cancelHandOver` {concerns}: what is still open for this object is no longer to be handed out.
/// What was handed out comes back with `receive`. For anyone who can read `concerns`, like asking.
pub fn cancel(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let concerns = needed(p, "concerns")?;
    check_concerns(host, p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let found = sys.query(
        HAND_OVER,
        &json!({ "equals": { "concerns": concerns, "state": "open" } }),
    )?;
    let ops: Vec<Value> = found
        .as_array()
        .into_iter()
        .flatten()
        .map(|h| json!({ "op": "update", "id": h["id"], "types": { HAND_OVER: { "state": "cancelled" } } }))
        .collect();
    let n = ops.len();
    if n > 0 {
        sys.order(&Value::Array(ops))?;
    }
    Ok(json!({ "cancelled": n }))
}
