//! Java / Kotlin `toString()` -> JSON converter.
//!
//! Supports:
//! - Nested objects `User{id=1, address=Address{city='Beijing'}}`
//! - Lists `[a, b, c]` and Java/Commons arrays `{a, b}`
//! - Maps `{k1=v1, k2=v2}` and plain JSON `{"a": 1}`
//! - Primitive inference (number / bool / null) and escaped characters in strings
//! - Lombok `@ToString` / Kotlin / record style `Person(name=Alice, age=30)`
//! - Apache Commons `ToStringBuilder` style `Person@1a2b3c[name=Alice, age=30]`,
//!   short prefix `Person[name=Alice]`, no class name `[name=Alice]`, multi-line
//! - Optional `_type` field preserving the class name

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub pretty: bool,
    pub include_type: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pretty: true,
            include_type: false,
        }
    }
}

/// Converts a `toString()` representation into a JSON string.
pub fn convert(input: &str, opts: Options) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("输入为空".to_string());
    }

    let chosen = match try_parse(trimmed, opts) {
        Ok((v, n)) if trailing_ok(&trimmed[n..]) => Ok((v, n)),
        first => {
            // Tolerate a log prefix, e.g. "2026-12-23 INFO User{name='Tom'}"
            let fallback = trimmed.find(|c| c == '{' || c == '[').and_then(|idx| {
                let tail = &trimmed[idx..];
                let (v, n) = try_parse(tail, opts).ok()?;
                if trailing_ok(&tail[n..]) {
                    Some((v, idx + n))
                } else {
                    None
                }
            });
            match fallback {
                Some(ok) => Ok(ok),
                None => match first {
                    Ok((_, n)) => Err(format!(
                        "存在无法解析的尾部内容：{}",
                        truncate(trimmed[n..].trim(), 60)
                    )),
                    Err(e) => Err(e),
                },
            }
        }
    };
    let (value, _) = chosen?;

    let mut out = String::new();
    write_json(&value, &mut out, 0, opts.pretty);
    Ok(out)
}

fn trailing_ok(rest: &str) -> bool {
    let r = rest.trim();
    r.is_empty() || r == ";" || r == ","
}

fn truncate(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i >= max_chars {
            out.push_str("...");
            break;
        }
        out.push(c);
    }
    out
}

fn try_parse(input: &str, opts: Options) -> Result<(JsonValue, usize), String> {
    let mut p = Parser {
        s: input,
        pos: 0,
        include_type: opts.include_type,
    };
    let value = p.parse_value()?;
    p.skip_ws();
    Ok((value, p.pos))
}

