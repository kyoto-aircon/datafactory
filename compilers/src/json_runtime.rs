//! Self-contained JSON runtime embedded into generated Rust artifacts, so a
//! compiled factory builds with plain `rustc` — no cargo project, no external
//! crates. Consumption hosts can run factories with only a Rust toolchain.
//!
//! The backend's rust gate harness embeds the same module, so gating a rust
//! implementation needs nothing but `rustc` as well.
//!
//! `json::Value` is the whole data model a node recipe sees: `as_str`/`as_string`,
//! `as_i64`/`as_u64`/`as_f64`, `as_bool`, `as_array`, `as_object`, `get`/`at`,
//! `is_*`, indexing by key or position, `Display` (JSON), and `Value::from`.
//! Recipes are written against this surface, not serde_json's.

pub const RUST_JSON_MODULE: &str = r##"pub mod json {
    use std::collections::BTreeMap;
    use std::fmt;
    use std::ops::Index;

    #[derive(Debug, Clone, PartialEq)]
    pub enum Value {
        Null,
        Bool(bool),
        Number(f64),
        String(String),
        Array(Vec<Value>),
        Object(BTreeMap<String, Value>),
    }

    /// Returned by `Index<&str>` for a key that is not in the object: reading a
    /// missing field is not an error, it is `null`.
    static NULL_VALUE: Value = Value::Null;

    impl Value {
        pub fn as_string(&self) -> String {
            match self {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            }
        }
        pub fn as_str(&self) -> Option<&str> {
            match self {
                Value::String(s) => Some(s),
                _ => None,
            }
        }
        pub fn as_f64(&self) -> f64 {
            match self {
                Value::Number(n) => *n,
                _ => f64::NAN,
            }
        }
        pub fn as_i64(&self) -> Option<i64> {
            match self {
                Value::Number(n) => Some(*n as i64),
                _ => None,
            }
        }
        pub fn as_u64(&self) -> Option<u64> {
            match self {
                Value::Number(n) if *n >= 0.0 => Some(*n as u64),
                _ => None,
            }
        }
        pub fn as_bool(&self) -> Option<bool> {
            match self {
                Value::Bool(b) => Some(*b),
                _ => None,
            }
        }
        pub fn as_array(&self) -> &Vec<Value> {
            match self {
                Value::Array(a) => a,
                // `panic!` only formats when it can, and generated artifacts are
                // built without `--edition 2021`: pass the value explicitly.
                other => panic!("not an array: {}", other),
            }
        }
        pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
            match self {
                Value::Object(o) => Some(o),
                _ => None,
            }
        }
        /// Object field by name, `None` when this is not an object or lacks the key.
        pub fn get(&self, key: &str) -> Option<&Value> {
            self.as_object().and_then(|o| o.get(key))
        }
        /// Array element by position, `None` when this is not an array or too short.
        pub fn at(&self, i: usize) -> Option<&Value> {
            self.as_array().get(i)
        }
        pub fn is_null(&self) -> bool {
            matches!(self, Value::Null)
        }
        pub fn is_bool(&self) -> bool {
            matches!(self, Value::Bool(_))
        }
        pub fn is_number(&self) -> bool {
            matches!(self, Value::Number(_))
        }
        pub fn is_string(&self) -> bool {
            matches!(self, Value::String(_))
        }
        pub fn is_array(&self) -> bool {
            matches!(self, Value::Array(_))
        }
        pub fn is_object(&self) -> bool {
            matches!(self, Value::Object(_))
        }
    }

    impl Index<usize> for Value {
        type Output = Value;
        fn index(&self, i: usize) -> &Value {
            &self.as_array()[i]
        }
    }

    impl Index<&str> for Value {
        type Output = Value;
        fn index(&self, key: &str) -> &Value {
            self.get(key).unwrap_or(&NULL_VALUE)
        }
    }

    impl From<&str> for Value {
        fn from(s: &str) -> Value {
            Value::String(s.to_string())
        }
    }
    impl From<String> for Value {
        fn from(s: String) -> Value {
            Value::String(s)
        }
    }
    impl From<bool> for Value {
        fn from(b: bool) -> Value {
            Value::Bool(b)
        }
    }
    impl From<i64> for Value {
        fn from(n: i64) -> Value {
            Value::Number(n as f64)
        }
    }
    impl From<u64> for Value {
        fn from(n: u64) -> Value {
            Value::Number(n as f64)
        }
    }
    impl From<f64> for Value {
        fn from(n: f64) -> Value {
            Value::Number(n)
        }
    }
    impl From<Vec<Value>> for Value {
        fn from(items: Vec<Value>) -> Value {
            Value::Array(items)
        }
    }

    impl fmt::Display for Value {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Value::Null => write!(f, "null"),
                Value::Bool(b) => write!(f, "{b}"),
                Value::Number(n) => {
                    if n.fract() == 0.0 && n.abs() < 9.0e15 {
                        write!(f, "{}", *n as i64)
                    } else {
                        write!(f, "{n}")
                    }
                }
                Value::String(s) => write!(f, "{}", escape(s)),
                Value::Array(a) => {
                    write!(f, "[")?;
                    for (i, v) in a.iter().enumerate() {
                        if i > 0 {
                            write!(f, ",")?;
                        }
                        write!(f, "{v}")?;
                    }
                    write!(f, "]")
                }
                Value::Object(o) => {
                    write!(f, "{{")?;
                    for (i, (k, v)) in o.iter().enumerate() {
                        if i > 0 {
                            write!(f, ",")?;
                        }
                        write!(f, "{}:{v}", escape(k))?;
                    }
                    write!(f, "}}")
                }
            }
        }
    }

    fn escape(s: &str) -> String {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    struct Parser {
        chars: Vec<char>,
        pos: usize,
    }

    impl Parser {
        fn peek(&self) -> Option<char> {
            self.chars.get(self.pos).copied()
        }
        fn next(&mut self) -> Option<char> {
            let c = self.peek();
            if c.is_some() {
                self.pos += 1;
            }
            c
        }
        fn skip_ws(&mut self) {
            while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
                self.pos += 1;
            }
        }
        fn expect(&mut self, c: char) -> Result<(), String> {
            if self.next() == Some(c) {
                Ok(())
            } else {
                Err(format!("expected '{c}' at position {}", self.pos))
            }
        }
        fn lit(&mut self, word: &str, v: Value) -> Result<Value, String> {
            for c in word.chars() {
                self.expect(c)?;
            }
            Ok(v)
        }
        fn value(&mut self) -> Result<Value, String> {
            self.skip_ws();
            match self.peek() {
                Some('{') => self.object(),
                Some('[') => self.array(),
                Some('"') => Ok(Value::String(self.string()?)),
                Some('t') => self.lit("true", Value::Bool(true)),
                Some('f') => self.lit("false", Value::Bool(false)),
                Some('n') => self.lit("null", Value::Null),
                Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
                other => Err(format!("unexpected {other:?} at position {}", self.pos)),
            }
        }
        fn number(&mut self) -> Result<Value, String> {
            let start = self.pos;
            if self.peek() == Some('-') {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
            if self.peek() == Some('.') {
                self.pos += 1;
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            if matches!(self.peek(), Some('e') | Some('E')) {
                self.pos += 1;
                if matches!(self.peek(), Some('+') | Some('-')) {
                    self.pos += 1;
                }
                while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            let text: String = self.chars[start..self.pos].iter().collect();
            text.parse::<f64>().map(Value::Number).map_err(|e| e.to_string())
        }
        fn string(&mut self) -> Result<String, String> {
            self.expect('"')?;
            let mut out = String::new();
            loop {
                match self.next() {
                    None => return Err("unterminated string".to_string()),
                    Some('"') => return Ok(out),
                    Some('\\') => match self.next() {
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some('/') => out.push('/'),
                        Some('b') => out.push('\u{0008}'),
                        Some('f') => out.push('\u{000C}'),
                        Some('n') => out.push('\n'),
                        Some('r') => out.push('\r'),
                        Some('t') => out.push('\t'),
                        Some('u') => {
                            let hex: String = (0..4).filter_map(|_| self.next()).collect();
                            let cp = u32::from_str_radix(&hex, 16).map_err(|e| e.to_string())?;
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                        other => return Err(format!("bad escape {other:?}")),
                    },
                    Some(c) => out.push(c),
                }
            }
        }
        fn array(&mut self) -> Result<Value, String> {
            self.expect('[')?;
            let mut items = Vec::new();
            self.skip_ws();
            if self.peek() == Some(']') {
                self.pos += 1;
                return Ok(Value::Array(items));
            }
            loop {
                items.push(self.value()?);
                self.skip_ws();
                match self.next() {
                    Some(',') => continue,
                    Some(']') => return Ok(Value::Array(items)),
                    other => return Err(format!("expected ',' or ']' got {other:?}")),
                }
            }
        }
        fn object(&mut self) -> Result<Value, String> {
            self.expect('{')?;
            let mut map = BTreeMap::new();
            self.skip_ws();
            if self.peek() == Some('}') {
                self.pos += 1;
                return Ok(Value::Object(map));
            }
            loop {
                self.skip_ws();
                let key = self.string()?;
                self.skip_ws();
                self.expect(':')?;
                let v = self.value()?;
                map.insert(key, v);
                self.skip_ws();
                match self.next() {
                    Some(',') => continue,
                    Some('}') => return Ok(Value::Object(map)),
                    other => return Err(format!("expected ',' or '}}' got {other:?}")),
                }
            }
        }
    }

    pub fn parse(input: &str) -> Result<Value, String> {
        let mut p = Parser {
            chars: input.chars().collect(),
            pos: 0,
        };
        let v = p.value()?;
        p.skip_ws();
        if p.pos != p.chars.len() {
            return Err("trailing characters".to_string());
        }
        Ok(v)
    }
}
"##;
