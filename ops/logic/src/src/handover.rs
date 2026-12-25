//! Goods that were sold and are still to be handed out. Another module, such as invoicing, asks for
//! it in its own order; what is handed out leaves the stock then, not with the invoice.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::book::{About, Book, all, check_location};
use crate::moves::{check_concerns, check_things, dissolve, things_of};
use crate::things::{check_sale, free, gone, only_used, serialized};
use crate::{
    Gate, HAND_OVER, HAND_OVER_LINE, Host, ITEM, all_ends, bad, date, error, first_end, needed,
    num, part, quantity, require, room, text,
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

/// Most lines of one call.
const MAX_LINES: usize = 200;

/// Asking and cancelling is for whoever works with the object it is for: who may make another object
/// of its type where it lies, such as someone who writes invoices, or a user of the stock. Reading it
/// is not enough, and an invoice that is already frozen can still be cancelled.
fn may_ask(host: &dyn Host, concerns: &str) -> Result<(), String> {
    let view = host.get(concerns)?;
    if crate::allows(host, Gate::User)? {
        return Ok(());
    }
    for t in view["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["type"].as_str())
    {
        if host.may(concerns, &format!("create@{t}"))? {
            return Ok(());
        }
    }
    Err(error(
        "stock.not_allowed",
        422,
        "you may not ask for goods for this object",
        "Ask someone who may make such objects, or for the profile named here.",
        json!({ "profile": "stock:user" }),
    ))
}

/// `handOver` {concerns, lines: [{article, quantity}], now?, location?, day?, key?}: what is to be
/// handed out for an invoice. With `now`, what is there leaves `location` at once and only the rest
/// stays open: an invoice does not fail because the shelf is empty. Without `now` nothing is booked
/// and no article is held.
pub fn hand_over(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let concerns = needed(p, "concerns")?;
    let now = if p["now"] == true {
        require(host, Gate::User)?;
        check_concerns(host, p)?;
        Some(needed(p, "location")?)
    } else {
        may_ask(host, concerns)?;
        None
    };
    let lines = p["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
    if lines.is_empty() || lines.len() > MAX_LINES {
        return Err(bad(
            "lines",
            "Pass 1 to 200 lines as [{article, quantity}].",
        ));
    }
    let sys = host.system()?;
    let sys = sys.as_ref();
    if let Some(key) = text(p, "key")
        && let Some(id) = all(sys, HAND_OVER, &json!({ "key": key }))?.first()
    {
        let view = sys.get(id)?;
        let was = part(&view, HAND_OVER).and_then(|h| h.get("concerns"));
        if was != Some(&json!(concerns)) {
            return Err(error(
                "stock.key_used",
                409,
                "the key belongs to another booking",
                "Use a key of its own for each booking.",
                json!({ "key": key }),
            ));
        }
        return Ok(json!({ "handOver": id, "repeated": true }));
    }
    let mut pieces: BTreeMap<String, i128> = BTreeMap::new();
    // articles of which only pieces are left that were lent before
    let mut used: Vec<String> = vec![];
    for line in lines {
        for (piece, q) in dissolve(sys, needed(line, "article")?, quantity(line, "quantity")?)? {
            // what is not kept in stock is nobody's task here
            let view = sys.get(&piece)?;
            if part(&view, ITEM).is_some() {
                if serialized(&view) && !pieces.contains_key(&piece) && only_used(sys, &piece)? {
                    used.push(piece.clone());
                }
                *pieces.entry(piece).or_insert(0) += q;
            }
        }
    }
    if pieces.is_empty() {
        return Ok(json!({ "handOver": null, "open": [] }));
    }
    let mut handed: BTreeMap<&str, i128> = BTreeMap::new();
    let mut book = None;
    if let Some(location) = now {
        check_location(sys, location, false)?;
        let ids: Vec<String> = pieces.keys().cloned().collect();
        let mut b = Book::open(sys, p, &ids)?;
        for (item, q) in &pieces {
            // a piece with an identifier has to be named, so it stays open
            let there = if b.item(item).serialized {
                0
            } else {
                b.at(item, location)?.min(*q)
            };
            if there > 0 {
                take(&mut b, item, location, there)?;
                handed.insert(item, there);
            }
        }
        book = Some(b);
    }
    let rest = |item: &str, q: i128| q - handed.get(item).copied().unwrap_or(0);
    let open: Vec<Value> = pieces
        .iter()
        .filter(|(i, q)| rest(i, **q) > 0)
        .map(|(i, q)| json!({ "article": i, "quantity": num::text(rest(i, *q), 3) }))
        .collect();
    let day = match date(p, "day")? {
        Some(d) => d,
        None => sys.today()?,
    };
    // the number so far keeps names apart when one order asks twice for the same object
    let n = all(sys, HAND_OVER, &json!({ "concerns": concerns }))?.len();
    let r = format!("hand-over-{concerns}-{n}");
    let stock = room(sys, "stock")?;
    let mut v = json!({ "day": day, "concerns": concerns, "state": if open.is_empty() { "done" } else { "open" } });
    if let Some(key) = text(p, "key") {
        v["key"] = json!(key);
    }
    let mut ops =
        vec![json!({ "op": "create", "ref": r, "room": stock, "types": { HAND_OVER: v } })];
    for (i, (item, q)) in pieces.iter().enumerate() {
        let line = format!("{r}-{i}");
        let h = handed.get(item.as_str()).copied().unwrap_or(0);
        ops.push(json!({ "op": "create", "ref": line, "room": stock, "types": { HAND_OVER_LINE: { "quantity": num::qty(*q), "handed": num::qty(h) } } }));
        ops.push(json!({ "op": "link", "reference": format!("{HAND_OVER_LINE}.handOver"), "from": line, "to": r }));
        ops.push(json!({ "op": "link", "reference": format!("{HAND_OVER_LINE}.item"), "from": line, "to": item }));
    }
    let done = match book {
        Some(mut b) => {
            for op in ops {
                b.push(op);
            }
            b.close()?
        }
        None => sys.order(&Value::Array(ops))?,
    };
    // whoever only asks learns nothing about sets and stock they could not read, but is told when what
    // they sell is no longer new
    if now.is_none() && !crate::allows(host, Gate::User)? {
        used.retain(|u| lines.iter().any(|l| text(l, "article") == Some(u)));
        return Ok(json!({ "handOver": done[r.as_str()], "onlyUsed": used }));
    }
    Ok(json!({ "handOver": done[r.as_str()], "open": open, "onlyUsed": used }))
}

fn line_rest(view: &Value) -> i128 {
    let n = |k: &str| {
        part(view, HAND_OVER_LINE)
            .and_then(|l| num::parse(l.get(k)?, 3))
            .unwrap_or(0)
    };
    n("quantity") - n("handed")
}

/// `handOut` {line, location, quantity?, things?, day?}: a line leaves the stock, as a whole or in
/// part. A piece that was lent before is refused until someone releases it.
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
    // first the hand-over, so that its lines and a cancellation run one after the other
    sys.order(&json!([{ "op": "hold", "id": whole }]))?;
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
    let things = things_of(p)?;
    check_things(book.item(&item).serialized, q, things.len(), "things")?;
    if things.is_empty() {
        take(&mut book, &item, location, q)?;
    }
    for id in &things {
        let thing = free(sys, id, &item, location)?;
        check_sale(&thing)?;
        gone(&mut book, &thing, "issue", None, Some("handed out"))?;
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
/// What was handed out comes back with `receive`. For whoever may ask.
pub fn cancel(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let concerns = needed(p, "concerns")?;
    may_ask(host, concerns)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut ids = all(
        sys,
        HAND_OVER,
        &json!({ "concerns": concerns, "state": "open" }),
    )?;
    ids.sort();
    if ids.is_empty() {
        return Ok(json!({ "cancelled": 0 }));
    }
    let holds = ids
        .iter()
        .map(|id| json!({ "op": "hold", "id": id }))
        .collect();
    sys.order(&Value::Array(holds))?;
    // someone may have handed out the rest before they were held
    ids = all(
        sys,
        HAND_OVER,
        &json!({ "concerns": concerns, "state": "open" }),
    )?;
    let ops: Vec<Value> = ids
        .iter()
        .map(|id| json!({ "op": "update", "id": id, "types": { HAND_OVER: { "state": "cancelled" } } }))
        .collect();
    if !ops.is_empty() {
        sys.order(&Value::Array(ops))?;
    }
    Ok(json!({ "cancelled": ids.len() }))
}