struct Parser<'a> {
    s: &'a str,
    pos: usize,
    include_type: bool,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> {
        self.s[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        let c = self.peek().ok_or_else(|| "意外的输入结束".to_string())?;
        match c {
            '{' => {
                self.bump();
                self.parse_object('{', None)
            }
            '[' => {
                if self.no_class_name_commons_object() {
                    self.bump();
                    self.parse_object('[', None)
                } else {
                    self.bump();
                    self.parse_array_ending_with(']')
                }
            }
            '\'' | '"' => Ok(JsonValue::String(self.parse_quoted()?)),
            _ => {
                // Apache Commons ToStringBuilder: `Person@1a2b3c[...]` or `Person[...]`.
                if let Some((type_name, _hash, bracket_offset)) = self.commons_prefix() {
                    self.pos += bracket_offset;
                    self.bump(); // '['
                    let type_field = if self.include_type {
                        Some(type_name.as_str())
                    } else {
                        None
                    };
                    return self.parse_object('[', type_field);
                }
                self.parse_bare()
            }
        }
    }

    /// Detects `[key=value, ...]` (Apache Commons NO_CLASS_NAME_STYLE) vs a normal list.
    fn no_class_name_commons_object(&self) -> bool {
        let rest = &self.s[self.pos + 1..];
        let mut chars = rest.chars();
        match chars.next() {
            Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$' || c == '\'' || c == '"' => {}
            _ => return false,
        }
        for c in chars {
            match c {
                '=' | ':' => return true,
                ',' | ']' | '}' | ')' | '\n' | '\r' => return false,
                _ => {}
            }
        }
        false
    }

    /// Matches `ClassName@<hex>[` or `ClassName[` for Apache Commons styles.
    fn commons_prefix(&self) -> Option<(String, Option<String>, usize)> {
        let rest = &self.s[self.pos..];
        let mut i = 0;
        let bytes = rest.as_bytes();
        if i >= bytes.len() || !(bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$') {
            return None;
        }
        i += 1;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || matches!(bytes[i], b'_' | b'$' | b'.'))
        {
            i += 1;
        }
        let name = rest[..i].to_string();
        let mut hash = None;
        if i < bytes.len() && bytes[i] == b'@' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i == start {
                return None;
            }
            hash = Some(rest[start..i].to_string());
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'[' {
            Some((name, hash, i))
        } else {
            None
        }
    }

    /// Reads a bare (unquoted) token, or a `ClassName{...}` / `ClassName(...)` object.
    fn parse_bare(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        let mut end = start;
        let mut object_start = None;

        while let Some(c) = self.peek() {
            if matches!(c, ',' | ']' | '}' | ')' | '\n' | '\r') {
                break;
            }
            if c == '{' || c == '(' {
                let prefix = self.s[start..self.pos].trim();
                if looks_like_type_name(prefix) {
                    object_start = Some((self.pos, c));
                    break;
                }
            }
            self.bump();
            end = self.pos;
        }

        if let Some((brace_pos, opening)) = object_start {
            let type_name = self.s[start..brace_pos].trim();
            let clean_name = type_name.split('@').next().unwrap_or(type_name).trim();
            self.pos = brace_pos;
            self.bump();
            let type_field = if self.include_type {
                Some(clean_name)
            } else {
                None
            };
            return self.parse_object(opening, type_field);
        }

        let token = self.s[start..end].trim();
        Ok(parse_scalar(token))
    }

    fn parse_object(
        &mut self,
        opening: char,
        type_name: Option<&str>,
    ) -> Result<JsonValue, String> {
        let closing = match opening {
            '{' => '}',
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        let mut fields: Vec<(String, JsonValue)> = Vec::new();
        if let Some(tn) = type_name {
            fields.push(("_type".to_string(), JsonValue::String(tn.to_string())));
        }

        self.skip_ws();
        if self.peek() == Some(closing) {
            self.bump();
            return Ok(JsonValue::Object(fields));
        }

        // `{a, b}` is a Java / Apache Commons array, not a map: no `=` or `:` separators.
        if !self.has_key_value_separator() {
            return self.parse_array_ending_with(closing);
        }

        loop {
            let key = self.parse_key()?;
            self.skip_ws();
            let sep = self
                .peek()
                .ok_or_else(|| format!("字段 '{key}' 后缺少 '=' 或 ':'"))?;
            if sep != '=' && sep != ':' {
                return Err(format!(
                    "字段 '{key}' 后期望 '=' 或 ':'，实际遇到 '{sep}'"
                ));
            }
            self.bump();
            let value = self.parse_value()?;
            fields.push((key, value));

            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.skip_ws();
                    if self.peek() == Some(closing) {
                        self.bump();
                        break;
                    }
                }
                Some(c) if c == closing => {
                    self.bump();
                    break;
                }
                Some(c) => {
                    return Err(format!(
                        "对象内期望 ',' 或 '{closing}'，实际遇到 '{c}'"
                    ))
                }
                None => return Err(format!("对象未闭合，缺少 '{closing}'")),
            }
        }

        Ok(JsonValue::Object(fields))
    }

    /// Checks for a top-level `=` or `:` separating fields inside `{...}` / `[...]`.
    /// Also treats whitespace between two bare tokens (`name 'Tom'`) as a malformed
    /// object so the object parser reports a proper error instead of an array.
    fn has_key_value_separator(&self) -> bool {
        let mut depth = 0usize;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut token_since_delim = false;
        let mut whitespace = false;
        for c in self.s[self.pos..].chars() {
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
                continue;
            }
            if c.is_whitespace() {
                whitespace = true;
                continue;
            }
            match c {
                '\'' | '"' => {
                    if whitespace && token_since_delim {
                        return true;
                    }
                    quote = Some(c);
                    token_since_delim = true;
                    whitespace = false;
                }
                '{' | '[' | '(' => depth += 1,
                '}' | ']' | ')' => {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                }
                ',' if depth == 0 => {
                    token_since_delim = false;
                    whitespace = false;
                }
                '=' | ':' if depth == 0 => return true,
                _ => {
                    if whitespace && token_since_delim && depth == 0 {
                        return true;
                    }
                    token_since_delim = true;
                    whitespace = false;
                }
            }
        }
        false
    }

    fn parse_array_ending_with(&mut self, closing: char) -> Result<JsonValue, String> {
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(closing) {
            self.bump();
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.bump();
                    self.skip_ws();
                    if self.peek() == Some(closing) {
                        self.bump();
                        break;
                    }
                }
                Some(c) if c == closing => {
                    self.bump();
                    break;
                }
                Some(c) => return Err(format!("数组内期望 ',' 或 '{closing}'，实际遇到 '{c}'")),
                None => return Err(format!("数组未闭合，缺少 '{closing}'")),
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_key(&mut self) -> Result<String, String> {
        self.skip_ws();
        let c = self.peek().ok_or_else(|| "对象缺少字段名".to_string())?;
        if c == '\'' || c == '"' {
            return self.parse_quoted();
        }
        let start = self.pos;
        while let Some(c) = self.peek() {
            if matches!(c, '=' | ':' | ',' | '}' | ']' | ')' | '\n' | '\r') {
                break;
            }
            self.bump();
        }
        let key = self.s[start..self.pos].trim();
        if key.is_empty() {
            return Err("对象缺少字段名".to_string());
        }
        Ok(key.to_string())
    }

    fn parse_quoted(&mut self) -> Result<String, String> {
        let quote = self.bump().unwrap();
        let mut out = String::new();
        while let Some(c) = self.bump() {
            if c == quote {
                return Ok(out);
            }
            if c == '\\' {
                let esc = self.bump().ok_or_else(|| "字符串转义未结束".to_string())?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            hex.push(self.bump().ok_or_else(|| "Unicode 转义不完整".to_string())?);
                        }
                        let code = u32::from_str_radix(&hex, 16)
                            .map_err(|_| "非法 Unicode 转义".to_string())?;
                        let ch = char::from_u32(code).ok_or_else(|| "非法 Unicode 码点".to_string())?;
                        out.push(ch);
                    }
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
        Err("字符串未闭合".to_string())
    }
}

