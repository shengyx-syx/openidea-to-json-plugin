# ToString to JSON

Convert Java / Kotlin `toString()` object strings into formatted JSON inside [OpenIDEA](https://github.com/l0ng-ai/openidea).

把 Java / Kotlin 对象 `toString()` 输出的字符串实时转换为格式化 JSON，支持右侧工具窗口、编辑器选区原地替换以及粘贴弹窗。

## Features

- **Tool window** (`ToString to JSON` in the right tool window bar): paste on the left, see syntax-highlighted JSON on the right in real time; font size is adjustable from 11px to 24px (`A−` / `A+`, `Ctrl/Cmd + wheel`, `Ctrl/Cmd + =/-/0`).
- **Convert Selection** (`Ctrl+Alt+J` / `Meta+Alt+J`, also in the editor context menu): replaces every non-empty selection with JSON in one undoable step. Falls back to an input dialog when there is no editor or selection.
- **Paste and Convert**: opens a multiline input dialog (pre-filled with the current selection), converts and copies the result to the clipboard.
- **Options**: pretty-print (2-space indent) and include class name (`"_type"`), shared between the commands and the tool window.

## Supported formats

| Style | Example |
|---|---|
| Java `toString()` | `User{id=1, name='Alice', tags=['vip','new'], address=Address{city='Beijing'}}` |
| Lombok `@ToString` / Kotlin / record | `Person(name=Alice, age=28)` |
| Apache Commons `ToStringBuilder` | `Person@1a2b3c[name=Alice, age=30, tags={vip, beta}, address=Address@4d5e6f[city=Beijing]]` (also `Person[...]`, `[k=v]`, multi-line) |
| Map & JSON | `{a=1, b='two'}` / `{"a": 1, "b": "two"}` |
| List / array | `[Item{id=1}, 'two', 3, true, null]` |
| Primitives & escapes | `null`, `true`, `false`, negative/scientific numbers, `\n`, `\"`, `\\`, `\u4e2d` |
| Log line prefix | `2026-12-23 INFO User{name='Tom'}` |

Conversion is performed by a self-contained recursive-descent parser written in Rust (`src/parser.rs`), with no runtime dependencies beyond `serde_json`. The HTML tool window calls the same Rust parser via the plugin view message bridge.

## Capabilities

| Capability | Level | Why |
|---|---|---|
| `editor.read` | required | Read the current selection for the "Convert Selection" command and the tool window's "Use Selection" button. |
| `editor.write` | optional | Replace the selected `toString()` text with JSON in place. |
| `clipboard` | optional | Copy converted JSON from the "Paste and Convert" command and the tool window's "Copy JSON" button. |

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
