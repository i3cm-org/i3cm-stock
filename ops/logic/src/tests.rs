//! Tests against a small in-memory kernel that applies orders: objects, links with both ends,
//! unique values, and whether every write came from the module's account.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::*;

/// The opposite end of each reference.
const OPPOSITE: &[(&str, &str)] = &[
    ("stock:Level.item", "levels"),
    ("stock:Level.location", "levels"),
    ("stock:Movement.item", "movements"),
    ("stock:Movement.from", "outgoing"),
    ("stock:Movement.to", "incoming"),
    ("stock:Movement.thing", "movements"),
    ("stock:Thing.item", "things"),
    ("stock:Thing.location", "things"),
    ("stock:Loan.person", "stockLoans"),
    ("stock:Loan.item", "loans"),
    ("stock:Loan.thing", "loans"),
    ("stock:Loan.from", "loans"),
    ("stock:HandOverLine.handOver", "lines"),
    ("stock:HandOverLine.item", "handOverLines"),
    ("stock:Count.location", "counts"),
    ("stock:CountLine.count", "lines"),
    ("stock:CountLine.item", "countLines"),
    ("stock:CountLine.thing", "countLines"),
    ("catalog:SetItem.set", "setItems"),
    ("catalog:SetItem.article", "inSets"),
    ("catalog:Article.variantOf", "variants"),
];

/// Attributes by type.
type Object = BTreeMap<String, Map<String, Value>>;

/// Attributes a type declares in `i3cm/types/stock.ts`: a write naming any other fails on the kernel.
fn declared(t: &str) -> Vec<String> {
    let source = include_str!("../../../i3cm/types/stock.ts");
    let class = format!("class {} ", t.split_once(':').unwrap().1);
    let body = source
        .split_once(&class)
        .unwrap_or_else(|| panic!("{t} is not declared"))
        .1;
    let body = body.split_once("\n}").unwrap().0;
    body.lines()
        .filter(|l| !l.contains("Ref<") && !l.trim_start().starts_with(['*', '/']))
        .filter_map(|l| {
            let head = l.split_once([':'])?.0.trim_end_matches(['!', '?']);
            Some(head.split_whitespace().last()?.to_string())
        })
        .collect()
}

/// Whether the profile `system` of `i3cm/module.ts` gives `art` on the type.
fn system_may(art: &str, t: &str) -> bool {
    let source = include_str!("../../../i3cm/module.ts");
    let profile = source.split_once("{ name: \"system\", assign").unwrap().1;
    let profile = profile.split_once("] },\n];").unwrap().0;
    profile.lines().filter(|l| l.contains("sign:")).any(|l| {
        let (arts, types) = l.split_once("types:").unwrap();
        arts.contains(&format!("\"{art}\"")) && types.contains(&format!("\"{t}\""))
    })
}

#[derive(Default)]
struct Kernel {
    objects: RefCell<BTreeMap<String, Object>>,
    links: RefCell<Vec<(String, String, String)>>,
    held: RefCell<BTreeSet<String>>,
    refs: RefCell<BTreeMap<String, String>>,
    /// Profiles of the caller, by the type whose `create` they carry.
    gates: RefCell<Vec<&'static str>>,
    /// Types the caller cannot read.
    hidden: RefCell<Vec<&'static str>>,
}

struct Me<'a>(&'a Kernel, bool);

impl Kernel {
    fn add(&self, id: &str, t: &str, v: Value) {
        self.objects
            .borrow_mut()
            .entry(id.into())
            .or_default()
            .insert(t.into(), v.as_object().unwrap().clone());
    }
    fn link(&self, reference: &str, from: &str, to: &str) {
        assert!(
            OPPOSITE.iter().any(|(r, _)| *r == reference),
            "unknown reference {reference}"
        );
        self.links
            .borrow_mut()
            .push((reference.into(), from.into(), to.into()));
    }
    fn at(&self, id: &str, end: &str) -> Vec<String> {
        let mut out = vec![];
        for (r, from, to) in self.links.borrow().iter() {
            if from == id && r.split_once('.').unwrap().1 == end {
                out.push(to.clone());
            }
            let back = OPPOSITE.iter().find(|(x, _)| x == r).unwrap().1;
            if to == id && back == end {
                out.push(from.clone());
            }
        }
        out
    }
    fn attr(&self, id: &str, t: &str, a: &str) -> Value {
        self.objects.borrow()[id][t]
            .get(a)
            .cloned()
            .unwrap_or(Value::Null)
    }
    fn all(&self, t: &str) -> Vec<String> {
        self.objects
            .borrow()
            .iter()
            .filter(|(_, o)| o.contains_key(t))
            .map(|(id, _)| id.clone())
            .collect()
    }
    fn run(&self, op: &str, p: Value) -> Result<Value, Value> {
        self.refs.borrow_mut().clear();
        self.held.borrow_mut().clear();
        self.step(op, p)
    }
    /// One more operation in the open order: local names stay taken.
    fn step(&self, op: &str, p: Value) -> Result<Value, Value> {
        self.held.borrow_mut().clear();
        // an order that fails leaves nothing behind
        let (o, l) = (self.objects.borrow().clone(), self.links.borrow().clone());
        super::run(&Me(self, false), op, &p).map_err(|e| {
            *self.objects.borrow_mut() = o;
            *self.links.borrow_mut() = l;
            serde_json::from_str(&e).unwrap()
        })
    }
    fn total(&self, article: &str) -> (Value, Value) {
        (
            self.attr(article, ITEM, "quantity"),
            self.attr(article, ITEM, "value")["amount"].clone(),
        )
    }
    fn level(&self, article: &str, location: &str) -> Value {
        let pair = json!(format!("{article}:{location}"));
        let id = self
            .all(LEVEL)
            .into_iter()
            .find(|l| self.attr(l, LEVEL, "pair") == pair)
            .unwrap();
        self.attr(&id, LEVEL, "quantity")
    }
    /// Levels and open loans of every article add up to its total, and nothing is below zero.
    fn sound(&self) {
        for article in self.all(ITEM) {
            let n = |id: &str, t: &str, a: &str| num::parse(&self.attr(id, t, a), 3).unwrap();
            let levels: i128 = self
                .at(&article, "levels")
                .iter()
                .map(|l| {
                    let q = n(l, LEVEL, "quantity");
                    assert!(q >= 0);
                    q
                })
                .sum();
            let lent: i128 = self
                .at(&article, "loans")
                .iter()
                .map(|l| n(l, LOAN, "quantity") - n(l, LOAN, "returned") - n(l, LOAN, "lost"))
                .sum();
            assert_eq!(levels + lent, n(&article, ITEM, "quantity"), "{article}");
            if self.attr(&article, ITEM, "tracking") == "value" {
                let moved: i128 = self
                    .at(&article, "movements")
                    .iter()
                    .filter_map(|m| num::parse(&self.attr(m, MOVEMENT, "value")["amount"], 2))
                    .sum();
                // before the first receipt there is no value yet
                let value = num::parse(&self.total(&article).1, 2).unwrap_or(0);
                assert_eq!(moved, value, "{article}");
            }
        }
    }
}

impl Me<'_> {
    /// The write names only declared attributes and the module's account may do it.
    fn known(&self, t: &str, v: &Value, art: &str) {
        let names = declared(t);
        for k in v.as_object().unwrap().keys() {
            assert!(names.contains(k), "{t} has no attribute {k}");
        }
        assert!(system_may(art, t), "the module's account may not {art} {t}");
    }
}