/// Java/Kotlin class or generic type names never contain these characters.
fn looks_like_type_name(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let first = s.chars().next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_' || first == '$') {
        return false;
    }
    s.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(
                c,
                '_' | '$' | '.' | '<' | '>' | ',' | ' ' | '?' | '[' | ']' | '@'
            )
    })
}

fn parse_scalar(token: &str) -> JsonValue {
    match token {
        "null" | "NULL" | "Null" => JsonValue::Null,
        "true" | "TRUE" | "True" => JsonValue::Bool(true),
        "false" | "FALSE" | "False" => JsonValue::Bool(false),
        t if is_json_number(t) => JsonValue::Number(t.to_string()),
        t => JsonValue::String(t.to_string()),
    }
}

fn is_json_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    if i >= b.len() {
        return false;
    }
    if b[i] == b'0' {
        i += 1;
    } else if b[i].is_ascii_digit() {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    } else {
        return false;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return false;
        }
    }
    i == b.len()
}

fn write_json(v: &JsonValue, out: &mut String, depth: usize, pretty: bool) {
    match v {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => out.push_str(n),
        JsonValue::String(s) => {
            out.push('"');
            escape_json(s, out);
            out.push('"');
        }
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if pretty {
                    out.push('\n');
                    indent(out, depth + 1);
                }
                write_json(item, out, depth + 1, pretty);
            }
            if pretty {
                out.push('\n');
                indent(out, depth);
            }
            out.push(']');
        }
        JsonValue::Object(fields) => {
            if fields.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push('{');
            for (i, (key, value)) in fields.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if pretty {
                    out.push('\n');
                    indent(out, depth + 1);
                }
                out.push('"');
                escape_json(key, out);
                out.push('"');
                out.push(':');
                if pretty {
                    out.push(' ');
                }
                write_json(value, out, depth + 1, pretty);
            }
            if pretty {
                out.push('\n');
                indent(out, depth);
            }
            out.push('}');
        }
    }
}

