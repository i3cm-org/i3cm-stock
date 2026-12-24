//! One booking: the articles and levels it touches, held and read once, changed in memory and
//! written together at the end.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::num::{self, Money, share};
use crate::{
    ARTICLE, Host, ITEM, LEVEL, LOCATION, MOVEMENT, SETTINGS, bad, error, first_end, part, room,
    text,
};

pub struct ItemState {
    pub name: String,
    pub valued: bool,
    pub serialized: bool,
    /// Total in thousandths, with what is lent.
    pub qty: i128,
    /// Total value in cents; 0 for an article that is only counted.
    pub cents: i128,
    pub currency: Option<String>,
    /// The average cost of one base unit when the stock last ran out, in hundredths of a cent.
    pub last: i128,
    /// How often it was booked before.
    bookings: i128,
    dirty: bool,
}

struct LevelState {
    id: Option<String>,
    qty: i128,
    minimum: Option<i128>,
    corrections: i64,
    dirty: bool,
}

/// What a movement says beside its kind, article and quantity.
#[derive(Default)]
pub struct About<'a> {
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub unit: Option<&'a str>,
    pub cents: Option<i128>,
    pub expensed: Option<i128>,
    pub key: Option<String>,
    pub reason: Option<&'a str>,
}

pub struct Book<'a> {
    pub sys: &'a dyn Host,
    pub room: String,
    pub day: String,
    /// The object all movements of the booking are for.
    pub concerns: Option<String>,
    /// The account that asked for the booking.
    by: Option<String>,
    items: BTreeMap<String, ItemState>,
    levels: BTreeMap<(String, String), LevelState>,
    ops: Vec<Value>,
    seed: String,
    n: usize,
}

fn read_item(sys: &dyn Host, id: &str) -> Result<ItemState, String> {
    let view = sys.get(id)?;
    let name = part(&view, ARTICLE)
        .and_then(|a| a.get("name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(i) = part(&view, ITEM) else {
        return Err(error(
            "stock.not_kept",
            409,
            "the article is not kept in stock",
            "Decide first how it is kept, with the operation track.",
            json!({ "article": id, "name": name }),
        ));
    };
    let value = i.get("value").and_then(Money::parse);
    Ok(ItemState {
        name,
        valued: i.get("tracking").and_then(Value::as_str) == Some("value"),
        serialized: i.get("serialized") == Some(&json!(true)),
        qty: num::parse(i.get("quantity").unwrap_or(&Value::Null), 3).unwrap_or(0),
        cents: value.as_ref().map_or(0, |m| m.cents),
        currency: value.map(|m| m.currency),
        last: num::parse(i.get("lastCost").unwrap_or(&Value::Null), 4).unwrap_or(0),
        bookings: i
            .get("bookings")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .into(),
        dirty: false,
    })
}

/// A location that exists; `incoming`: also one still in use.
pub fn check_location(sys: &dyn Host, id: &str, incoming: bool) -> Result<(), String> {
    let view = sys.get(id)?;
    let Some(l) = part(&view, LOCATION) else {
        return Err(bad("location", "Pass the id of a stock:Location."));
    };
    if incoming && l.get("active") != Some(&json!(true)) {
        return Err(error(
            "stock.location_closed",
            409,
            "the location is no longer in use",
            "Choose another location.",
            json!({ "location": id }),
        ));
    }
    Ok(())
}

/// The ids of the objects of a type with these values.
pub fn all(sys: &dyn Host, t: &str, equals: &Value) -> Result<Vec<String>, String> {
    let found = sys.query(t, &json!({ "equals": equals }))?;
    Ok(found
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o["id"].as_str().map(String::from))
        .collect())
}

/// The movement booked before with this key, if any. A key used for another kind of booking is a
/// mistake of the caller.
pub fn booked(sys: &dyn Host, key: Option<&str>, kind: &str) -> Result<Option<String>, String> {
    let Some(key) = key else { return Ok(None) };
    let found = sys.query(MOVEMENT, &json!({ "equals": { "key": key } }))?;
    let Some(id) = found[0]["id"].as_str() else {
        return Ok(None);
    };
    let view = sys.get(id)?;
    let was = part(&view, MOVEMENT)
        .and_then(|m| m.get("kind"))
        .and_then(Value::as_str);
    if was != Some(kind) {
        return Err(error(
            "stock.key_used",
            409,
            "the key belongs to another booking",
            "Use a key of its own for each booking.",
            json!({ "key": key, "movement": id }),
        ));
    }
    Ok(Some(id.to_string()))
}