impl Host for Me<'_> {
    fn me(&self) -> String {
        if self.1 {
            "system".into()
        } else {
            "caller".into()
        }
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        let objects = self.0.objects.borrow();
        let Some(o) = objects.get(id) else {
            return Err(error(
                "object.not_found",
                404,
                "not found",
                "",
                json!({ "id": id }),
            ));
        };
        let readable = |t: &str| {
            if self.1 {
                system_may("read", t)
            } else {
                !self.0.hidden.borrow().contains(&t)
            }
        };
        let parts: Vec<Value> = o
            .iter()
            .filter(|(t, _)| readable(t))
            .map(|(t, a)| json!({ "type": t, "attributes": a }))
            .collect();
        if parts.is_empty() {
            return Err(error(
                "object.not_found",
                404,
                "not found",
                "",
                json!({ "id": id }),
            ));
        }
        let mut refs = json!({});
        for (r, back) in OPPOSITE {
            for end in [r.split_once('.').unwrap().1, back] {
                let ids = self.0.at(id, end);
                if !ids.is_empty() {
                    refs[end] = json!(ids);
                }
            }
        }
        Ok(json!({ "id": id, "parts": parts, "references": refs }))
    }
    fn ends(&self, id: &str, end: &str, offset: u32) -> Result<Vec<String>, String> {
        // the kernel refuses an end the object cannot have
        let has = |t: &str| self.0.objects.borrow()[id].contains_key(t);
        let fits = match end {
            "setItems" => has(PRODUCT),
            "variants" => has(ARTICLE),
            "levels" => has(ITEM) || has(LOCATION),
            "counts" => has(LOCATION),
            "lines" => has(COUNT) || has(HAND_OVER),
            "things" => has(ITEM) || has(LOCATION),
            "loans" => has(ITEM) || has(LOCATION) || has(THING),
            "movements" | "countLines" => has(ITEM) || has(THING),
            _ => true,
        };
        if !fits {
            return Err(error(
                "reference.unknown_end",
                400,
                "the object has no such end",
                "",
                json!({ "end": end }),
            ));
        }
        Ok(self
            .0
            .at(id, end)
            .into_iter()
            .skip(offset as usize)
            .take(500)
            .collect())
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        if !self.1 {
            // the one write of a caller: an entry of the inventory, which the hook lets through
            let op = &ops[0];
            assert_eq!(
                (&op["op"], &op["type"]),
                (&json!("attach"), &json!(THING)),
                "{ops}"
            );
            if !self.0.gates.borrow().contains(&THING) {
                return Err(error("rights.denied", 403, "not allowed", "", json!({})));
            }
            super::run(self, "guardWrites", &attach(&op["id"], &op["values"]))?;
        }
        let mut created = json!({});
        let id = |v: &Value| -> String {
            let s = v.as_str().unwrap();
            self.0
                .refs
                .borrow()
                .get(s)
                .cloned()
                .unwrap_or_else(|| s.to_string())
        };
        for op in ops.as_array().unwrap() {
            match op["op"].as_str().unwrap() {
                "hold" => {
                    let target = id(&op["id"]);
                    let first = self.0.held.borrow().is_empty();
                    let count = self.0.objects.borrow()[&target].contains_key(COUNT);
                    assert!(first || !count, "a count is held before all else");
                    self.0.held.borrow_mut().insert(target);
                }
                "create" => {
                    let r = op["ref"].as_str().unwrap();
                    let new = format!("o{}", self.0.objects.borrow().len());
                    assert!(
                        self.0
                            .refs
                            .borrow_mut()
                            .insert(r.into(), new.clone())
                            .is_none(),
                        "local name used twice: {r}"
                    );
                    created[r] = json!(new);
                    for (t, v) in op["types"].as_object().unwrap() {
                        self.known(t, v, "create");
                        for unique in ["pair", "key", "identifier"] {
                            let Some(x) = v.get(unique) else { continue };
                            if self
                                .0
                                .all(t)
                                .iter()
                                .any(|o| self.0.attr(o, t, unique) == *x)
                            {
                                return Err(error(
                                    "integrity.not_unique",
                                    409,
                                    "not unique",
                                    "",
                                    json!({ "attribute": unique }),
                                ));
                            }
                        }
                        self.0.add(&new, t, v.clone());
                    }
                }
                "update" => {
                    let target = id(&op["id"]);
                    for (t, v) in op["types"].as_object().unwrap() {
                        self.known(t, v, "write");
                        if t == COUNT_LINE {
                            let whole = self.0.at(&target, "count")[0].clone();
                            assert!(self.0.held.borrow().contains(&whole), "a line of {whole}");
                        }
                        if [ITEM, LEVEL, THING, USED].contains(&t.as_str()) {
                            let item = if t == ITEM {
                                target.clone()
                            } else {
                                let items = self.0.at(&target, "item");
                                items.first().unwrap_or(&target).clone()
                            };
                            assert!(
                                self.0.held.borrow().contains(&item),
                                "written without holding {item}"
                            );
                        }
                        let mut o = self.0.objects.borrow_mut();
                        let a = o.get_mut(&target).unwrap().get_mut(t).unwrap();
                        for (k, x) in v.as_object().unwrap() {
                            if x.is_null() {
                                a.remove(k);
                            } else {
                                a.insert(k.clone(), x.clone());
                            }
                        }
                    }
                }
                "attach" => {
                    let t = op["type"].as_str().unwrap();
                    self.known(t, &op["values"], "create");
                    self.0.add(&id(&op["id"]), t, op["values"].clone());
                }
                "detach" => {
                    let t = op["type"].as_str().unwrap();
                    assert!(system_may("delete", t));
                    let mut o = self.0.objects.borrow_mut();
                    o.get_mut(&id(&op["id"])).unwrap().remove(t).unwrap();
                }
                "delete" => {
                    let gone = self.0.objects.borrow_mut().remove(&id(&op["id"])).unwrap();
                    assert!(gone.keys().all(|t| system_may("delete", t)));
                    let gone = id(&op["id"]);
                    self.0
                        .links
                        .borrow_mut()
                        .retain(|(_, f, t)| *f != gone && *t != gone);
                }
                "link" => {
                    let to = id(&op["to"]);
                    let readable = self.0.objects.borrow()[&to]
                        .keys()
                        .any(|t| system_may("read", t));
                    assert!(readable, "linking needs read on {to}");
                    self.0
                        .link(op["reference"].as_str().unwrap(), &id(&op["from"]), &to);
                }
                "unlink" => {
                    let (from, end) = (id(&op["id"]), op["end"].as_str().unwrap());
                    self.0
                        .links
                        .borrow_mut()
                        .retain(|(r, f, _)| !(*f == from && r.split_once('.').unwrap().1 == end));
                }
                "freeze" => {
                    let types = self.0.objects.borrow()[&id(&op["id"])]
                        .keys()
                        .cloned()
                        .collect::<Vec<_>>();
                    assert!(
                        types.iter().all(|t| system_may("freeze", t)),
                        "freezing {types:?}"
                    );
                }
                other => panic!("operation {other}"),
            }
        }
        Ok(created)
    }
    fn may(&self, _id: &str, art: &str) -> Result<bool, String> {
        Ok(self
            .0
            .gates
            .borrow()
            .iter()
            .any(|t| art == format!("create@{t}")))
    }
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String> {
        let found: Vec<Value> = self
            .0
            .all(t)
            .into_iter()
            .filter(|o| {
                filter["equals"]
                    .as_object()
                    .is_none_or(|e| e.iter().all(|(k, v)| self.0.attr(o, t, k) == *v))
            })
            .map(|id| json!({ "id": id }))
            .collect();
        Ok(if filter["equals"].is_object() {
            json!(found)
        } else {
            json!({ "items": found, "next": null })
        })
    }
    fn rooms(&self) -> Result<Value, String> {
        Ok(json!({ "stock": "r1", "stock/loans": "r2" }))
    }
    fn blockers(&self, id: &str) -> Result<Value, String> {
        assert!(!self.0.objects.borrow().contains_key(id), "{id} is deleted");
        let links = self.0.links.borrow();
        let found: Vec<Value> = links
            .iter()
            .filter(|(_, _, to)| to == id)
            .take(100)
            .map(|(r, from, _)| json!({ "object": from, "type": r.split_once('.').unwrap().0 }))
            .collect();
        Ok(json!({ "blockers": found }))
    }
    fn today(&self) -> Result<String, String> {
        Ok("2027-01-15".into())
    }
    fn system(&self) -> Result<Box<dyn Host + '_>, String> {
        Ok(Box::new(Me(self.0, true)))
    }
}

