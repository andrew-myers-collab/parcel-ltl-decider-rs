//! Small JSON value with a reader and a pretty writer.
//! Objects keep the key order of the input. Number text follows the JavaScript rules
//! for the ranges that this tool uses, so report text matches the original.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// Look up a key. A list answers to index keys, as in JavaScript.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k.as_str() == key).map(|(_, v)| v),
            Json::Arr(items) => match key.parse::<usize>() {
                Ok(i) => items.get(i),
                Err(_) => None,
            },
            _ => None,
        }
    }

    /// The value as a finite number, or None.
    pub fn num(&self) -> Option<f64> {
        match self {
            Json::Num(x) if x.is_finite() => Some(*x),
            _ => None,
        }
    }

    /// True for objects and lists (JavaScript `typeof v === 'object'`, not null).
    pub fn is_object_like(&self) -> bool {
        matches!(self, Json::Obj(_) | Json::Arr(_))
    }

    /// JavaScript truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(b) => *b,
            Json::Num(x) => *x != 0.0 && !x.is_nan(),
            Json::Str(s) => !s.is_empty(),
            Json::Arr(_) | Json::Obj(_) => true,
        }
    }

    /// Keys in JavaScript `Object.keys` order: index keys ascending, then the others in input order.
    pub fn keys(&self) -> Vec<String> {
        match self {
            Json::Arr(items) => (0..items.len()).map(|i| i.to_string()).collect(),
            Json::Obj(pairs) => {
                let mut index_keys: Vec<(u64, String)> = Vec::new();
                let mut other: Vec<String> = Vec::new();
                for (k, _) in pairs {
                    match index_key(k) {
                        Some(n) => index_keys.push((n, k.clone())),
                        None => other.push(k.clone()),
                    }
                }
                index_keys.sort();
                let mut out: Vec<String> = index_keys.into_iter().map(|(_, k)| k).collect();
                out.extend(other);
                out
            }
            _ => Vec::new(),
        }
    }

    /// JavaScript `String(value)`.
    pub fn js_text(&self) -> String {
        match self {
            Json::Null => "null".to_string(),
            Json::Bool(b) => b.to_string(),
            Json::Num(x) => fmt_num(*x),
            Json::Str(s) => s.clone(),
            Json::Arr(items) => {
                let parts: Vec<String> = items
                    .iter()
                    .map(|v| match v {
                        Json::Null => String::new(),
                        other => other.js_text(),
                    })
                    .collect();
                parts.join(",")
            }
            Json::Obj(_) => "[object Object]".to_string(),
        }
    }
}

fn index_key(k: &str) -> Option<u64> {
    if k.is_empty() || k.len() > 10 || !k.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if k.len() > 1 && k.starts_with('0') {
        return None;
    }
    match k.parse::<u64>() {
        Ok(n) if n < 4_294_967_295 => Some(n),
        _ => None,
    }
}

/// Number text as JavaScript writes it (no exponent form; this tool does not need it).
pub fn fmt_num(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_string()
    } else if x.is_infinite() {
        if x > 0.0 {
            "Infinity".to_string()
        } else {
            "-Infinity".to_string()
        }
    } else if x == 0.0 {
        "0".to_string()
    } else {
        format!("{}", x)
    }
}

/// Read one JSON value from text.
pub fn parse(text: &str) -> Result<Json, String> {
    let mut p = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    p.skip_ws();
    let v = p.value()?;
    p.skip_ws();
    if p.pos != p.chars.len() {
        return Err(p.error("unexpected text after the value"));
    }
    Ok(v)
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn error(&self, msg: &str) -> String {
        format!("JSON error at character {}: {}", self.pos, msg)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\u{feff}' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn word(&mut self, word: &str, v: Json) -> Result<Json, String> {
        for c in word.chars() {
            if self.peek() != Some(c) {
                return Err(self.error("unknown word"));
            }
            self.pos += 1;
        }
        Ok(v)
    }

    fn value(&mut self) -> Result<Json, String> {
        match self.peek() {
            None => Err(self.error("unexpected end of text")),
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('"') => {
                let s = self.string()?;
                Ok(Json::Str(s))
            }
            Some('t') => self.word("true", Json::Bool(true)),
            Some('f') => self.word("false", Json::Bool(false)),
            Some('n') => self.word("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => self.number(),
            Some(_) => Err(self.error("unexpected character")),
        }
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        match text.parse::<f64>() {
            Ok(x) => Ok(Json::Num(x)),
            Err(_) => Err(self.error("bad number")),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut n: u32 = 0;
        for _ in 0..4 {
            let d = match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => d,
                None => return Err(self.error("bad \\u escape")),
            };
            n = n * 16 + d;
            self.pos += 1;
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1; // skip the opening quote
        let mut out = String::new();
        loop {
            let c = match self.peek() {
                Some(c) => c,
                None => return Err(self.error("unterminated string")),
            };
            self.pos += 1;
            if c == '"' {
                return Ok(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let e = match self.peek() {
                Some(e) => e,
                None => return Err(self.error("unterminated string")),
            };
            self.pos += 1;
            match e {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'u' => {
                    let hi = self.hex4()?;
                    let pair_follows = self.peek() == Some('\\') && self.chars.get(self.pos + 1).copied() == Some('u');
                    if (0xD800..0xDC00).contains(&hi) && pair_follows {
                        self.pos += 2;
                        let lo = self.hex4()?;
                        let code = 0x10000 + ((hi - 0xD800) << 10) + (lo.wrapping_sub(0xDC00) & 0x3FF);
                        out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    } else {
                        out.push(char::from_u32(hi).unwrap_or('\u{fffd}'));
                    }
                }
                _ => return Err(self.error("bad escape")),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut items: Vec<Json> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            self.skip_ws();
            let v = self.value()?;
            items.push(v);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some(']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(self.error("expected , or ]")),
            }
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.pos += 1;
        let mut pairs: Vec<(String, Json)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Ok(Json::Obj(pairs));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some('"') {
                return Err(self.error("expected a key"));
            }
            let key = self.string()?;
            self.skip_ws();
            if self.peek() != Some(':') {
                return Err(self.error("expected :"));
            }
            self.pos += 1;
            self.skip_ws();
            let v = self.value()?;
            // A repeated key keeps its first place and takes the last value, as in JavaScript.
            match pairs.iter().position(|(k, _)| *k == key) {
                Some(i) => pairs[i].1 = v,
                None => pairs.push((key, v)),
            }
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(pairs));
                }
                _ => return Err(self.error("expected , or }")),
            }
        }
    }
}

/// Write a value with 2-space indent, the same layout as `JSON.stringify(v, null, 2)`.
pub fn to_pretty(v: &Json) -> String {
    let mut out = String::new();
    write_value(&mut out, v, 0);
    out
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_value(out: &mut String, v: &Json, depth: usize) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Num(x) => {
            if x.is_finite() {
                out.push_str(&fmt_num(*x));
            } else {
                out.push_str("null");
            }
        }
        Json::Str(s) => write_str(out, s),
        Json::Arr(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 1);
                write_value(out, item, depth + 1);
            }
            out.push('\n');
            indent(out, depth);
            out.push(']');
        }
        Json::Obj(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (k, item)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 1);
                write_str(out, k);
                out.push_str(": ");
                write_value(out, item, depth + 1);
            }
            out.push('\n');
            indent(out, depth);
            out.push('}');
        }
    }
}

fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Compare two values. Numbers are equal when they differ by at most 1e-9 (relative).
/// Object key order does not matter. Returns the path of the first difference.
pub fn diff(a: &Json, b: &Json, path: &str) -> Option<String> {
    match (a, b) {
        (Json::Num(x), Json::Num(y)) => {
            let (x, y) = (*x, *y);
            let tol = 1e-9 * x.abs().max(y.abs()).max(1.0);
            if (x - y).abs() <= tol {
                None
            } else {
                Some(format!("{}: {} is not {}", path, fmt_num(x), fmt_num(y)))
            }
        }
        (Json::Arr(xs), Json::Arr(ys)) => {
            if xs.len() != ys.len() {
                return Some(format!("{}: list length {} is not {}", path, xs.len(), ys.len()));
            }
            for (i, (x, y)) in xs.iter().zip(ys.iter()).enumerate() {
                let d = diff(x, y, &format!("{}[{}]", path, i));
                if d.is_some() {
                    return d;
                }
            }
            None
        }
        (Json::Obj(xs), Json::Obj(ys)) => {
            if xs.len() != ys.len() {
                return Some(format!("{}: key count {} is not {}", path, xs.len(), ys.len()));
            }
            for (k, x) in xs {
                let d = match b.get(k) {
                    None => Some(format!("{}.{}: key is missing", path, k)),
                    Some(y) => diff(x, y, &format!("{}.{}", path, k)),
                };
                if d.is_some() {
                    return d;
                }
            }
            None
        }
        _ => {
            if a == b {
                None
            } else {
                Some(format!("{}: {} is not {}", path, a.js_text(), b.js_text()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_print_round_trip() {
        let text = "{\n  \"a\": [\n    1,\n    2.5,\n    \"x\"\n  ],\n  \"b\": {},\n  \"c\": [],\n  \"d\": null,\n  \"e\": true\n}";
        let v = parse(text).unwrap();
        assert_eq!(to_pretty(&v), text);
    }

    #[test]
    fn string_escapes() {
        let v = parse(r#""a\"b\\c\n\u0041\ud83d\ude00""#).unwrap();
        assert_eq!(v, Json::Str("a\"b\\c\nA\u{1F600}".to_string()));
        assert_eq!(to_pretty(&Json::Str("q\"\u{1}".to_string())), "\"q\\\"\\u0001\"");
    }

    #[test]
    fn number_text_like_javascript() {
        assert_eq!(fmt_num(100.0), "100");
        assert_eq!(fmt_num(0.85), "0.85");
        assert_eq!(fmt_num(-0.0), "0");
        assert_eq!(fmt_num(1.7632653061224488), "1.7632653061224488");
        assert_eq!(fmt_num(0.1 + 0.2), "0.30000000000000004");
    }

    #[test]
    fn keys_put_index_keys_first() {
        let v = parse(r#"{"b": 1, "10": 2, "a": 3, "2": 4}"#).unwrap();
        assert_eq!(v.keys(), vec!["2", "10", "b", "a"]);
    }

    #[test]
    fn bad_json_is_an_error() {
        assert!(parse("{\"a\": }").is_err());
        assert!(parse("[1, 2").is_err());
        assert!(parse("[1] x").is_err());
    }

    #[test]
    fn diff_uses_tolerance_and_ignores_key_order() {
        let a = parse(r#"{"x": 1.0000000000001, "y": [1, 2]}"#).unwrap();
        let b = parse(r#"{"y": [1, 2], "x": 1}"#).unwrap();
        assert_eq!(diff(&a, &b, "$"), None);
        let c = parse(r#"{"y": [1, 3], "x": 1}"#).unwrap();
        assert_eq!(diff(&a, &c, "$"), Some("$.y[1]: 2 is not 3".to_string()));
    }
}
