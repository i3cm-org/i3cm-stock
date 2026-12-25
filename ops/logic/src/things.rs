//! The inventory: single things, pieces of an article or not, and objects of other modules. Where a
//! thing is, whether it may be lent, and whether it may still be sold after it was.

use serde_json::{Value, json};

use crate::book::{About, Book, check_location};
use crate::num::Money;
use crate::{
    ARTICLE, Gate, Host, ITEM, LENDABLE, PRODUCT, THING, USED, bad, date, error, first_end, needed,
    part, require, room, text,
};

/// A thing as the module sees it.
pub(crate) struct Piece {
    pub id: String,
    /// The article it is a piece of.
    pub item: Option<String>,
    pub location: Option<String>,
    pub state: String,
    /// Whether it was lent, and then whether it was released for sale.
    pub used: Option<bool>,
    pub lendable: bool,
    named: bool,
}

pub(crate) fn read(sys: &dyn Host, id: &str) -> Result<Piece, String> {
    let view = sys.get(id)?;
    let Some(t) = part(&view, THING) else {
        return Err(bad("thing", "Pass the id of a stock:Thing."));
    };
    Ok(Piece {
        id: id.to_string(),
        item: first_end(&view, "item"),
        location: first_end(&view, "location"),
        state: t
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        used: part(&view, USED).map(|u| u.get("released") == Some(&json!(true))),
        lendable: part(&view, LENDABLE).is_some(),
        named: t.contains_key("name"),
    })
}

/// Opens the booking of a thing: its article is held, or the thing itself when it has none. Then the
/// thing is read again, since another booking may have changed it before.
pub(crate) fn open<'a>(
    sys: &'a dyn Host,
    p: &Value,
    id: &str,
) -> Result<(Book<'a>, Piece), String> {
    let item = read(sys, id)?.item;
    let own = if item.is_none() {
        vec![id.to_string()]
    } else {
        vec![]
    };
    let book = Book::open_with(sys, p, item.as_slice(), &own)?;
    Ok((book, read(sys, id)?))
}

impl Piece {
    /// Whether it is an entry at an object of another module: neither a piece nor named here.
    fn foreign(&self) -> bool {
        self.item.is_none() && !self.named
    }
}

/// Whether the view shows a part that does not belong to this module.
fn shows_more(view: &Value) -> bool {
    let mut parts = view["parts"].as_array().into_iter().flatten();
    parts.any(|p| !p["type"].as_str().unwrap_or_default().starts_with("stock:"))
}

/// Who works with an object of another module has to be able to read it there, not only its entry. A
/// manager need not: when that module is gone, someone has to be able to end the entry.
pub(crate) fn check_seen(host: &dyn Host, thing: &Piece) -> Result<(), String> {
    if !thing.foreign() || shows_more(&host.get(&thing.id)?) || crate::allows(host, Gate::Manager)?
    {
        return Ok(());
    }
    Err(error(
        "stock.thing_not_readable",
        422,
        "the thing belongs to another module, where you may not read it",
        "Ask for the right to read it there.",
        json!({ "thing": thing.id }),
    ))
}

pub(crate) fn not_there(thing: &Piece, location: Option<&str>) -> String {
    error(
        "stock.thing_not_there",
        409,
        "the thing is lent, gone, or not at this location",
        "Look up where it is or who has it.",
        json!({ "thing": thing.id, "location": location, "state": thing.state }),
    )
}

/// A piece of `item`, free at `location`.
pub(crate) fn free(sys: &dyn Host, id: &str, item: &str, location: &str) -> Result<Piece, String> {
    let thing = read(sys, id)?;
    if thing.state == "available"
        && thing.item.as_deref() == Some(item)
        && thing.location.as_deref() == Some(location)
    {
        return Ok(thing);
    }
    Err(not_there(&thing, Some(location)))
}

fn set(book: &mut Book, id: &str, v: Value) {
    book.push(json!({ "op": "update", "id": id, "types": { THING: v } }));
}

pub(crate) fn unplace(book: &mut Book, id: &str) {
    book.push(json!({ "op": "unlink", "id": id, "end": "location" }));
}

