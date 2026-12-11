use std::{collections::HashMap, ops::Range};

use openidea_plugin::{Position, Project};

use crate::{
    model,
    syntax::{Annotation, Source, identifier, literal},
};

pub(crate) struct Route {
    pub method: Option<String>,
    pub path: String,
    pub framework: &'static str,
    pub controller: String,
    pub handler: String,
    pub position: Position,
    pub declaration: Range<usize>,
    args: Range<usize>,
    query: Vec<(String, String)>,
    pub body: Option<String>,
}

impl Route {
    pub fn populate_examples(&mut self, source: &Source<'_>, project: Option<&Project>) {
        (self.query, self.body) =
            parameters(source, self.args.clone(), self.framework == "Spring", &source.types(), project);
    }

    pub fn label(&self) -> String {
        format!("{} {}", self.method.as_deref().unwrap_or("ANY"), self.path)
    }

    pub fn query(&self) -> String {
        self.query
            .iter()
            .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
            .collect::<Vec<_>>()
            .join("&")
    }

    pub fn query_fields(&self) -> String {
        self.query
            .iter()
            .map(|(name, value)| format!("{}:{}", name.replace(['\r', '\n'], " "), value.replace(['\r', '\n'], " ")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn url(&self, base: &str, http_client: bool) -> String {
        let path = if http_client { http_path(&self.path) } else { self.path.clone() };
        let mut url = format!("{}{path}", base.trim_end_matches('/'));
        let query = self.query();
        if !query.is_empty() {
            url.push('?');
            url.push_str(&query);
        }
        url
    }

    pub fn request(&self, base: &str) -> String {
        let method = self.method.as_deref().unwrap_or("GET");
        let mut request = format!("### {}\n{method} {}\n", self.handler, self.url(base, true));
        if let Some(body) = &self.body {
            request.push_str("Content-Type: application/json\n\n");
            request.push_str(body);
            request.push('\n');
        }
        request
    }
}

#[derive(Default)]
struct Mapping {
    paths: Vec<String>,
    methods: Vec<String>,
    is_endpoint: bool,
}

pub(crate) fn scan(source: &Source<'_>) -> Vec<Route> {
    let mut type_annotations = HashMap::new();
    let mut index = 0;
    while index < source.tokens.len() {
        if source.at(index) == "@" {
            let (annotations, next) = source.annotations(index, source.tokens.len());
            if next > index {
                type_annotations.insert(next, annotations);
                index = next;
                continue;
            }
        }
        index += 1;
    }

    let types = source.types();
    let mut routes = Vec::new();
    for ty in &types {
        let Some(body) = &ty.body else { continue };
        let class_annotations = type_annotations.get(&ty.declaration).map_or(&[][..], Vec::as_slice);
        let spring_prefix = mapping(source, class_annotations, true);
        let jax_prefix = mapping(source, class_annotations, false);
        let mut index = body.start;
        while index < body.end {
            if source.at(index) != "@" {
                index = source.skip(index);
                continue;
            }
            let start = index;
            let (annotations, head) = source.annotations(index, body.end);
            index = head.max(index + 1);
            let Some((name, args, end)) = method(source, head, body.end) else { continue };
            index = end;
            for (spring, prefix) in [(true, &spring_prefix), (false, &jax_prefix)] {
                let mapped = mapping(source, &annotations, spring);
                if !mapped.is_endpoint || mapped.paths.is_empty() || prefix.paths.is_empty() {
                    continue;
                }
                let methods = combine_methods(&prefix.methods, &mapped.methods);
                for parent in &prefix.paths {
                    for path in &mapped.paths {
                        let path = join_paths(parent, path);
                        if path.len() > 1024 || path.chars().any(char::is_control) {
                            continue;
                        }
                        for verb in methods.iter().map(Some).chain(methods.is_empty().then_some(None)) {
                            if routes.len() == 10_000 {
                                return routes;
                            }
                            routes.push(Route {
                                method: verb.cloned(),
                                path: path.clone(),
                                framework: if spring { "Spring" } else { "JAX-RS" },
                                controller: ty.name.trim_matches('`').into(),
                                handler: source.at(name).trim_matches('`').into(),
                                position: source.position(name),
                                declaration: source.tokens[start].start..source.tokens[end - 1].end,
                                args: args.clone(),
                                query: Vec::new(),
                                body: None,
                            });
                        }
                    }
                }
            }
        }
    }
    routes
}

fn method(source: &Source<'_>, head: usize, limit: usize) -> Option<(usize, Range<usize>, usize)> {
    if source.kotlin && source.at(head) != "fun"
        || matches!(source.at(head), "class" | "interface" | "enum" | "record" | "object")
    {
        return None;
    }
    let mut open = head;
    while open < limit && !matches!(source.at(open), "(" | "{" | "=" | ";" | "@") {
        open += 1;
    }
    let name = open.checked_sub(1)?;
    if open >= limit || open <= head || source.at(open) != "(" || !identifier(source.at(name)) {
        return None;
    }
    let close = source.tokens[open].close?;
    let mut end = close + 1;
    while end < limit {
        let token = source.at(end);
        match token {
            "{" | ";" => {
                end = source.skip(end).min(limit);
                break;
            }
            "@" => break,
            "=" if source.kotlin => {
                end += 1;
                while end < limit && !source.new_line(end - 1, end) && source.at(end) != ";" {
                    end = source.skip(end).min(limit);
                }
                break;
            }
            _ if source.kotlin && source.new_line(end - 1, end) && token != ":" => break,
            _ => end += 1,
        }
    }
    Some((name, open + 1..close, end))
}

fn mapping(source: &Source<'_>, annotations: &[Annotation<'_>], spring: bool) -> Mapping {
    let mut mapping = Mapping::default();
    let mut specifies_path = false;
    for annotation in annotations {
        let name = annotation.name;
        if spring
            && matches!(
                name,
                "RequestMapping" | "GetMapping" | "PostMapping" | "PutMapping" | "DeleteMapping" | "PatchMapping"
            )
            || !spring && name == "Path"
        {
            mapping.is_endpoint |= spring;
            for argument in source.split(annotation.args.clone(), ",", false) {
                let key = source.at(argument.start);
                let named = source.at(argument.start + 1) == "=";
                if spring && named && key == "method" {
                    mapping.methods.extend(argument.filter_map(|token| http_verb(source.at(token)).map(str::to_owned)));
                } else if !named || matches!(key, "value" | "path") {
                    specifies_path = true;
                    let start = argument.start + usize::from(named) * 2;
                    mapping.paths.extend(path_values(source, start..argument.end));
                }
            }
            if let Some(method) = match name {
                "GetMapping" => Some("GET"),
                "PostMapping" => Some("POST"),
                "PutMapping" => Some("PUT"),
                "DeleteMapping" => Some("DELETE"),
                "PatchMapping" => Some("PATCH"),
                _ => None,
            } {
                mapping.methods.push(method.into());
            }
        } else if !spring
            && annotation.args.is_empty()
            && let Some(method) = http_verb(name)
        {
            mapping.is_endpoint = true;
            mapping.methods.push(method.into());
        }
    }
    if !specifies_path {
        mapping.paths.push(String::new());
    }
    mapping.paths.sort();
    mapping.paths.dedup();
    mapping.methods.sort();
    mapping.methods.dedup();
    mapping
}

fn path_values(source: &Source<'_>, mut span: Range<usize>) -> Vec<String> {
    if source.at(span.start) == "arrayOf" {
        span.start += 1;
    }
    if matches!(source.at(span.start), "[" | "{" | "(") && source.tokens[span.start].close == span.end.checked_sub(1) {
        return source
            .split(span.start + 1..span.end - 1, ",", false)
            .into_iter()
            .filter_map(|item| string_expression(source, item))
            .collect();
    }
    string_expression(source, span).into_iter().collect()
}

fn string_expression(source: &Source<'_>, span: Range<usize>) -> Option<String> {
    let mut values = source.split(span, "+", false);
    let first = values.first()?.clone();
    let mut result = path_literal(source, first)?;
    for part in values.drain(1..) {
        result.push_str(&path_literal(source, part)?);
    }
    Some(result)
}

fn path_literal(source: &Source<'_>, span: Range<usize>) -> Option<String> {
    if span.len() != 1 {
        return None;
    }
    literal(source.at(span.start)).filter(|value| !value.contains("${") && (!source.kotlin || !value.contains('$')))
}

fn http_verb(value: &str) -> Option<&str> {
    match value {
        "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS" | "TRACE" => Some(value),
        _ => None,
    }
}

fn combine_methods(parent: &[String], child: &[String]) -> Vec<String> {
    if parent.is_empty() {
        return child.to_vec();
    }
    if child.is_empty() {
        return parent.to_vec();
    }
    // Spring combines a type-level and method-level RequestMethodsRequestCondition by union.
    let mut methods = parent.to_vec();
    methods.extend_from_slice(child);
    methods.sort();
    methods.dedup();
    methods
}

fn parameters(
    source: &Source<'_>,
    args: Range<usize>,
    spring: bool,
    types: &[crate::syntax::TypeDecl<'_>],
    project: Option<&Project>,
) -> (Vec<(String, String)>, Option<String>) {
    let mut query = Vec::new();
    let mut body = None;
    for param in source.split(args, ",", true) {
        let (annotations, head) = source.annotations(param.start, param.end);
        let Some((name, type_span)) = model::variable(source, head..param.end) else { continue };
        let binding =
            annotations.iter().find(|annotation| annotation.name == if spring { "RequestParam" } else { "QueryParam" });
        if let Some(binding) = binding {
            let sample = model::sample_type(source, type_span, types, None);
            let name = string_argument(source, binding, &["value", "name"], true).unwrap_or_else(|| name.into());
            let default = string_argument(source, binding, &["defaultValue"], false).or_else(|| {
                annotations
                    .iter()
                    .find(|a| a.name == "DefaultValue")
                    .and_then(|a| string_argument(source, a, &["value"], true))
            });
            let sample = default.unwrap_or_else(|| query_sample(&sample));
            query.push((name, sample));
        } else if spring && annotations.iter().any(|a| a.name == "RequestBody") || !spring && annotations.is_empty() {
            let sample = model::sample_type(source, type_span, types, project);
            body = serde_json::to_string_pretty(&sample).ok();
        } else if spring && annotations.is_empty() {
            let sample = model::sample_type(source, type_span, types, None);
            if sample.is_number() || sample.is_boolean() || sample.is_string() {
                query.push((name.into(), query_sample(&sample)));
            }
        }
    }
    (query, body)
}

pub(crate) fn string_argument(
    source: &Source<'_>,
    annotation: &Annotation<'_>,
    keys: &[&str],
    positional: bool,
) -> Option<String> {
    source.split(annotation.args.clone(), ",", false).into_iter().find_map(|arg| {
        if source.at(arg.start + 1) == "=" && keys.contains(&source.at(arg.start)) {
            literal(source.at(arg.start + 2))
        } else if positional && arg.len() == 1 {
            literal(source.at(arg.start))
        } else {
            None
        }
    })
}

fn query_sample(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(_) | serde_json::Value::Bool(_) => value.to_string(),
        serde_json::Value::Array(values) => values.iter().map(query_sample).collect::<Vec<_>>().join(","),
        _ => String::new(),
    }
}

fn join_paths(prefix: &str, path: &str) -> String {
    let prefix = prefix.trim_matches('/');
    let path = path.trim_start_matches('/');
    if prefix.is_empty() {
        format!("/{path}")
    } else if path.is_empty() {
        format!("/{prefix}")
    } else {
        format!("/{prefix}/{path}")
    }
}

fn http_path(path: &str) -> String {
    let mut request = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('{') {
        let tail = &rest[start + 1..];
        let mut depth = 1;
        let mut escaped = false;
        let end = tail.char_indices().find_map(|(index, c)| {
            if !escaped {
                match c {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    _ => {}
                }
            }
            escaped = !escaped && c == '\\';
            (depth == 0).then_some(index)
        });
        let Some(end) = end else { break };
        request.push_str(&rest[..start]);
        let name = tail[..end].split(':').next().unwrap_or("").trim_start_matches('*');
        request.push_str("{{");
        request.push_str(name.trim());
        request.push_str("}}");
        rest = &tail[end + 1..];
    }
    request.push_str(rest);
    request
}

fn encode(value: &str) -> String {
    use std::fmt::Write;

    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}
