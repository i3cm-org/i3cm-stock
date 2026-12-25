//! Stocktaking: a list per location, counted line by line, booked at once.

use serde_json::{Map, Value, json};

use crate::book::{Book, check_location, within_limit};
use crate::things::{self, Piece};
use crate::{
    COUNT, COUNT_LINE, Gate, Host, all_ends, bad, date, error, first_end, needed, num, part,
    require, room,
};

/// Most lines of one count: booking them is one order with a time limit.
const MAX_LINES: usize = 100;

/// `startCount` {location, day?}: one line per article at the location, and one per single thing.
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
    let mut items = vec![];
    for level in all_ends(sys, location, "levels")? {
        let Some(item) = first_end(&sys.get(&level)?, "item") else {
            continue;
        };
        // pieces with an identifier are counted one by one
        if !things::serialized(&sys.get(&item)?) {
            items.push(item)
        }
    }
    let single = all_ends(sys, location, "things")?;
    fits(items.len() + single.len())?;
    let stock = room(sys, "stock")?;
    // the number of counts so far keeps names apart when one order starts two
    let n = all_ends(sys, location, "counts")?.len();
    let name = format!("count-{location}-{n}");
    let mut ops = vec![
        json!({ "op": "create", "ref": name, "room": stock, "types": { COUNT: { "day": day, "state": "open" } } }),
        json!({ "op": "link", "reference": format!("{COUNT}.location"), "from": name, "to": location }),
    ];
    let lines = [("item", &items), ("thing", &single)];
    let lines = lines
        .iter()
        .flat_map(|(end, ids)| ids.iter().map(move |id| (end, id)));
    for (n, (end, id)) in lines.enumerate() {
        let line = format!("{name}-{n}");
        ops.push(
            json!({ "op": "create", "ref": line, "room": stock, "types": { COUNT_LINE: {} } }),
        );
        ops.push(json!({ "op": "link", "reference": format!("{COUNT_LINE}.count"), "from": line, "to": name }));
        ops.push(json!({ "op": "link", "reference": format!("{COUNT_LINE}.{end}"), "from": line, "to": id }));
    }
    let done = sys.order(&Value::Array(ops))?;
    Ok(json!({ "count": done[name.as_str()], "lines": items.len() + single.len() }))
}