pub(crate) fn place(book: &mut Book, id: &str, location: &str) {
    book.push(json!({ "op": "link", "reference": format!("{THING}.location"), "from": id, "to": location }));
}

/// A thing that is on hand leaves for good: `issue` when someone takes it out, `lost` when it is
/// missing.
pub(crate) fn gone(
    book: &mut Book,
    thing: &Piece,
    kind: &str,
    key: Option<String>,
    reason: Option<&str>,
) -> Result<String, String> {
    if thing.state != "available" {
        return Err(not_there(thing, None));
    }
    if let (Some(item), Some(location)) = (&thing.item, &thing.location) {
        book.take(item, location, 1000)?;
        book.total(item, -1000, None);
    }
    let mut v = json!({ "state": "gone", "goneOn": book.day });
    if let Some(r) = reason {
        v["goneReason"] = json!(r);
    }
    set(book, &thing.id, v);
    if thing.location.is_some() {
        unplace(book, &thing.id);
    }
    Ok(book.movement(
        kind,
        thing.item.as_deref(),
        1000,
        About {
            from: thing.location.as_deref(),
            thing: Some(&thing.id),
            key,
            reason,
            ..About::default()
        },
    ))
}

/// Brings a thing that is on hand to a location.
pub(crate) fn bring(
    book: &mut Book,
    thing: &Piece,
    to: &str,
    reason: Option<&str>,
) -> Result<String, String> {
    if let Some(item) = &thing.item {
        if let Some(from) = &thing.location {
            book.take(item, from, 1000)?;
        }
        book.put(item, to, 1000)?;
    }
    if thing.location.is_some() {
        unplace(book, &thing.id);
    }
    place(book, &thing.id, to);
    Ok(book.movement(
        "transfer",
        thing.item.as_deref(),
        1000,
        About {
            from: thing.location.as_deref(),
            to: Some(to),
            thing: Some(&thing.id),
            reason,
            ..About::default()
        },
    ))
}

/// A thing that was gone is there again.
pub(crate) fn back(
    book: &mut Book,
    thing: &Piece,
    to: &str,
    reason: Option<&str>,
) -> Result<String, String> {
    if let Some(item) = &thing.item {
        if !book.item(item).serialized {
            return Err(error(
                "stock.not_serialized",
                409,
                "the article is now kept by quantity alone",
                "Receive it as a quantity.",
                json!({ "article": item, "thing": thing.id }),
            ));
        }
        book.put(item, to, 1000)?;
        book.total(item, 1000, None);
    }
    set(
        book,
        &thing.id,
        json!({ "state": "available", "goneOn": null, "goneReason": null }),
    );
    place(book, &thing.id, to);
    Ok(book.movement(
        "found",
        thing.item.as_deref(),
        1000,
        About {
            to: Some(to),
            thing: Some(&thing.id),
            reason,
            ..About::default()
        },
    ))
}

/// What a caller may say about a thing when it enters the inventory.
fn described(p: &Value) -> Result<Value, String> {
    let mut v = json!({});
    for k in ["identifier", "condition"] {
        if let Some(x) = text(p, k) {
            v[k] = json!(x);
        }
    }
    if let Some(d) = date(p, "acquiredOn")? {
        v["acquiredOn"] = json!(d);
    }
    if !p["cost"].is_null() {
        let cost = Money::parse(&p["cost"])
            .filter(|m| m.cents >= 0)
            .ok_or_else(|| bad("cost", "Pass {amount, currency}, not below zero."))?;
        v["cost"] = cost.json();
    }
    Ok(v)
}

fn may_add(host: &dyn Host, at: &str) -> Result<(), String> {
    if host.may(at, &format!("create@{THING}"))? {
        return Ok(());
    }
    Err(error(
        "stock.not_allowed",
        422,
        "you may not take things into the inventory",
        "Ask your administrator for the profile named here.",
        json!({ "profile": "stock:keeper" }),
    ))
}

