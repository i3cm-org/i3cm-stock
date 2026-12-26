//! Operations and hooks of the stock module, written against a small `Host` trait so that they can be
//! tested without the kernel. The component (`stock-ops`) implements `Host` on the kernel's
//! connection.
//!
//! Every booking is one order. It first holds the articles it touches, in the order of their ids, so
//! that two bookings of one article run one after the other. Then it works on the state in memory
//! (`book::Book`) and writes the result as the module's account. What the caller may do is asked
//! before, with the caller's own rights.

pub mod book;
pub mod counts;
pub mod handover;
pub mod loans;
pub mod moves;
pub mod num;
pub mod things;

use serde_json::{Map, Value, json};

pub const ARTICLE: &str = "catalog:Article";
pub const PART: &str = "catalog:Part";
pub const PRODUCT: &str = "catalog:Product";
pub const SET_ITEM: &str = "catalog:SetItem";
pub const ITEM: &str = "stock:Item";
pub const LOCATION: &str = "stock:Location";
pub const LEVEL: &str = "stock:Level";
pub const MOVEMENT: &str = "stock:Movement";
pub const THING: &str = "stock:Thing";
pub const LENDABLE: &str = "stock:Lendable";
pub const USED: &str = "stock:Used";
pub const LOAN: &str = "stock:Loan";
pub const HAND_OVER: &str = "stock:HandOver";
pub const HAND_OVER_LINE: &str = "stock:HandOverLine";
pub const COUNT: &str = "stock:Count";
pub const COUNT_LINE: &str = "stock:CountLine";
pub const SETTINGS: &str = "stock:Settings";
pub const PERSON: &str = "base:Person";

/// What the code needs from the kernel, checked against the rights of the handle's identity.
pub trait Host {
    fn me(&self) -> String;
    fn get(&self, id: &str) -> Result<Value, String>;
    /// Ids at a reference end, at most 500 from `offset`.
    fn ends(&self, id: &str, end: &str, offset: u32) -> Result<Vec<String>, String>;
    fn order(&self, ops: &Value) -> Result<Value, String>;
    fn may(&self, id: &str, art: &str) -> Result<bool, String>;
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String>;
    fn rooms(&self) -> Result<Value, String>;
    /// What still points at an object that is deleted, at most 100.
    fn blockers(&self, id: &str) -> Result<Value, String>;
    /// The calendar day in the tenant's zone.
    fn today(&self) -> Result<String, String>;
    /// A handle on the open order acting as the module's account.
    fn system(&self) -> Result<Box<dyn Host + '_>, String>;
}

pub fn run(host: &dyn Host, op: &str, p: &Value) -> Result<Value, String> {
    // the module's account writes the movements, so they name who asked for them
    let mut named = p.clone();
    if named.is_object() {
        named["_by"] = json!(host.me());
    }
    let p = &named;
    match op {
        "track" => moves::track(host, p),
        "receive" => moves::receive(host, p),
        "issue" => moves::issue(host, p),
        "transfer" => moves::transfer(host, p),
        "returnToSupplier" => moves::return_to_supplier(host, p),
        "adjustCost" => moves::adjust_cost(host, p),
        "setMinimum" => moves::set_minimum(host, p),
        "retire" => things::retire(host, p),
        "addThing" => things::add(host, p),
        "removeThing" => things::remove(host, p),
        "describeThing" => things::describe(host, p),
        "moveThing" => things::relocate(host, p),
        "recoverThing" => things::recover(host, p),
        "setLendable" => things::set_lendable(host, p),
        "releaseForSale" => things::release(host, p),
        "lend" => loans::lend(host, p),
        "takeBack" => loans::take_back(host, p),
        "writeOff" => loans::write_off(host, p),
        "handOver" => handover::hand_over(host, p),
        "handOut" => handover::hand_out(host, p),
        "cancelHandOver" => handover::cancel(host, p),
        "startCount" => counts::start(host, p),
        "countLine" => counts::count_line(host, p),
        "countThing" => counts::count_thing(host, p),
        "bookCount" => counts::book(host, p),
        "guardWrites" => guard_writes(host, p),
        "guardPerson" => loans::guard_person(host, p),
        "releasePerson" => loans::release_person(host, p),
        _ => Err(error(
            "stock.unknown_operation",
            404,
            "no such operation",
            "See docs/operations.md.",
            json!({ "op": op }),
        )),
    }
}

/// A module error as the kernel expects it.
pub fn error(id: &str, status: u16, description: &str, hint: &str, params: Value) -> String {
    json!({ "error_id": id, "status": status, "description": description, "hint": hint, "params": params }).to_string()
}

