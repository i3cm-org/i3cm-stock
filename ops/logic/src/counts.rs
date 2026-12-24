//! Stocktaking: a list per location, counted line by line, booked at once.

use serde_json::{Map, Value, json};

use crate::book::{Book, check_location, within_limit};
use crate::{
    COUNT, COUNT_LINE, Gate, Host, ITEM, all_ends, bad, date, error, first_end, needed, num, part,
    require, room,
};

/// Most lines of one count: booking them is one order with a time limit.
const MAX_LINES: usize = 100;

/// `startCount` {location, day?}: one line per article at the location. Articles kept by
/// identifiers are left out and named in the answer.
pub fn start(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let location = needed(p, "location")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    check_location(sys, location, false)?;
    for count in crate::book::all(sys, COUNT, &json!({ "state": "open" }))? {
        if first_end(&sys.get(&count)?, "location").as_deref() == Some(location) {
            return Err(error(
                "stock.count_open",
                409,
                "a count of this location is still open",
                "Book it first.",
                json!({ "count": count }),
            ));
        }
    }
    let day = match date(p, "day")? {
        Some(d) => d,
        None => sys.today()?,
    };
    let (mut items, mut skipped) = (vec![], vec![]);
    for level in all_ends(sys, location, "levels")? {
        let Some(item) = first_end(&sys.get(&level)?, "item") else {
            continue;
        };
        let view = sys.get(&item)?;
        let serialized = part(&view, ITEM).and_then(|i| i.get("serialized")) == Some(&json!(true));
        if serialized {
            skipped.push(item)
        } else {
            items.push(item)
        }
    }
    if items.len() > MAX_LINES {
        return Err(error(
            "stock.count_too_large",
            422,
            "there are too many articles at this location for one count",
            "Divide the location into smaller ones.",
            json!({ "articles": items.len(), "most": MAX_LINES }),
        ));
    }
    let stock = room(sys, "stock")?;
    // the number of counts so far keeps names apart when one order starts two
    let n = all_ends(sys, location, "counts")?.len();
    let name = format!("count-{location}-{n}");
    let mut ops = vec![
        json!({ "op": "create", "ref": name, "room": stock, "types": { COUNT: { "day": day, "state": "open" } } }),
        json!({ "op": "link", "reference": format!("{COUNT}.location"), "from": name, "to": location }),
    ];
    for (n, item) in items.iter().enumerate() {
        let line = format!("{name}-{n}");
        ops.push(
            json!({ "op": "create", "ref": line, "room": stock, "types": { COUNT_LINE: {} } }),
        );
        ops.push(json!({ "op": "link", "reference": format!("{COUNT_LINE}.count"), "from": line, "to": name }));
        ops.push(json!({ "op": "link", "reference": format!("{COUNT_LINE}.item"), "from": line, "to": item }));
    }
    let done = sys.order(&Value::Array(ops))?;
    Ok(json!({ "count": done[name.as_str()], "lines": items.len(), "skipped": skipped }))
}

fn open_count(sys: &dyn Host, count: &str) -> Result<(Value, String), String> {
    let view = sys.get(count)?;
    let (Some(c), Some(location)) = (part(&view, COUNT), first_end(&view, "location")) else {
        return Err(bad("count", "Pass the id of a stock:Count."));
    };
    if c.get("state") != Some(&json!("open")) {
        return Err(error(
            "stock.count_booked",
            409,
            "the count is already booked",
            "Start a new count.",
            json!({ "count": count }),
        ));
    }
    Ok((view, location))
}

/// `countLine` {line, counted}: the difference to the stock now, so bookings between the start of
/// the count and this moment do no harm.
pub fn count_line(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let line = needed(p, "line")?;
    let counted = num::parse(&p["counted"], 3)
        .filter(|c| *c >= 0)
        .ok_or_else(|| bad("counted", "Pass a quantity of zero or more, as text."))?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let view = sys.get(line)?;
    let (Some(count), Some(item)) = (first_end(&view, "count"), first_end(&view, "item")) else {
        return Err(bad("line", "Pass the id of a stock:CountLine."));
    };
    let mut book = Book::open(sys, p, std::slice::from_ref(&item))?;
    let (_, location) = open_count(sys, &count)?;
    let expected = book.at(&item, &location)?;
    let difference = counted - expected;
    let corrections = book.corrections(&item, &location)?;
    book.push(json!({ "op": "update", "id": line, "types": { COUNT_LINE: { "counted": num::qty(counted), "expected": num::qty(expected), "corrections": corrections, "difference": num::qty(difference) } } }));
    book.close()?;
    Ok(json!({ "line": line, "difference": num::text(difference, 3) }))
}

/// `bookCount` {count, day?}: one movement per difference; lines not counted change nothing. The
/// count is frozen.
pub fn book(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let count = needed(p, "count")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut items = vec![];
    let lines = all_ends(sys, count, "lines")?;
    for line in &lines {
        items.extend(first_end(&sys.get(line)?, "item"));
    }
    let mut book = Book::open(sys, p, &items)?;
    let (_, location) = open_count(sys, count)?;
    let mut worth = vec![];
    let (mut corrected, mut open) = (0, 0);
    for line in &lines {
        let view = sys.get(line)?;
        let none = Map::new();
        let l = part(&view, COUNT_LINE).unwrap_or(&none);
        let (Some(item), Some(difference)) = (
            first_end(&view, "item"),
            l.get("difference").and_then(|d| num::parse(d, 3)),
        ) else {
            open += 1;
            continue;
        };
        // a correction since then has booked the same difference already
        let since = l.get("corrections").and_then(Value::as_i64);
        if since != Some(book.corrections(&item, &location)?)
            || book.at(&item, &location)? + difference < 0
        {
            return Err(error(
                "stock.count_outdated",
                409,
                "the stock was corrected, or too much taken out, since a line was counted",
                "Count this line again.",
                json!({ "line": line, "article": item }),
            ));
        }
        worth.push(book.correct(&item, &location, difference, Some("stocktaking"))?);
        corrected += usize::from(difference != 0);
    }
    within_limit(host, sys, &worth)?;
    book.push(json!({ "op": "update", "id": count, "types": { COUNT: { "state": "booked" } } }));
    book.push(json!({ "op": "freeze", "id": count }));
    book.close()?;
    Ok(json!({ "count": count, "corrected": corrected, "notCounted": open }))
}