fn fits(lines: usize) -> Result<(), String> {
    if lines <= MAX_LINES {
        return Ok(());
    }
    Err(error(
        "stock.count_too_large",
        422,
        "there are too many articles and things at this location for one count",
        "Divide the location into smaller ones.",
        json!({ "lines": lines, "most": MAX_LINES }),
    ))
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

/// How often a thing was booked: when that changes after counting, its place is known from there.
fn moved(sys: &dyn Host, thing: &str) -> Result<usize, String> {
    Ok(all_ends(sys, thing, "movements")?.len())
}

/// `countLine` {line, counted or present}: the difference to the stock now, so bookings between the
/// start of the count and this moment do no harm. For a single thing: whether it is there.
pub fn count_line(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let line = needed(p, "line")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let view = sys.get(line)?;
    if let (Some(count), Some(thing)) = (first_end(&view, "count"), first_end(&view, "thing")) {
        let present = p["present"]
            .as_bool()
            .ok_or_else(|| bad("present", "Say whether the thing is there: true or false."))?;
        hold(sys, &count)?;
        let (book, _) = things::open(sys, p, &thing)?;
        return tick(book, sys, line, &thing, present);
    }
    let counted = num::parse(&p["counted"], 3)
        .filter(|c| *c >= 0)
        .ok_or_else(|| bad("counted", "Pass a quantity of zero or more, as text."))?;
    let (Some(count), Some(item)) = (first_end(&view, "count"), first_end(&view, "item")) else {
        return Err(bad("line", "Pass the id of a stock:CountLine."));
    };
    hold(sys, &count)?;
    let mut book = Book::open(sys, p, std::slice::from_ref(&item))?;
    let (_, location) = open_count(sys, &count)?;
    let expected = book.at(&item, &location)?;
    let difference = counted - expected;
    let corrections = book.corrections(&item, &location)?;
    book.push(json!({ "op": "update", "id": line, "types": { COUNT_LINE: { "counted": num::qty(counted), "expected": num::qty(expected), "corrections": corrections, "difference": num::qty(difference) } } }));
    book.close()?;
    Ok(json!({ "line": line, "difference": num::text(difference, 3) }))
}

fn tick(
    mut book: Book,
    sys: &dyn Host,
    line: &str,
    thing: &str,
    present: bool,
) -> Result<Value, String> {
    let n = moved(sys, thing)?;
    book.push(json!({ "op": "update", "id": line, "types": { COUNT_LINE: { "present": present, "corrections": n } } }));
    book.close()?;
    Ok(json!({ "line": line, "present": present }))
}

/// Holds an open count, always before its articles and things: writing a line waits for the count, so
/// the other order could end in a deadlock.
fn hold(sys: &dyn Host, count: &str) -> Result<(), String> {
    open_count(sys, count)?;
    sys.order(&json!([{ "op": "hold", "id": count }]))?;
    open_count(sys, count).map(|_| ())
}

/// `countThing` {count, thing}: a thing stands here that the list does not name. Booking the count
/// brings it here, also when it was thought to be gone.
pub fn count_thing(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (count, id) = (needed(p, "count")?, needed(p, "thing")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    hold(sys, count)?;
    let (mut book, thing) = things::open(sys, p, id)?;
    things::check_seen(host, &thing)?;
    if thing.state == "lent" {
        return Err(things::not_there(&thing, None));
    }
    let lines = all_ends(sys, count, "lines")?;
    for line in &lines {
        if first_end(&sys.get(line)?, "thing").as_deref() == Some(id) {
            return tick(book, sys, line, id, true);
        }
    }
    fits(lines.len() + 1)?;
    let n = moved(sys, id)?;
    let r = book.local("line");
    let room = book.room.clone();
    book.push(json!({ "op": "create", "ref": r, "room": room, "types": { COUNT_LINE: { "present": true, "corrections": n } } }));
    for (end, to) in [("count", count), ("thing", id)] {
        book.push(json!({ "op": "link", "reference": format!("{COUNT_LINE}.{end}"), "from": r, "to": to }));
    }
    let done = book.close()?;
    Ok(json!({ "line": done[r.as_str()], "present": true }))
}

/// Books what was found out about one thing; whether anything changed.
fn settle(book: &mut Book, thing: &Piece, present: bool, location: &str) -> Result<bool, String> {
    let here = thing.location.as_deref() == Some(location);
    let why = Some("stocktaking");
    match (thing.state.as_str(), present) {
        ("available", false) if here => things::gone(book, thing, "lost", None, why)?,
        ("available", true) if !here => things::bring(book, thing, location, why)?,
        ("gone", true) => things::back(book, thing, location, why)?,
        _ => return Ok(false),
    };
    Ok(true)
}

/// `bookCount` {count, day?}: one movement per difference; lines not counted change nothing. The
/// count is frozen.
pub fn book(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let count = needed(p, "count")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    hold(sys, count)?;
    let (mut items, mut single) = (vec![], vec![]);
    let lines = all_ends(sys, count, "lines")?;
    for line in &lines {
        let view = sys.get(line)?;
        items.extend(first_end(&view, "item"));
        if let Some(t) = first_end(&view, "thing") {
            match things::read(sys, &t)?.item {
                Some(item) => items.push(item),
                None => single.push(t),
            }
        }
    }
    let mut book = Book::open_with(sys, p, &items, &single)?;
    let (_, location) = open_count(sys, count)?;
    let mut worth = vec![];
    let (mut corrected, mut open) = (0, 0);
    for line in &lines {
        let view = sys.get(line)?;
        let none = Map::new();
        let l = part(&view, COUNT_LINE).unwrap_or(&none);
        if let Some(t) = first_end(&view, "thing") {
            let Some(present) = l.get("present").and_then(Value::as_bool) else {
                open += 1;
                continue;
            };
            // booked since it was counted: where it is now is known better from there
            if l.get("corrections").and_then(Value::as_u64) == Some(moved(sys, &t)? as u64) {
                let thing = things::read(sys, &t)?;
                corrected += usize::from(settle(&mut book, &thing, present, &location)?);
            }
            continue;
        }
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