/// `addThing` {object? or name?, identifier?, condition?, acquiredOn?, cost?, location?}: takes an
/// object of another module into the inventory, or a new thing that belongs to no article. Without a
/// location it is listed as lacking one. Pieces of an article come in with `receive`.
pub fn add(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let mut v = described(p)?;
    v["state"] = json!("available");
    let location = text(p, "location");
    let sys = host.system()?;
    let sys = sys.as_ref();
    let link = |from: &str, to: &str| json!({ "op": "link", "reference": format!("{THING}.location"), "from": from, "to": to });
    let Some(object) = text(p, "object") else {
        let stock = room(sys, "stock")?;
        may_add(host, &stock)?;
        v["name"] = json!(text(p, "name").ok_or_else(|| {
            bad(
                "name",
                "Name the thing, or pass the id of an object as `object`.",
            )
        })?);
        let mut ops =
            vec![json!({ "op": "create", "ref": "thing", "room": stock, "types": { THING: v } })];
        if let Some(l) = location {
            check_location(sys, l, true)?;
            ops.push(link("thing", l));
        }
        let done = sys.order(&Value::Array(ops))?;
        return Ok(json!({ "thing": done["thing"] }));
    };
    // the caller has to see the object; the module's account cannot, so the caller attaches the entry,
    // and the kernel decides whether they may
    let view = host.get(object)?;
    if text(p, "name").is_some() {
        return Err(bad("name", "The object has a name of its own."));
    }
    if part(&view, THING).is_some() {
        return Err(error(
            "stock.already_added",
            409,
            "the object is in the inventory already",
            "Use moveThing to say where it is.",
            json!({ "thing": object }),
        ));
    }
    if let Some(l) = location {
        check_location(sys, l, true)?;
    }
    host.order(&json!([{ "op": "attach", "id": object, "type": THING, "values": v }]))?;
    if let Some(l) = location {
        sys.order(&json!([link(object, l)]))?;
    }
    Ok(json!({ "thing": object }))
}

/// Types an entry in the inventory makes no sense at: they are kept elsewhere, or are no thing.
fn is_a_thing(view: &Value) -> bool {
    view["parts"].as_array().into_iter().flatten().all(|p| {
        let t = p["type"].as_str().unwrap_or_default();
        !(t.starts_with("stock:") || t.starts_with("catalog:") || t.starts_with("base:"))
    })
}

/// The one write that is not the module's own: a new entry at an object of another module, free and
/// without a name. Everything else about it is written by the operations.
pub(crate) fn guard_attach(host: &dyn Host, sys: &dyn Host, p: &Value) -> Result<Value, String> {
    let v = &p["op"]["types"][THING];
    let known = ["state", "identifier", "condition", "acquiredOn", "cost"];
    let plain = v["state"] == "available"
        && v.as_object()
            .is_some_and(|v| v.keys().all(|k| known.contains(&k.as_str())));
    // what the module cannot read may still be seen by the caller, who runs this hook
    let fits = p["id"].as_str().is_some_and(|id| {
        [host, sys]
            .iter()
            .all(|h| h.get(id).map_or(true, |v| is_a_thing(&v)))
    });
    if plain && fits {
        return Ok(json!({}));
    }
    Err(error(
        "stock.not_a_thing",
        409,
        "this object cannot enter the inventory in this way",
        "Use addThing with a single thing, not with an article, a person or an object of the stock.",
        json!({ "id": p["id"] }),
    ))
}

/// `removeThing` {thing}: takes back a mistake, as long as the thing has no history. A thing that
/// stands alone is deleted; an object of another module only loses its entry.
pub fn remove(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let id = needed(p, "thing")?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    let mut history = thing.item.is_some() || thing.used.is_some() || thing.state != "available";
    for end in ["movements", "loans", "countLines"] {
        history = history || !sys.ends(id, end, 0)?.is_empty();
    }
    if history {
        return Err(error(
            "stock.thing_has_history",
            409,
            "something was booked for this thing",
            "Retire it instead.",
            json!({ "thing": id }),
        ));
    }
    if thing.named {
        // deleting takes the parts of other modules with it
        if shows_more(&host.get(id)?) {
            return Err(error(
                "stock.thing_has_parts",
                409,
                "another module has attached something to this thing",
                "Remove it there first, or retire the thing.",
                json!({ "thing": id }),
            ));
        }
        book.push(json!({ "op": "delete", "id": id }));
    } else {
        if thing.lendable {
            book.push(json!({ "op": "detach", "id": id, "type": LENDABLE }));
        }
        if thing.location.is_some() {
            unplace(&mut book, id);
        }
        book.push(json!({ "op": "detach", "id": id, "type": THING }));
    }
    book.close()?;
    Ok(json!({ "thing": id, "deleted": thing.named }))
}

