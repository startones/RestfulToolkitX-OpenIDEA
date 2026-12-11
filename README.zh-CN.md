# RestfulToolkitX for OpenIDEA

[English](README.md) · **简体中文**

面向 [OpenIDEA v0.1.59](https://github.com/l0ng-ai/openidea/releases/tag/v0.1.59)（插件 API 1.22）的 Rust / WebAssembly 移植版。功能参考 [RestfulToolkitX](https://github.com/huangbaihua001/RestfulToolkitX)，界面使用 OpenIDEA 原生组件。

## 功能

| 操作 | 入口 |
| --- | --- |
| 按 URL 或 HTTP 方法搜索并跳转到声明 | `Ctrl+\`（macOS `Cmd+Option+R`）、**Find REST Route**，也可使用 OpenIDEA 的 **Search Everywhere → Endpoints** |
| 按控制器浏览 Spring MVC / Spring Boot 和 JAX-RS 端点 | 右侧 **REST Services**，双击端点跳到源码，点 **Refresh** 重新扫描 |
| 生成完整 URL、相对 URL、查询字符串、逐行键值和 JSON 请求体 | 在请求方法内或在 **REST Services** 端点上右键，选择对应的 **Copy** 命令 |
| 编辑、发送和保存 HTTP 请求 | 使用 OpenIDEA 的 **Open in HTTP Client**，也可以将 **Copy HTTP Client Request** 生成的请求粘贴到项目中的 `.http` 文件 |
| 生成格式化或压缩的 JSON 示例 | 在 Java 类、record 或 Kotlin 类内执行 **Copy Class as Example JSON** 或 **Copy Class as Compact Example JSON** |
| 格式化 JSON | 执行 **Format JSON Selection or File**。有选区时一次格式化所有选区，否则格式化当前文件 |

复制完整 URL 和 `.http` 请求时，插件默认使用 `http://localhost:8080`。可在插件设置里修改 **Base URL for copied requests**，包括应用的 context path。OpenIDEA 内置 HTTP 客户端生成的请求沿用 IDE 自身的地址解析规则。

## 安装

如果已有 `.oiplugin` 安装包，在 OpenIDEA 中打开 **Settings → Plugins → ⚙ → Install Plugin from Package File…**，直接选择该文件。安装后，打开项目并运行 **Find REST Route** 搜索接口。

## 从源码构建

此目录是源码工程。准备 Rust stable、rustup 和 Git，然后在此目录中执行以下 PowerShell 命令。首次获取 SDK 或安装插件 CLI 时需要访问 GitHub 和 Rust 软件包源。

```powershell
cargo install --locked --git https://github.com/l0ng-ai/openidea --tag v0.1.59 ide-host --bin openidea-plugin
openidea-plugin build
```

命令生成 `dist/plugin.wasm` 并校验插件清单。在 OpenIDEA 中打开 **Settings → Plugins → ⚙ → Install Plugin from Disk…**，选中包含 `plugin.toml` 的工程目录。分发安装包时，把 `plugin.toml`、`settings.json`、`LICENSE` 和 `dist/plugin.wasm` 按原目录层次放入 ZIP，在 **Install Plugin from Package File…** 中选择该 ZIP。安装时会请求项目读取、编辑器读取与编辑、剪贴板写入和项目文件变更通知权限。发送请求由 OpenIDEA 的 HTTP 客户端处理。

## 识别范围

- Spring 支持 `@RequestMapping`、`@GetMapping`、`@PostMapping`、`@PutMapping`、`@DeleteMapping`、`@PatchMapping`，以及类级和方法级路径组合、路径数组、常见查询参数和 `@RequestBody`。
- JAX-RS 支持 `javax.ws.rs` 和 `jakarta.ws.rs` 的 `@Path`、常见 HTTP 方法注解、`@QueryParam` 和 `@DefaultValue`。
- 路由根据源码中的直接注解和字面量识别。注解别名、组合注解、继承的映射、静态常量引用、属性占位符、程序化路由和 JAX-RS 子资源定位器未实现。
- JSON 示例覆盖常见基本类型、集合、枚举、Java 字段和 record 组件，以及带明确类型的 Kotlin 属性。项目内按类型同名文件查找可解析的 DTO，无法解析的类型和循环引用用 `null` 表示。示例没有执行应用自身的序列化器。
- 扫描使用 IDE 的项目文件列表，尊重项目忽略规则，每种语言最多扫描 4,000 个文件，单个源码文件上限为 512 KiB。**REST Services** 会提示扫描达到上限。

## 许可证

Apache License 2.0。见 [LICENSE](LICENSE)。
