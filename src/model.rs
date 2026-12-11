use std::ops::Range;

use openidea_plugin::Project;
use serde_json::{Map, Value, json};

use crate::{
    routes::string_argument,
    syntax::{Source, TypeDecl, identifier},
};

pub(crate) fn variable<'a>(source: &Source<'a>, span: Range<usize>) -> Option<(&'a str, Range<usize>)> {
    let mut end = span.start;
    while end < span.end && source.at(end) != "=" {
        end = source.skip(end);
    }
    if source.kotlin {
        let colon = (span.start..end).find(|index| source.at(*index) == ":")?;
        let name = source.at(colon.checked_sub(1)?);
        return (identifier(name) && colon > span.start && colon + 1 < end)
            .then_some((name.trim_matches('`'), colon + 1..end));
    }
    let mut name = end.checked_sub(1)?;
    while name >= span.start + 2 && source.at(name) == "]" && source.at(name - 1) == "[" {
        name -= 2;
    }
    let label = source.at(name);
    (name > span.start && identifier(label) && source.at(name - 1) != ".").then_some((label, span.start..name))
}

pub(crate) fn class_sample(source: &Source<'_>, caret: usize, project: Option<&Project>) -> Option<Value> {
    let types = source.types();
    let class = types
        .iter()
        .rev()
        .find(|ty| {
            let end = ty.end.saturating_sub(1).max(ty.name_token);
            source.tokens[ty.declaration].start <= caret && caret <= source.tokens[end].end
        })
        .or_else(|| (types.len() == 1).then(|| &types[0]))?;
    Some(type_object(source, class, &types, &mut Vec::new(), &mut Resolver::new(project)))
}

pub(crate) fn sample_type(
    source: &Source<'_>,
    span: Range<usize>,
    types: &[TypeDecl<'_>],
    project: Option<&Project>,
) -> Value {
    sample(source, span, types, &mut Vec::new(), 0, &mut Resolver::new(project))
}

struct Resolver<'a> {
    project: Option<&'a Project>,
    lookups: u8,
}

impl<'a> Resolver<'a> {
    fn new(project: Option<&'a Project>) -> Self {
        Self { project, lookups: 12 }
    }

    fn find(&mut self, source: &Source<'_>, name: &str) -> Option<(String, bool)> {
        let project = self.project?;
        if self.lookups == 0 || name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
        {
            return None;
        }
        self.lookups -= 1;
        let imports = source.namespace("import").collect::<Vec<_>>();
        let explicit = imports.iter().find_map(|import| {
            let (package, imported) = import.rsplit_once('.')?;
            (imported == name).then_some(package)
        });
        let package = source.namespace("package").next().unwrap_or_default();
        let extensions = if source.kotlin { ["kt", "java"] } else { ["java", "kt"] };
        let mut match_in_wildcard = None;
        for extension in extensions {
            let files = project.find_files(&format!("**/{name}.{extension}"), 16).ok()?;
            for file in files {
                let text = project.read_file(&file).ok()?;
                if text.len() > 512 * 1024 {
                    continue;
                }
                let kotlin = extension == "kt";
                let foreign = Source::new(&text, kotlin);
                let namespace = foreign.namespace("package").next().unwrap_or_default();
                if !foreign.types().iter().any(|ty| ty.name == name) {
                    continue;
                }
                if namespace == explicit.unwrap_or(&package) {
                    return Some((text, kotlin));
                }
                if explicit.is_none()
                    && imports.iter().any(|import| import.strip_suffix(".*") == Some(namespace.as_str()))
                {
                    if match_in_wildcard.is_some() {
                        return None;
                    }
                    match_in_wildcard = Some((text, kotlin));
                }
            }
        }
        match_in_wildcard
    }
}

