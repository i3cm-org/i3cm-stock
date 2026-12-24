//! Handing out and taking back. What is lent leaves its location but stays in the totals of the
//! article until it is written off.

use serde_json::{Value, json};

use crate::book::{About, Book, check_location, free_unit};
use crate::{
    Gate, Host, LOAN, PERSON, UNIT, bad, date, error, first_end, needed, num, part, quantity,
    require, room, text,
};

/// `lend` {article, location, person, quantity?, unit?, dueOn?, day?}: one unit, or a quantity.
pub fn lend(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (article, location, person) = (
        needed(p, "article")?,
        needed(p, "location")?,
        needed(p, "person")?,
    );
    if part(&host.get(person)?, PERSON).is_none() {
        return Err(bad("person", "Pass the id of a base:Person."));
    }
    let unit = text(p, "unit");
    let q = if unit.is_some() && p["quantity"].is_null() {
        1000
    } else {
        quantity(p, "quantity")?
    };
    let due = date(p, "dueOn")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let mut book = Book::open(sys, p, &[article.to_string()])?;
    check_location(sys, location, false)?;
    if book.item(article).serialized != unit.is_some() || (unit.is_some() && q != 1000) {
        return Err(bad(
            "unit",
            "Name one unit for an article kept by identifiers, and none for any other.",
        ));
    }
    if due.as_ref().is_some_and(|d| *d < book.day) {
        return Err(bad("dueOn", "It lies before the day of the loan."));
    }
    if let Some(u) = unit {
        free_unit(sys, u, article, location)?;
        book.push(json!({ "op": "update", "id": u, "types": { UNIT: { "state": "lent" } } }));
        book.push(json!({ "op": "unlink", "id": u, "end": "location" }));
    }
    book.take(article, location, q)?;
    book.movement(
        "lend",
        article,
        q,
        About {
            from: Some(location),
            unit,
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
        ("item", Some(article)),
        ("unit", unit),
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

struct Open {
    unit: Option<String>,
    returned: i128,
    lost: i128,
    outstanding: i128,
}

fn read(sys: &dyn Host, loan: &str) -> Result<(String, Open), String> {
    let view = sys.get(loan)?;
    let (Some(l), Some(item)) = (part(&view, LOAN), first_end(&view, "item")) else {
        return Err(bad("loan", "Pass the id of a stock:Loan."));
    };
    let n = |k: &str| l.get(k).and_then(|v| num::parse(v, 3)).unwrap_or(0);
    let (returned, lost) = (n("returned"), n("lost"));
    let open = Open {
        unit: first_end(&view, "unit"),
        returned,
        lost,
        outstanding: n("quantity") - returned - lost,
    };
    Ok((item, open))
}

/// Opens the booking of a loan's article, then reads the loan again: another booking may have
/// changed it before the article was held.
fn open<'a>(
    sys: &'a dyn Host,
    p: &Value,
    loan: &str,
) -> Result<(Book<'a>, String, Open, i128), String> {
    let (item, _) = read(sys, loan)?;
    let book = Book::open(sys, p, std::slice::from_ref(&item))?;
    let (_, o) = read(sys, loan)?;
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
    if o.unit.is_some() && q != o.outstanding {
        return Err(bad(
            "quantity",
            "A single piece comes back or is lost as a whole.",
        ));
    }
    Ok((book, item, o, q))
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
    let (mut book, item, o, q) = open(sys, p, loan)?;
    check_location(sys, location, true)?;
    if let Some(u) = &o.unit {
        let mut v = json!({ "state": "available" });
        if let Some(c) = text(p, "condition") {
            v["condition"] = json!(c);
        }
        book.push(json!({ "op": "update", "id": u, "types": { UNIT: v } }));
        book.push(json!({ "op": "link", "reference": format!("{UNIT}.location"), "from": u, "to": location }));
    }
    book.put(&item, location, q)?;
    book.movement(
        "back",
        &item,
        q,
        About {
            to: Some(location),
            unit: o.unit.as_deref(),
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
    let (mut book, item, o, q) = open(sys, p, loan)?;
    let worth = book.worth(&item, q);
    let money = book.money(&item, worth.unwrap_or(0));
    crate::book::within_limit(host, sys, &[money])?;
    let cents = worth.map(|w| -w);
    book.total(&item, -q, cents);
    if let Some(u) = &o.unit {
        book.push(json!({ "op": "update", "id": u, "types": { UNIT: { "state": "gone", "goneOn": book.day, "goneReason": reason } } }));
    }
    book.movement(
        "lost",
        &item,
        q,
        About {
            unit: o.unit.as_deref(),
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
        if read(sys, &loan)?.1.outstanding > 0 {
            return Err(error(
                "stock.person_has_loans",
                409,
                "something of the stock is still lent to this person",
                "Take it back or write it off first.",
                json!({ "person": person }),
            ));
        }
    }
    Ok(json!({}))
}