/// FNV-1a, for local names that differ between the bookings of one order.
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

impl<'a> Book<'a> {
    /// Holds the articles in the order of their ids and reads them.
    pub fn open(
        sys: &'a dyn Host,
        params: &Value,
        articles: &[String],
    ) -> Result<Book<'a>, String> {
        let mut ids = articles.to_vec();
        ids.sort();
        ids.dedup();
        for id in &ids {
            read_item(sys, id)?; // refuses an article that is not kept before holding any
        }
        let holds: Vec<Value> = ids
            .iter()
            .map(|id| json!({ "op": "hold", "id": id }))
            .collect();
        sys.order(&Value::Array(holds))?;
        let mut items = BTreeMap::new();
        let mut seed = String::new();
        for id in ids {
            let item = read_item(sys, &id)?;
            // the number grows with every booking, so names do not repeat within an order
            seed += &format!("|{id}:{}", item.bookings);
            items.insert(id, item);
        }
        Ok(Book {
            sys,
            room: room(sys, "stock")?,
            day: match crate::date(params, "day")? {
                Some(d) => d,
                None => sys.today()?,
            },
            concerns: text(params, "concerns").map(String::from),
            by: text(params, "_by").map(String::from),
            items,
            levels: BTreeMap::new(),
            ops: vec![],
            seed,
            n: 0,
        })
    }

    pub fn item(&mut self, id: &str) -> &mut ItemState {
        self.items
            .get_mut(id)
            .expect("a booking opens every article it touches")
    }

    fn level(&mut self, item: &str, location: &str) -> Result<&mut LevelState, String> {
        let key = (item.to_string(), location.to_string());
        if !self.levels.contains_key(&key) {
            let found = self.sys.query(
                LEVEL,
                &json!({ "equals": { "pair": format!("{item}:{location}") } }),
            )?;
            let state = match found[0]["id"].as_str() {
                Some(id) => {
                    let view = self.sys.get(id)?;
                    let none = Map::new();
                    let l = part(&view, LEVEL).unwrap_or(&none);
                    LevelState {
                        id: Some(id.to_string()),
                        qty: num::parse(l.get("quantity").unwrap_or(&Value::Null), 3).unwrap_or(0),
                        minimum: l.get("minimum").and_then(|m| num::parse(m, 3)),
                        corrections: l.get("corrections").and_then(Value::as_i64).unwrap_or(0),
                        dirty: false,
                    }
                }
                None => LevelState {
                    id: None,
                    qty: 0,
                    minimum: None,
                    corrections: 0,
                    dirty: false,
                },
            };
            self.levels.insert(key.clone(), state);
        }
        Ok(self.levels.get_mut(&key).expect("just read"))
    }

    pub fn at(&mut self, item: &str, location: &str) -> Result<i128, String> {
        Ok(self.level(item, location)?.qty)
    }

    /// How often the level was corrected.
    pub fn corrections(&mut self, item: &str, location: &str) -> Result<i64, String> {
        Ok(self.level(item, location)?.corrections)
    }

    pub fn put(&mut self, item: &str, location: &str, q: i128) -> Result<(), String> {
        let l = self.level(item, location)?;
        l.qty += q;
        l.dirty = true;
        Ok(())
    }

    /// Takes from a level; refuses what is not there, so no level falls below zero.
    pub fn take(&mut self, item: &str, location: &str, q: i128) -> Result<(), String> {
        let there = self.at(item, location)?;
        if there < q {
            return Err(error(
                "stock.not_enough",
                409,
                "there is less in stock than you want to take",
                "Take less, or say with `left` how much remains on the shelf afterwards.",
                json!({ "article": item, "name": self.item(item).name, "location": location,
                    "available": num::text(there, 3), "wanted": num::text(q, 3) }),
            ));
        }
        self.put(item, location, -q)
    }

    pub fn set_minimum(
        &mut self,
        item: &str,
        location: &str,
        minimum: Option<i128>,
    ) -> Result<(), String> {
        let l = self.level(item, location)?;
        l.minimum = minimum;
        l.dirty = true;
        Ok(())
    }

    /// The value of `q` at the average cost; the last piece takes the whole rest with it. None for
    /// an article that is only counted.
    pub fn worth(&mut self, item: &str, q: i128) -> Option<i128> {
        let i = self.item(item);
        if !i.valued {
            return None;
        }
        Some(if i.qty <= 0 {
            0
        } else if q == i.qty {
            i.cents
        } else {
            share(i.cents, q, i.qty)
        })
    }

    /// Changes the totals of an article.
    pub fn total(&mut self, item: &str, q: i128, cents: Option<i128>) {
        let i = self.item(item);
        if i.valued && i.qty > 0 && i.qty + q == 0 {
            i.last = share(i.cents, 100_000, i.qty);
        }
        i.qty += q;
        i.cents += cents.unwrap_or(0);
        i.dirty = true;
    }

    pub fn currency(&mut self, item: &str, currency: &str) -> Result<(), String> {
        let i = self.item(item);
        match &i.currency {
            Some(c) if c != currency => Err(error(
                "stock.other_currency",
                422,
                "the article is valued in another currency",
                "Convert the amount first.",
                json!({ "article": item, "currency": c, "given": currency }),
            )),
            _ => {
                i.currency = Some(currency.to_string());
                Ok(())
            }
        }
    }

    pub fn local(&mut self, kind: &str) -> String {
        self.n += 1;
        format!("{kind}-{:016x}-{}", hash(&self.seed), self.n)
    }

    pub fn push(&mut self, op: Value) {
        self.ops.push(op);
    }

    pub fn movement(&mut self, kind: &str, item: &str, q: i128, a: About) -> String {
        let currency = self
            .item(item)
            .currency
            .clone()
            .unwrap_or_else(|| "EUR".into());
        let money = |cents: i128| {
            Money {
                cents,
                currency: currency.clone(),
            }
            .json()
        };
        let mut v = json!({ "kind": kind, "day": self.day, "quantity": num::qty(q) });
        if let Some(c) = a.cents {
            v["value"] = money(c);
        }
        if let Some(c) = a.expensed {
            v["expensed"] = money(c);
        }
        for (name, value) in [
            ("key", a.key.as_deref()),
            ("reason", a.reason),
            ("concerns", self.concerns.as_deref()),
            ("by", self.by.as_deref()),
        ] {
            if let Some(x) = value {
                v[name] = json!(x);
            }
        }
        let r = self.local("movement");
        self.push(json!({ "op": "create", "ref": r, "room": self.room, "types": { MOVEMENT: v } }));
        for (end, target) in [
            ("item", Some(item)),
            ("from", a.from),
            ("to", a.to),
            ("unit", a.unit),
        ] {
            if let Some(t) = target {
                self.push(json!({ "op": "link", "reference": format!("{MOVEMENT}.{end}"), "from": r, "to": t }));
            }
        }
        r
    }

    /// Brings a level to what was found there: more is `found`, less is `lost`, both at the average
    /// cost. Returns what the difference is worth, without sign.
    pub fn correct(
        &mut self,
        item: &str,
        location: &str,
        diff: i128,
        reason: Option<&str>,
    ) -> Result<Money, String> {
        if diff == 0 {
            return Ok(self.money(item, 0));
        }
        let q = diff.abs();
        let sign = diff.signum();
        // what is lost is worth at most what is there; what is found has the average cost, or the
        // last one when nothing was left
        let worth = if sign < 0 {
            self.worth(item, q)
        } else {
            let i = self.item(item);
            i.valued.then(|| {
                if i.qty <= 0 {
                    share(i.last, q, 100_000)
                } else {
                    share(i.cents, q, i.qty)
                }
            })
        };
        if sign < 0 {
            self.take(item, location, q)?
        } else {
            self.put(item, location, q)?
        }
        self.level(item, location)?.corrections += 1;
        let cents = worth.map(|w| w * sign);
        self.total(item, diff, cents);
        let about = if sign < 0 {
            About {
                from: Some(location),
                cents,
                reason,
                ..About::default()
            }
        } else {
            About {
                to: Some(location),
                cents,
                reason,
                ..About::default()
            }
        };
        self.movement(if sign < 0 { "lost" } else { "found" }, item, q, about);
        Ok(self.money(item, worth.unwrap_or(0)))
    }

    /// An amount in the currency of the article.
    pub fn money(&mut self, item: &str, cents: i128) -> Money {
        let currency = self
            .item(item)
            .currency
            .clone()
            .unwrap_or_else(|| "EUR".into());
        Money { cents, currency }
    }

    /// Writes everything as the module's account; answers the ids by local name.
    pub fn close(mut self) -> Result<Value, String> {
        let mut ops = vec![];
        for (id, i) in &self.items {
            let mut v = json!({ "quantity": num::qty(i.qty), "bookings": i.bookings as i64 + 1 });
            if let (true, true, Some(c)) = (i.dirty, i.valued, &i.currency) {
                v["value"] = Money {
                    cents: i.cents,
                    currency: c.clone(),
                }
                .json();
                v["lastCost"] = json!(num::text(i.last, 4));
            }
            ops.push(json!({ "op": "update", "id": id, "types": { ITEM: v } }));
        }
        let levels = std::mem::take(&mut self.levels);
        for ((item, location), l) in levels.iter().filter(|(_, l)| l.dirty) {
            let v = json!({
                "quantity": num::qty(l.qty),
                "minimum": l.minimum.map_or(Value::Null, num::qty),
                "below": l.minimum.is_some_and(|m| l.qty < m),
                "corrections": l.corrections,
            });
            if let Some(id) = &l.id {
                ops.push(json!({ "op": "update", "id": id, "types": { LEVEL: v } }));
                continue;
            }
            let r = self.local("level");
            let mut v = v;
            v["pair"] = json!(format!("{item}:{location}"));
            if l.minimum.is_none() {
                v.as_object_mut().expect("an object").remove("minimum");
            }
            ops.push(json!({ "op": "create", "ref": r, "room": self.room, "types": { LEVEL: v } }));
            ops.push(json!({ "op": "link", "reference": format!("{LEVEL}.item"), "from": r, "to": item }));
            ops.push(json!({ "op": "link", "reference": format!("{LEVEL}.location"), "from": r, "to": location }));
        }
        ops.append(&mut self.ops);
        self.sys.order(&Value::Array(ops))
    }
}