fn sample(
    source: &Source<'_>,
    span: Range<usize>,
    types: &[TypeDecl<'_>],
    ancestors: &mut Vec<(String, String)>,
    depth: usize,
    resolver: &mut Resolver<'_>,
) -> Value {
    if span.is_empty() || depth >= 8 {
        return Value::Null;
    }
    let mut end = span.end;
    while end > span.start && matches!(source.at(end - 1), "?" | "!") {
        end -= 1;
    }
    if end >= span.start + 2 && source.at(end - 2) == "[" && source.at(end - 1) == "]" {
        return json!([sample(source, span.start..end - 2, types, ancestors, depth + 1, resolver)]);
    }
    let generic = (span.start..end).find(|index| source.at(*index) == "<");
    let name = (span.start..generic.unwrap_or(end))
        .rev()
        .map(|index| source.at(index))
        .find(|text| identifier(text))
        .unwrap_or("");
    let arguments = generic.filter(|_| end > span.start && source.at(end - 1) == ">");
    let args = arguments.map_or_else(Vec::new, |start| source.split(start + 1..end - 1, ",", true));
    let mut arg = |index: usize| {
        args.get(index).map_or(Value::Null, |arg| sample(source, arg.clone(), types, ancestors, depth + 1, resolver))
    };
    match name {
        "String" | "CharSequence" | "char" | "Char" | "Character" => json!(""),
        "boolean" | "Boolean" => json!(false),
        "byte" | "Byte" | "short" | "Short" | "int" | "Int" | "Integer" | "long" | "Long" | "BigInteger" | "UInt"
        | "ULong" => json!(0),
        "double" | "Double" | "float" | "Float" | "BigDecimal" | "Number" => json!(0.0),
        "UUID" => json!("00000000-0000-0000-0000-000000000000"),
        "LocalDate" => json!("2000-01-01"),
        "LocalTime" => json!("00:00:00"),
        "LocalDateTime" => json!("2000-01-01T00:00:00"),
        "Date" | "Instant" | "ZonedDateTime" | "OffsetDateTime" => json!("2000-01-01T00:00:00Z"),
        "Array" | "List" | "ArrayList" | "Set" | "HashSet" | "Collection" | "Iterable" | "MutableList"
        | "MutableSet" | "MutableCollection" => json!([arg(0)]),
        "IntArray" | "LongArray" | "ShortArray" | "ByteArray" => json!([0]),
        "DoubleArray" | "FloatArray" => json!([0.0]),
        "BooleanArray" => json!([false]),
        "CharArray" => json!([""]),
        "Map" | "HashMap" | "LinkedHashMap" | "MutableMap" | "SortedMap" => json!({"key": arg(1)}),
        "Optional" => arg(0),
        _ => {
            if let Some(ty) = types.iter().find(|ty| ty.name == name) {
                return type_object(source, ty, types, ancestors, resolver);
            }
            let Some((text, kotlin)) = resolver.find(source, name) else { return Value::Null };
            let foreign = Source::new(&text, kotlin);
            let types = foreign.types();
            types
                .iter()
                .find(|ty| ty.name == name)
                .map_or(Value::Null, |ty| type_object(&foreign, ty, &types, ancestors, resolver))
        }
    }
}

fn type_object(
    source: &Source<'_>,
    ty: &TypeDecl<'_>,
    types: &[TypeDecl<'_>],
    ancestors: &mut Vec<(String, String)>,
    resolver: &mut Resolver<'_>,
) -> Value {
    let key = (source.namespace("package").next().unwrap_or_default(), ty.name.to_owned());
    if ancestors.len() >= 6 || ancestors.contains(&key) {
        return Value::Null;
    }
    let kind = source.at(ty.declaration);
    if kind == "enum" || source.at(ty.declaration.wrapping_sub(1)) == "enum" {
        return ty
            .body
            .as_ref()
            .and_then(|body| {
                let (_, first) = source.annotations(body.start, body.end);
                (first < body.end && identifier(source.at(first))).then(|| json!(source.at(first)))
            })
            .unwrap_or(Value::Null);
    }
    ancestors.push(key);
    let mut fields = Map::new();
    if let Some(constructor) = &ty.constructor {
        for component in source.split(constructor.clone(), ",", true) {
            add_fields(source, component, source.kotlin, types, ancestors, resolver, &mut fields);
        }
    }
    if let Some(body) = &ty.body {
        let mut start = body.start;
        while start < body.end {
            let (_, head) = source.annotations(start, body.end);
            if head >= body.end {
                break;
            }
            let mut end = head;
            let mut declaration = true;
            let mut tail = None;
            let mut seen_assignment = false;
            while end < body.end {
                let token = source.at(end);
                if token == ";"
                    || source.kotlin
                        && end > head
                        && source.new_line(end - 1, end)
                        && !matches!(token, "=" | ":" | "{")
                        && source.at(end - 1) != "="
                {
                    break;
                }
                if token == "=" {
                    seen_assignment = true;
                } else if !seen_assignment && token == "(" {
                    declaration = false;
                } else if !seen_assignment && token == "{" {
                    declaration = source.kotlin && matches!(source.at(head), "val" | "var");
                    tail = Some(source.skip(end));
                    break;
                }
                end = source.skip(end);
            }
            if declaration {
                add_fields(source, start..end, source.kotlin, types, ancestors, resolver, &mut fields);
            }
            let next = tail.unwrap_or_else(|| end + usize::from(source.at(end) == ";"));
            start = next.max(start + 1);
        }
    }
    ancestors.pop();
    Value::Object(fields)
}

fn add_fields(
    source: &Source<'_>,
    span: Range<usize>,
    kotlin: bool,
    types: &[TypeDecl<'_>],
    ancestors: &mut Vec<(String, String)>,
    resolver: &mut Resolver<'_>,
    fields: &mut Map<String, Value>,
) {
    let (annotations, head) = source.annotations(span.start, span.end);
    if head >= span.end
        || kotlin && !matches!(source.at(head), "val" | "var")
        || (span.start..head).any(|index| matches!(source.at(index), "static" | "transient"))
        || annotations.iter().any(|a| a.name == "JsonIgnore" || a.name == "Transient")
    {
        return;
    }
    let fields_span = head + usize::from(kotlin)..span.end;
    let mut parts = if kotlin { vec![fields_span] } else { source.split(fields_span, ",", true) }.into_iter();
    let Some((name, ty)) = parts.next().and_then(|part| variable(source, part)) else { return };
    let renamed = annotations
        .iter()
        .find_map(|a| {
            matches!(a.name, "JsonProperty" | "SerializedName")
                .then(|| string_argument(source, a, &["value"], true))
                .flatten()
        })
        .filter(|name| !name.is_empty());
    let value = sample(source, ty, types, ancestors, 0, resolver);
    fields.insert(renamed.unwrap_or_else(|| name.into()), value.clone());
    for part in parts {
        let name = source.at(part.start);
        if identifier(name) {
            fields.insert(name.into(), value.clone());
        }
    }
}
