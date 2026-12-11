# RestfulToolkitX for OpenIDEA

**English** · [简体中文](README.zh-CN.md)

RestfulToolkitX for OpenIDEA helps you find REST endpoints in Java and Kotlin projects, jump to their handlers, and generate sample requests. It is written in Rust, runs as a WebAssembly component, and uses OpenIDEA's native tool windows and HTTP Client. It targets OpenIDEA v0.1.59 (plugin API 1.22) and is inspired by the original RestfulToolkitX for IntelliJ IDEA. [OpenIDEA v0.1.59](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.59) · [Original RestfulToolkitX](https://github.com/huangbaihua001/RestfulToolkitX)

## Features

| Task | How to use it |
| --- | --- |
| Find a route by URL or HTTP method and jump to its handler | Press `Ctrl+\` (`Cmd+Option+R` on macOS), run **Find REST Route**, or use **Search Everywhere → Endpoints**. |
| Browse Spring MVC, Spring Boot, and JAX-RS routes by controller | Open **REST Services** in the right sidebar. Double-click a route to open its source. Click **Refresh** to rescan the project. |
| Copy a full or relative URL, query parameters, or a JSON request body | Right-click inside a route handler or on an endpoint in **REST Services**. Query parameters are available as a URL-encoded string or one key-value pair per line. |
| Edit, send, and save an HTTP request | Use **Open in HTTP Client**, or run **Copy HTTP Client Request** and paste the result into an `.http` file. |
| Generate sample JSON from a Java class, Java record, or Kotlin class | Run **Copy Class as Example JSON** for formatted output or **Copy Class as Compact Example JSON** for a compact string. |
| Format JSON | Run **Format JSON Selection or File**. It formats every selection, or the entire file when there is no selection. |

Copied full URLs and `.http` requests use `http://localhost:8080` by default. To specify a different host, port, or context path, update **Base URL for copied requests** in the plugin settings. Requests created through **Open in HTTP Client** use the IDE's own URL resolution.

## Install

If you have an `.oiplugin` package, open **Settings → Plugins → ⚙ → Install Plugin from Package File…** in OpenIDEA and select it. Open a project and run **Find REST Route** to search its endpoints.

## Build from source

Install Git and use `rustup` to install stable Rust. Run the following commands from the repository root. The initial build needs access to GitHub and the Rust package registry.

```powershell
cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.59 ide-host --bin openidea-plugin
openidea-plugin build
```

The build produces `dist/plugin.wasm` and validates the plugin manifest. In OpenIDEA, open **Settings → Plugins → ⚙ → Install Plugin from Disk…** and select the directory containing `plugin.toml`. To create a ZIP for local installation, include `plugin.toml`, `settings.json`, `LICENSE`, and `dist/plugin.wasm` at their existing paths, then select the ZIP in **Install Plugin from Package File…**.

The plugin requests access to read project files, read and edit editor contents, write to the clipboard, and receive project file change notifications. OpenIDEA's built-in HTTP Client sends requests.

## Supported source patterns

- **Spring MVC and Spring Boot** support `@RequestMapping`, `@GetMapping`, `@PostMapping`, `@PutMapping`, `@DeleteMapping`, and `@PatchMapping`. The scanner combines class-level and method-level paths and handles path arrays, common query parameters, and `@RequestBody`.
- **JAX-RS** supports `@Path`, common HTTP method annotations, `@QueryParam`, and `@DefaultValue` from `javax.ws.rs` and `jakarta.ws.rs`.
- Route detection uses direct annotations and literal paths in source files. Annotation aliases, composed annotations, inherited mappings, constant references, property placeholders, programmatic routes, and JAX-RS subresource locators are outside the scanner's current coverage.
- JSON examples cover common scalar types, collections, enums, Java fields and record components, and explicitly typed Kotlin properties. The plugin looks for project DTOs in files that match their type names. Unresolved types and circular references appear as `null`. The examples use type information from source code.
- The scanner follows the IDE's project file list and ignore rules. It scans up to 4,000 files per language and up to 512 KiB per file. **REST Services** reports when a scan reaches these limits.

## License

Apache License 2.0. See [LICENSE](LICENSE).