/// Refuses corrections worth more than the limit of the settings, unless the caller is a manager. An
/// amount in another currency than the limit counts as above it.
pub fn within_limit(host: &dyn Host, sys: &dyn Host, worth: &[Money]) -> Result<(), String> {
    let found = sys.query(SETTINGS, &json!({ "limit": 1 }))?;
    let Some(id) = found["items"][0]["id"].as_str() else {
        return Ok(());
    };
    let view = sys.get(id)?;
    let Some(limit) = part(&view, SETTINGS)
        .and_then(|s| s.get("correctionLimit"))
        .and_then(Money::parse)
    else {
        return Ok(());
    };
    let same: i128 = worth
        .iter()
        .filter(|m| m.currency == limit.currency)
        .map(|m| m.cents)
        .sum();
    let other = worth
        .iter()
        .any(|m| m.cents > 0 && m.currency != limit.currency);
    if (same <= limit.cents && !other) || crate::allows(host, crate::Gate::Manager)? {
        return Ok(());
    }
    Err(error(
        "stock.over_limit",
        422,
        "the correction is worth more than you may book",
        "Ask a manager of the stock to book it.",
        json!({ "limit": limit.json(), "worth": worth.iter().map(Money::json).collect::<Vec<_>>() }),
    ))
}

/// The unit's article, checked to be free at `location`.
pub fn free_unit(sys: &dyn Host, unit: &str, item: &str, location: &str) -> Result<(), String> {
    let view = sys.get(unit)?;
    let state = part(&view, crate::UNIT)
        .and_then(|u| u.get("state"))
        .and_then(Value::as_str);
    if state == Some("available")
        && first_end(&view, "item").as_deref() == Some(item)
        && first_end(&view, "location").as_deref() == Some(location)
    {
        return Ok(());
    }
    Err(error(
        "stock.unit_not_there",
        409,
        "the unit is not available at this location",
        "Look up where the unit is or who has it.",
        json!({ "unit": unit, "location": location, "state": state }),
    ))
}