/// What the hook is told when an entry of the inventory is attached.
fn attach(id: &Value, values: &Value) -> Value {
    json!({ "phase": "before", "on": "create", "type": THING, "id": id, "op": { "op": "attach", "id": id, "types": { THING: values } } })
}

/// A club with an office and an equipment room, shirts kept with value, paper by quantity, keys by
/// identifier, and a caller who may do everything.
fn club() -> Kernel {
    let k = Kernel::default();
    *k.gates.borrow_mut() = vec![MOVEMENT, LOAN, SETTINGS, THING];
    for a in ["shirt", "paper", "key", "mug", "set", "talk"] {
        k.add(
            a,
            ARTICLE,
            json!({ "name": a, "unit": "piece", "active": true }),
        );
        if a == "set" {
            k.add(a, PRODUCT, json!({}));
        } else {
            k.add(a, PART, json!({ "stocked": a != "talk" }));
        }
    }
    k.add(
        "office",
        LOCATION,
        json!({ "name": "Office", "active": true }),
    );
    k.add("shed", LOCATION, json!({ "name": "Shed", "active": true }));
    k.add("yilmaz", PERSON, json!({ "lastName": "Yilmaz" }));
    k.run("track", json!({ "article": "shirt", "tracking": "value" }))
        .unwrap();
    k.run(
        "track",
        json!({ "article": "paper", "tracking": "quantity" }),
    )
    .unwrap();
    k.run(
        "track",
        json!({ "article": "key", "tracking": "quantity", "serialized": true }),
    )
    .unwrap();
    for a in ["shirt", "paper", "key"] {
        k.run("setLendable", json!({ "article": a, "lendable": true }))
            .unwrap();
    }
    k
}

fn eur(a: &str) -> Value {
    json!({ "amount": a, "currency": "EUR" })
}

fn shirts(k: &Kernel, q: &str, cost: &str) {
    k.run(
        "receive",
        json!({ "article": "shirt", "location": "office", "quantity": q, "unitCost": eur(cost) }),
    )
    .unwrap();
}

fn paper(k: &Kernel, q: &str) {
    k.run(
        "receive",
        json!({ "article": "paper", "location": "office", "quantity": q }),
    )
    .unwrap();
}

#[test]
fn numbers() {
    assert_eq!(num::parse(&json!("12.5"), 3), Some(12500));
    assert_eq!(num::parse(&json!("-0.05"), 2), Some(-5));
    assert_eq!(num::parse(&json!(3), 3), Some(3000));
    for bad in ["", "-", "1.2345", "1,5", "1e3", ".5"] {
        assert_eq!(num::parse(&json!(bad), 3), None, "{bad}");
    }
    assert_eq!(num::text(-5, 2), "-0.05");
    assert_eq!(num::share(100, 1, 3), 33);
    assert_eq!(num::share(-1, 1, 2), -1);
}

#[test]
fn average_cost_moves_with_receipts_and_not_with_issues() {
    let k = club();
    shirts(&k, "40", "8");
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "30" }),
    )
    .unwrap();
    assert_eq!(k.total("shirt"), (json!("10.000"), json!("80.00")));
    shirts(&k, "30", "10");
    assert_eq!(k.total("shirt"), (json!("40.000"), json!("380.00")));
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "2" }),
    )
    .unwrap();
    assert_eq!(k.total("shirt"), (json!("38.000"), json!("361.00")));
    k.sound();
}

#[test]
fn the_last_piece_takes_the_rest_of_the_value() {
    let k = club();
    shirts(&k, "3", "3.3333");
    assert_eq!(k.total("shirt").1, "10.00");
    for _ in 0..3 {
        k.run(
            "issue",
            json!({ "article": "shirt", "location": "office", "quantity": "1" }),
        )
        .unwrap();
    }
    assert_eq!(k.total("shirt"), (json!("0.000"), json!("0.00")));
    k.sound();
}

#[test]
fn nothing_falls_below_zero() {
    let k = club();
    paper(&k, "2");
    let e = k
        .run(
            "issue",
            json!({ "article": "paper", "location": "office", "quantity": "3" }),
        )
        .unwrap_err();
    assert_eq!(
        (&e["error_id"], &e["params"]["available"]),
        (&json!("stock.not_enough"), &json!("2.000"))
    );
    assert_eq!(k.level("paper", "office"), "2.000");
}

#[test]
fn more_on_the_shelf_than_booked() {
    let k = club();
    paper(&k, "2");
    k.run(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "3", "left": "2" }),
    )
    .unwrap();
    assert_eq!(k.level("paper", "office"), "2.000");
    // less than booked is corrected as well
    k.run(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "1", "left": "0" }),
    )
    .unwrap();
    assert_eq!(k.level("paper", "office"), "0.000");
    k.sound();
}

#[test]
fn corrections_above_the_limit_need_a_manager() {
    let k = club();
    k.add(
        "settings",
        SETTINGS,
        json!({ "correctionLimit": eur("20") }),
    );
    shirts(&k, "10", "10");
    *k.gates.borrow_mut() = vec![MOVEMENT];
    let p = json!({ "article": "shirt", "location": "office", "quantity": "1", "left": "6" });
    assert_eq!(
        k.run("issue", p.clone()).unwrap_err()["error_id"],
        "stock.over_limit"
    );
    assert_eq!(k.total("shirt").0, "10.000");
    *k.gates.borrow_mut() = vec![MOVEMENT, SETTINGS];
    k.run("issue", p).unwrap();
    assert_eq!(k.total("shirt"), (json!("6.000"), json!("60.00")));
    k.sound();
}

#[test]
fn a_key_books_once() {
    let k = club();
    let p = json!({ "article": "paper", "location": "office", "quantity": "5", "key": "gr-1" });
    let first = k.run("receive", p.clone()).unwrap();
    let again = k.run("receive", p).unwrap();
    assert_eq!(
        (&again["movement"], &again["repeated"]),
        (&first["movement"], &json!(true))
    );
    assert_eq!(k.level("paper", "office"), "5.000");
}

#[test]
fn minimum_marks_the_level() {
    let k = club();
    paper(&k, "6");
    k.run(
        "setMinimum",
        json!({ "article": "paper", "location": "office", "minimum": "5" }),
    )
    .unwrap();
    let level = k.all(LEVEL)[0].clone();
    assert_eq!(k.attr(&level, LEVEL, "below"), false);
    k.run(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "2" }),
    )
    .unwrap();
    assert_eq!(k.attr(&level, LEVEL, "below"), true);
    paper(&k, "1");
    assert_eq!(k.attr(&level, LEVEL, "below"), false);
}

