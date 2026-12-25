//! OpenIDEA plugin: convert Java / Kotlin `toString()` object strings into JSON.

use std::sync::Mutex;

use openidea_plugin::views::{Body, Button, View, ViewEvent, Viewport, Views};
use openidea_plugin::{host, register_plugin, Error, Invocation, NotificationLevel, Plugin, TextEdit};
use serde_json::{json, Value};

mod parser;

const VIEW: &str = "to-json-window";
const PAGE: &str = include_str!("page.html");
const MIN_FONT_PX: f64 = 11.0;
const MAX_FONT_PX: f64 = 24.0;
const FONT_STORAGE_KEY: &str = "fontPx";
const THEME_STORAGE_KEY: &str = "theme";
/// Caches the `ignoreFields` setting as a static str for `parser::Options` (Copy).
static IGNORE_FIELDS: Mutex<&'static str> = Mutex::new("");

fn stored_font_px() -> Option<f64> {
    host::storage::get(FONT_STORAGE_KEY)
        .ok()
        .flatten()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|px| px.clamp(MIN_FONT_PX, MAX_FONT_PX))
}

fn font_px() -> f64 {
    // Persisted in the plugin's own storage so A+/A− survive IDE restarts.
    // Falls back to the IDE setting page font size if no stored value exists yet.
    stored_font_px()
        .unwrap_or_else(|| host::setting_number("fontSize").unwrap_or(14.0))
        .clamp(MIN_FONT_PX, MAX_FONT_PX)
}

fn font_scale() -> f64 {
    (font_px() / 12.0).clamp(MIN_FONT_PX / 12.0, MAX_FONT_PX / 12.0)
}

fn set_font_px(px: f64) -> (f64, bool) {
    let clamped = px.clamp(MIN_FONT_PX, MAX_FONT_PX).round();
    let persisted = host::storage::set(FONT_STORAGE_KEY, &clamped.to_string()).is_ok();
    (clamped, persisted)
}

fn stored_theme() -> Option<String> {
    host::storage::get(THEME_STORAGE_KEY).ok().flatten().map(|s| match s.as_str() {
        "light" => "light".to_string(),
        "dark" => "dark".to_string(),
        _ => "auto".to_string(),
    })
}

fn theme() -> String {
    stored_theme().unwrap_or_else(|| match host::setting_string("theme").as_deref() {
        Some("light") => "light".to_string(),
        Some("dark") => "dark".to_string(),
        _ => "auto".to_string(),
    })
}

fn set_theme(name: &str) -> String {
    let normalized = match name {
        "light" => "light",
        "dark" => "dark",
        _ => "auto",
    };
    let _ = host::storage::set(THEME_STORAGE_KEY, normalized);
    normalized.to_string()
}

fn setting_str(key: &str, default: &str) -> String {
    host::setting_string(key).unwrap_or_else(|| default.to_string())
}

fn static_ignore(value: &str) -> &'static str {
    let mut guard = IGNORE_FIELDS.lock().unwrap_or_else(|e| e.into_inner());
    if *guard != value {
        *guard = Box::leak(value.to_string().into_boxed_str());
    }
    *guard
}

fn batch_mode(s: &str) -> parser::BatchMode {
    match s {
        "single" => parser::BatchMode::Single,
        "array" => parser::BatchMode::Array,
        "ndjson" => parser::BatchMode::Ndjson,
        "first" => parser::BatchMode::First,
        _ => parser::BatchMode::Auto,
    }
}

fn output_format(s: &str) -> parser::OutputFormat {
    match s {
        "java-escaped" => parser::OutputFormat::JavaEscaped,
        "yaml" => parser::OutputFormat::Yaml,
        "python" => parser::OutputFormat::Python,
        _ => parser::OutputFormat::Json,
    }
}

fn key_case(s: &str) -> parser::KeyCase {
    match s {
        "snake" => parser::KeyCase::Snake,
        _ => parser::KeyCase::Keep,
    }
}

