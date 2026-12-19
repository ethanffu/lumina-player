//! Minimal internal JSON parser/serializer used by the zero-dependency FFI wire
//! contract helpers and unit tests.
//!
//! This module is intentionally crate-private: the rest of `lumina-mobile-core`
//! stays serde-free, while the FFI contract tests can still exercise real JSON
//! strings (legacy payload fallback, round-trips and schema validation). It
//! supports standard JSON values (null, bool, numbers with arbitrary valid
//! syntax retained as text, UTF-8 strings including escapes/surrogate pairs,
//! arrays and objects) with a bounded nesting depth.

use std::collections::BTreeMap;
use std::fmt;
use std::fmt::Write as _;

const MAX_DEPTH: usize = 64;

/// Crate-private JSON value used by contract wire helpers and tests.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    /// Parse one complete JSON document.
    pub(crate) fn parse(input: &str) -> Result<Self, JsonParseError> {
        let mut parser = Parser::new(input);
        let value = parser.parse_value(0)?;
        parser.skip_whitespace();
        if !parser.is_end() {
            return Err(parser.error("trailing characters after JSON value"));
        }
        Ok(value)
    }

    /// Serialize to a compact JSON string using deterministic sorted object
    /// keys.
    pub(crate) fn to_compact_string(&self) -> String {
        let mut output = String::new();
        write_json(self, &mut output);
        output
    }

    /// Borrow an object map.
    pub(crate) fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }

    /// Borrow an array slice.
    pub(crate) fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    /// Borrow a string value.
    pub(crate) fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// Copy a boolean value.
    #[cfg(test)]
    pub(crate) fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Parse a numeric value as `f64`. Non-finite parse results are preserved
    /// so callers can apply their own clamping/default rules.
    pub(crate) fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(raw) => raw.parse::<f64>().ok(),
            _ => None,
        }
    }

    /// Parse a non-negative integer value as `u64`.
    pub(crate) fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(raw) => raw.parse::<u64>().ok(),
            _ => None,
        }
    }

    /// Parse a non-negative integer value as `u32`.
    pub(crate) fn as_u32(&self) -> Option<u32> {
        self.as_u64().and_then(|value| u32::try_from(value).ok())
    }

    /// Construct a JSON string value.
    pub(crate) fn string(value: impl Into<String>) -> Self {
        Self::String(value.into())
    }

    /// Construct a JSON number value from any `Display` numeric type.
    pub(crate) fn number(value: impl fmt::Display) -> Self {
        Self::Number(value.to_string())
    }

    /// Construct a JSON boolean value.
    pub(crate) fn boolean(value: bool) -> Self {
        Self::Bool(value)
    }

    /// Construct a JSON array.
    pub(crate) fn array(values: Vec<Self>) -> Self {
        Self::Array(values)
    }

    /// Construct a sorted JSON object from key/value pairs.
    pub(crate) fn object(entries: impl IntoIterator<Item = (String, Self)>) -> Self {
        Self::Object(entries.into_iter().collect())
    }
}

/// Parse error with byte position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JsonParseError {
    pub(crate) message: String,
    pub(crate) position: usize,
}

impl fmt::Display for JsonParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "JSON parse error at byte {}: {}",
            self.position, self.message
        )
    }
}

impl std::error::Error for JsonParseError {}