pub(crate) fn bad(what: &str, hint: &str) -> String {
    error(
        "stock.bad_parameter",
        400,
        &format!("`{what}` is missing or not valid"),
        hint,
        json!({ "parameter": what }),
    )
}

pub(crate) fn part<'a>(view: &'a Value, t: &str) -> Option<&'a Map<String, Value>> {
    view["parts"].as_array()?.iter().find(|p| p["type"] == t)?["attributes"].as_object()
}

pub(crate) fn first_end(view: &Value, end: &str) -> Option<String> {
    view["references"][end]
        .as_array()?
        .first()?
        .as_str()
        .map(String::from)
}

pub(crate) fn all_ends(host: &dyn Host, id: &str, end: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    loop {
        let page = host.ends(id, end, out.len() as u32)?;
        let n = page.len();
        out.extend(page);
        if n < 500 {
            return Ok(out);
        }
    }
}

pub(crate) fn text<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p[key].as_str().map(str::trim).filter(|s| !s.is_empty())
}

pub(crate) fn needed<'a>(p: &'a Value, key: &str) -> Result<&'a str, String> {
    text(p, key).ok_or_else(|| bad(key, "Pass it as text."))
}

/// A quantity above zero.
pub(crate) fn quantity(p: &Value, key: &str) -> Result<i128, String> {
    num::parse(&p[key], 3).filter(|q| *q > 0).ok_or_else(|| {
        bad(
            key,
            "Pass a quantity above zero with at most three decimals, as text.",
        )
    })
}

pub(crate) fn date(p: &Value, key: &str) -> Result<Option<String>, String> {
    let Some(d) = text(p, key) else {
        return Ok(None);
    };
    let b = d.as_bytes();
    let shape = b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        });
    if shape {
        Ok(Some(d.to_string()))
    } else {
        Err(bad(key, "Pass a day as YYYY-MM-DD."))
    }
}

/// What a caller may start, from least to most.
#[derive(Clone, Copy)]
pub(crate) enum Gate {
    User,
    Keeper,
    Manager,
}

pub(crate) fn room(host: &dyn Host, path: &str) -> Result<String, String> {
    host.rooms()?[path]
        .as_str()
        .map(String::from)
        .ok_or_else(|| {
            error(
                "stock.no_room",
                409,
                "a room of the module is missing",
                "Ask the operator to sync the module.",
                json!({ "room": path }),
            )
        })
}

pub(crate) fn allows(host: &dyn Host, gate: Gate) -> Result<bool, String> {
    let (path, t) = match gate {
        Gate::User => ("stock", MOVEMENT),
        Gate::Keeper => ("stock/loans", LOAN),
        Gate::Manager => ("stock", SETTINGS),
    };
    host.may(&room(host, path)?, &format!("create@{t}"))
}

pub(crate) fn require(host: &dyn Host, gate: Gate) -> Result<(), String> {
    if allows(host, gate)? {
        return Ok(());
    }
    let profile = match gate {
        Gate::User => "stock:user",
        Gate::Keeper => "stock:keeper",
        Gate::Manager => "stock:manager",
    };
    Err(error(
        "stock.not_allowed",
        422,
        "you may not do this in the stock",
        "Ask your administrator for the profile named here.",
        json!({ "profile": profile }),
    ))
}

/// Hook `before` on writing the module's types: only the module's account does. The hook runs in the
/// identity that writes.
fn guard_writes(host: &dyn Host, p: &Value) -> Result<Value, String> {
    let sys = host.system()?;
    if host.me() == sys.me() {
        return Ok(json!({}));
    }
    // the module cannot read an object of another module, so whoever takes it into the inventory
    // attaches the entry; the kernel has checked the right to do so
    if p["type"] == THING && p["on"] == "create" && p["op"]["op"] == "attach" {
        return things::guard_attach(host, sys.as_ref(), p);
    }
    // the hook also runs when another type of the same object is written: the article of a stock item
    // belongs to the catalogue
    let written = p["op"]["types"].as_object();
    if p["on"] == "update"
        && written.is_some_and(|w| !w.contains_key(p["type"].as_str().unwrap_or_default()))
    {
        return Ok(json!({}));
    }
    Err(error(
        "stock.written_by_module",
        409,
        "quantities, movements, things, loans and counts are written only by the stock module",
        "Use the operations of the stock module.",
        json!({ "type": p["type"], "on": p["on"] }),
    ))
}

#[cfg(test)]
mod tests;