#[test]
fn transfer_keeps_value_and_totals() {
    let k = club();
    shirts(&k, "10", "8");
    k.run(
        "transfer",
        json!({ "article": "shirt", "from": "office", "to": "shed", "quantity": "4" }),
    )
    .unwrap();
    assert_eq!(
        (k.level("shirt", "office"), k.level("shirt", "shed")),
        (json!("6.000"), json!("4.000"))
    );
    assert_eq!(k.total("shirt"), (json!("10.000"), json!("80.00")));
    k.sound();
}

#[test]
fn a_dearer_invoice_is_split_between_stock_and_expense() {
    let k = club();
    shirts(&k, "10", "8");
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "4" }),
    )
    .unwrap();
    let r = k
        .run(
            "adjustCost",
            json!({ "article": "shirt", "quantity": "10", "difference": eur("5") }),
        )
        .unwrap();
    assert_eq!(
        (&r["kept"]["amount"], &r["expensed"]["amount"]),
        (&json!("3.00"), &json!("2.00"))
    );
    assert_eq!(k.total("shirt"), (json!("6.000"), json!("51.00")));
    // the value never falls below zero
    let r = k
        .run(
            "adjustCost",
            json!({ "article": "shirt", "quantity": "6", "difference": eur("-60") }),
        )
        .unwrap();
    assert_eq!(
        (&r["kept"]["amount"], &r["expensed"]["amount"]),
        (&json!("-51.00"), &json!("-9.00"))
    );
    k.sound();
}

#[test]
fn a_set_leaves_by_its_parts_or_not_at_all() {
    let k = club();
    k.run("track", json!({ "article": "mug", "tracking": "quantity" }))
        .unwrap();
    for (n, (a, q)) in [("shirt", "1"), ("mug", "2"), ("talk", "1")]
        .iter()
        .enumerate()
    {
        let id = format!("line{n}");
        k.add(&id, SET_ITEM, json!({ "quantity": q }));
        k.link("catalog:SetItem.set", &id, "set");
        k.link("catalog:SetItem.article", &id, a);
    }
    shirts(&k, "5", "8");
    k.run(
        "receive",
        json!({ "article": "mug", "location": "office", "quantity": "5" }),
    )
    .unwrap();
    let r = k
        .run(
            "issue",
            json!({ "article": "set", "location": "office", "quantity": "2", "key": "inv-1" }),
        )
        .unwrap();
    assert_eq!(r["movements"].as_array().unwrap().len(), 2);
    assert_eq!(
        (k.level("shirt", "office"), k.level("mug", "office")),
        (json!("3.000"), json!("1.000"))
    );
    let e = k
        .run(
            "issue",
            json!({ "article": "set", "location": "office", "quantity": "1" }),
        )
        .unwrap_err();
    assert_eq!(e["error_id"], "stock.not_enough");
    assert_eq!(k.level("shirt", "office"), "3.000");
    assert_eq!(
        k.run("track", json!({ "article": "set", "tracking": "quantity" }))
            .unwrap_err()["error_id"],
        "stock.not_stockable"
    );
    k.sound();
}

#[test]
fn pieces_are_lent_once_taken_back_and_retired() {
    let k = club();
    let r = k.run("receive", json!({ "article": "key", "location": "office", "quantity": "2", "serials": ["7", "8"] })).unwrap();
    let thing = r["things"][0].as_str().unwrap().to_string();
    let lend = json!({ "article": "key", "location": "office", "person": "yilmaz", "thing": thing, "dueOn": "2027-06-30" });
    let loan = k.run("lend", lend.clone()).unwrap()["loan"].clone();
    assert_eq!(
        k.run("lend", lend).unwrap_err()["error_id"],
        "stock.thing_not_there"
    );
    assert_eq!(
        k.run("retire", json!({ "thing": thing, "reason": "broken" }))
            .unwrap_err()["error_id"],
        "stock.thing_not_there"
    );
    k.sound();
    k.run(
        "takeBack",
        json!({ "loan": loan, "location": "shed", "condition": "scratched" }),
    )
    .unwrap();
    assert_eq!(
        (k.attr(&thing, THING, "state"), k.at(&thing, "location")),
        (json!("available"), vec!["shed".to_string()])
    );
    k.run("retire", json!({ "thing": thing, "reason": "broken" }))
        .unwrap();
    assert_eq!(
        (k.attr(&thing, THING, "state"), k.total("key").0),
        (json!("gone"), json!("1.000"))
    );
    k.sound();
    let e = k
        .run(
            "receive",
            json!({ "article": "key", "location": "office", "quantity": "2", "serials": ["9"] }),
        )
        .unwrap_err();
    assert_eq!(e["params"]["parameter"], "serials");
}

#[test]
fn quantities_are_lent_and_partly_lost() {
    let k = club();
    shirts(&k, "10", "8");
    let loan = k.run("lend", json!({ "article": "shirt", "location": "office", "person": "yilmaz", "quantity": "10" })).unwrap()["loan"].clone();
    // lent pieces stay the property: total and value do not change
    assert_eq!(
        (k.level("shirt", "office"), k.total("shirt")),
        (json!("0.000"), (json!("10.000"), json!("80.00")))
    );
    let r = k
        .run(
            "takeBack",
            json!({ "loan": loan, "location": "office", "quantity": "8" }),
        )
        .unwrap();
    assert_eq!(r["outstanding"], "2.000");
    assert_eq!(
        k.run(
            "takeBack",
            json!({ "loan": loan, "location": "office", "quantity": "3" })
        )
        .unwrap_err()["error_id"],
        "stock.not_outstanding"
    );
    k.sound();
    k.run(
        "writeOff",
        json!({ "loan": loan, "reason": "lost in the woods" }),
    )
    .unwrap();
    assert_eq!(k.total("shirt"), (json!("8.000"), json!("64.00")));
    assert_eq!(
        k.attr(loan.as_str().unwrap(), LOAN, "closedOn"),
        "2027-01-15"
    );
    k.sound();
}

#[test]
fn a_count_books_its_differences() {
    let k = club();
    shirts(&k, "24", "8");
    paper(&k, "5");
    let count = k
        .run("startCount", json!({ "location": "office" }))
        .unwrap()["count"]
        .as_str()
        .unwrap()
        .to_string();
    let line = k
        .at(&count, "lines")
        .into_iter()
        .find(|l| k.at(l, "item") == ["shirt"])
        .unwrap();
    // someone takes a shirt out while the count is open
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "1" }),
    )
    .unwrap();
    assert_eq!(
        k.run("countLine", json!({ "line": line, "counted": "22" }))
            .unwrap()["difference"],
        "-1.000"
    );
    let r = k.run("bookCount", json!({ "count": count })).unwrap();
    assert_eq!((&r["corrected"], &r["notCounted"]), (&json!(1), &json!(1)));
    assert_eq!(
        (k.total("shirt"), k.level("paper", "office")),
        ((json!("22.000"), json!("176.00")), json!("5.000"))
    );
    assert_eq!(
        k.run("bookCount", json!({ "count": count })).unwrap_err()["error_id"],
        "stock.count_booked"
    );
    k.sound();
}