fn options() -> parser::Options {
    parser::Options {
        pretty: host::setting_bool("pretty").unwrap_or(true),
        include_type: host::setting_bool("includeType").unwrap_or(false),
        batch: batch_mode(&setting_str("batchMode", "auto")),
        format: output_format(&setting_str("outputFormat", "json")),
        key_case: key_case(&setting_str("keyCase", "keep")),
        sort_keys: host::setting_bool("sortKeys").unwrap_or(false),
        infer_numbers: host::setting_bool("inferNumbers").unwrap_or(false),
        mask_sensitive: host::setting_bool("maskSensitive").unwrap_or(false),
        ignore_fields: static_ignore(&setting_str("ignoreFields", "")),
    }
}

fn options_from_message(v: &Value) -> parser::Options {
    let mut o = options();
    if let Some(b) = v.get("pretty").and_then(Value::as_bool) {
        o.pretty = b;
    }
    if let Some(b) = v.get("includeType").and_then(Value::as_bool) {
        o.include_type = b;
    }
    if let Some(s) = v.get("batch").and_then(Value::as_str) {
        o.batch = batch_mode(s);
    }
    if let Some(s) = v.get("format").and_then(Value::as_str) {
        o.format = output_format(s);
    }
    if let Some(s) = v.get("keyCase").and_then(Value::as_str) {
        o.key_case = key_case(s);
    }
    if let Some(b) = v.get("sortKeys").and_then(Value::as_bool) {
        o.sort_keys = b;
    }
    if let Some(b) = v.get("inferNumbers").and_then(Value::as_bool) {
        o.infer_numbers = b;
    }
    if let Some(b) = v.get("maskSensitive").and_then(Value::as_bool) {
        o.mask_sensitive = b;
    }
    if let Some(s) = v.get("ignoreFields").and_then(Value::as_str) {
        o.ignore_fields = static_ignore(s);
    }
    o
}

fn render_page() -> String {
    let init = json!({
        "fontPx": font_px().round() as u32,
        "theme": theme(),
        "pretty": host::setting_bool("pretty").unwrap_or(true),
        "includeType": host::setting_bool("includeType").unwrap_or(false),
        "batch": setting_str("batchMode", "auto"),
        "format": setting_str("outputFormat", "json"),
        "keyCase": setting_str("keyCase", "keep"),
        "sortKeys": host::setting_bool("sortKeys").unwrap_or(false),
        "inferNumbers": host::setting_bool("inferNumbers").unwrap_or(false),
        "maskSensitive": host::setting_bool("maskSensitive").unwrap_or(false),
        "ignoreFields": setting_str("ignoreFields", ""),
    });
    PAGE.replace("/*__INIT__*/", &html_safe_json(&init))
        .replace("--k: 1.1667;", &format!("--k: {:.4};", font_scale()))
        .replace("data-theme=\"auto\"", &format!("data-theme=\"{}\"", theme()))
}

/// Serializes JSON for embedding inside an inline `<script>` element.
/// Project-controlled settings (e.g. `ignoreFields`) may contain `</script>`;
/// JSON string escaping alone does not protect the HTML script boundary.
/// Replacing `<`, `>` and `&` with JSON Unicode escapes keeps the parsed
/// JavaScript value identical while making script breakout impossible.
fn html_safe_json(value: &Value) -> String {
    value
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
}

#[derive(Default)]
struct ToJson {
    /// Most recent JSON produced by the tool window, used by "Apply to Editor".
    last_json: String,
}

