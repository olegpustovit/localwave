//! A small JSON reader with ordered objects, f64 numbers and bounded nesting.
#[derive(Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(items) => items.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Json::Str(s)) => s,
            _ => "",
        }
    }
    pub fn num(&self, key: &str) -> f64 {
        match self.get(key) {
            Some(Json::Num(n)) => *n,
            _ => 0.0,
        }
    }
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.get(key), Some(Json::Bool(true)))
    }
    pub fn items(&self, key: &str) -> &[Json] {
        match self.get(key) {
            Some(Json::Arr(items)) => items,
            _ => &[],
        }
    }
}

pub fn parse(text: &str) -> Result<Json, String> {
    let mut p = (text.as_bytes(), 0usize);
    let value = value(&mut p, 0)?;
    ws(&mut p);
    if p.1 != p.0.len() {
        return Err("Trailing JSON data".into());
    }
    Ok(value)
}

type P<'a> = (&'a [u8], usize);
fn ws(p: &mut P) {
    while matches!(p.0.get(p.1), Some(b' ' | b'\n' | b'\r' | b'\t')) {
        p.1 += 1;
    }
}
fn eat(p: &mut P, byte: u8) -> Result<(), String> {
    ws(p);
    if p.0.get(p.1) == Some(&byte) {
        p.1 += 1;
        Ok(())
    } else {
        Err(format!("Expected '{}' at byte {}", byte as char, p.1))
    }
}
fn value(p: &mut P, depth: usize) -> Result<Json, String> {
    ws(p);
    match p.0.get(p.1).copied() {
        Some(b'{' | b'[') if depth == 64 => Err("JSON nesting exceeds 64 levels".into()),
        Some(b'{') => {
            p.1 += 1;
            let mut items = Vec::new();
            ws(p);
            if p.0.get(p.1) == Some(&b'}') {
                p.1 += 1;
                return Ok(Json::Obj(items));
            }
            loop {
                ws(p);
                let key = string(p)?;
                eat(p, b':')?;
                items.push((key, value(p, depth + 1)?));
                ws(p);
                match p.0.get(p.1) {
                    Some(b',') => p.1 += 1,
                    Some(b'}') => {
                        p.1 += 1;
                        return Ok(Json::Obj(items));
                    }
                    _ => return Err(format!("Bad object at byte {}", p.1)),
                }
            }
        }
        Some(b'[') => {
            p.1 += 1;
            let mut items = Vec::new();
            ws(p);
            if p.0.get(p.1) == Some(&b']') {
                p.1 += 1;
                return Ok(Json::Arr(items));
            }
            loop {
                items.push(value(p, depth + 1)?);
                ws(p);
                match p.0.get(p.1) {
                    Some(b',') => p.1 += 1,
                    Some(b']') => {
                        p.1 += 1;
                        return Ok(Json::Arr(items));
                    }
                    _ => return Err(format!("Bad array at byte {}", p.1)),
                }
            }
        }
        Some(b'"') => Ok(Json::Str(string(p)?)),
        Some(b't') if p.0[p.1..].starts_with(b"true") => {
            p.1 += 4;
            Ok(Json::Bool(true))
        }
        Some(b'f') if p.0[p.1..].starts_with(b"false") => {
            p.1 += 5;
            Ok(Json::Bool(false))
        }
        Some(b'n') if p.0[p.1..].starts_with(b"null") => {
            p.1 += 4;
            Ok(Json::Null)
        }
        Some(_) => number(p),
        None => Err("Unexpected end of JSON".into()),
    }
}

