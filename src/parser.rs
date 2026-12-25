//! Java / Kotlin / Python / JS `toString()` -> JSON converter.
//!
//! Supports:
//! - Nested objects `User{id=1, address=Address{city='Beijing'}}`
//! - Lists `[a, b, c]` and Java/Commons arrays `{a, b}`
//! - Maps `{k1=v1, k2=v2}`, plain JSON `{"a": 1}`, Python dicts `{'a': None}`,
//!   and JS object literals `{a: 1, name: 'Tom'}`
//! - Primitive inference (number / bool / null) and escaped characters in strings
//! - Lombok `@ToString` / Kotlin / record style `Person(name=Alice, age=30)`
//! - Apache Commons `ToStringBuilder` style `Person@1a2b3c[name=Alice, age=30]`,
//!   short prefix `Person[name=Alice]`, no class name `[name=Alice]`, multi-line
//! - `Optional.empty`, `Optional[value]`, `Optional.of(value)`, `String[]{...}`
//! - Batch log conversion: multiple objects in pasted logs -> JSON array / NDJSON
//! - Output formats: JSON, Java string literal, YAML, Python dict
//! - Field normalization: ignore / mask sensitive / snake_case / sort / infer numbers
//! - Optional `_type` field preserving the class name (without identity hash)

/// How multiple objects in one input are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BatchMode {
    /// Parse the whole input as a single object (legacy behavior).
    #[default]
    Single,
    /// Single object stays a single JSON value; multiple objects become an array.
    Auto,
    /// Always collect every object into a JSON array.
    Array,
    /// One compact JSON per line.
    Ndjson,
    /// Convert only the first object found.
    First,
}

/// Serialization format for the converted result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputFormat {
    #[default]
    Json,
    /// Escaped JSON string literal, ready to paste into Java / Kotlin source.
    JavaEscaped,
    Yaml,
    Python,
}

/// Field name transformation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyCase {
    #[default]
    Keep,
    Snake,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    pub pretty: bool,
    pub include_type: bool,
    pub batch: BatchMode,
    pub format: OutputFormat,
    pub key_case: KeyCase,
    pub sort_keys: bool,
    /// Convert quoted numeric strings (e.g. `"age": "3"`) into JSON numbers.
    pub infer_numbers: bool,
    /// Replace values of sensitive fields (password, token, phone, ...) with `"******"`.
    pub mask_sensitive: bool,
    /// Comma-separated field names to drop (case-insensitive, exact match).
    pub ignore_fields: &'static str,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            pretty: true,
            include_type: false,
            batch: BatchMode::Single,
            format: OutputFormat::Json,
            key_case: KeyCase::Keep,
            sort_keys: false,
            infer_numbers: false,
            mask_sensitive: false,
            ignore_fields: "",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

/// Converts a `toString()` representation (or a batch of log lines) into the chosen format.
pub fn convert(input: &str, opts: Options) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("输入为空".to_string());
    }

    match opts.batch {
        BatchMode::Single => convert_one(trimmed, &opts).map(|v| write_value(&v, &opts)),
        BatchMode::Auto => {
            // Preserve the legacy single-object behavior whenever the whole input is one object.
            if let Ok(value) = convert_one(trimmed, &opts) {
                return Ok(write_value(&value, &opts));
            }
            let values = extract_and_convert(trimmed, &opts)?;
            if values.len() == 1 {
                Ok(write_value(&values[0], &opts))
            } else {
                Ok(write_value(&JsonValue::Array(values), &opts))
            }
        }
        BatchMode::Array => {
            let values = extract_and_convert(trimmed, &opts)?;
            Ok(write_value(&JsonValue::Array(values), &opts))
        }
        BatchMode::First => {
            let values = extract_and_convert(trimmed, &opts)?;
            Ok(write_value(&values[0], &opts))
        }
        BatchMode::Ndjson => {
            let values = extract_and_convert(trimmed, &opts)?;
            let mut compact = opts.clone();
            compact.pretty = false;
            compact.format = OutputFormat::Json;
            Ok(values
                .iter()
                .map(|v| write_value(v, &compact))
                .collect::<Vec<_>>()
                .join("\n"))
        }
    }
}

