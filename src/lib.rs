//! OpenIDEA plugin: convert Java / Kotlin `toString()` object strings into JSON.

use std::sync::atomic::{AtomicU32, Ordering};

use openidea_plugin::views::{Body, Button, View, ViewEvent, Viewport, Views};
use openidea_plugin::{host, register_plugin, Error, Invocation, NotificationLevel, Plugin, TextEdit};
use serde_json::{json, Value};

mod parser;

const VIEW: &str = "to-json-window";
const PAGE: &str = include_str!("page.html");
#[cfg(test)]
const DEFAULT_FONT_SCALE: f64 = 14.0 / 12.0;
const MIN_FONT_SCALE: f64 = 11.0 / 12.0;
const MAX_FONT_SCALE: f64 = 24.0 / 12.0;
/// Tool-window font scale in ten-thousandths, shared across view re-renders.
static FONT_SCALE: AtomicU32 = AtomicU32::new(11667);

fn font_scale() -> f64 {
    FONT_SCALE.load(Ordering::Relaxed) as f64 / 10_000.0
}

fn set_font_scale(scale: f64) {
    let clamped = scale.clamp(MIN_FONT_SCALE, MAX_FONT_SCALE);
    FONT_SCALE.store((clamped * 10_000.0).round() as u32, Ordering::Relaxed);
}

fn render_page() -> String {
    PAGE.replace(
        "--k: 1.1667;",
        &format!("--k: {:.4};", font_scale()),
    )
}

#[derive(Default)]
struct ToJson {
    /// Most recent JSON produced by the tool window, used by "Apply to Editor".
    last_json: String,
}

fn options() -> parser::Options {
    parser::Options {
        pretty: host::setting_bool("pretty").unwrap_or(true),
        include_type: host::setting_bool("includeType").unwrap_or(false),
    }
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
        "粘贴 toString 对象字符串（Ctrl/Cmd+Enter 确认）",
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
                        let opts = parser::Options {
                            pretty: v.get("pretty").and_then(Value::as_bool).unwrap_or(true),
                            include_type: v.get("includeType").and_then(Value::as_bool).unwrap_or(false),
                        };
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
                        if let Some(scale) = v.get("scale").and_then(Value::as_f64) {
                            set_font_scale(scale);
                        }
                        Ok(())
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
        assert_eq!(messages.len(), 1);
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
                ViewEvent::Message(r#"{"op":"font","scale":1.5}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_scale() - 1.5).abs() < 0.001);
        let view = plugin
            .render(VIEW, None, &host.invocation())
            .unwrap();
        match view.body {
            Body::Html(html) => assert!(html.contains("--k: 1.5000;")),
            _ => panic!("expected HTML body"),
        }

        // Out-of-range values are clamped to 11px..24px (relative to 12px base).
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","scale":9.0}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_scale() - MAX_FONT_SCALE).abs() < 0.001);
        plugin
            .handle(
                VIEW,
                ViewEvent::Message(r#"{"op":"font","scale":0.1}"#.to_string()),
                &host.invocation(),
            )
            .unwrap();
        assert!((font_scale() - MIN_FONT_SCALE).abs() < 0.001);

        set_font_scale(DEFAULT_FONT_SCALE);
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