/// `describeThing` {thing, identifier?, condition?, acquiredOn?, cost?, name?}: a label put on
/// later, or a correction.
pub fn describe(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let id = needed(p, "thing")?;
    let mut v = described(p)?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    if let Some(name) = text(p, "name") {
        if !thing.named {
            return Err(bad(
                "name",
                "The thing is named by its article or by the module it belongs to.",
            ));
        }
        v["name"] = json!(name);
    }
    if v == json!({}) {
        return Err(bad("identifier", "Say what is to change."));
    }
    set(&mut book, id, v);
    book.close()?;
    Ok(json!({ "thing": id }))
}

/// `moveThing` {thing, location, reason?, day?}: says where a thing is that has no place yet, or
/// brings it to another one.
pub fn relocate(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (id, to) = (needed(p, "thing")?, needed(p, "location")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    check_location(sys, to, true)?;
    if thing.state != "available" {
        return Err(not_there(&thing, None));
    }
    if thing.location.as_deref() == Some(to) {
        return Err(bad("location", "The thing is there already."));
    }
    let r = bring(&mut book, &thing, to, text(p, "reason"))?;
    let done = book.close()?;
    Ok(json!({ "movement": done[r.as_str()] }))
}

/// `recoverThing` {thing, location, reason, day?}: what was gone is there again.
pub fn recover(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (id, to, reason) = (
        needed(p, "thing")?,
        needed(p, "location")?,
        needed(p, "reason")?,
    );
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    check_location(sys, to, true)?;
    if thing.state != "gone" {
        return Err(error(
            "stock.not_gone",
            409,
            "the thing is not gone",
            "Take it back when it is lent, or move it.",
            json!({ "thing": id, "state": thing.state }),
        ));
    }
    let r = back(&mut book, &thing, to, Some(reason))?;
    let done = book.close()?;
    Ok(json!({ "movement": done[r.as_str()] }))
}

/// `retire` {thing, reason, day?}: a thing that is on hand is no longer used.
pub fn retire(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (id, reason) = (needed(p, "thing")?, needed(p, "reason")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    let r = gone(&mut book, &thing, "issue", None, Some(reason))?;
    let done = book.close()?;
    Ok(json!({ "movement": done[r.as_str()] }))
}

/// Whether an article may be lent: it says so itself, or its base article does.
pub(crate) fn article_lendable(sys: &dyn Host, view: &Value) -> Result<bool, String> {
    if part(view, LENDABLE).is_some() {
        return Ok(true);
    }
    match first_end(view, "variantOf") {
        Some(base) => Ok(part(&sys.get(&base)?, LENDABLE).is_some()),
        None => Ok(false),
    }
}

/// Refuses to lend what is not marked for it, and a mere quantity of what is sold as well: nobody
/// could tell later which piece is no longer new.
pub(crate) fn check_lendable(
    sys: &dyn Host,
    article: Option<&str>,
    thing: Option<&Piece>,
) -> Result<(), String> {
    let mut lendable = thing.is_some_and(|t| t.lendable);
    if let Some(a) = article {
        let view = sys.get(a)?;
        lendable = article_lendable(sys, &view)?;
        if lendable && thing.is_none() && part(&view, PRODUCT).is_some() {
            return Err(error(
                "stock.needs_identifiers",
                409,
                "the article is sold as well, so only single pieces of it are lent",
                "Keep the article with identifiers.",
                json!({ "article": a }),
            ));
        }
    }
    if lendable {
        return Ok(());
    }
    Err(error(
        "stock.not_lendable",
        409,
        "this is not marked as something to lend",
        "Mark it with setLendable.",
        json!({ "article": article, "thing": thing.map(|t| &t.id) }),
    ))
}

/// `setLendable` {article or thing, lendable}: an article, also a base article for all its
/// variants, or a thing that belongs to no article.
pub fn set_lendable(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let want = p["lendable"]
        .as_bool()
        .ok_or_else(|| bad("lendable", "Pass true or false."))?;
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (id, is) = match (text(p, "article"), text(p, "thing")) {
        (Some(a), None) => {
            let view = sys.get(a)?;
            if part(&view, ARTICLE).is_none() {
                return Err(bad("article", "Pass the id of a catalog:Article."));
            }
            (a, part(&view, LENDABLE).is_some())
        }
        (None, Some(t)) => {
            let thing = read(sys, t)?;
            check_seen(host, &thing)?;
            if thing.item.is_some() {
                return Err(bad("thing", "Mark its article instead."));
            }
            (t, thing.lendable)
        }
        _ => return Err(bad("article", "Pass either an article or a thing.")),
    };
    if want && !is {
        sys.order(&json!([{ "op": "attach", "id": id, "type": LENDABLE, "values": {} }]))?;
    }
    if !want && is {
        sys.order(&json!([{ "op": "detach", "id": id, "type": LENDABLE }]))?;
    }
    Ok(json!({ "id": id, "lendable": want }))
}

/// Notes that a thing is lent: from the first time on it is used, and a release for sale ends.
pub(crate) fn mark_used(book: &mut Book, thing: &Piece) {
    let id = &thing.id;
    match thing.used {
        None => {
            let v = json!({ "since": book.day, "released": false });
            book.push(json!({ "op": "attach", "id": id, "type": USED, "values": v }));
        }
        Some(true) => {
            book.push(json!({ "op": "update", "id": id, "types": { USED: { "released": false } } }))
        }
        Some(false) => {}
    }
}

/// Refuses to hand out as sold what was lent before.
pub(crate) fn check_sale(thing: &Piece) -> Result<(), String> {
    if thing.used != Some(false) {
        return Ok(());
    }
    Err(error(
        "stock.was_lent",
        409,
        "the thing was lent before and is no longer new",
        "Choose another piece, or release this one with releaseForSale.",
        json!({ "thing": thing.id }),
    ))
}

/// `releaseForSale` {thing, reason, day?}: a thing that was lent may be sold as used, until it is
/// lent again.
pub fn release(host: &dyn Host, p: &Value) -> Result<Value, String> {
    require(host, Gate::Keeper)?;
    let (id, reason) = (needed(p, "thing")?, needed(p, "reason")?);
    let sys = host.system()?;
    let sys = sys.as_ref();
    let (mut book, thing) = open(sys, p, id)?;
    check_seen(host, &thing)?;
    if thing.used.is_none() || thing.state != "available" {
        return Err(error(
            "stock.not_to_release",
            409,
            "only a thing that was lent and is back is released for sale",
            "Take it back first; a thing that was never lent needs no release.",
            json!({ "thing": id, "state": thing.state }),
        ));
    }
    let mut v = json!({ "released": true, "releasedOn": book.day, "releaseReason": reason });
    if let Some(by) = text(p, "_by") {
        v["releasedBy"] = json!(by);
    }
    book.push(json!({ "op": "update", "id": id, "types": { USED: v } }));
    book.close()?;
    Ok(json!({ "thing": id }))
}

/// Most things looked at to say whether a new one is left.
const LOOK: usize = 200;

/// Whether an article kept with identifiers has pieces on hand, but none that may be sold as new.
/// Says nothing when there are too many to look at.
pub(crate) fn only_used(sys: &dyn Host, item: &str) -> Result<bool, String> {
    let ids = sys.ends(item, "things", 0)?;
    if ids.len() > LOOK {
        return Ok(false);
    }
    let mut some = false;
    for id in ids {
        let thing = read(sys, &id)?;
        if thing.state != "available" {
            continue;
        }
        if thing.used != Some(false) {
            return Ok(false);
        }
        some = true;
    }
    Ok(some)
}

/// Whether the article is kept with identifiers.
pub(crate) fn serialized(view: &Value) -> bool {
    part(view, ITEM).and_then(|i| i.get("serialized")) == Some(&json!(true))
}