fn convert_one(input: &str, opts: &Options) -> Result<JsonValue, String> {
    let trimmed = input.trim();
    let chosen = match try_parse(trimmed, opts) {
        Ok((v, n)) if trailing_ok(&trimmed[n..]) => Ok((v, n)),
        first => {
            // Tolerate a log prefix, e.g. "2026-12-23 INFO User{name='Tom'}"
            let fallback = trimmed.find(|c| c == '{' || c == '[' || c == '(').and_then(|idx| {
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
    Ok(normalize(value, opts))
}

/// Extracts every balanced `{...}`, `[...]` or `(...)` object from multi-line logs
/// and converts each one independently.
fn extract_and_convert(input: &str, opts: &Options) -> Result<Vec<JsonValue>, String> {
    let mut values = Vec::new();
    let mut last_error = None;
    for fragment in extract_objects(input) {
        match convert_one(&fragment, opts) {
            Ok(v) => values.push(v),
            Err(e) => last_error = Some(e),
        }
    }
    if values.is_empty() {
        return Err(match last_error {
            Some(e) => e,
            None => "未找到可解析的对象（支持 {...}、[...]、Person(...) 等）".to_string(),
        });
    }
    Ok(values)
}

/// Scans text for balanced container fragments, skipping quoted strings and nested pairs.
fn extract_objects(input: &str) -> Vec<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut quote: Option<u8> = None;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'"' {
            quote = Some(b);
            i += 1;
            continue;
        }
        if !matches!(b, b'{' | b'[' | b'(') {
            i += 1;
            continue;
        }

        // Find the matching closing bracket using a stack.
        let mut stack = vec![b];
        let mut j = i + 1;
        let mut inner_quote: Option<u8> = None;
        let mut inner_escaped = false;
        while j < bytes.len() {
            let c = bytes[j];
            if let Some(q) = inner_quote {
                if inner_escaped {
                    inner_escaped = false;
                } else if c == b'\\' {
                    inner_escaped = true;
                } else if c == q {
                    inner_quote = None;
                }
            } else if c == b'\'' || c == b'"' {
                inner_quote = Some(c);
            } else if c == b'{' || c == b'[' || c == b'(' {
                stack.push(c);
            } else if c == b'}' || c == b']' || c == b')' {
                let expected = match c {
                    b'}' => b'{',
                    b']' => b'[',
                    _ => b'(',
                };
                if stack.pop() != Some(expected) {
                    break;
                }
                if stack.is_empty() {
                    j += 1;
                    break;
                }
            }
            j += 1;
        }
        if !stack.is_empty() {
            i += 1;
            continue;
        }

        // Include a leading class name, e.g. `INFO User{...}` or `Person@1a2b3c[...]`.
        let mut start = i;
        while start > 0 {
            let prev = bytes[start - 1];
            if prev.is_ascii_alphanumeric() || matches!(prev, b'_' | b'$' | b'.' | b'@') {
                start -= 1;
            } else {
                break;
            }
        }
        if start < i && !(bytes[start].is_ascii_alphabetic() || matches!(bytes[start], b'_' | b'$')) {
            start = i;
        }
        out.push(input[start..j].to_string());
        i = j;
        quote = None;
        escaped = false;
    }
    out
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

fn try_parse(input: &str, opts: &Options) -> Result<(JsonValue, usize), String> {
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

    fn err(&self, msg: &str) -> String {
        format!("第 {} 个字符附近：{}", self.pos + 1, msg)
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
        let c = self.peek().ok_or_else(|| self.err("意外的输入结束"))?;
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
                // java.util.Optional: `Optional.empty`, `Optional[Tom]`, `Optional.of(Tom)`.
                if let Some(v) = self.parse_optional()? {
                    return Ok(v);
                }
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

    /// Handles `Optional.empty`, `Optional.empty()`, `Optional[value]`, `Optional.of(value)`.
    fn parse_optional(&mut self) -> Result<Option<JsonValue>, String> {
        let rest = &self.s[self.pos..];
        if !rest.starts_with("Optional") {
            return Ok(None);
        }
        let after = &rest["Optional".len()..];
        if after.starts_with(".empty") {
            let tail = &after[".empty".len()..];
            let tail = tail.strip_prefix("()").unwrap_or(tail);
            if tail.is_empty()
                || tail.starts_with(|c: char| c.is_whitespace() || matches!(c, ',' | ']' | '}' | ')' | ';'))
            {
                self.pos += "Optional".len() + ".empty".len() + (after[".empty".len()..].len() - tail.len());
                return Ok(Some(JsonValue::Null));
            }
        }
        if after.starts_with('[') {
            self.pos += "Optional".len() + 1;
            let value = self.parse_value()?;
            self.skip_ws();
            if self.peek() != Some(']') {
                return Err(self.err("Optional 缺少 ']'"));
            }
            self.bump();
            return Ok(Some(value));
        }
        if let Some(inner) = after
            .strip_prefix(".of(")
            .or_else(|| after.strip_prefix(".ofNullable("))
        {
            let _ = inner;
            self.pos += "Optional".len() + if after.starts_with(".of(") { 4 } else { 12 };
            let value = self.parse_value()?;
            self.skip_ws();
            if self.peek() != Some(')') {
                return Err(self.err("Optional 缺少 ')'"));
            }
            self.bump();
            return Ok(Some(value));
        }
        Ok(None)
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
        // `String[]{...}` is a Java array type, not an Apache Commons prefix.
        if i < bytes.len() && bytes[i] == b'[' && bytes.get(i + 1) != Some(&b']') {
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
            if matches!(c, ',' | '}' | ')' | '\n' | '\r' | ';') {
                break;
            }
            // Allow Java array type suffixes like `String[]{...}` or `int[][]{...}`.
            if c == ']' && !matches!(self.s[self.pos + 1..].chars().next(), Some('{' | '[' | '(')) {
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
                .ok_or_else(|| self.err(&format!("字段 '{key}' 后缺少 '=' 或 ':'")))?;
            if sep != '=' && sep != ':' {
                return Err(self.err(&format!("字段 '{key}' 后期望 '=' 或 ':'，实际遇到 '{sep}'")));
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
                    return Err(self.err(&format!("对象内期望 ',' 或 '{closing}'，实际遇到 '{c}'")))
                }
                None => return Err(self.err(&format!("对象未闭合，缺少 '{closing}'"))),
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
                Some(c) => {
                    return Err(self.err(&format!("数组内期望 ',' 或 '{closing}'，实际遇到 '{c}'")))
                }
                None => return Err(self.err(&format!("数组未闭合，缺少 '{closing}'"))),
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_key(&mut self) -> Result<String, String> {
        self.skip_ws();
        let c = self.peek().ok_or_else(|| self.err("对象缺少字段名"))?;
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
            return Err(self.err("对象缺少字段名"));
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
                let esc = self.bump().ok_or_else(|| self.err("字符串转义未结束"))?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            hex.push(self.bump().ok_or_else(|| self.err("Unicode 转义不完整"))?);
                        }
                        let code = u32::from_str_radix(&hex, 16)
                            .map_err(|_| self.err("非法 Unicode 转义"))?;
                        let ch = char::from_u32(code).ok_or_else(|| self.err("非法 Unicode 码点"))?;
                        out.push(ch);
                    }
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
        Err(self.err("字符串未闭合"))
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
        "null" | "NULL" | "Null" | "None" | "nil" => JsonValue::Null,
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

const SENSITIVE_MARKERS: &[&str] = &[
    "password", "passwd", "pwd", "token", "secret", "authorization", "apikey", "api_key", "phone",
    "mobile", "idcard", "cardno", "credential",
];

fn is_sensitive(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_MARKERS.iter().any(|m| lower.contains(m))
}

fn to_snake_case(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    let mut out = String::with_capacity(key.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && chars[i - 1] != '_' && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit()) {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn normalize(v: JsonValue, opts: &Options) -> JsonValue {
    match v {
        JsonValue::Array(items) => {
            JsonValue::Array(items.into_iter().map(|item| normalize(item, opts)).collect())
        }
        JsonValue::Object(fields) => {
            let mut out: Vec<(String, JsonValue)> = Vec::with_capacity(fields.len());
            for (key, value) in fields {
                if key != "_type"
                    && opts
                        .ignore_fields
                        .split(',')
                        .map(str::trim)
                        .any(|f| !f.is_empty() && f.eq_ignore_ascii_case(&key))
                {
                    continue;
                }
                let mut value = normalize(value, opts);
                if key != "_type" {
                    if opts.mask_sensitive && is_sensitive(&key) {
                        value = JsonValue::String("******".to_string());
                    } else if opts.infer_numbers {
                        if let JsonValue::String(s) = &value {
                            if is_json_number(s) {
                                value = JsonValue::Number(s.clone());
                            }
                        }
                    }
                }
                let new_key = if key == "_type" || opts.key_case == KeyCase::Keep {
                    key
                } else {
                    to_snake_case(&key)
                };
                out.push((new_key, value));
            }
            if opts.sort_keys {
                out.sort_by(|a, b| {
                    if a.0 == "_type" {
                        std::cmp::Ordering::Less
                    } else if b.0 == "_type" {
                        std::cmp::Ordering::Greater
                    } else {
                        a.0.cmp(&b.0)
                    }
                });
            }
            JsonValue::Object(out)
        }
        other => other,
    }
}

/// Serializes a normalized value using the configured output format.
pub fn write_value(v: &JsonValue, opts: &Options) -> String {
    match opts.format {
        OutputFormat::Json => {
            let mut out = String::new();
            write_json(v, &mut out, 0, opts.pretty);
            out
        }
        OutputFormat::JavaEscaped => {
            let mut raw = String::new();
            write_json(v, &mut raw, 0, opts.pretty);
            let mut out = String::with_capacity(raw.len() + 2);
            out.push('"');
            escape_json(&raw, &mut out);
            out.push('"');
            out
        }
        OutputFormat::Yaml => {
            let mut out = String::new();
            write_yaml(v, &mut out, 0);
            out.trim_end_matches('\n').to_string()
        }
        OutputFormat::Python => {
            let mut out = String::new();
            write_python(v, &mut out, 0, opts.pretty);
            out
        }
    }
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

fn write_yaml(v: &JsonValue, out: &mut String, depth: usize) {
    match v {
        JsonValue::Array(items) => {
            for item in items {
                indent(out, depth);
                out.push_str("- ");
                if matches!(item, JsonValue::Object(_) | JsonValue::Array(_)) {
                    let mut buf = String::new();
                    write_yaml(item, &mut buf, depth + 1);
                    let buf = buf.trim_start_matches(' ');
                    out.push_str(buf);
                } else {
                    write_yaml(item, out, 0);
                    out.push('\n');
                }
            }
        }
        JsonValue::Object(fields) => {
            for (key, value) in fields {
                indent(out, depth);
                out.push('"');
                escape_json(key, out);
                out.push_str("\": ");
                match value {
                    JsonValue::Object(_) | JsonValue::Array(_) => {
                        out.push('\n');
                        write_yaml(value, out, depth + 1);
                    }
                    _ => {
                        write_yaml(value, out, 0);
                        out.push('\n');
                    }
                }
            }
        }
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(n) => out.push_str(n),
        JsonValue::String(s) => {
            out.push('"');
            escape_json(s, out);
            out.push('"');
        }
    }
}

fn write_python(v: &JsonValue, out: &mut String, depth: usize, pretty: bool) {
    match v {
        JsonValue::Null => out.push_str("None"),
        JsonValue::Bool(b) => out.push_str(if *b { "True" } else { "False" }),
        JsonValue::Number(n) => out.push_str(n),
        JsonValue::String(s) => {
            out.push('\'');
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\'' => out.push_str("\\'"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c => out.push(c),
                }
            }
            out.push('\'');
        }
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(if pretty { "," } else { ", " });
                }
                if pretty {
                    out.push('\n');
                    indent_py(out, depth + 1);
                }
                write_python(item, out, depth + 1, pretty);
            }
            if pretty {
                out.push('\n');
                indent_py(out, depth);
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
                    out.push_str(if pretty { "," } else { ", " });
                }
                if pretty {
                    out.push('\n');
                    indent_py(out, depth + 1);
                }
                out.push('\'');
                escape_json(key, out);
                out.push_str("': ");
                write_python(value, out, depth + 1, pretty);
            }
            if pretty {
                out.push('\n');
                indent_py(out, depth);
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

fn indent_py(out: &mut String, depth: usize) {
    for _ in 0..depth * 4 {
        out.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compact() -> Options {
        Options {
            pretty: false,
            include_type: false,
            ..Options::default()
        }
    }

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
        let json = convert(input, compact()).unwrap();
        assert_eq!(
            json,
            "{\"url\":\"jdbc:mysql://host/db?a=1,b=2\",\"text\":\"say \\\"hi\\\", ok\",\"path\":\"C:\\\\tmp\\\\a\"}"
        );
    }

    #[test]
    fn top_level_array_and_empty_containers() {
        let json = convert("[Item{id=1}, 2, null, [], {}]", compact()).unwrap();
        assert_eq!(json, "[{\"id\":1},2,null,[],{}]");
    }

    #[test]
    fn scientific_notation_and_negative_numbers() {
        let json = convert("Metrics{rate=1.5E-3, delta=-42, name=NaN}", compact()).unwrap();
        assert_eq!(json, "{\"rate\":1.5E-3,\"delta\":-42,\"name\":\"NaN\"}");
    }

    #[test]
    fn include_type_option() {
        let json = convert(
            "com.example.User{name='Tom'}",
            Options { include_type: true, ..compact() },
        )
        .unwrap();
        assert_eq!(json, "{\"_type\":\"com.example.User\",\"name\":\"Tom\"}");
    }

    #[test]
    fn log_line_prefix_is_tolerated() {
        let json = convert(
            "2026-12-23 10:00:00 INFO User{name='Tom', age=3}",
            compact(),
        )
        .unwrap();
        assert_eq!(json, "{\"name\":\"Tom\",\"age\":3}");
    }

    #[test]
    fn apache_commons_tostringbuilder_styles() {
        let opts = compact();
        let full = "Person@1a2b3c[name=Alice, age=30, tags={vip, beta}, \
                    address=Address@4d5e6f[city=Beijing, zip=100000], active=true, score=null]";
        assert_eq!(
            convert(full, opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30,\"tags\":[\"vip\",\"beta\"],\
             \"address\":{\"city\":\"Beijing\",\"zip\":100000},\"active\":true,\"score\":null}"
        );
        assert_eq!(
            convert("Person[name=Alice, age=30]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        assert_eq!(
            convert("[name=Alice, age=30]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        assert_eq!(
            convert("Person@1a2b3c[\n  name=Alice,\n  age=30\n]", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":30}"
        );
        let typed = convert(
            "Person@1a2b3c[name=Alice]",
            Options { include_type: true, ..compact() },
        )
        .unwrap();
        assert_eq!(typed, "{\"_type\":\"Person\",\"name\":\"Alice\"}");
    }

    #[test]
    fn all_supported_tostring_styles() {
        let opts = compact();
        assert_eq!(
            convert("Order(orderNo='ORD-1', customer=Customer{name='Bob', vip=false})", opts).unwrap(),
            "{\"orderNo\":\"ORD-1\",\"customer\":{\"name\":\"Bob\",\"vip\":false}}"
        );
        assert_eq!(
            convert("[Item{id=1}, 'two', 3, true, null]", opts).unwrap(),
            "[{\"id\":1},\"two\",3,true,null]"
        );
        assert_eq!(
            convert("{k1='v1', k2=2, k3=[a, b]}", opts).unwrap(),
            "{\"k1\":\"v1\",\"k2\":2,\"k3\":[\"a\",\"b\"]}"
        );
        assert_eq!(
            convert("Value{i=42, f=-1.25e2, ok=true, no=false, empty=null}", opts).unwrap(),
            "{\"i\":42,\"f\":-1.25e2,\"ok\":true,\"no\":false,\"empty\":null}"
        );
        assert_eq!(
            convert("Text{a='line1\\nline2', b=\"say \\\"hi\\\", ok\", c='C:\\\\tmp\\\\x', d='\\u4e2d'}", opts).unwrap(),
            "{\"a\":\"line1\\nline2\",\"b\":\"say \\\"hi\\\", ok\",\"c\":\"C:\\\\tmp\\\\x\",\"d\":\"中\"}"
        );
        assert_eq!(
            convert("User(name=Alice, age=28, city=null)", opts).unwrap(),
            "{\"name\":\"Alice\",\"age\":28,\"city\":null}"
        );
    }

    #[test]
    fn invalid_inputs_return_errors_with_position() {
        assert!(convert("   ", Options::default()).is_err());
        assert!(convert("User{name='Tom'", Options::default())
            .unwrap_err()
            .contains("第"));
        assert!(convert("User{name 'Tom'}", Options::default()).is_err());
        assert!(convert("User{name='Tom'} trailing", Options::default()).is_err());
    }

    #[test]
    fn batch_logs_to_array_and_ndjson() {
        let logs = "2026-12-24 INFO User{name='Tom', age=3}\n\
                    2026-12-24 WARN User{name='Jerry', age=4, tags=['a,b']}\n\
                    2026-12-24 INFO done";
        let arr = convert(
            logs,
            Options { batch: BatchMode::Auto, ..compact() },
        )
        .unwrap();
        assert_eq!(
            arr,
            "[{\"name\":\"Tom\",\"age\":3},{\"name\":\"Jerry\",\"age\":4,\"tags\":[\"a,b\"]}]"
        );
        let ndjson = convert(
            logs,
            Options { batch: BatchMode::Ndjson, ..compact() },
        )
        .unwrap();
        assert_eq!(
            ndjson,
            "{\"name\":\"Tom\",\"age\":3}\n{\"name\":\"Jerry\",\"age\":4,\"tags\":[\"a,b\"]}"
        );
        let first = convert(
            logs,
            Options { batch: BatchMode::First, ..compact() },
        )
        .unwrap();
        assert_eq!(first, "{\"name\":\"Tom\",\"age\":3}");
        let always_array = convert(
            "User{name='Tom'}",
            Options { batch: BatchMode::Array, ..compact() },
        )
        .unwrap();
        assert_eq!(always_array, "[{\"name\":\"Tom\"}]");
    }

    #[test]
    fn cross_language_literals_and_optional() {
        let py = convert(
            "{'name': 'Alice', 'age': None, 'ok': True, 'items': [1, 2]}",
            compact(),
        )
        .unwrap();
        assert_eq!(py, "{\"name\":\"Alice\",\"age\":null,\"ok\":true,\"items\":[1,2]}");
        let js = convert("{name: 'Tom', vip: false, score: 9.5}", compact()).unwrap();
        assert_eq!(js, "{\"name\":\"Tom\",\"vip\":false,\"score\":9.5}");
        let opt = convert(
            "Rec{a=Optional.empty, b=Optional[Alice], c=Optional.of(42), d=String[]{'x','y'}}",
            compact(),
        )
        .unwrap();
        assert_eq!(opt, "{\"a\":null,\"b\":\"Alice\",\"c\":42,\"d\":[\"x\",\"y\"]}");
    }

    #[test]
    fn normalization_options() {
        let opts = Options {
            key_case: KeyCase::Snake,
            sort_keys: true,
            mask_sensitive: true,
            ignore_fields: "debugInfo",
            ..compact()
        };
        let out = convert(
            "User{userName='Tom', accessToken='abc', phone='13800138000', debugInfo='x', age='3'}",
            opts.clone(),
        )
        .unwrap();
        assert_eq!(
            out,
            "{\"access_token\":\"******\",\"age\":\"3\",\"phone\":\"******\",\"user_name\":\"Tom\"}"
        );
        let inferred = Options { infer_numbers: true, ..opts };
        let out2 = convert("User{age='3', score='1.5', zip='00123'}", inferred).unwrap();
        assert_eq!(out2, "{\"age\":3,\"score\":1.5,\"zip\":\"00123\"}");
    }

    #[test]
    fn alternative_output_formats() {
        let opts = compact();
        let escaped = convert(
            "User{name='Tom'}",
            Options { format: OutputFormat::JavaEscaped, ..opts },
        )
        .unwrap();
        assert_eq!(escaped, "\"{\\\"name\\\":\\\"Tom\\\"}\"");
        let py = convert(
            "User{name='Tom', ok=True, nothing=None}",
            Options { format: OutputFormat::Python, ..opts },
        )
        .unwrap();
        assert_eq!(py, "{'name': 'Tom', 'ok': True, 'nothing': None}");
        let yaml = convert(
            "User{name='Tom', age=3}",
            Options { format: OutputFormat::Yaml, ..opts },
        )
        .unwrap();
        assert_eq!(yaml, "\"name\": \"Tom\"\n\"age\": 3");
    }
}