#[test]
fn changing_how_an_article_is_kept() {
    let k = club();
    paper(&k, "4");
    assert_eq!(
        k.run("track", json!({ "article": "paper", "tracking": "value" }))
            .unwrap_err()["params"]["parameter"],
        "value"
    );
    k.run(
        "track",
        json!({ "article": "paper", "tracking": "value", "value": eur("20") }),
    )
    .unwrap();
    assert_eq!(k.total("paper"), (json!("4.000"), json!("20.00")));
    k.sound();
    k.run(
        "track",
        json!({ "article": "paper", "tracking": "quantity" }),
    )
    .unwrap();
    assert_eq!(k.total("paper"), (json!("4.000"), Value::Null));
    *k.gates.borrow_mut() = vec![MOVEMENT, LOAN];
    assert_eq!(
        k.run("track", json!({ "article": "paper", "tracking": "value" }))
            .unwrap_err()["params"]["profile"],
        "stock:manager"
    );
}

#[test]
fn each_operation_asks_for_its_profile() {
    let k = club();
    paper(&k, "5");
    k.gates.borrow_mut().clear();
    for (op, profile) in [
        ("issue", "user"),
        ("handOut", "user"),
        ("receive", "keeper"),
        ("transfer", "keeper"),
        ("returnToSupplier", "keeper"),
        ("setMinimum", "keeper"),
        ("lend", "keeper"),
        ("takeBack", "keeper"),
        ("writeOff", "keeper"),
        ("retire", "keeper"),
        ("removeThing", "keeper"),
        ("describeThing", "keeper"),
        ("moveThing", "keeper"),
        ("recoverThing", "keeper"),
        ("setLendable", "keeper"),
        ("releaseForSale", "keeper"),
        ("countThing", "keeper"),
        ("startCount", "keeper"),
        ("countLine", "keeper"),
        ("bookCount", "keeper"),
        ("track", "keeper"),
        ("adjustCost", "manager"),
    ] {
        let e = k.run(op, json!({})).unwrap_err();
        assert_eq!(e["params"]["profile"], format!("stock:{profile}"), "{op}");
    }
}

#[test]
fn only_the_module_writes_its_types() {
    let k = club();
    let p = json!({ "phase": "before", "on": "update", "type": LEVEL, "id": "x" });
    assert!(super::run(&Me(&k, true), "guardWrites", &p).is_ok());
    let e = super::run(&Me(&k, false), "guardWrites", &p).unwrap_err();
    assert!(e.contains("stock.written_by_module"));
    // the article is an object of the catalogue too
    let write = |t: &str| {
        let p = json!({ "phase": "before", "on": "update", "type": ITEM, "id": "shirt", "op": { "op": "update", "id": "shirt", "types": { t: {} } } });
        super::run(&Me(&k, false), "guardWrites", &p)
    };
    assert!(write(ARTICLE).is_ok());
    assert!(write(ITEM).is_err());
}

#[test]
fn several_bookings_fit_into_one_order() {
    let k = club();
    let receive = json!({ "article": "paper", "location": "office", "quantity": "5" });
    k.run("receive", receive.clone()).unwrap();
    k.step(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "5" }),
    )
    .unwrap();
    k.step("receive", receive).unwrap();
    let first = k
        .step("startCount", json!({ "location": "office" }))
        .unwrap()["count"]
        .clone();
    assert_eq!(
        k.step("startCount", json!({ "location": "office" }))
            .unwrap_err()["error_id"],
        "stock.count_open"
    );
    k.step("bookCount", json!({ "count": first })).unwrap();
    k.step("startCount", json!({ "location": "office" }))
        .unwrap();
    k.sound();
}

#[test]
fn a_movement_names_what_it_was_for() {
    let k = club();
    k.add(
        "project",
        ARTICLE,
        json!({ "name": "stands for a project" }),
    );
    k.run(
        "receive",
        json!({ "article": "paper", "location": "office", "quantity": "5" }),
    )
    .unwrap();
    let p =
        json!({ "article": "paper", "location": "office", "quantity": "1", "concerns": "project" });
    let m = k.run("issue", p).unwrap()["movements"][0]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(k.attr(&m, MOVEMENT, "concerns"), "project");
    assert_eq!(k.attr(&m, MOVEMENT, "by"), "caller");
    let p =
        json!({ "article": "paper", "location": "office", "quantity": "1", "concerns": "nowhere" });
    assert_eq!(
        k.run("issue", p).unwrap_err()["error_id"],
        "object.not_found"
    );
}

#[test]
fn a_key_belongs_to_one_kind_of_booking() {
    let k = club();
    let p = json!({ "article": "paper", "location": "office", "quantity": "5", "key": "k" });
    k.run("receive", p.clone()).unwrap();
    assert_eq!(k.run("issue", p).unwrap_err()["error_id"], "stock.key_used");
}

#[test]
fn a_piece_is_received_and_comes_back_as_a_whole() {
    let k = club();
    let r = k.run("receive", json!({ "article": "key", "location": "office", "quantity": "2", "serials": ["7", "8"], "key": "gr-7" })).unwrap();
    for thing in r["things"].as_array().unwrap() {
        assert_eq!(k.at(thing.as_str().unwrap(), "movements").len(), 1);
    }
    let thing = r["things"][0].clone();
    let loan = k
        .run(
            "lend",
            json!({ "article": "key", "location": "office", "person": "yilmaz", "thing": thing }),
        )
        .unwrap()["loan"]
        .clone();
    for op in ["takeBack", "writeOff"] {
        let e = k
            .run(
                op,
                json!({ "loan": loan, "location": "office", "reason": "r", "quantity": "0.5" }),
            )
            .unwrap_err();
        assert_eq!(e["params"]["parameter"], "quantity", "{op}");
    }
    k.sound();
}

#[test]
fn a_count_overtaken_by_events_says_which_line() {
    let k = club();
    paper(&k, "10");
    let count = k
        .run("startCount", json!({ "location": "office" }))
        .unwrap()["count"]
        .as_str()
        .unwrap()
        .to_string();
    let line = k.at(&count, "lines")[0].clone();
    k.run("countLine", json!({ "line": line, "counted": "4" }))
        .unwrap();
    k.run(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "8" }),
    )
    .unwrap();
    let e = k.run("bookCount", json!({ "count": count })).unwrap_err();
    assert_eq!(
        (&e["error_id"], &e["params"]["line"]),
        (&json!("stock.count_outdated"), &json!(line))
    );
    k.run("countLine", json!({ "line": line, "counted": "2" }))
        .unwrap();
    k.run("bookCount", json!({ "count": count })).unwrap();
    k.sound();
}

#[test]
fn a_line_cost_that_does_not_divide_is_kept_exactly() {
    let k = club();
    k.run(
        "receive",
        json!({ "article": "shirt", "location": "office", "quantity": "5", "cost": eur("12.99") }),
    )
    .unwrap();
    assert_eq!(k.total("shirt").1, "12.99");
    k.sound();
}

#[test]
fn what_is_found_after_the_stock_ran_out_has_the_last_cost() {
    let k = club();
    shirts(&k, "4", "9.50");
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "4" }),
    )
    .unwrap();
    // two more were on the shelf; one stays there
    k.run(
        "issue",
        json!({ "article": "shirt", "location": "office", "quantity": "1", "left": "1" }),
    )
    .unwrap();
    assert_eq!(k.total("shirt"), (json!("1.000"), json!("9.50")));
    k.sound();
}

