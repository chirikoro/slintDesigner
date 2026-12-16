//! 生成した `.slint` を本物の Slint で表示するプレビュー用のプロセス。
//!
//! エディタ（Tauri）が子プロセスとして起動し、標準入力に1行1件の JSON を送る:
//! `{"source": "...", "path": "/文書のフォルダ/preview.slint"}`
//! （`path` は画像やフォントの相対パスを解決する基準）
//!
//! 受け取るたびにコンパイルして表示を差し替え、結果を標準出力に1行の JSON で返す:
//! `{"ok": true}` または `{"ok": false, "errors": ["..."]}`
//!
//! Tauri と Slint はどちらも macOS のメインスレッドでイベントループを回す必要があるため、
//! 別のプロセスにしている。標準入力が閉じたら（エディタが終わったら）終了する。

use serde::Deserialize;
use slint_interpreter::{ComponentHandle, ComponentInstance, Compiler, DiagnosticLevel};
use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::PathBuf;

#[derive(Deserialize)]
struct Request {
    source: String,
    path: PathBuf,
}

thread_local! {
    static CURRENT: RefCell<Option<ComponentInstance>> = const { RefCell::new(None) };
}

fn reply(errors: &[String]) {
    let msg = if errors.is_empty() {
        serde_json::json!({ "ok": true })
    } else {
        serde_json::json!({ "ok": false, "errors": errors })
    };
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{msg}");
    let _ = out.flush();
}

fn show(req: Request) -> Result<(), Vec<String>> {
    let compiler = Compiler::default();
    let result = spin_on::spin_on(compiler.build_from_source(req.source, req.path));
    let errors: Vec<String> = result
        .diagnostics()
        .filter(|d| d.level() == DiagnosticLevel::Error)
        .map(|d| d.to_string())
        .collect();
    if !errors.is_empty() {
        return Err(errors);
    }
    let def = result.components().last().ok_or_else(|| vec!["コンポーネントがありません".to_string()])?;
    let instance = def.create().map_err(|e| vec![e.to_string()])?;
    CURRENT.with(|current| {
        let mut current = current.borrow_mut();
        // 新しいウィンドウを、前のウィンドウと同じ位置に出す
        if let Some(old) = current.take() {
            instance.window().set_position(old.window().position());
            let _ = old.hide();
        }
        instance.show().map_err(|e| vec![e.to_string()])?;
        *current = Some(instance);
        Ok(())
    })
}

fn main() -> Result<(), slint::PlatformError> {
    // 別スレッドから invoke_from_event_loop を呼ぶ前に、バックエンドを用意しておく必要がある
    // （用意される前に呼ぶと、エラーになって処理が捨てられる）
    slint::BackendSelector::new().select()?;
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let _ = slint::invoke_from_event_loop(move || {
                let result = serde_json::from_str::<Request>(&line)
                    .map_err(|e| vec![format!("要求を読めません: {e}")])
                    .and_then(show);
                reply(&result.err().unwrap_or_default());
            });
        }
        let _ = slint::quit_event_loop();
    });
    // ウィンドウを閉じても終了せず、次の要求を待つ
    slint::run_event_loop_until_quit()
}