/// Picks the first non-empty selection as a pre-fill for the input dialog.
fn selected_text(ctx: &Invocation) -> String {
    ctx.editor()
        .and_then(|editor| {
            let doc = editor.document().ok()?;
            let ranges = editor.selections().ok()?;
            ranges
                .iter()
                .find_map(|r| doc.text_in(*r).filter(|s| !s.trim().is_empty()))
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn all_selected_texts(ctx: &Invocation) -> Vec<String> {
    ctx.editor()
        .and_then(|editor| {
            let doc = editor.document().ok()?;
            let ranges = editor.selections().ok()?;
            let mut texts = Vec::new();
            for r in ranges {
                if let Some(t) = doc.text_in(r).filter(|s| !s.trim().is_empty()) {
                    texts.push(t.to_string());
                }
            }
            Some(texts)
        })
        .unwrap_or_default()
}

/// Replaces all non-empty selections with `json` in one undoable change.
fn replace_selections_with_json(ctx: &Invocation, json: &str) -> Result<(), Error> {
    let editor = ctx
        .editor()
        .ok_or_else(|| Error::Invalid("没有打开的编辑器".to_string()))?;
    let doc = editor.document()?;
    let mut edits = Vec::new();
    for range in editor.selections()? {
        let text = doc.text_in(range).unwrap_or("");
        if text.trim().is_empty() {
            continue;
        }
        edits.push(TextEdit {
            range,
            text: json.to_string(),
        });
    }
    if edits.is_empty() {
        return Err(Error::Invalid("请先选中要转换的 toString 文本".to_string()));
    }
    if let Err(e) = editor.apply_edits(doc.version, &edits) {
        if matches!(e, Error::Denied(_)) {
            return Err(Error::Invalid(
                "未授予 editor.write 权限，可在 设置 › 插件 中开启后重试".to_string(),
            ));
        }
        return Err(e);
    }
    Ok(())
}

/// Ask for a toString string (pre-filled with the current selection),
/// convert it, copy the JSON to the clipboard and show the result.
fn convert_via_dialog(ctx: &Invocation) -> Result<Option<String>, Error> {
    let initial = selected_text(ctx);
    let input = host::input_multiline(
        "粘贴 toString 对象字符串（支持多行日志，Ctrl/Cmd+Enter 确认）",
        Some(&initial),
    )?
    .ok_or(Error::Cancelled)?;
    let json =
        parser::convert(&input, options()).map_err(|e| Error::Invalid(format!("转换失败：{e}")))?;
    let copied = match host::copy_to_clipboard(&json) {
        Ok(()) => true,
        // `clipboard` is optional; converting still works if the user revoked it.
        Err(Error::Denied(_)) => false,
        Err(e) => return Err(e),
    };
    host::notify(
        NotificationLevel::Info,
        "ToString → JSON",
        if copied {
            "转换成功，已复制到剪贴板"
        } else {
            "转换成功（未授予剪贴板权限，结果已显示在输出中）"
        },
    );
    Ok(Some(json))
}

fn notify_copy_result(json: &str) -> Result<(), Error> {
    match host::copy_to_clipboard(json) {
        Ok(()) => {
            host::notify(NotificationLevel::Info, "ToString → JSON", "转换成功，已复制到剪贴板");
            Ok(())
        }
        Err(Error::Denied(_)) => {
            host::notify(
                NotificationLevel::Info,
                "ToString → JSON",
                "未授予 clipboard 权限，可在 设置 › 插件 中开启后重试",
            );
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn post(message: &Value) -> Result<(), Error> {
    host::post_view_message(VIEW, &message.to_string())
}

impl Plugin for ToJson {
    fn run_command(
        &mut self,
        id: &str,
        ctx: &Invocation,
        _arg: Option<&str>,
    ) -> Result<Option<String>, Error> {
        match id {
            "open-window" => {
                host::reveal_view(VIEW)?;
                Ok(None)
            }

            // Replace every non-empty selection with formatted JSON in one undoable change.
            // Without an editor or selection (e.g. launched from Settings), fall back to
            // the input dialog instead of failing with "no editor".
            "convert-selection" => {
                let mut write_denied = false;
                if let Some(editor) = ctx.editor() {
                    let doc = editor.document()?;
                    let opts = options();
                    let mut edits = Vec::new();
                    for range in editor.selections()? {
                        let text = doc.text_in(range).unwrap_or("");
                        if text.trim().is_empty() {
                            continue;
                        }
                        let json = parser::convert(text, opts)
                            .map_err(|e| Error::Invalid(format!("转换失败：{e}")))?;
                        edits.push(TextEdit { range, text: json });
                    }
                    if !edits.is_empty() {
                        match editor.apply_edits(doc.version, &edits) {
                            Ok(_) => return Ok(None),
                            // `editor.write` is optional: degrade to the dialog instead of failing.
                            Err(Error::Denied(_)) => write_denied = true,
                            Err(e) => return Err(e),
                        }
                    }
                }
                if write_denied {
                    host::notify(
                        NotificationLevel::Info,
                        "ToString → JSON",
                        "未授予 editor.write 权限，已改为弹窗显示转换结果",
                    );
                }
                convert_via_dialog(ctx)
            }

            "convert-input" => convert_via_dialog(ctx),

            // Convert selected text(s) and copy to clipboard without modifying the editor.
            "convert-copy" => {
                let texts = all_selected_texts(ctx);
                if texts.is_empty() {
                    return convert_via_dialog(ctx);
                }
                let input = texts.join("\n");
                let json = parser::convert(&input, options())
                    .map_err(|e| Error::Invalid(format!("转换失败：{e}")))?;
                notify_copy_result(&json)?;
                Ok(Some(json))
            }

            _ => Err(Error::NotFound(format!("unknown command {id}"))),
        }
    }
}

impl Views for ToJson {
    fn render(
        &mut self,
        view: &str,
        _viewport: Option<Viewport>,
        _ctx: &Invocation,
    ) -> Result<View, Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        // The page owns its state; never re-render it (that would reload the frame).
        Ok(View::new(Body::Html(render_page()))
            .button(Button::new("use-selection", "读取选区").icon("paste"))
            .button(Button::new("apply-to-editor", "替换选区").icon("check")))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != VIEW {
            return Err(Error::NotFound(view.into()));
        }
        match event {
            ViewEvent::Button(b) if b == "use-selection" => {
                post(&json!({ "op": "text", "text": selected_text(ctx) }))
            }
            ViewEvent::Button(b) if b == "apply-to-editor" => {
                if self.last_json.is_empty() {
                    return Ok(());
                }
                replace_selections_with_json(ctx, &self.last_json)
            }
            ViewEvent::Message(text) => {
                let Ok(v) = serde_json::from_str::<Value>(&text) else {
                    return Ok(());
                };
                match v.get("op").and_then(Value::as_str) {
                    Some("convert") => {
                        let seq = v.get("seq").and_then(Value::as_u64).unwrap_or(0);
                        let input = v.get("text").and_then(Value::as_str).unwrap_or("");
                        let opts = options_from_message(&v);
                        if input.trim().is_empty() {
                            self.last_json.clear();
                            return post(&json!({ "op": "result", "seq": seq, "json": "" }));
                        }
                        match parser::convert(input, opts) {
                            Ok(json) => {
                                self.last_json = json.clone();
                                post(&json!({ "op": "result", "seq": seq, "json": json }))
                            }
                            Err(e) => {
                                self.last_json.clear();
                                post(&json!({ "op": "result", "seq": seq, "error": e }))
                            }
                        }
                    }
                    Some("selection") => {
                        post(&json!({ "op": "text", "text": selected_text(ctx) }))
                    }
                    Some("font") => {
                        let requested = v
                            .get("px")
                            .and_then(Value::as_f64)
                            .or_else(|| v.get("scale").and_then(Value::as_f64).map(|s| s * 12.0));
                        if let Some(px) = requested {
                            let (applied, persisted) = set_font_px(px);
                            post(&json!({ "op": "font", "px": applied as u32, "persisted": persisted }))
                        } else {
                            Ok(())
                        }
                    }
                    Some("theme") => {
                        if let Some(name) = v.get("name").and_then(Value::as_str) {
                            let current = set_theme(name);
                            post(&json!({ "op": "theme", "name": current }))
                        } else {
                            Ok(())
                        }
                    }
                    Some("copy") => {
                        if self.last_json.is_empty() {
                            return Ok(());
                        }
                        match host::copy_to_clipboard(&self.last_json) {
                            Ok(()) => post(&json!({ "op": "copied", "ok": true })),
                            Err(Error::Denied(_)) => post(&json!({
                                "op": "copied",
                                "ok": false,
                                "error": "未授予 clipboard 权限，可在 设置 › 插件 中开启后重试"
                            })),
                            Err(e) => post(&json!({
                                "op": "copied",
                                "ok": false,
                                "error": format!("复制失败：{e}")
                            })),
                        }
                    }
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }
}

register_plugin!(ToJson, views);

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn convert_selection_replaces_only_the_selected_to_string() {
        let host = MockHost::install();
        let text = "log: User{name='Tom', age=3, tags=['a', 'b']} end";
        let start = text.find("User{").unwrap();
        let end = text.find("} end").unwrap() + 1;
        host.open_editor(
            "/project/a.txt",
            "plaintext",
            text,
            &[(0, start as u32, 0, end as u32)],
        );

        ToJson::default()
            .run_command("convert-selection", &host.invocation(), None)
            .unwrap();

        assert_eq!(
            host.editor_text(),
            "log: {\n  \"name\": \"Tom\",\n  \"age\": 3,\n  \"tags\": [\n    \"a\",\n    \"b\"\n  ]\n} end"
        );
    }

    #[test]
    fn convert_selection_without_editor_falls_back_to_dialog() {
        let host = MockHost::install();
        host.answer_next_prompt(Some(&["User{name='Tom', age=3}"]));
        let result = ToJson::default()
            .run_command("convert-selection", &host.invocation(), None)
            .unwrap();
        assert_eq!(result.unwrap(), "{\n  \"name\": \"Tom\",\n  \"age\": 3\n}");
        assert_eq!(host.clipboard().as_deref(), Some("{\n  \"name\": \"Tom\",\n  \"age\": 3\n}"));
    }

    #[test]
    fn convert_selection_without_selection_falls_back_to_dialog() {
        let host = MockHost::install();
        host.open_editor("/project/a.txt", "plaintext", "User{name='Tom'}", &[(0, 0, 0, 0)]);
        host.answer_next_prompt(Some(&["Person(name=Bob, vip=true)"]));
        let result = ToJson::default()
            .run_command("convert-selection", &host.invocation(), None)
            .unwrap();
        assert_eq!(result.unwrap(), "{\n  \"name\": \"Bob\",\n  \"vip\": true\n}");
    }

    #[test]
    fn convert_input_dialog_copies_json() {
        let host = MockHost::install();
        host.answer_next_prompt(Some(&["{a=1, b='two'}"]));
        let result = ToJson::default()
            .run_command("convert-input", &host.invocation(), None)
            .unwrap();
        assert_eq!(result.unwrap(), "{\n  \"a\": 1,\n  \"b\": \"two\"\n}");
    }

    #[test]
    fn convert_copy_command_copies_without_editing() {
        let host = MockHost::install();
        let text = "before User{name='Tom', age=3} after";
        let start = text.find("User{").unwrap();
        let end = text.find("} after").unwrap() + 1;
        host.open_editor(
            "/project/a.txt",
            "plaintext",
            text,
            &[(0, start as u32, 0, end as u32)],
        );
        let result = ToJson::default()
            .run_command("convert-copy", &host.invocation(), None)
            .unwrap();
        assert_eq!(result.unwrap(), "{\n  \"name\": \"Tom\",\n  \"age\": 3\n}");
        assert_eq!(host.editor_text(), text);
        assert_eq!(host.clipboard().as_deref(), Some("{\n  \"name\": \"Tom\",\n  \"age\": 3\n}"));
    }

    #[test]
    fn open_window_reveals_tool_window() {
        let host = MockHost::install();
        ToJson::default()
            .run_command("open-window", &host.invocation(), None)
            .unwrap();
        assert_eq!(host.revealed_views(), vec![VIEW.to_string()]);
    }

    #[test]
    fn window_convert_posts_json_and_apply_replaces_selection() {
        let host = MockHost::install();
        let text = "before User{name='Tom', age=3} after";
        let start = text.find("User{").unwrap();
        let end = text.find("} after").unwrap() + 1;
        host.open_editor(
            "/project/a.txt",
            "plaintext",
            text,
            &[(0, start as u32, 0, end as u32)],
        );

        let mut plugin = ToJson::default();
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(
                    r#"{"op":"convert","seq":5,"text":"User{name='Tom', age=3}","pretty":false,"includeType":false}"#
                        .to_string(),
                ),
                &host.invocation(),
            )
            .unwrap();
        let messages = host.view_messages();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].0, VIEW);
        let reply: Value = serde_json::from_str(&messages[0].1).unwrap();
        assert_eq!(reply["op"], "result");
        assert_eq!(reply["seq"], 5);
        assert_eq!(reply["json"], "{\"name\":\"Tom\",\"age\":3}");

        plugin
            .handle(
                VIEW,
                ViewEvent::Button("apply-to-editor".to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert_eq!(host.editor_text(), "before {\"name\":\"Tom\",\"age\":3} after");
    }

    #[test]
    fn window_use_selection_posts_editor_text() {
        let host = MockHost::install();
        let text = "User{name='Tom'}";
        host.open_editor("/project/a.txt", "plaintext", text, &[(0, 0, 0, text.len() as u32)]);
        ToJson::default()
            .handle(
                VIEW,
                ViewEvent::Button("use-selection".to_string()),
                &host.invocation(),
            )
            .unwrap();
        let messages = host.view_messages();
        let reply: Value = serde_json::from_str(&messages[0].1).unwrap();
        assert_eq!(reply["op"], "text");
        assert_eq!(reply["text"], text);
    }

    #[test]
    fn window_font_scale_is_persisted_and_clamped() {
        let host = MockHost::install();
        let mut plugin = ToJson::default();

        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","px":18}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_px() - 18.0).abs() < 0.001);
        let view = plugin.render(VIEW, None, &host.invocation()).unwrap();
        match view.body {
            Body::Html(html) => assert!(html.contains("--k: 1.5000;")),
            _ => panic!("expected HTML body"),
        }

        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","px":99}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_px() - MAX_FONT_PX).abs() < 0.001);
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","px":1}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_px() - MIN_FONT_PX).abs() < 0.001);

    }

    #[test]
    fn font_and_theme_persist_in_storage_across_restart() {
        let host = MockHost::install();
        host.set_setting("fontSize", "14");
        host.set_setting("theme", "\"auto\"");
        let mut plugin = ToJson::default();
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","px":18}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"theme","name":"dark"}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();

        // A new plugin instance reads the same persisted values (as after an IDE restart).
        assert_eq!(font_px(), 18.0);
        assert_eq!(theme(), "dark");
        let view = ToJson::default().render(VIEW, None, &host.invocation()).unwrap();
        match view.body {
            Body::Html(html) => {
                assert!(html.contains("--k: 1.5000;"));
                assert!(html.contains("\"fontPx\":18"));
                assert!(html.contains("data-theme=\"dark\""));
            }
            _ => panic!("expected HTML body"),
        }
    }

    #[test]
    fn settings_drive_font_theme_and_conversion() {
        let host = MockHost::install();
        host.set_setting("fontSize", "16");
        host.set_setting("theme", "\"dark\"");
        host.set_setting("batchMode", "\"ndjson\"");
        host.set_setting("maskSensitive", "true");
        assert_eq!(font_px(), 16.0);
        assert_eq!(theme(), "dark");
        let view = ToJson::default().render(VIEW, None, &host.invocation()).unwrap();
        match view.body {
            Body::Html(html) => {
                assert!(html.contains("\"fontPx\":16"));
                assert!(html.contains("data-theme=\"dark\""));
                assert!(html.contains("\"batch\":\"ndjson\""));
            }
            _ => panic!("expected HTML body"),
        }
        let text = "User{name='Tom', token='abc'}\nUser{name='Jerry', token='xyz'}";
        host.open_editor(
            "/project/log.txt",
            "plaintext",
            text,
            &[(0, 0, 0, 999), (1, 0, 1, 999)],
        );
        let result = ToJson::default()
            .run_command("convert-copy", &host.invocation(), None)
            .unwrap();
        assert_eq!(
            result.unwrap(),
            "{\"name\":\"Tom\",\"token\":\"******\"}\n{\"name\":\"Jerry\",\"token\":\"******\"}"
        );
    }

    #[test]
    fn init_json_escapes_html_script_boundaries() {
        let host = MockHost::install();
        let evil = "</script><script>alert('x')</script>&";
        host.set_setting("ignoreFields", &serde_json::to_string(evil).unwrap());
        let view = ToJson::default().render(VIEW, None, &host.invocation()).unwrap();
        match view.body {
            Body::Html(html) => {
                let init_line = html.lines().find(|l| l.contains("const INIT =")).unwrap();
                assert!(!init_line.contains('<'), "raw '<' in inline script INIT");
                assert!(!init_line.contains('>'), "raw '>' in inline script INIT");
                assert!(!init_line.contains('&'), "raw '&' in inline script INIT");
                assert!(init_line.contains("\\u003c/script\\u003e"));
                let json_str = init_line
                    .split_once("const INIT = ")
                    .unwrap()
                    .1
                    .trim_end_matches(';');
                let parsed: Value = serde_json::from_str(json_str).unwrap();
                assert_eq!(parsed["ignoreFields"], evil);
            }
            _ => panic!("expected HTML body"),
        }
    }

    fn convert_in_window(plugin: &mut ToJson, host: &MockHost) {
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(
                    r#"{"op":"convert","seq":1,"text":"User{name='Tom', age=3}","pretty":false,"includeType":false}"#
                        .to_string(),
                ),
                &host.invocation(),
            )
            .unwrap();
    }

    #[test]
    fn window_copy_uses_host_clipboard() {
        let host = MockHost::install();
        let mut plugin = ToJson::default();
        convert_in_window(&mut plugin, &host);

        plugin
            .handle(VIEW, ViewEvent::Message(r#"{"op":"copy"}"#.to_string()), &host.invocation())
            .unwrap();

        assert_eq!(host.clipboard().as_deref(), Some("{\"name\":\"Tom\",\"age\":3}"));
        let messages = host.view_messages();
        let reply: Value = serde_json::from_str(&messages.last().unwrap().1).unwrap();
        assert_eq!(reply["op"], "copied");
        assert_eq!(reply["ok"], true);
    }

    #[test]
    fn window_copy_without_clipboard_permission_reports_hint() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        let mut plugin = ToJson::default();
        convert_in_window(&mut plugin, &host);

        plugin
            .handle(VIEW, ViewEvent::Message(r#"{"op":"copy"}"#.to_string()), &host.invocation())
            .unwrap();

        let messages = host.view_messages();
        let reply: Value = serde_json::from_str(&messages.last().unwrap().1).unwrap();
        assert_eq!(reply["op"], "copied");
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].as_str().unwrap().contains("clipboard"));
    }
}