#[test]
fn identifiers_and_value_exclude_each_other() {
    let k = club();
    for p in [
        json!({ "article": "mug", "tracking": "value", "serialized": true }),
        json!({ "article": "key", "tracking": "value" }),
    ] {
        assert_eq!(
            k.run("track", p).unwrap_err()["error_id"],
            "stock.serialized_value"
        );
    }
}

#[test]
fn what_is_sold_leaves_when_it_is_handed_out() {
    let k = club();
    k.add(
        "invoice",
        ARTICLE,
        json!({ "name": "stands for an invoice" }),
    );
    shirts(&k, "10", "8");
    let p = json!({ "concerns": "invoice", "key": "inv-1", "lines": [{ "article": "shirt", "quantity": "4" }, { "article": "talk", "quantity": "1" }] });
    // who writes invoices needs no profile of the stock; who can only read them may not ask
    let gates = k.gates.take();
    assert_eq!(
        k.run("handOver", p.clone()).unwrap_err()["error_id"],
        "stock.not_allowed"
    );
    *k.gates.borrow_mut() = vec![ARTICLE];
    let r = k.run("handOver", p.clone()).unwrap();
    assert!(r.get("open").is_none());
    k.gates.replace(gates);
    assert_eq!(k.level("shirt", "office"), "10.000");
    assert_eq!(k.run("handOver", p).unwrap()["repeated"], true);
    let line = k.all(HAND_OVER_LINE)[0].clone();
    k.run(
        "handOut",
        json!({ "line": line, "location": "office", "quantity": "1" }),
    )
    .unwrap();
    assert_eq!(
        k.run("handOut", json!({ "line": line, "location": "office" }))
            .unwrap()["open"],
        "0.000"
    );
    assert_eq!(k.level("shirt", "office"), "6.000");
    assert_eq!(
        k.attr(r["handOver"].as_str().unwrap(), HAND_OVER, "state"),
        "done"
    );
    assert_eq!(
        k.run("handOut", json!({ "line": line, "location": "office" }))
            .unwrap_err()["error_id"],
        "stock.not_to_hand_out"
    );
    k.sound();
}

#[test]
fn handed_over_at_once_as_far_as_it_is_there() {
    let k = club();
    k.add(
        "invoice",
        ARTICLE,
        json!({ "name": "stands for an invoice" }),
    );
    shirts(&k, "3", "8");
    let p = json!({ "concerns": "invoice", "now": true, "location": "office", "lines": [{ "article": "shirt", "quantity": "4" }] });
    let r = k.run("handOver", p).unwrap();
    assert_eq!(
        r["open"],
        json!([{ "article": "shirt", "quantity": "1.000" }])
    );
    assert_eq!(k.level("shirt", "office"), "0.000");
    assert_eq!(
        k.run("cancelHandOver", json!({ "concerns": "invoice" }))
            .unwrap()["cancelled"],
        1
    );
    let line = k.all(HAND_OVER_LINE)[0].clone();
    assert_eq!(
        k.run("handOut", json!({ "line": line, "location": "office" }))
            .unwrap_err()["params"]["open"],
        "0.000"
    );
    k.sound();
}

#[test]
fn a_correction_after_counting_is_not_booked_twice() {
    let k = club();
    paper(&k, "8");
    let count = k
        .run("startCount", json!({ "location": "office" }))
        .unwrap()["count"]
        .as_str()
        .unwrap()
        .to_string();
    let line = k.at(&count, "lines")[0].clone();
    k.run("countLine", json!({ "line": line, "counted": "5" }))
        .unwrap();
    // someone takes one out and finds the same difference
    k.run(
        "issue",
        json!({ "article": "paper", "location": "office", "quantity": "1", "left": "4" }),
    )
    .unwrap();
    assert_eq!(
        k.run("bookCount", json!({ "count": count })).unwrap_err()["error_id"],
        "stock.count_outdated"
    );
    k.run("countLine", json!({ "line": line, "counted": "4" }))
        .unwrap();
    k.run("bookCount", json!({ "count": count })).unwrap();
    assert_eq!(k.level("paper", "office"), "4.000");
    k.sound();
}

#[test]
fn a_person_with_something_of_ours_is_not_deleted() {
    let k = club();
    paper(&k, "3");
    let loan = k.run("lend", json!({ "article": "paper", "location": "office", "person": "yilmaz", "quantity": "2" })).unwrap()["loan"].clone();
    let hook = |phase: &str, op: &str| {
        let p = json!({ "phase": phase, "on": "delete", "type": PERSON, "id": "yilmaz" });
        super::run(&Me(&k, false), op, &p)
    };
    let e = hook("before", "guardPerson").unwrap_err();
    assert!(e.contains("stock.person_has_loans"));
    for _ in 0..120 {
        let p = json!({ "article": "paper", "location": "office", "person": "yilmaz", "quantity": "1" });
        let l = k.run("lend", p).unwrap()["loan"].clone();
        k.run("takeBack", json!({ "loan": l, "location": "office" }))
            .unwrap();
    }
    k.run("takeBack", json!({ "loan": loan, "location": "office" }))
        .unwrap();
    hook("before", "guardPerson").unwrap();
    assert_eq!(k.at("yilmaz", "stockLoans").len(), 121);
    // something lent after the first look, before the person was gone
    let p =
        json!({ "article": "paper", "location": "office", "person": "yilmaz", "quantity": "1" });
    let late = k.run("lend", p).unwrap()["loan"].clone();
    let person = k.objects.borrow_mut().remove("yilmaz").unwrap();
    let e = hook("after", "releasePerson").unwrap_err();
    assert!(e.contains("stock.person_has_loans"));
    k.objects.borrow_mut().insert("yilmaz".into(), person);
    k.run("takeBack", json!({ "loan": late, "location": "office" }))
        .unwrap();
    k.objects.borrow_mut().remove("yilmaz");
    hook("after", "releasePerson").unwrap();
    // the closed loans stay, without the person
    assert!(k.at("yilmaz", "stockLoans").is_empty());
    assert_eq!(k.all(LOAN).len(), 122);
}