struct Parser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            position: 0,
        }
    }

    fn is_end(&self) -> bool {
        self.position >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn error(&self, message: impl Into<String>) -> JsonParseError {
        JsonParseError {
            message: message.into(),
            position: self.position,
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(byte) = self.peek() {
            if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') {
                self.position += 1;
            } else {
                break;
            }
        }
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, JsonParseError> {
        if depth > MAX_DEPTH {
            return Err(self.error("JSON nesting depth exceeds limit"));
        }
        self.skip_whitespace();
        match self.peek() {
            None => Err(self.error("unexpected end of JSON input")),
            Some(b'{') => self.parse_object(depth),
            Some(b'[') => self.parse_array(depth),
            Some(b'"') => self.parse_string().map(JsonValue::String),
            Some(b't') => self.parse_literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal("null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_number(),
            Some(other) => Err(self.error(format!("unexpected character '{}'", other as char))),
        }
    }

    fn parse_literal(
        &mut self,
        literal: &str,
        value: JsonValue,
    ) -> Result<JsonValue, JsonParseError> {
        if self.input[self.position..].starts_with(literal) {
            self.position += literal.len();
            Ok(value)
        } else {
            Err(self.error(format!("expected '{literal}'")))
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, JsonParseError> {
        self.position += 1; // consume '{'
        let mut map = BTreeMap::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_whitespace();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected object key string"));
            }
            let key = self.parse_string()?;
            self.skip_whitespace();
            if self.peek() != Some(b':') {
                return Err(self.error("expected ':' after object key"));
            }
            self.position += 1;
            let value = self.parse_value(depth + 1)?;
            map.insert(key, value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b'}') => {
                    self.position += 1;
                    break;
                }
                _ => return Err(self.error("expected ',' or '}' in object")),
            }
        }
        Ok(JsonValue::Object(map))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, JsonParseError> {
        self.position += 1; // consume '['
        let mut values = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.position += 1;
            return Ok(JsonValue::Array(values));
        }
        loop {
            let value = self.parse_value(depth + 1)?;
            values.push(value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => {
                    self.position += 1;
                }
                Some(b']') => {
                    self.position += 1;
                    break;
                }
                _ => return Err(self.error("expected ',' or ']' in array")),
            }
        }
        Ok(JsonValue::Array(values))
    }

    fn parse_string(&mut self) -> Result<String, JsonParseError> {
        // consume opening quote
        self.position += 1;
        let mut output = String::new();
        loop {
            let byte = self
                .bytes
                .get(self.position)
                .copied()
                .ok_or_else(|| self.error("unterminated string"))?;
            match byte {
                b'"' => {
                    self.position += 1;
                    return Ok(output);
                }
                b'\\' => {
                    self.position += 1;
                    let escape = self
                        .bytes
                        .get(self.position)
                        .copied()
                        .ok_or_else(|| self.error("unterminated escape sequence"))?;
                    self.position += 1;
                    match escape {
                        b'"' => output.push('"'),
                        b'\\' => output.push('\\'),
                        b'/' => output.push('/'),
                        b'b' => output.push('\u{0008}'),
                        b'f' => output.push('\u{000C}'),
                        b'n' => output.push('\n'),
                        b'r' => output.push('\r'),
                        b't' => output.push('\t'),
                        b'u' => self.parse_unicode_escape(&mut output)?,
                        other => {
                            return Err(self.error(format!("invalid escape '\\{}'", other as char)));
                        }
                    }
                }
                0x00..=0x1F => {
                    return Err(self.error("unescaped control character in string"));
                }
                _ => {
                    let ch = self.input[self.position..]
                        .chars()
                        .next()
                        .ok_or_else(|| self.error("invalid UTF-8 in string"))?;
                    output.push(ch);
                    self.position += ch.len_utf8();
                }
            }
        }
    }

    fn parse_unicode_escape(&mut self, output: &mut String) -> Result<(), JsonParseError> {
        let first = self.parse_hex_quad()?;
        if (0xD800..=0xDBFF).contains(&first) {
            if self.position + 2 > self.bytes.len()
                || self.bytes[self.position] != b'\\'
                || self.bytes[self.position + 1] != b'u'
            {
                return Err(self.error("unpaired high surrogate in string escape"));
            }
            self.position += 2;
            let second = self.parse_hex_quad()?;
            if !(0xDC00..=0xDFFF).contains(&second) {
                return Err(self.error("invalid low surrogate in string escape"));
            }
            let combined =
                0x1_0000 + (u32::from(first - 0xD800) << 10) + u32::from(second - 0xDC00);
            let ch = char::from_u32(combined)
                .ok_or_else(|| self.error("invalid Unicode scalar value"))?;
            output.push(ch);
        } else if (0xDC00..=0xDFFF).contains(&first) {
            return Err(self.error("unpaired low surrogate in string escape"));
        } else {
            let ch = char::from_u32(u32::from(first))
                .ok_or_else(|| self.error("invalid Unicode scalar value"))?;
            output.push(ch);
        }
        Ok(())
    }

    fn parse_hex_quad(&mut self) -> Result<u16, JsonParseError> {
        if self.position + 4 > self.bytes.len() {
            return Err(self.error("incomplete \\u escape"));
        }
        // Validate exactly four ASCII hex bytes directly from `self.bytes`.
        // Slicing `self.input` by byte offset here would panic when malformed
        // input has a multi-byte UTF-8 character inside the four-byte window.
        let digits = &self.bytes[self.position..self.position + 4];
        if !digits.iter().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error("invalid \\u escape hex digits"));
        }
        let value = digits.iter().fold(0u16, |value, byte| {
            let digit = match byte {
                b'0'..=b'9' => u16::from(*byte - b'0'),
                b'a'..=b'f' => u16::from(*byte - b'a') + 10,
                b'A'..=b'F' => u16::from(*byte - b'A') + 10,
                _ => 0,
            };
            value * 16 + digit
        });
        self.position += 4;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<JsonValue, JsonParseError> {
        let start = self.position;
        if self.peek() == Some(b'-') {
            self.position += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.position += 1;
            }
            Some(b'1'..=b'9') => {
                self.position += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.position += 1;
                }
            }
            _ => return Err(self.error("invalid number")),
        }
        if self.peek() == Some(b'.') {
            self.position += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("missing digits after decimal point"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("missing digits in exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.position += 1;
            }
        }
        let raw = &self.input[start..self.position];
        if raw.parse::<f64>().is_err() {
            return Err(self.error("number out of range"));
        }
        Ok(JsonValue::Number(raw.to_string()))
    }
}

