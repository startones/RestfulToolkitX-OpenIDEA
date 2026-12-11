mod json_format;
mod model;
mod routes;
mod syntax;

use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
};

use openidea_plugin::{
    Context, Error, Event, Invocation, Location, NotificationLevel, PickItem, Plugin, Project, Range, TextEditor,
    endpoints::{Endpoint, EndpointsProvider},
    host, register_plugin,
    views::{Body, Button, TreeItem, View, ViewEvent, Viewport, Views},
};

use crate::{routes::Route, syntax::Source};

const VIEW: &str = "routes";
const FILE_LIMIT: u32 = 4_000;
const ROUTE_LIMIT: usize = 5_000;
const FILE_BYTES: usize = 512 * 1024;
const DEFAULT_BASE: &str = "http://localhost:8080";

#[derive(Default)]
struct RestfulToolkit {
    index: Option<RouteIndex>,
    collapsed: HashSet<String>,
}

struct IndexedRoute {
    file: String,
    route: Route,
    key: String,
}

struct RouteIndex {
    root: String,
    entries: Vec<IndexedRoute>,
    limited: bool,
}

impl RouteIndex {
    fn load(project: &Project, root: String) -> Result<Self, Error> {
        let java = project.find_files("**/*.java", FILE_LIMIT + 1)?;
        let kotlin = project.find_files("**/*.kt", FILE_LIMIT + 1)?;
        let limited = java.len() > FILE_LIMIT as usize || kotlin.len() > FILE_LIMIT as usize;
        let mut index = Self { root, entries: Vec::new(), limited };
        let mut metadata = 0;
        let mut seen = HashSet::new();
        let files = java.into_iter().take(FILE_LIMIT as usize).chain(kotlin.into_iter().take(FILE_LIMIT as usize));
        for file in files {
            let text = match project.read_file(&file) {
                Ok(text) => text,
                Err(Error::NotFound(_)) => continue,
                Err(Error::Invalid(_)) => {
                    index.limited = true;
                    continue;
                }
                Err(error) => return Err(error),
            };
            if text.len() > FILE_BYTES {
                index.limited = true;
                continue;
            }
            if ![
                "Mapping", "@Path", "@GET", "@POST", "@PUT", "@DELETE", "@PATCH", "@HEAD", "@OPTIONS", "@TRACE",
                ".ws.rs.",
            ]
            .iter()
            .any(|&marker| text.contains(marker))
            {
                continue;
            }
            let source = Source::new(&text, file.ends_with(".kt"));
            for route in routes::scan(&source) {
                let key =
                    key("route", &(&file, route.position.line, route.position.character, &route.method, &route.path));
                if !seen.insert(key.clone()) {
                    continue;
                }
                metadata += file.len() + route.path.len() + route.handler.len() + 128;
                if metadata > 3 * 1024 * 1024 || index.entries.len() == ROUTE_LIMIT {
                    index.limited = true;
                    break;
                }
                index.entries.push(IndexedRoute { file: file.clone(), route, key });
            }
            if metadata > 3 * 1024 * 1024 || index.entries.len() == ROUTE_LIMIT {
                index.limited = true;
                break;
            }
        }
        index.entries.sort_by(|left, right| {
            (&left.file, &left.route.controller, &left.route.path, &left.route.method).cmp(&(
                &right.file,
                &right.route.controller,
                &right.route.path,
                &right.route.method,
            ))
        });
        Ok(index)
    }

    fn item(&self, key: &str) -> Result<&IndexedRoute, Error> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .ok_or_else(|| "This endpoint has changed. Select it again after refreshing REST Services.".into())
    }
}

impl RestfulToolkit {
    fn index(&mut self, ctx: &Invocation, refresh: bool) -> Result<&RouteIndex, Error> {
        let project = ctx.project().ok_or("Open a project to find REST routes.")?;
        let root = project.root()?;
        if refresh || self.index.as_ref().is_none_or(|index| index.root != root) {
            self.index = Some(RouteIndex::load(&project, root)?);
        }
        self.index.as_ref().ok_or_else(|| "REST routes are unavailable.".into())
    }

    fn copy_from_view(&mut self, command: &str, key: &str, ctx: &Invocation) -> Result<(), Error> {
        let entry = self.index(ctx, false)?.item(key)?;
        let project = ctx.project().ok_or("Open a project first.")?;
        let text = project.read_file(&entry.file)?;
        let source = source_file(&text, &entry.file)?;
        let mut current = routes::scan(&source)
            .into_iter()
            .find(|route| {
                route.path == entry.route.path
                    && route.method == entry.route.method
                    && route.controller == entry.route.controller
                    && route.handler == entry.route.handler
                    && route.position == entry.route.position
            })
            .ok_or("This endpoint has changed. Refresh REST Services.")?;
        current.populate_examples(&source, Some(&project));
        copy_route(command, &current)
    }
}

