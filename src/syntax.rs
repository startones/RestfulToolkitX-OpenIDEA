use std::ops::Range;

use openidea_plugin::Position;

#[derive(Clone, Copy)]
pub(crate) struct Token<'a> {
    pub text: &'a str,
    pub start: usize,
    pub end: usize,
    pub close: Option<usize>,
}

pub(crate) struct Annotation<'a> {
    pub name: &'a str,
    pub args: Range<usize>,
}

pub(crate) struct TypeDecl<'a> {
    pub name: &'a str,
    pub name_token: usize,
    pub declaration: usize,
    pub constructor: Option<Range<usize>>,
    pub body: Option<Range<usize>>,
    pub end: usize,
}

pub(crate) struct Source<'a> {
    pub tokens: Vec<Token<'a>>,
    pub kotlin: bool,
    text: &'a str,
    lines: Vec<usize>,
}

impl<'a> Source<'a> {
    pub fn new(text: &'a str, kotlin: bool) -> Self {
        let lines = std::iter::once(0).chain(text.match_indices('\n').map(|(index, _)| index + 1)).collect();
        Self { tokens: tokenize(text, kotlin), kotlin, text, lines }
    }

    pub fn at(&self, index: usize) -> &'a str {
        self.tokens.get(index).map_or("", |token| token.text)
    }

    pub fn skip(&self, index: usize) -> usize {
        self.tokens[index].close.unwrap_or(index) + 1
    }

    pub fn position(&self, index: usize) -> Position {
        let offset = self.tokens[index].start;
        let line = self.lines.partition_point(|start| *start <= offset) - 1;
        let column = self.text[self.lines[line]..offset].encode_utf16().count();
        Position::new(line as u32, column as u32)
    }

    pub fn offset(&self, line: u32, column: u32) -> Option<usize> {
        let start = *self.lines.get(line as usize)?;
        let end = self.lines.get(line as usize + 1).copied().unwrap_or(self.text.len());
        let text = self.text[start..end].trim_end_matches(['\r', '\n']);
        let mut units = 0;
        for (offset, c) in text.char_indices() {
            if units == column {
                return Some(start + offset);
            }
            units += c.len_utf16() as u32;
        }
        (units == column).then_some(start + text.len())
    }

    pub fn new_line(&self, left: usize, right: usize) -> bool {
        self.text[self.tokens[left].end..self.tokens[right].start].contains('\n')
    }

    pub fn namespace(&self, keyword: &'static str) -> impl Iterator<Item = String> + '_ {
        self.tokens.iter().enumerate().filter_map(move |(index, token)| {
            if token.text != keyword {
                return None;
            }
            let mut part = index + 1;
            let mut name = String::new();
            while identifier(self.at(part)) || self.at(part) == "*" {
                name.push_str(self.at(part));
                if self.at(part + 1) != "." {
                    break;
                }
                name.push('.');
                part += 2;
            }
            (!name.is_empty()).then_some(name)
        })
    }

    pub fn annotation(&self, start: usize) -> Option<(Annotation<'a>, usize)> {
        if self.at(start) != "@" || !identifier(self.at(start + 1)) {
            return None;
        }
        let mut name = start + 1;
        if self.at(name + 1) == ":" && identifier(self.at(name + 2)) {
            name += 2;
        }
        while self.at(name + 1) == "." && identifier(self.at(name + 2)) {
            name += 2;
        }
        let open = name + 1;
        let close = (self.at(open) == "(").then(|| self.tokens[open].close).flatten();
        let args = close.map_or(open..open, |end| open + 1..end);
        Some((Annotation { name: self.at(name), args }, close.map_or(open, |end| end + 1)))
    }

    pub fn annotations(&self, start: usize, end: usize) -> (Vec<Annotation<'a>>, usize) {
        let mut annotations = Vec::new();
        let mut index = start;
        while index < end {
            if let Some((annotation, next)) = self.annotation(index) {
                annotations.push(annotation);
                index = next;
            } else if modifier(self.at(index)) {
                index += 1;
            } else {
                break;
            }
        }
        (annotations, index)
    }

    pub fn split(&self, span: Range<usize>, separator: &str, generics: bool) -> Vec<Range<usize>> {
        let mut pieces = Vec::new();
        let mut angles = 0_u32;
        let mut start = span.start;
        let mut index = start;
        while index < span.end {
            match self.at(index) {
                "<" if generics => angles += 1,
                ">" if generics => angles = angles.saturating_sub(1),
                token if token == separator && angles == 0 => {
                    pieces.push(start..index);
                    start = index + 1;
                }
                _ => {}
            }
            index = self.skip(index);
        }
        if start < span.end {
            pieces.push(start..span.end);
        }
        pieces
    }

    pub fn types(&self) -> Vec<TypeDecl<'a>> {
        let mut types = Vec::new();
        for index in 0..self.tokens.len() {
            let kind = self.at(index);
            if !matches!(kind, "class" | "interface" | "record" | "enum" | "object")
                || !identifier(self.at(index + 1))
                || matches!(self.at(index.wrapping_sub(1)), "." | ":" | "@")
                || kind == "enum" && self.at(index + 1) == "class"
            {
                continue;
            }
            let mut constructor = None;
            let mut body = None;
            let mut cursor = index + 2;
            let mut in_supertypes = false;
            let mut angles = 0_u32;
            while cursor < self.tokens.len() {
                let token = self.at(cursor);
                if cursor > index + 1
                    && self.kotlin
                    && angles == 0
                    && self.new_line(cursor - 1, cursor)
                    && (matches!(token, "@" | "class" | "object" | "interface" | "enum" | "fun" | "val" | "var")
                        || modifier(token))
                {
                    break;
                }
                match token {
                    ":" | "extends" | "implements" if angles == 0 => in_supertypes = true,
                    "<" => angles += 1,
                    ">" => angles = angles.saturating_sub(1),
                    "(" if !in_supertypes && angles == 0 && constructor.is_none() => {
                        if let Some(close) = self.tokens[cursor].close {
                            constructor = Some(cursor + 1..close);
                        }
                    }
                    "{" if angles == 0 => {
                        let close = self.tokens[cursor].close.unwrap_or(self.tokens.len());
                        body = Some(cursor + 1..close);
                        cursor = (close + 1).min(self.tokens.len());
                        break;
                    }
                    ";" | "}" | "=" => break,
                    _ => {}
                }
                cursor = self.skip(cursor);
            }
            types.push(TypeDecl {
                name: self.at(index + 1),
                name_token: index + 1,
                declaration: index,
                constructor,
                body,
                end: cursor,
            });
        }
        types
    }
}