fn write_json(value: &JsonValue, output: &mut String) {
    match value {
        JsonValue::Null => output.push_str("null"),
        JsonValue::Bool(true) => output.push_str("true"),
        JsonValue::Bool(false) => output.push_str("false"),
        JsonValue::Number(raw) => output.push_str(raw),
        JsonValue::String(text) => write_string(text, output),
        JsonValue::Array(values) => {
            output.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_json(value, output);
            }
            output.push(']');
        }
        JsonValue::Object(map) => {
            output.push('{');
            for (index, (key, value)) in map.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                write_string(key, output);
                output.push(':');
                write_json(value, output);
            }
            output.push('}');
        }
    }
}

fn write_string(text: &str, output: &mut String) {
    output.push('"');
    for ch in text.chars() {
        match ch {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\u{0008}' => output.push_str("\\b"),
            '\u{000C}' => output.push_str("\\f"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                write!(output, "\\u{:04x}", ch as u32).expect("writing to String cannot fail");
            }
            ch => output.push(ch),
        }
    }
    output.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_nested_json_with_escapes_and_unicode() {
        let input = r#"{
            "null": null,
            "true": true,
            "false": false,
            "int": -12,
            "float": 1.5e2,
            "string": "line\n\"quote\"\\slash/",
            "unicode": "\u4f60\u597d \ud83d\ude00",
            "array": [1, 2, {"nested": "value"}],
            "object": {}
        }"#;
        let value = JsonValue::parse(input).unwrap();
        let map = value.as_object().unwrap();
        assert_eq!(map.get("null"), Some(&JsonValue::Null));
        assert_eq!(map.get("true").unwrap().as_bool(), Some(true));
        assert_eq!(map.get("false").unwrap().as_bool(), Some(false));
        assert_eq!(map.get("int").unwrap().as_u64(), None);
        assert_eq!(map.get("float").unwrap().as_f64(), Some(150.0));
        assert_eq!(
            map.get("string").unwrap().as_str(),
            Some("line\n\"quote\"\\slash/")
        );
        assert_eq!(map.get("unicode").unwrap().as_str(), Some("你好 😀"));
        assert_eq!(map.get("array").unwrap().as_array().unwrap().len(), 3);
        assert!(map.get("object").unwrap().as_object().unwrap().is_empty());

        let serialized = value.to_compact_string();
        assert_eq!(JsonValue::parse(&serialized).unwrap(), value);
    }

    #[test]
    fn constructs_values_and_handles_unsigned_integers() {
        let value = JsonValue::object([
            ("name".to_string(), JsonValue::string("test")),
            ("enabled".to_string(), JsonValue::boolean(true)),
            ("count".to_string(), JsonValue::number(42u64)),
            (
                "items".to_string(),
                JsonValue::array(vec![JsonValue::number(1u32), JsonValue::Null]),
            ),
        ]);
        let map = value.as_object().unwrap();
        assert_eq!(map.get("name").unwrap().as_str(), Some("test"));
        assert_eq!(map.get("enabled").unwrap().as_bool(), Some(true));
        assert_eq!(map.get("count").unwrap().as_u64(), Some(42));
        assert_eq!(map.get("count").unwrap().as_u32(), Some(42));
        let items = map.get("items").unwrap().as_array().unwrap();
        assert_eq!(items[0].as_u64(), Some(1));
        assert_eq!(items[0].as_f64(), Some(1.0));
        assert_eq!(items[1].as_bool(), None);
        assert_eq!(value.as_array(), None);
    }

    #[test]
    fn rejects_malformed_json_and_depth_limits() {
        for bad in [
            "",
            "{",
            "{\"key\":}",
            "{\"key\":1,}",
            "[1,]",
            "\"unterminated",
            "01",
            "1.",
            "1e",
            "true false",
            "\"bad\\xescape\"",
            "\"\\ud800\"",
            "\"\\udc00\"",
            "\"control\u{0001}\"",
            // Malformed \u escapes containing multi-byte UTF-8 or invalid
            // hex must return a parse error and never panic on a byte slice.
            "\"\\u你你好\"",
            "\"\\u12你\"",
            "\"\\u12g4\"",
            "\"\\u12\"",
            "\"\\ud800你\"",
            "\"\\ud800\\u你你好\"",
        ] {
            assert!(
                JsonValue::parse(bad).is_err(),
                "expected parse failure for {bad:?}"
            );
        }
        let nested = format!("{}{}", "[".repeat(MAX_DEPTH + 2), "]".repeat(MAX_DEPTH + 2));
        assert!(JsonValue::parse(&nested).is_err());
        let at_limit = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
        assert!(JsonValue::parse(&at_limit).is_ok());
    }
}