/// A new thing with a name of its own, at the shed.
fn desk(k: &Kernel) -> String {
    let p = json!({ "name": "Old desk", "location": "shed" });
    k.run("addThing", p).unwrap()["thing"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Two keys with identifiers at the office.
fn keys(k: &Kernel) -> Vec<String> {
    let p =
        json!({ "article": "key", "location": "office", "quantity": "2", "serials": ["7", "8"] });
    let r = k.run("receive", p).unwrap();
    let things = r["things"].as_array().unwrap();
    things.iter().map(|t| t.as_str().unwrap().into()).collect()
}

fn count(k: &Kernel, location: &str) -> String {
    let r = k.run("startCount", json!({ "location": location }));
    r.unwrap()["count"].as_str().unwrap().to_string()
}

fn line(k: &Kernel, count: &str, thing: &str) -> String {
    let lines = k.at(count, "lines").into_iter();
    lines
        .into_iter()
        .find(|l| k.at(l, "thing") == [thing])
        .unwrap()
}

#[test]
fn a_thing_without_an_article_is_lent_moved_and_retired() {
    let k = club();
    let d = desk(&k);
    let lend = json!({ "thing": d, "person": "yilmaz" });
    assert_eq!(
        k.run("lend", lend.clone()).unwrap_err()["error_id"],
        "stock.not_lendable"
    );
    k.run("setLendable", json!({ "thing": d, "lendable": true }))
        .unwrap();
    let loan = k.run("lend", lend.clone()).unwrap()["loan"].clone();
    assert_eq!(k.at(loan.as_str().unwrap(), "from"), ["shed"]);
    assert_eq!(k.attr(&d, THING, "state"), "lent");
    assert_eq!(k.attr(&d, USED, "since"), "2027-01-15");
    for (op, p) in [
        ("lend", lend),
        ("retire", json!({ "thing": d, "reason": "r" })),
        ("moveThing", json!({ "thing": d, "location": "office" })),
    ] {
        assert_eq!(
            k.run(op, p).unwrap_err()["error_id"],
            "stock.thing_not_there",
            "{op}"
        );
    }
    k.run("takeBack", json!({ "loan": loan, "location": "office" }))
        .unwrap();
    k.run("moveThing", json!({ "thing": d, "location": "shed" }))
        .unwrap();
    assert_eq!(k.at(&d, "location"), ["shed"]);
    k.run("retire", json!({ "thing": d, "reason": "broken" }))
        .unwrap();
    assert_eq!(k.attr(&d, THING, "state"), "gone");
    assert!(k.at(&d, "location").is_empty());
    // lend, back, transfer, issue
    assert_eq!(k.at(&d, "movements").len(), 4);
    k.sound();
}

#[test]
fn an_object_of_another_module_enters_the_inventory_and_leaves_it() {
    let k = club();
    k.add("bus", "fleet:Vehicle", json!({ "plate": "B-X 1" }));
    let p = json!({ "object": "bus", "identifier": "V-1", "cost": eur("9000") });
    k.run("addThing", p.clone()).unwrap();
    assert!(k.at("bus", "location").is_empty());
    assert_eq!(
        k.run("addThing", p).unwrap_err()["error_id"],
        "stock.already_added"
    );
    let e = k.run("describeThing", json!({ "thing": "bus", "name": "Bus" }));
    assert_eq!(e.unwrap_err()["params"]["parameter"], "name");
    k.run(
        "describeThing",
        json!({ "thing": "bus", "condition": "new" }),
    )
    .unwrap();
    k.run("setLendable", json!({ "thing": "bus", "lendable": true }))
        .unwrap();
    let r = k.run("removeThing", json!({ "thing": "bus" })).unwrap();
    assert_eq!(r["deleted"], false);
    assert_eq!(k.objects.borrow()["bus"].len(), 1);
    // with a history it stays
    k.run("addThing", json!({ "object": "bus", "location": "shed" }))
        .unwrap();
    k.run("moveThing", json!({ "thing": "bus", "location": "office" }))
        .unwrap();
    assert_eq!(
        k.run("removeThing", json!({ "thing": "bus" })).unwrap_err()["error_id"],
        "stock.thing_has_history"
    );
    // a thing of its own is deleted with its entry
    let d = desk(&k);
    let r = k.run("removeThing", json!({ "thing": d })).unwrap();
    assert_eq!(r["deleted"], true);
    assert!(!k.objects.borrow().contains_key(&d));
}

#[test]
fn a_caller_attaches_nothing_but_a_plain_entry() {
    let k = club();
    k.add("bus", "fleet:Vehicle", json!({}));
    let ask =
        |id: &str, v: Value| super::run(&Me(&k, false), "guardWrites", &attach(&json!(id), &v));
    assert!(ask("bus", json!({ "state": "available" })).is_ok());
    for (id, v) in [
        ("bus", json!({ "state": "gone" })),
        ("bus", json!({ "state": "available", "name": "Bus" })),
        ("shirt", json!({ "state": "available" })),
        ("office", json!({ "state": "available" })),
        ("yilmaz", json!({ "state": "available" })),
    ] {
        assert!(
            ask(id, v).unwrap_err().contains("stock.not_a_thing"),
            "{id}"
        );
    }
    // a new object is not made by hand
    let mut p = attach(&json!("x"), &json!({ "state": "available" }));
    p["op"]["op"] = json!("create");
    let e = super::run(&Me(&k, false), "guardWrites", &p).unwrap_err();
    assert!(e.contains("stock.written_by_module"));
    // who may not take things in is told so
    *k.gates.borrow_mut() = vec![MOVEMENT];
    for (p, id) in [
        (json!({ "object": "bus" }), "rights.denied"),
        (json!({ "name": "Desk" }), "stock.not_allowed"),
    ] {
        assert_eq!(k.run("addThing", p).unwrap_err()["error_id"], id);
    }
}

#[test]
fn what_was_lent_is_sold_only_after_a_release() {
    let k = club();
    k.add("invoice", ARTICLE, json!({ "name": "stands for one" }));
    k.add("key", PRODUCT, json!({}));
    let keys = keys(&k);
    let sell = |key: &str| {
        let p = json!({ "concerns": "invoice", "key": key, "lines": [{ "article": "key", "quantity": "1" }] });
        k.run("handOver", p).unwrap()
    };
    assert_eq!(sell("a")["onlyUsed"], json!([]));
    let lend = |t: &str| {
        let loan = k.run("lend", json!({ "thing": t, "person": "yilmaz" }));
        let p = json!({ "loan": loan.unwrap()["loan"], "location": "office" });
        k.run("takeBack", p).unwrap();
    };
    lend(&keys[0]);
    assert_eq!(sell("b")["onlyUsed"], json!([]));
    lend(&keys[1]);
    assert_eq!(sell("c")["onlyUsed"], json!(["key"]));
    let line = k.all(HAND_OVER_LINE)[0].clone();
    let out = json!({ "line": line, "location": "office", "things": [keys[0]] });
    assert_eq!(
        k.run("handOut", out.clone()).unwrap_err()["error_id"],
        "stock.was_lent"
    );
    let free = json!({ "thing": keys[0], "reason": "sold as used" });
    k.run("releaseForSale", free.clone()).unwrap();
    assert_eq!(k.attr(&keys[0], USED, "releasedBy"), "caller");
    // lent again, the release has ended, but it stays on record
    lend(&keys[0]);
    assert_eq!(k.attr(&keys[0], USED, "releaseReason"), "sold as used");
    assert_eq!(
        k.run("handOut", out.clone()).unwrap_err()["error_id"],
        "stock.was_lent"
    );
    k.run("releaseForSale", free).unwrap();
    k.run("handOut", out).unwrap();
    assert_eq!(k.attr(&keys[0], THING, "state"), "gone");
    k.sound();
}

#[test]
fn only_what_is_lendable_is_lent() {
    let k = club();
    shirts(&k, "10", "8");
    let lend =
        json!({ "article": "shirt", "location": "office", "person": "yilmaz", "quantity": "1" });
    // sold as well: nobody could tell later which shirt is no longer new
    k.add("shirt", PRODUCT, json!({}));
    assert_eq!(
        k.run("lend", lend.clone()).unwrap_err()["error_id"],
        "stock.needs_identifiers"
    );
    k.objects
        .borrow_mut()
        .get_mut("shirt")
        .unwrap()
        .remove(PRODUCT);
    k.run(
        "setLendable",
        json!({ "article": "shirt", "lendable": false }),
    )
    .unwrap();
    assert_eq!(
        k.run("lend", lend.clone()).unwrap_err()["error_id"],
        "stock.not_lendable"
    );
    // marked at the base article, it holds for the variants
    k.link("catalog:Article.variantOf", "shirt", "mug");
    k.run("setLendable", json!({ "article": "mug", "lendable": true }))
        .unwrap();
    k.run("lend", lend).unwrap();
    // a piece is marked at its article
    let e = k.run(
        "setLendable",
        json!({ "thing": keys(&k)[0], "lendable": true }),
    );
    assert_eq!(e.unwrap_err()["params"]["parameter"], "thing");
    k.sound();
}

#[test]
fn what_was_lost_is_there_again() {
    let k = club();
    let keys = keys(&k);
    let loan = k
        .run("lend", json!({ "thing": keys[0], "person": "yilmaz" }))
        .unwrap()["loan"]
        .clone();
    let again = json!({ "thing": keys[0], "location": "shed", "reason": "in the car" });
    assert_eq!(
        k.run("recoverThing", again.clone()).unwrap_err()["error_id"],
        "stock.not_gone"
    );
    k.run("writeOff", json!({ "loan": loan, "reason": "lost" }))
        .unwrap();
    assert_eq!(k.total("key").0, "1.000");
    k.run("recoverThing", again).unwrap();
    assert_eq!(
        (k.total("key").0, k.level("key", "shed")),
        (json!("2.000"), json!("1.000"))
    );
    assert_eq!(k.attr(&keys[0], THING, "goneReason"), Value::Null);
    k.sound();
}

#[test]
fn a_count_finds_things_missing_and_things_from_elsewhere() {
    let k = club();
    let keys = keys(&k);
    let d = desk(&k);
    let c = count(&k, "office");
    let tick = |t: &str, present: bool| {
        let p = json!({ "line": line(&k, &c, t), "present": present });
        k.run("countLine", p).unwrap();
    };
    tick(&keys[0], false);
    tick(&keys[1], true);
    // the desk from the shed stands here
    let p = json!({ "count": c, "thing": d });
    let first = k.run("countThing", p.clone()).unwrap();
    assert_eq!(k.run("countThing", p).unwrap()["line"], first["line"]);
    let r = k.run("bookCount", json!({ "count": c })).unwrap();
    assert_eq!((&r["corrected"], &r["notCounted"]), (&json!(2), &json!(0)));
    assert_eq!(k.attr(&keys[0], THING, "state"), "gone");
    assert_eq!(k.at(&d, "location"), ["office"]);
    assert_eq!(k.total("key").0, "1.000");
    k.sound();
    // what was thought to be gone comes back with the next count
    let c = count(&k, "shed");
    k.run("countThing", json!({ "count": c, "thing": keys[0] }))
        .unwrap();
    k.run("bookCount", json!({ "count": c })).unwrap();
    assert_eq!(k.level("key", "shed"), "1.000");
    k.sound();
}

#[test]
fn a_thing_booked_after_counting_stays_where_it_went() {
    let k = club();
    let keys = keys(&k);
    let c = count(&k, "office");
    for t in &keys {
        let p = json!({ "line": line(&k, &c, t), "present": false });
        k.run("countLine", p).unwrap();
    }
    k.run("moveThing", json!({ "thing": keys[0], "location": "shed" }))
        .unwrap();
    k.run("lend", json!({ "thing": keys[1], "person": "yilmaz" }))
        .unwrap();
    let e = k.run("countThing", json!({ "count": c, "thing": keys[1] }));
    assert_eq!(e.unwrap_err()["error_id"], "stock.thing_not_there");
    let r = k.run("bookCount", json!({ "count": c })).unwrap();
    assert_eq!(r["corrected"], 0);
    assert_eq!(k.attr(&keys[1], THING, "state"), "lent");
    k.sound();
}

#[test]
fn an_article_belongs_to_a_group() {
    let k = club();
    let track = |g: &str| {
        let p = json!({ "article": "shirt", "tracking": "value", "group": g });
        k.run("track", p).unwrap();
        k.attr("shirt", ITEM, "group")
    };
    assert_eq!(track("goods for sale"), "goods for sale");
    assert_eq!(track(""), Value::Null);
}

#[test]
fn who_cannot_read_the_object_does_not_work_with_its_entry() {
    let k = club();
    k.add("bus", "fleet:Vehicle", json!({}));
    k.run("addThing", json!({ "object": "bus", "location": "shed" }))
        .unwrap();
    *k.hidden.borrow_mut() = vec!["fleet:Vehicle"];
    *k.gates.borrow_mut() = vec![MOVEMENT, LOAN, THING];
    let c = count(&k, "office");
    for (op, p) in [
        ("retire", json!({ "thing": "bus", "reason": "r" })),
        ("removeThing", json!({ "thing": "bus" })),
        ("describeThing", json!({ "thing": "bus", "condition": "c" })),
        ("moveThing", json!({ "thing": "bus", "location": "office" })),
        (
            "recoverThing",
            json!({ "thing": "bus", "location": "office", "reason": "r" }),
        ),
        ("releaseForSale", json!({ "thing": "bus", "reason": "r" })),
        ("setLendable", json!({ "thing": "bus", "lendable": true })),
        ("lend", json!({ "thing": "bus", "person": "yilmaz" })),
        ("countThing", json!({ "count": c, "thing": "bus" })),
    ] {
        let e = k.run(op, p).unwrap_err();
        assert_eq!(e["error_id"], "stock.thing_not_readable", "{op}");
    }
    assert_eq!(k.at("bus", "location"), ["shed"]);
    // a manager can end the entry, also when the other module is gone
    *k.gates.borrow_mut() = vec![MOVEMENT, LOAN, THING, SETTINGS];
    k.run("retire", json!({ "thing": "bus", "reason": "r" }))
        .unwrap();
}

#[test]
fn the_caller_is_asked_what_the_module_cannot_read() {
    let k = club();
    // the module's account reads no such type, the caller does
    k.add("room", "base:Room", json!({}));
    let e = k.run("addThing", json!({ "object": "room" })).unwrap_err();
    assert_eq!(e["error_id"], "stock.not_a_thing");
}

#[test]
fn the_owner_changes_the_object_but_not_its_entry() {
    let k = club();
    let hook = |on: &str, op: Value| {
        let p = json!({ "phase": "before", "on": on, "type": THING, "id": "bus", "op": op });
        super::run(&Me(&k, false), "guardWrites", &p)
    };
    let types = |t: &str| json!({ "op": "update", "id": "bus", "types": { t: {} } });
    assert!(hook("update", types("fleet:Vehicle")).is_ok());
    assert!(hook("update", types(THING)).is_err());
    for op in ["delete", "freeze", "detach"] {
        let on = if op == "freeze" { "freeze" } else { "delete" };
        let e = hook(on, json!({ "op": op, "id": "bus" })).unwrap_err();
        assert!(e.contains("stock.written_by_module"), "{op}");
    }
}

#[test]
fn a_thing_with_a_past_or_with_foreign_parts_is_not_removed() {
    let k = club();
    let d = desk(&k);
    k.add(&d, "accounting:Asset", json!({}));
    let remove = || k.run("removeThing", json!({ "thing": d }));
    assert_eq!(remove().unwrap_err()["error_id"], "stock.thing_has_parts");
    k.objects
        .borrow_mut()
        .get_mut(&d)
        .unwrap()
        .remove("accounting:Asset");
    // on a list of a stocktaking, and missing there
    let c = count(&k, "shed");
    assert_eq!(remove().unwrap_err()["error_id"], "stock.thing_has_history");
    let p = json!({ "line": line(&k, &c, &d), "present": false });
    k.run("countLine", p).unwrap();
    k.run("bookCount", json!({ "count": c })).unwrap();
    assert_eq!(k.attr(&d, THING, "state"), "gone");
    assert_eq!(k.at(&d, "movements").len(), 1);
    assert!(k.all(LEVEL).is_empty());
    assert_eq!(remove().unwrap_err()["error_id"], "stock.thing_has_history");
}