pub(crate) fn identifier(text: &str) -> bool {
    text.starts_with('`') || text.chars().next().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '$'))
}

fn modifier(text: &str) -> bool {
    matches!(
        text,
        "public"
            | "protected"
            | "private"
            | "final"
            | "abstract"
            | "static"
            | "internal"
            | "open"
            | "override"
            | "suspend"
            | "data"
            | "sealed"
            | "inline"
            | "operator"
            | "infix"
            | "native"
            | "synchronized"
            | "default"
            | "strictfp"
            | "external"
            | "actual"
            | "expect"
            | "transient"
            | "volatile"
            | "lateinit"
            | "const"
    )
}

pub(crate) fn literal(text: &str) -> Option<String> {
    if let Some(raw) = text.strip_prefix("\"\"\"").and_then(|s| s.strip_suffix("\"\"\"")) {
        return Some(raw.to_owned());
    }
    if !text.starts_with('"') {
        return None;
    }
    serde_json::from_str::<String>(text).ok()
}

fn tokenize(text: &str, kotlin: bool) -> Vec<Token<'_>> {
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut brackets = Vec::new();
    let mut cursor = 0;
    while cursor < text.len() {
        let start = cursor;
        let tail = &text[start..];
        let ch = tail.chars().next().unwrap();
        cursor += ch.len_utf8();
        if ch.is_whitespace() || ch == '\u{feff}' {
            continue;
        }
        if tail.starts_with("//") {
            cursor = start + tail.find('\n').unwrap_or(tail.len());
            continue;
        }
        if let Some(comment) = tail.strip_prefix("/*") {
            cursor = start + 2 + comment_length(comment, kotlin);
            continue;
        }
        if let Some(raw) = tail.strip_prefix("\"\"\"") {
            cursor = start + 3 + raw.find("\"\"\"").map_or(raw.len(), |end| end + 3);
        } else if matches!(ch, '"' | '\'' | '`') {
            let mut escaped = false;
            for next in text[cursor..].chars() {
                cursor += next.len_utf8();
                if !escaped && (next == ch || next == '\n') {
                    break;
                }
                escaped = !escaped && next == '\\';
            }
        } else if identifier(&text[start..cursor]) || ch.is_ascii_digit() {
            for next in text[cursor..].chars() {
                if !next.is_alphanumeric() && !matches!(next, '_' | '$') {
                    break;
                }
                cursor += next.len_utf8();
            }
        }
        let token = &text[start..cursor];
        match token {
            "(" | "[" | "{" => brackets.push((token, tokens.len())),
            ")" | "]" | "}" => {
                if let Some(&(open, index)) = brackets.last()
                    && matches!((open, token), ("(", ")") | ("[", "]") | ("{", "}"))
                {
                    tokens[index].close = Some(tokens.len());
                    brackets.pop();
                }
            }
            _ => {}
        }
        tokens.push(Token { text: token, start, end: cursor, close: None });
    }
    tokens
}

fn comment_length(comment: &str, nested: bool) -> usize {
    if !nested {
        return comment.find("*/").map_or(comment.len(), |end| end + 2);
    }
    let bytes = comment.as_bytes();
    let mut depth = 1;
    let mut index = 0;
    while index + 1 < bytes.len() {
        match &bytes[index..index + 2] {
            b"/*" => depth += 1,
            b"*/" => depth -= 1,
            _ => {
                index += 1;
                continue;
            }
        }
        index += 2;
        if depth == 0 {
            return index;
        }
    }
    bytes.len()
}
