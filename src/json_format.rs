use openidea_plugin::{Error, Position, Range, TextEdit, TextEditor};
use serde_json::value::RawValue;

pub(crate) fn format_editor(editor: &TextEditor) -> Result<(), Error> {
    let document = editor.document()?;
    let mut ranges = editor.selections()?;
    ranges.retain(|range| range.start != range.end);
    if ranges.is_empty() {
        let (line, last) = document.text.split('\n').enumerate().last().unwrap_or((0, ""));
        let end = Position::new(line as u32, last.trim_end_matches('\r').encode_utf16().count() as u32);
        ranges.push(Range::new(Position::new(0, 0), end));
    }
    let mut edits = Vec::new();
    for range in ranges {
        let old = document.text_in(range).ok_or("A selection is outside the document.")?;
        let new = format_json(old)?;
        if new != old {
            edits.push(TextEdit { range, text: new });
        }
    }
    if !edits.is_empty() {
        editor.apply_edits(document.version, &edits)?;
    }
    Ok(())
}

fn format_json(text: &str) -> Result<String, Error> {
    if text.len() > 2 * 1024 * 1024 {
        return Err("JSON exceeds the 2 MiB formatting limit.".into());
    }
    let raw = serde_json::from_str::<&RawValue>(text).map_err(|error| format!("Invalid JSON: {error}"))?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut input = raw.get().chars().peekable();
    let mut output = String::new();
    let mut depth = 0_usize;
    while let Some(ch) = input.next() {
        match ch {
            '"' => {
                output.push(ch);
                let mut escaped = false;
                for ch in input.by_ref() {
                    output.push(ch);
                    if ch == '"' && !escaped {
                        break;
                    }
                    escaped = ch == '\\' && !escaped;
                }
            }
            '{' | '[' => {
                output.push(ch);
                while input.peek().is_some_and(|ch| ch.is_ascii_whitespace()) {
                    input.next();
                }
                let close = if ch == '{' { '}' } else { ']' };
                if input.peek() == Some(&close) {
                    output.push(close);
                    input.next();
                } else {
                    depth += 1;
                    if depth > 128 {
                        return Err("JSON exceeds 128 levels of nesting.".into());
                    }
                    indent(&mut output, newline, depth);
                }
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                indent(&mut output, newline, depth);
                output.push(ch);
            }
            ',' => {
                output.push(ch);
                indent(&mut output, newline, depth);
            }
            ':' => output.push_str(": "),
            ch if ch.is_ascii_whitespace() => {}
            _ => output.push(ch),
        }
        if output.len() > 8 * 1024 * 1024 {
            return Err("Formatted JSON exceeds 8 MiB.".into());
        }
    }
    if text.ends_with('\n') {
        output.push_str(newline);
    }
    Ok(output)
}

fn indent(output: &mut String, newline: &str, depth: usize) {
    output.push_str(newline);
    output.extend(std::iter::repeat_n(' ', depth * 2));
}