fn number(p: &mut P) -> Result<Json, String> {
    let start = p.1;
    let bad_value = || format!("Bad value at byte {start}");
    if p.0.get(p.1) == Some(&b'-') {
        p.1 += 1;
    }
    if p.0.get(p.1) == Some(&b'0') {
        p.1 += 1;
    } else if !digits(p) {
        return Err(bad_value());
    }
    if p.0.get(p.1) == Some(&b'.') {
        p.1 += 1;
        if !digits(p) {
            return Err(bad_value());
        }
    }
    if matches!(p.0.get(p.1), Some(b'e' | b'E')) {
        p.1 += 1;
        if matches!(p.0.get(p.1), Some(b'+' | b'-')) {
            p.1 += 1;
        }
        if !digits(p) {
            return Err(bad_value());
        }
    }
    let n: f64 = std::str::from_utf8(&p.0[start..p.1])
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(bad_value)?;
    if !n.is_finite() {
        return Err(bad_value());
    }
    Ok(Json::Num(n))
}

fn digits(p: &mut P) -> bool {
    let start = p.1;
    while p.0.get(p.1).is_some_and(u8::is_ascii_digit) {
        p.1 += 1;
    }
    p.1 != start
}

fn string(p: &mut P) -> Result<String, String> {
    if p.0.get(p.1) != Some(&b'"') {
        return Err(format!("Expected string at byte {}", p.1));
    }
    p.1 += 1;
    let mut out: Vec<u8> = Vec::new();
    loop {
        let byte = *p.0.get(p.1).ok_or("Unterminated string")?;
        p.1 += 1;
        match byte {
            b'"' => return String::from_utf8(out).map_err(|e| e.to_string()),
            b'\\' => {
                let escape = *p.0.get(p.1).ok_or("Unterminated escape")?;
                p.1 += 1;
                let c = match escape {
                    b'n' => '\n',
                    b't' => '\t',
                    b'r' => '\r',
                    b'b' => '\u{8}',
                    b'f' => '\u{c}',
                    b'u' => {
                        let high = unicode_unit(p)?;
                        let code = if (0xD800..=0xDBFF).contains(&high) {
                            if !p.0[p.1..].starts_with(b"\\u") {
                                return Err("Unpaired JSON surrogate".into());
                            }
                            p.1 += 2;
                            let low = unicode_unit(p)?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err("Unpaired JSON surrogate".into());
                            }
                            0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
                        } else {
                            high
                        };
                        char::from_u32(code).ok_or("Bad \\u escape")?
                    }
                    b'"' | b'\\' | b'/' => escape as char,
                    _ => return Err("Bad JSON escape".into()),
                };
                out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
            0..=0x1f => return Err("Unescaped JSON control character".into()),
            _ => out.push(byte),
        }
    }
}

fn unicode_unit(p: &mut P) -> Result<u32, String> {
    let hex = p.0.get(p.1..p.1 + 4).ok_or("Short \\u escape")?;
    if !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err("Bad JSON Unicode escape".into());
    }
    p.1 += 4;
    u32::from_str_radix(std::str::from_utf8(hex).unwrap(), 16).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_escapes_and_nesting() {
        let json = parse(r#"{"a":[1,-2.5,true,null],"s":"x·😀\n","o":{}}"#).unwrap();
        assert_eq!(json.items("a").len(), 4);
        assert_eq!(json.str("s"), "x\u{b7}\u{1f600}\n");
        assert!(parse("{\"a\":1} x").is_err());
    }

    #[test]
    fn limits_arrays_and_objects_to_64_levels() {
        for (start, end) in [("[", "]"), (r#"{"x":"#, "}")] {
            assert!(parse(&format!("{}null{}", start.repeat(64), end.repeat(64))).is_ok());
            assert!(parse(&format!("{}null{}", start.repeat(65), end.repeat(65))).is_err());
        }
    }

    #[test]
    fn rejects_invalid_numbers_and_string_escapes() {
        for invalid in [
            "+1",
            "1.",
            ".5",
            "01",
            "1e",
            "1e9999",
            "\"\n\"",
            r#""\x""#,
            r#""\uD800""#,
            r#""\u-123""#,
        ] {
            assert!(parse(invalid).is_err(), "{invalid:?}");
        }
        assert_eq!(parse(r#""\uD83D\uDE00""#).unwrap(), Json::Str("😀".into()));
    }
}
