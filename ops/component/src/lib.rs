//! The stock module's code as a WebAssembly component (world `i3cm:module`): dispatches operations
//! and hooks by name to `stock-logic`, with the kernel's connection as host.

wit_bindgen::generate!({ path: "../wit", world: "module" });

use serde_json::Value;
use stock_logic::Host;

struct Stock;
/// The kernel's connection of the call.
struct Kernel<'a>(&'a Connection);
/// The kernel's connection acting as the module's carrier.
struct System(Connection);

fn parse(text: Result<String, String>) -> Result<Value, String> {
    serde_json::from_str(&text?).map_err(|e| e.to_string())
}

impl Host for Kernel<'_> {
    fn me(&self) -> String {
        self.0.me()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        parse(self.0.get(id))
    }
    fn ends(&self, id: &str, end: &str, offset: u32) -> Result<Vec<String>, String> {
        let v = parse(self.0.ends(id, end, offset, 500))?;
        Ok(v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(String::from))
            .collect())
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        parse(self.0.order(&ops.to_string()))
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        self.0.may(id, art, None)
    }
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String> {
        parse(self.0.query(t, &filter.to_string()))
    }
    fn rooms(&self) -> Result<Value, String> {
        parse(self.0.rooms())
    }
    fn blockers(&self, id: &str) -> Result<Value, String> {
        parse(self.0.blockers(&[id.to_string()]))
    }
    fn today(&self) -> Result<String, String> {
        Ok(parse(self.0.tenant_time("{}"))?["today"]
            .as_str()
            .unwrap_or_default()
            .to_string())
    }
    fn system(&self) -> Result<Box<dyn Host + '_>, String> {
        Ok(Box::new(System(self.0.impersonate("system")?)))
    }
}

impl Host for System {
    fn me(&self) -> String {
        Kernel(&self.0).me()
    }
    fn get(&self, id: &str) -> Result<Value, String> {
        Kernel(&self.0).get(id)
    }
    fn ends(&self, id: &str, end: &str, offset: u32) -> Result<Vec<String>, String> {
        Kernel(&self.0).ends(id, end, offset)
    }
    fn order(&self, ops: &Value) -> Result<Value, String> {
        Kernel(&self.0).order(ops)
    }
    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        Kernel(&self.0).may(id, art)
    }
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String> {
        Kernel(&self.0).query(t, filter)
    }
    fn rooms(&self) -> Result<Value, String> {
        Kernel(&self.0).rooms()
    }
    fn blockers(&self, id: &str) -> Result<Value, String> {
        Kernel(&self.0).blockers(id)
    }
    fn today(&self) -> Result<String, String> {
        Kernel(&self.0).today()
    }
    fn system(&self) -> Result<Box<dyn Host + '_>, String> {
        Ok(Box::new(System(self.0.impersonate("system")?)))
    }
}

impl Guest for Stock {
    fn run(conn: &Connection, op: String, params: String) -> Result<String, String> {
        let params: Value = serde_json::from_str(&params).unwrap_or(Value::Null);
        stock_logic::run(&Kernel(conn), &op, &params).map(|v| v.to_string())
    }
}

export!(Stock);