impl Plugin for RestfulToolkit {
    fn activate(&mut self, _: &Context) -> Result<(), Error> {
        host::subscribe_paths("files-changed", &["**/*.java", "**/*.kt"])
    }

    fn handle_events(&mut self, events: &[Event], _: &Invocation) {
        if events.iter().any(|event| matches!(event, Event::FilesChanged(_))) {
            self.index = None;
            host::refresh_view(VIEW);
        }
    }

    fn run_command(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        match id {
            "show-routes" => host::reveal_view(VIEW)?,
            "find-route" => {
                let index = self.index(ctx, false)?;
                if index.entries.is_empty() {
                    host::notify(NotificationLevel::Info, "REST Services", "No annotated REST routes found.");
                } else {
                    let items = index
                        .entries
                        .iter()
                        .map(|entry| {
                            PickItem::new(&entry.key, &entry.route.label())
                                .description(&format!("{}.{}", entry.route.controller, entry.route.handler))
                        })
                        .collect::<Vec<_>>();
                    if let Some(key) = host::pick("Find REST Route", &items)? {
                        navigate(index.item(&key)?)?;
                    }
                }
            }
            "copy-url" | "copy-path" | "copy-query" | "copy-query-fields" | "copy-body" | "copy-request" => {
                if let Some(key) = arg.filter(|key| key.starts_with("route:")) {
                    self.copy_from_view(id, key, ctx)?;
                } else {
                    let editor = ctx.editor().ok_or("Open a Java or Kotlin controller first.")?;
                    let document = editor.document()?;
                    let source = source_file(&document.text, &editor.path())?;
                    let caret = caret(&editor, &source)?;
                    let mut matches = routes::scan(&source)
                        .into_iter()
                        .filter(|route| route.declaration.contains(&caret))
                        .collect::<Vec<_>>();
                    let project = ctx.project();
                    match matches.as_mut_slice() {
                        [] => return Err("Place the caret inside an annotated REST handler.".into()),
                        [route] => {
                            route.populate_examples(&source, project.as_ref());
                            copy_route(id, route)?;
                        }
                        _ => {
                            let items = matches
                                .iter()
                                .enumerate()
                                .map(|(index, route)| PickItem::new(&index.to_string(), &route.label()))
                                .collect::<Vec<_>>();
                            if let Some(choice) = host::pick("Choose a route", &items)?
                                && let Some(route) =
                                    choice.parse::<usize>().ok().and_then(|index| matches.get_mut(index))
                            {
                                route.populate_examples(&source, project.as_ref());
                                copy_route(id, route)?;
                            }
                        }
                    }
                }
            }
            "class-to-json" | "class-to-compact-json" => {
                let editor = ctx.editor().ok_or("Open a Java or Kotlin class first.")?;
                let document = editor.document()?;
                let source = source_file(&document.text, &editor.path())?;
                let example = model::class_sample(&source, caret(&editor, &source)?, ctx.project().as_ref())
                    .ok_or("Place the caret inside a class or record.")?;
                let json = if id == "class-to-compact-json" {
                    serde_json::to_string(&example)
                } else {
                    serde_json::to_string_pretty(&example)
                }
                .map_err(|error| error.to_string())?;
                copy(&json, "Example JSON copied.")?;
            }
            "format-json" => {
                let editor = ctx.editor().ok_or("Open a document with JSON first.")?;
                json_format::format_editor(&editor)?;
            }
            _ => return Err(Error::NotFound(id.into())),
        }
        Ok(None)
    }
}

impl EndpointsProvider for RestfulToolkit {
    fn endpoints(&mut self, ctx: &Invocation) -> Result<Vec<Endpoint>, Error> {
        let index = self.index(ctx, true)?;
        Ok(index
            .entries
            .iter()
            .map(|entry| Endpoint {
                method: entry.route.method.clone(),
                path: entry.route.path.clone(),
                framework: entry.route.framework.into(),
                handler: Some(format!("{}.{}", entry.route.controller, entry.route.handler)),
                location: Location { path: entry.file.clone(), range: route_range(&entry.route) },
            })
            .collect())
    }
}

