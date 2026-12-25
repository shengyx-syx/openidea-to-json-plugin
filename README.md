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
