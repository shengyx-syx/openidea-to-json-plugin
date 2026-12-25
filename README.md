# ToString to JSON

Convert Java / Kotlin `toString()` object strings (and multi-line logs containing them) into JSON inside [OpenIDEA](https://github.com/l0ng-ai/openidea).

把 Java / Kotlin 对象 `toString()` 输出的字符串、以及包含多个对象的整段日志实时转换为 JSON，支持右侧工具窗口、编辑器选区原地替换、一键转换并复制与粘贴弹窗。

## Features

- **Tool window** (`ToString to JSON` in the right tool window bar): paste on the left, see syntax-highlighted JSON on the right in real time; switch between a line-numbered **text view** (with search highlight) and a collapsible **JSON tree view**; toggle horizontal / vertical layout; recall the last 20 conversions from **History**; font size adjustable from 11px to 24px (`A−` / `A+`, `Ctrl/Cmd + wheel`, `Ctrl/Cmd + =/-/0`).
- **Batch log conversion**: paste multiple log lines and get a JSON array (`auto` / `array`), NDJSON (`ndjson`), or just the first object (`first`).
- **Convert and Copy** (`Ctrl+Shift+J` / `Meta+Shift+J`, also in the editor context menu): converts the selection without modifying the editor and copies the result to the clipboard.
- **Convert Selection** (`Ctrl+Alt+J` / `Meta+Alt+J`, also in the editor context menu): replaces every non-empty selection with JSON in one undoable step. Falls back to an input dialog when there is no editor or selection.
- **Paste and Convert**: opens a multiline input dialog (pre-filled with the current selection), converts and copies the result to the clipboard.
- **Settings & themes**: font size (`fontSize`), theme (`auto` / `light` / `dark`), batch mode, output format, field normalization and ignore list are persisted in `Settings › Plugins › ToString to JSON`.

## 功能总览（中文）

- **独立工具窗口**：右侧常驻，左侧粘贴、右侧实时高亮显示 JSON；可在「带行号与搜索高亮的文本视图」和「可折叠 JSON 树视图」间切换，支持左右/上下布局切换、最近 20 条转换历史、字号 11–24px 调节（`A−` / `A+`、`Ctrl/Cmd + 滚轮`、`Ctrl/Cmd + =/-/0`）。
- **批量日志转换**：一次粘贴多行日志，自动提取其中所有对象，按 `auto` / `array` / `ndjson` / `first` / `single` 输出。
- **一键转换并复制**（`Ctrl+Shift+J` / `Meta+Shift+J`，右键菜单）：不修改编辑器内容，直接把转换结果复制到剪贴板。
- **选区转换替换**（`Ctrl+Alt+J` / `Meta+Alt+J`，右键菜单）：把所有非空选区一次转成 JSON，可一次撤销；无编辑器或无选区时自动弹出多行输入框。
- **粘贴转换**：弹窗粘贴或编辑文本后转换并复制，适合从日志、聊天窗口临时粘贴。
- **支持的对象格式**：Java `toString()`、Lombok `@ToString` / Kotlin / record、Apache Commons `ToStringBuilder`、Map / List、标准 JSON、Python dict、JS 对象字面量、`Optional`、Java 数组类型、带日志前缀的多行文本，以及常见转义字符。
- **输出与字段处理**：JSON / Java 转义字符串 / YAML / Python；缩进美化、保留类名 `_type`、字段排序、驼峰转下划线、字符串数字推断、敏感字段（`password`/`token`/`phone` 等）脱敏、自定义忽略字段。
- **设置与权限持久化**：窗口内 `A−` / `A+` 调节的字号与主题通过插件私有存储持久保存，重启 IDE 依然生效；全部解析选项在「设置 › 插件 › ToString to JSON」持久保存。必需权限为 `editor.read` 与 `storage`（仅存字号/主题两个键值），`editor.write` 与 `clipboard` 由用户自行选择授予或撤销。
- **错误定位**：解析失败时提示出错的字符位置，便于排查异常日志。

## 更新日志 / Changelog

### 1.1.0
- **中文**：新增批量日志转换；新增「一键转换并复制」命令与快捷键；字号与主题等设置持久化；扩展解析能力（Python/JS 字面量、`Optional`、Java 数组类型、错误位置提示）；新增多种输出格式与字段规范化（排序、下划线、数字推断、脱敏、忽略字段）；工具窗口新增 JSON 树形视图、行号、搜索高亮、布局切换与 20 条历史。
- **English**: Added batch log conversion; added the Convert and Copy command with shortcut; persisted font size, theme and parser settings; expanded parser (Python/JS literals, `Optional`, Java array types, error positions); added output formats and field normalization (sorting, snake_case, number inference, masking, ignore list); added a collapsible JSON tree, line numbers, search highlight, layout toggle and 20-entry history to the tool window.

### 1.0.1
- **中文**：将插件市场简介改为中文，功能无变化。
- **English**: Chinese marketplace description; no functional changes.

### 1.0.0
- **中文**：首发版本，支持 Java / Kotlin / Lombok / Apache Commons / Map / List 的 `toString()` 转 JSON，提供右侧工具窗口、选区替换、可调字号与示例。
- **English**: Initial release: Java / Kotlin / Lombok / Apache Commons / Map / List `toString()` to JSON, right tool window, selection replacement, adjustable font size and examples.

## Supported formats

| Style | Example |
|---|---|
| Java `toString()` | `User{id=1, name='Alice', tags=['vip','new'], address=Address{city='Beijing'}}` |
| Lombok `@ToString` / Kotlin / record | `Person(name=Alice, age=28)` |
| Apache Commons `ToStringBuilder` | `Person@1a2b3c[name=Alice, age=30, tags={vip, beta}, address=Address@4d5e6f[city=Beijing]]` (also `Person[...]`, `[k=v]`, multi-line) |
| Map & JSON | `{a=1, b='two'}` / `{"a": 1, "b": "two"}` |
| Python dict / JS object literal | `{'name': 'Alice', 'age': None, 'ok': True}` / `{name: 'Tom', vip: false}` |
| List / array / Java array type | `[Item{id=1}, 'two', 3, true, null]` / `String[]{'x','y'}` |
| `java.util.Optional` | `Optional.empty`, `Optional[Alice]`, `Optional.of(42)` |
| Primitives & escapes | `null`, `None`, `true`, `false`, negative/scientific numbers, `\n`, `\"`, `\\`, `\u4e2d` |
| Log line prefix & batch logs | `2026-12-23 INFO User{name='Tom'}` (multiple lines supported) |

Conversion is performed by a self-contained recursive-descent parser written in Rust (`src/parser.rs`), with no runtime dependencies beyond `serde_json`. The HTML tool window calls the same Rust parser via the plugin view message bridge. Parse errors include the character position where parsing failed.

## Settings

| Key | Type | Default | Description |
|---|---|---|---|
| `pretty` | boolean | `true` | 2-space indentation; disable for compact output. |
| `includeType` | boolean | `false` | Add `"_type"` containing the class name (without identity hash). |
| `fontSize` | integer | `14` | Tool-window font size in px (11–24). Window `A−`/`A+` changes apply to the current session. |
| `theme` | string | `auto` | `auto` (follow IDE), `light`, or `dark`. |
| `batchMode` | string | `auto` | `single`, `auto`, `array`, `ndjson`, `first`. |
| `outputFormat` | string | `json` | `json`, `java-escaped` (string literal for Java/Kotlin source), `yaml`, `python`. |
| `keyCase` | string | `keep` | `keep` or `snake` (camelCase → snake_case). |
| `sortKeys` | boolean | `false` | Sort object keys alphabetically (`_type` first). |
| `inferNumbers` | boolean | `false` | Convert quoted numeric strings such as `"age": "3"` into numbers. |
| `maskSensitive` | boolean | `false` | Replace values of password/token/secret/phone-like fields with `******`. |
| `ignoreFields` | string | `""` | Comma-separated field names to drop (case-insensitive). |

## Capabilities

| Capability | Level | Why |
|---|---|---|
| `editor.read` | required | Read the current selection for the conversion commands and the tool window's "Use Selection" button. |
| `storage` | required | The plugin's own key-value store; persists the tool window's font size and theme across IDE restarts. |
| `editor.write` | optional | Replace the selected `toString()` text with JSON in place. |
| `clipboard` | optional | Copy converted JSON from the "Convert and Copy" / "Paste and Convert" commands and the tool window's "Copy JSON" button. |

No `network:`, `process:`, or filesystem capabilities are requested. If an optional capability is revoked, the plugin degrades gracefully (shows the result in a dialog / status bar with a hint) instead of failing.

## Build from source

Requires Rust with the `wasm32-wasip2` target and `openidea-plugin` (from an OpenIDEA release, or `cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin`).

```sh
cargo test
openidea-plugin build
```

`openidea-plugin build` compiles `dist/plugin.wasm` and runs `openidea-plugin check`. To create a signed, publishable package:

```sh
openidea-plugin pack . --key <publisher>.key --publisher <publisher>
```

## License

MIT — see [LICENSE](LICENSE). Third-party notices are in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
