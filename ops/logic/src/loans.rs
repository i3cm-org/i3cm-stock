//! Handing out and taking back. What is lent leaves its location but stays in the totals of the
//! article until it is written off.

use serde_json::{Value, json};

use crate::book::{About, Book, check_location};
use crate::things::{self, Piece, check_lendable, mark_used, not_there, place, unplace};
use crate::{
    Gate, Host, LOAN, PERSON, THING, bad, date, error, first_end, needed, num, part, quantity,
    require, room, text,
};

/// `lend` {person, thing or article + location + quantity, dueOn?, day?}: one thing, wherever it is, or
/// a quantity of an article. Only what is marked as lendable.
pub fn lend(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let person = needed(p, "person")?;
    if part(&host.get(person)?, PERSON).is_none() {
        return Err(bad("person", "Pass the id of a base:Person."));
    }
    let due = date(p, "dueOn")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, item, thing, from, q) = match text(p, "thing") {
        Some(id) => {
            let (book, thing) = things::open(sys, p, id)?;
            things::check_seen(host, &thing)?;
            let elsewhere = |given: Option<&str>, is: &Option<String>| {
                given.is_some_and(|g| is.as_deref() != Some(g))
            };
            if thing.state != "available" || elsewhere(text(p, "location"), &thing.location) {
                return Err(not_there(&thing, text(p, "location")));
            }
            if elsewhere(text(p, "article"), &thing.item) {
                return Err(bad("article", "The thing is no piece of this article."));
            }
            if !p["quantity"].is_null() && quantity(p, "quantity")? != 1000 {
                return Err(bad("quantity", "A thing is lent as a whole."));
            }
            let (item, from) = (thing.item.clone(), thing.location.clone());
            (book, item, Some(thing), from, 1000)
        }
        None => {
            let (article, location) = (needed(p, "article")?, needed(p, "location")?);
            let q = quantity(p, "quantity")?;
            let mut book = Book::open(sys, p, &[article.to_string()])?;
            check_location(sys, location, false)?;
            if book.item(article).serialized {
                return Err(bad(
                    "thing",
                    "The article is kept with identifiers: name one thing.",
                ));
            }
            (book, Some(article.into()), None, Some(location.into()), q)
        }
    };
    check_lendable(sys, item.as_deref(), thing.as_ref())?;
    if due.as_ref().is_some_and(|d| *d < book.day) {
        return Err(bad("dueOn", "It lies before the day of the loan."));
    }
    if let Some(t) = &thing {
        leave(&mut book, t);
    }
    if let (Some(item), Some(from)) = (&item, &from) {
        book.take(item, from, q)?;
    }
    let id = thing.as_ref().map(|t| t.id.as_str());
    book.movement(
        "lend",
        item.as_deref(),
        q,
        About {
            from: from.as_deref(),
            thing: id,
            ..About::default()
        },
    );
    let mut v = json!({ "quantity": num::qty(q), "returned": "0.000", "lost": "0.000", "lentOn": book.day });
    if let Some(d) = due {
        v["dueOn"] = json!(d);
    }
    let r = book.local("loan");
    book.push(json!({ "op": "create", "ref": r, "room": room(sys, "stock/loans")?, "types": { LOAN: v } }));
    for (end, target) in [
        ("person", Some(person)),
        ("item", item.as_deref()),
        ("thing", id),
        ("from", from.as_deref()),
    ] {
        if let Some(t) = target {
            book.push(
                json!({ "op": "link", "reference": format!("{LOAN}.{end}"), "from": r, "to": t }),
            );
        }
    }
    let done = book.close()?;
    Ok(json!({ "loan": done[r.as_str()] }))
}

/// The thing goes to a person; from now on it is no longer new.
fn leave(book: &mut Book, thing: &Piece) {
    book.push(json!({ "op": "update", "id": thing.id, "types": { THING: { "state": "lent" } } }));
    if thing.location.is_some() {
        unplace(book, &thing.id);
    }
    mark_used(book, thing);
}

struct Open {
    /// None for a thing that belongs to no article.
    item: Option<String>,
    thing: Option<String>,
    returned: i128,
    lost: i128,
    outstanding: i128,
}

fn read(sys: &dyn Host, loan: &str) -> Result<Open, String> {
    let view = sys.get(loan)?;
    let Some(l) = part(&view, LOAN) else {
        return Err(bad("loan", "Pass the id of a stock:Loan."));
    };
    let n = |k: &str| l.get(k).and_then(|v| num::parse(v, 3)).unwrap_or(0);
    let (returned, lost) = (n("returned"), n("lost"));
    Ok(Open {
        item: first_end(&view, "item"),
        thing: first_end(&view, "thing"),
        returned,
        lost,
        outstanding: n("quantity") - returned - lost,
    })
}