fn escape_json(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth * 2 {
        out.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_to_string_with_nested_objects_and_arrays() {
        let input = "User{id=1, name='Alice', age=30, active=true, balance=12.5, \
                     friend=null, address=Address{city='Beijing', zip='100000'}, \
                     tags=['vip', \"new user\"], items=[Item{id=10, name='x'}, Item{id=20, name='y'}]}";
        let json = convert(input, Options::default()).unwrap();
        let expected = "{\n  \"id\": 1,\n  \"name\": \"Alice\",\n  \"age\": 30,\n  \
                        \"active\": true,\n  \"balance\": 12.5,\n  \"friend\": null,\n  \
                        \"address\": {\n    \"city\": \"Beijing\",\n    \"zip\": \"100000\"\n  },\n  \
                        \"tags\": [\n    \"vip\",\n    \"new user\"\n  ],\n  \
                        \"items\": [\n    {\n      \"id\": 10,\n      \"name\": \"x\"\n    },\n    \
                        {\n      \"id\": 20,\n      \"name\": \"y\"\n    }\n  ]\n}";
        assert_eq!(json, expected);
    }

    #[test]
    fn kotlin_and_lombok_parentheses_style() {
        let json = convert("Person(name=Alice, age=28, city=null)", Options::default()).unwrap();
        assert_eq!(
            json,
            "{\n  \"name\": \"Alice\",\n  \"age\": 28,\n  \"city\": null\n}"
        );
    }

    #[test]
    fn map_style_and_json_style() {
        let map = convert("{a=1, b='two', c=true}", Options::default()).unwrap();
        assert_eq!(map, "{\n  \"a\": 1,\n  \"b\": \"two\",\n  \"c\": true\n}");
        let json = convert("{\"a\": 1, \"b\": \"two\"}", Options::default()).unwrap();
        assert_eq!(json, "{\n  \"a\": 1,\n  \"b\": \"two\"\n}");
    }

    #[test]
    fn quoted_values_with_commas_equals_and_escapes() {
        let input = "Config{url='jdbc:mysql://host/db?a=1,b=2', text=\"say \\\"hi\\\", ok\", path='C:\\\\tmp\\\\a'}";
        let json = convert(input, Options { pretty: false, include_type: false }).unwrap();
        assert_eq!(
            json,
            "{\"url\":\"jdbc:mysql://host/db?a=1,b=2\",\"text\":\"say \\\"hi\\\", ok\",\"path\":\"C:\\\\tmp\\\\a\"}"
        );
    }

    #[test]
    fn top_level_array_and_empty_containers() {
        let json = convert("[Item{id=1}, 2, null, [], {}]", Options { pretty: false, include_type: false }).unwrap();
        assert_eq!(json, "[{\"id\":1},2,null,[],{}]");
    }

    #[test]
    fn scientific_notation_and_negative_numbers() {
        let json = convert("Metrics{rate=1.5E-3, delta=-42, name=NaN}", Options { pretty: false, include_type: false }).unwrap();
        assert_eq!(json, "{\"rate\":1.5E-3,\"delta\":-42,\"name\":\"NaN\"}");
    }

    #[test]
    fn include_type_option() {
        let json = convert("com.example.User{name='Tom'}", Options { pretty: false, include_type: true }).unwrap();
        assert_eq!(json, "{\"_type\":\"com.example.User\",\"name\":\"Tom\"}");
    }

    #[test]
    fn log_line_prefix_is_tolerated() {
        let json = convert("2026-12-23 10:00:00 INFO User{name='Tom', age=3}", Options { pretty: false, include_type: false }).unwrap();
        assert_eq!(json, "{\"name\":\"Tom\",\"age\":3}");
    }

    #[test]
    fn apache_commons_tostringbuilder_styles() {
        let opts = Options { pretty: false, include_type: false };
        // Default REFLECTION_STYLE with identity hash, nested object and array fields.
        let full = "Person@1a2b3c[name=Alice, age=30, tags={vip, beta}, \
                    address=Address@4d5e6f[city=Beijing, zip=100000], active=true, score=null]";
        assert_eq!(
            convert(full, opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30,\"tags\":[\"vip\",\"beta\"],\
             \"address\":{\"city\":\"Beijing\",\"zip\":100000},\"active\":true,\"score\":null}"
        );
        // SHORT_PREFIX_STYLE and NO_CLASS_NAME_STYLE.
        assert_eq!(
            convert("Person[name=Alice, age=30]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        assert_eq!(
            convert("[name=Alice, age=30]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        // MULTI_LINE_STYLE.
        assert_eq!(
            convert("Person@1a2b3c[\n  name=Alice,\n  age=30\n]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        // `_type` keeps the class name only, without the identity hash.
        let typed = convert("Person@1a2b3c[name=Alice]", Options { pretty: false, include_type: true }).unwrap();
        assert_eq!(typed, "{\"_type\":\"Person\",\"name\":\"Alice\"}");
    }

    #[test]
    fn all_supported_tostring_styles() {
        let opts = Options { pretty: false, include_type: false };
        // Nested object (Class(k=v, ...))
        assert_eq!(
            convert("Order(orderNo='ORD-1', customer=Customer{name='Bob', vip=false})", opts).unwrap(),
            "{\"orderNo\":\"ORD-1\",\"customer\":{\"name\":\"Bob\",\"vip\":false}}"
        );
        // List [a, b, c] incl. nested objects
        assert_eq!(
            convert("[Item{id=1}, 'two', 3, true, null]", opts).unwrap(),
            "[{\"id\":1},\"two\",3,true,null]"
        );
        // Map {k1=v1, k2=v2}
        assert_eq!(
            convert("{k1='v1', k2=2, k3=[a, b]}", opts).unwrap(),
            "{\"k1\":\"v1\",\"k2\":2,\"k3\":[\"a\",\"b\"]}"
        );
        // Primitive inference
        assert_eq!(
            convert("Value{i=42, f=-1.25e2, ok=true, no=false, empty=null}", opts).unwrap(),
            "{\"i\":42,\"f\":-1.25e2,\"ok\":true,\"no\":false,\"empty\":null}"
        );
        // Special characters in strings
        assert_eq!(
            convert("Text{a='line1\\nline2', b=\"say \\\"hi\\\", ok\", c='C:\\\\tmp\\\\x', d='\\u4e2d'}", opts).unwrap(),
            "{\"a\":\"line1\\nline2\",\"b\":\"say \\\"hi\\\", ok\",\"c\":\"C:\\\\tmp\\\\x\",\"d\":\"中\"}"
        );
        // Lombok @ToString style
        assert_eq!(
            convert("User(name=Alice, age=28, city=null)", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":28,\"city\":null}"
        );
    }

    #[test]
    fn invalid_inputs_return_errors() {
        assert!(convert("   ", Options::default()).is_err());
        assert!(convert("User{name='Tom'", Options::default()).is_err());
        assert!(convert("User{name 'Tom'}", Options::default()).is_err());
        assert!(convert("User{name='Tom'} trailing", Options::default()).is_err());
    }
}
