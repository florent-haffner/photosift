//! Small helpers over rusqlite: rows as JSON objects, JSON values as parameters.

use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde_json::{Map, Value};

pub type Row = Map<String, Value>;

pub fn to_sql(v: &Value) -> Sql {
    match v {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(*b as i64),
        Value::Number(n) => n.as_i64().map(Sql::Integer).unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => Sql::Text(s.clone()),
        other => Sql::Text(other.to_string()),
    }
}

fn from_ref(v: ValueRef) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => serde_json::Number::from_f64(f).map(Value::Number).unwrap_or(Value::Null),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
        ValueRef::Blob(b) => Value::String(format!("<{} bytes>", b.len())),
    }
}

pub fn query(db: &Connection, sql: &str, params: &[Value]) -> rusqlite::Result<Vec<Row>> {
    let mut stmt = db.prepare_cached(sql)?;
    let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let rows = stmt.query_map(params_from_iter(params.iter().map(to_sql)), |row| {
        let mut out = Map::with_capacity(names.len());
        for (i, name) in names.iter().enumerate() {
            out.insert(name.clone(), from_ref(row.get_ref(i)?));
        }
        Ok(out)
    })?;
    rows.collect()
}

pub fn execute(db: &Connection, sql: &str, params: &[Value]) -> rusqlite::Result<usize> {
    db.prepare_cached(sql)?.execute(params_from_iter(params.iter().map(to_sql)))
}

/// Accessors that read a JSON row the way the SQL columns are typed.
pub trait RowExt {
    fn s(&self, k: &str) -> &str;
    fn opt_s(&self, k: &str) -> Option<&str>;
    fn i(&self, k: &str) -> i64;
    fn opt_i(&self, k: &str) -> Option<i64>;
    fn f(&self, k: &str) -> f64;
    fn opt_f(&self, k: &str) -> Option<f64>;
}

impl RowExt for Row {
    fn s(&self, k: &str) -> &str {
        self.get(k).and_then(Value::as_str).unwrap_or("")
    }
    fn opt_s(&self, k: &str) -> Option<&str> {
        self.get(k).and_then(Value::as_str)
    }
    fn i(&self, k: &str) -> i64 {
        self.opt_i(k).unwrap_or(0)
    }
    fn opt_i(&self, k: &str) -> Option<i64> {
        self.get(k).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
    }
    fn f(&self, k: &str) -> f64 {
        self.opt_f(k).unwrap_or(0.0)
    }
    fn opt_f(&self, k: &str) -> Option<f64> {
        self.get(k).and_then(Value::as_f64)
    }
}

/// `?,?,?` for `n` parameters.
pub fn marks(n: usize) -> String {
    vec!["?"; n].join(",")
}