/// Opens the booking of what was lent, then reads the loan again: another booking may have changed it
/// before the article or the thing was held.
fn open<'a>(sys: &'a dyn Host, p: &Value, loan: &str) -> Result<(Book<'a>, Open, i128), String> {
    let o = read(sys, loan)?;
    let own = if o.item.is_none() {
        o.thing.as_slice()
    } else {
        &[]
    };
    let book = Book::open_with(sys, p, o.item.as_slice(), own)?;
    let o = read(sys, loan)?;
    let q = if p["quantity"].is_null() {
        o.outstanding
    } else {
        quantity(p, "quantity")?
    };
    if q > o.outstanding || o.outstanding == 0 {
        return Err(error(
            "stock.not_outstanding",
            409,
            "less is outstanding on this loan",
            "Look at what is still outstanding.",
            json!({ "loan": loan, "outstanding": num::text(o.outstanding, 3) }),
        ));
    }
    if o.thing.is_some() && q != o.outstanding {
        return Err(bad(
            "quantity",
            "A single piece comes back or is lost as a whole.",
        ));
    }
    Ok((book, o, q))
}

fn settle(book: &mut Book, loan: &str, o: &Open, returned: i128, lost: i128) {
    let mut v =
        json!({ "returned": num::qty(o.returned + returned), "lost": num::qty(o.lost + lost) });
    if o.outstanding == returned + lost {
        v["closedOn"] = json!(book.day);
    }
    book.push(json!({ "op": "update", "id": loan, "types": { LOAN: v } }));
    // not frozen: a frozen loan would keep its person from ever being deleted
}

/// `takeBack` {loan, location, quantity?, condition?, day?}: all that is outstanding, or a part.
pub fn take_back(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (loan, location) = (needed(p, "loan")?, needed(p, "location")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, o, q) = open(sys, p, loan)?;
    check_location(sys, location, true)?;
    if let Some(t) = &o.thing {
        let mut v = json!({ "state": "available" });
        if let Some(c) = text(p, "condition") {
            v["condition"] = json!(c);
        }
        book.push(json!({ "op": "update", "id": t, "types": { THING: v } }));
        place(&mut book, t, location);
    }
    if let Some(item) = &o.item {
        book.put(item, location, q)?;
    }
    book.movement(
        "back",
        o.item.as_deref(),
        q,
        About {
            to: Some(location),
            thing: o.thing.as_deref(),
            ..About::default()
        },
    );
    settle(&mut book, loan, &o, q, 0);
    book.close()?;
    Ok(json!({ "loan": loan, "outstanding": num::text(o.outstanding - q, 3) }))
}

/// `writeOff` {loan, reason, quantity?, day?}: what does not come back leaves the totals.
pub fn write_off(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (loan, reason) = (needed(p, "loan")?, needed(p, "reason")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, o, q) = open(sys, p, loan)?;
    let mut cents = None;
    if let Some(item) = &o.item {
        let worth = book.worth(item, q);
        let money = book.money(item, worth.unwrap_or(0));
        crate::book::within_limit(host, sys, &[money])?;
        cents = worth.map(|w| -w);
        book.total(item, -q, cents);
    }
    if let Some(t) = &o.thing {
        book.push(json!({ "op": "update", "id": t, "types": { THING: { "state": "gone", "goneOn": book.day, "goneReason": reason } } }));
    }
    book.movement(
        "lost",
        o.item.as_deref(),
        q,
        About {
            thing: o.thing.as_deref(),
            cents,
            reason: Some(reason),
            ..About::default()
        },
    );
    settle(&mut book, loan, &o, 0, q);
    book.close()?;
    Ok(json!({ "loan": loan, "outstanding": num::text(o.outstanding - q, 3) }))
}

/// Hook `before` on deleting a person: not while something lent to them is outstanding.
pub fn guard_person(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let sys = host.system()?;
    let sys = sys.as_ref();
    let Some(person) = text(p, "id") else {
        return Ok(json!({}));
    };
    for loan in crate::all_ends(sys, person, "stockLoans")? {
        check_closed(sys, &loan, person)?;
    }
    Ok(json!({}))
}

fn check_closed(sys: &dyn Host, loan: &str, person: &str) -> Result<(), String> {
    if read(sys, loan)?.outstanding == 0 {
        return Ok(());
    }
    Err(error(
        "stock.person_has_loans",
        409,
        "something of the stock is still lent to this person",
        "Take it back or write it off first.",
        json!({ "person": person }),
    ))
}

/// Hook `after` on deleting a person: their closed loans let go of them, because the kernel deletes
/// nothing a live object still points at. The ends of a deleted object cannot be read. Each loan is
/// looked at again: one may have been made since `guard_person` looked.
pub fn release_person(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let sys = host.system()?;
    let sys = sys.as_ref();
    let Some(person) = text(p, "id") else {
        return Ok(json!({}));
    };
    let mut done: Vec<String> = vec![];
    loop {
        let found = sys.blockers(person)?;
        // one of an open transaction is not ours to end; the kernel refuses and names it
        let loans: Vec<String> = found["blockers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == crate::LOAN && b["transaction"].is_null())
            .filter_map(|b| b["object"].as_str().map(String::from))
            .filter(|l| !done.contains(l))
            .collect();
        if loans.is_empty() {
            return Ok(json!({}));
        }
        let mut ops = vec![];
        for loan in &loans {
            check_closed(sys, loan, person)?;
            ops.push(json!({ "op": "unlink", "id": loan, "end": "person", "target": person }));
        }
        sys.order(&json!(ops))?;
        done.extend(loans);
    }
}