impl Views for RestfulToolkit {
    fn render(&mut self, _: &str, _: Option<Viewport>, ctx: &Invocation) -> Result<View, Error> {
        if ctx.project().is_none() {
            return Ok(View::message("Open a Java or Kotlin project to find REST services."));
        }
        self.index(ctx, false)?;
        let index = self.index.as_ref().ok_or("REST routes are unavailable.")?;
        let refresh = Button::new("refresh", "Refresh").icon("refresh");
        if index.entries.is_empty() {
            return Ok(View::message("No annotated REST routes found.").button(refresh));
        }
        let mut items = Vec::new();
        let mut previous = None;
        for entry in &index.entries {
            let group = (&entry.file, &entry.route.controller);
            let parent = key("controller", &group);
            let expanded = !self.collapsed.contains(&parent);
            if previous != Some(group) {
                items.push(TreeItem::new(&parent, &entry.route.controller).expandable(expanded).detail(
                    entry.file.strip_prefix(index.root.as_str()).unwrap_or(&entry.file).trim_start_matches(['/', '\\']),
                ));
                previous = Some(group);
            }
            if expanded {
                items.push(
                    TreeItem::new(&entry.key, &entry.route.label())
                        .parent(&parent)
                        .detail(&format!("{} · {}", entry.route.framework, entry.route.handler)),
                );
            }
        }
        let count = index.entries.len();
        let status =
            if index.limited { format!("{count} routes · scan limit reached") } else { format!("{count} routes") };
        Ok(View::new(Body::Tree(items)).button(refresh).status(&status))
    }

    fn handle(&mut self, _: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        match event {
            ViewEvent::Button(id) if id == "refresh" => {
                self.index(ctx, true)?;
                host::refresh_view(VIEW);
            }
            ViewEvent::Activate(key) if key.starts_with("route:") => navigate(self.index(ctx, false)?.item(&key)?)?,
            ViewEvent::Expand(key) => {
                self.collapsed.remove(&key);
                host::refresh_view(VIEW);
            }
            ViewEvent::Collapse(key) => {
                self.collapsed.insert(key);
                host::refresh_view(VIEW);
            }
            _ => {}
        }
        Ok(())
    }
}

fn key(kind: &str, value: &impl Hash) -> String {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    format!("{kind}:{:016x}", hash.finish())
}

fn source_file<'a>(text: &'a str, file: &str) -> Result<Source<'a>, Error> {
    if !file.ends_with(".java") && !file.ends_with(".kt") {
        return Err("This action uses Java or Kotlin source files.".into());
    }
    if text.len() > FILE_BYTES {
        return Err("Source file exceeds the 512 KiB scan limit.".into());
    }
    Ok(Source::new(text, file.ends_with(".kt")))
}

fn caret(editor: &TextEditor, source: &Source<'_>) -> Result<usize, Error> {
    let selection = editor.selections()?.into_iter().next().ok_or("The editor has no caret.")?;
    source
        .offset(selection.start.line, selection.start.character)
        .ok_or_else(|| "The editor changed. Try again.".into())
}

fn route_range(route: &Route) -> Range {
    Range::new(route.position, route.position)
}

fn navigate(entry: &IndexedRoute) -> Result<(), Error> {
    host::open_editor(&entry.file, Some(route_range(&entry.route)))
}

fn copy_route(command: &str, route: &Route) -> Result<(), Error> {
    match command {
        "copy-path" => return copy(&route.url("", false), "Relative REST URL copied."),
        "copy-query" | "copy-query-fields" => {
            let query = if command == "copy-query-fields" { route.query_fields() } else { route.query() };
            if query.is_empty() {
                host::notify(
                    NotificationLevel::Info,
                    "RestfulToolkitX",
                    "This route has no recognized query parameters.",
                );
                return Ok(());
            }
            return copy(&query, "Query parameters copied.");
        }
        "copy-body" => {
            let body = route.body.as_deref().ok_or("This route has no recognized JSON request body.")?;
            return copy(body, "Request JSON copied.");
        }
        _ => {}
    }
    let base = host::setting_string("baseUrl").unwrap_or_else(|| DEFAULT_BASE.into());
    let base = base.trim();
    if base.contains(['?', '#'])
        || base.chars().any(char::is_whitespace)
        || base
            .strip_prefix("http://")
            .or_else(|| base.strip_prefix("https://"))
            .is_none_or(|host| host.split('/').next().is_none_or(str::is_empty))
    {
        return Err("Set an HTTP or HTTPS base URL in the plugin settings.".into());
    }
    if command == "copy-url" {
        copy(&route.url(base, false), "REST URL copied.")
    } else {
        copy(&route.request(base), "HTTP request copied. Paste it into an .http file to run it.")
    }
}

fn copy(value: &str, message: &str) -> Result<(), Error> {
    host::copy_to_clipboard(value)?;
    host::notify(NotificationLevel::Info, "RestfulToolkitX", message);
    Ok(())
}

register_plugin!(RestfulToolkit, endpoints, views);
