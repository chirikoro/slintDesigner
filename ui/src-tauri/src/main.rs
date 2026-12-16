//! slintDesigner のアプリ本体。
//!
//! 画面（ui/src）とエディタの中核（WASM）はウィンドウの中で動く。ここが受け持つのは、
//! 画面からはできないことだけ: ファイルの保存・読み込み、`.slint` の書き出し、
//! 本物の Slint でのプレビュー（別プロセスの sd-preview）。

use sd_core::{Document, SlintOptions};
use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// 文書で使うフォント。書き出し先とプレビューにも同じファイルを置く。
const FONTS: &[(&str, &[u8])] = &[
    ("NotoSansJP-Regular.ttf", include_bytes!("../../../fonts/NotoSansJP-Regular.ttf")),
    ("NotoSansJP-Bold.ttf", include_bytes!("../../../fonts/NotoSansJP-Bold.ttf")),
];
const FONT_LICENSE: (&str, &[u8]) = ("OFL.txt", include_bytes!("../../../fonts/OFL.txt"));

type Result<T> = std::result::Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
struct Opened {
    path: String,
    json: String,
}

fn parse(json: &str) -> Result<Document> {
    sd_core::from_json(json).map_err(|e| format!("文書を読めません: {e}"))
}

fn issues_text(issues: Vec<sd_core::Issue>) -> String {
    issues.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n")
}

#[tauri::command]
async fn open_document(app: AppHandle) -> Result<Option<Opened>> {
    let Some(file) = app.dialog().file().add_filter("slintDesigner の文書", &["json"]).blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(err)?;
    let json = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&json)?; // 読めない文書は開かない
    Ok(Some(Opened { path: path.display().to_string(), json }))
}

#[tauri::command]
async fn save_document(app: AppHandle, json: String, path: Option<String>) -> Result<Option<String>> {
    let path = match path {
        Some(p) => PathBuf::from(p),
        None => {
            let Some(file) = app
                .dialog()
                .file()
                .add_filter("slintDesigner の文書", &["json"])
                .set_file_name("design.json")
                .blocking_save_file()
            else {
                return Ok(None);
            };
            file.into_path().map_err(err)?
        }
    };
    std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Some(path.display().to_string()))
}

/// `from` のフォルダから `to` のフォルダへの相対パス（末尾に / を付ける。同じなら空）。
fn relative_dir(from: &Path, to: &Path) -> String {
    let from: Vec<Component> = from.components().collect();
    let to: Vec<Component> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".into(); from.len() - common];
    parts.extend(to[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    parts.iter().map(|p| format!("{p}/")).collect()
}

fn has_images(n: &sd_core::Node) -> bool {
    matches!(n.kind, sd_core::NodeKind::Image(_)) || n.children().iter().any(has_images)
}

fn write_fonts(dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut paths = Vec::new();
    for (name, data) in FONTS.iter().chain([&FONT_LICENSE]) {
        let p = dir.join(name);
        if std::fs::read(&p).ok().as_deref() != Some(*data) {
            std::fs::write(&p, data).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        if name.ends_with(".ttf") {
            paths.push(p);
        }
    }
    Ok(paths)
}

/// `.slint` を書き出す。フォントは書き出し先の fonts/ に置き、画像は文書からの相対パスで参照する。
#[tauri::command]
async fn export_slint(app: AppHandle, json: String, doc_path: Option<String>) -> Result<Option<String>> {
    let doc = parse(&json)?;
    let doc_dir = doc_path.as_deref().map(|p| Path::new(p).parent().unwrap_or(Path::new("/")).to_path_buf());
    if doc_dir.is_none() && has_images(&doc.root) {
        return Err(
            "画像を含む文書は、先に保存してから書き出してください（画像の場所を文書の場所から決めるため）"
                .into(),
        );
    }
    // 先に検証して、書き出せないなら保存先を尋ねない
    sd_core::to_slint(&doc, &SlintOptions::default()).map_err(issues_text)?;

    let mut dialog =
        app.dialog().file().add_filter("Slint", &["slint"]).set_file_name(format!("{}.slint", doc.name));
    if let Some(dir) = &doc_dir {
        dialog = dialog.set_directory(dir);
    }
    let Some(file) = dialog.blocking_save_file() else { return Ok(None) };
    let out = file.into_path().map_err(err)?;
    let out_dir = out.parent().ok_or("書き出し先のフォルダがありません")?;

    write_fonts(&out_dir.join("fonts"))?;
    let opts = SlintOptions {
        asset_prefix: doc_dir.as_deref().map(|d| relative_dir(out_dir, d)).unwrap_or_default(),
        font_imports: FONTS.iter().map(|(name, _)| format!("fonts/{name}")).collect(),
        probe: false,
        preview_window: false,
    };
    let source = sd_core::to_slint(&doc, &opts).map_err(issues_text)?;
    std::fs::write(&out, source).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Some(out.display().to_string()))
}

/// 画像を選ぶ。文書のフォルダの外にあれば、文書のフォルダの images/ に写す。文書からの相対パスを返す。
#[tauri::command]
async fn pick_image(app: AppHandle, doc_path: String) -> Result<Option<String>> {
    let Some(file) =
        app.dialog().file().add_filter("画像", &["png", "jpg", "jpeg", "svg"]).blocking_pick_file()
    else {
        return Ok(None);
    };
    let src = file.into_path().map_err(err)?;
    let doc_dir = Path::new(&doc_path).parent().ok_or("文書のフォルダがありません")?;
    if let Ok(rel) = src.strip_prefix(doc_dir) {
        return Ok(Some(rel.to_string_lossy().replace('\\', "/")));
    }
    let images = doc_dir.join("images");
    std::fs::create_dir_all(&images).map_err(|e| format!("{}: {e}", images.display()))?;
    let name = src.file_name().ok_or("ファイル名がありません")?.to_string_lossy().into_owned();
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
    let mut dest = images.join(&name);
    for n in 2.. {
        if !dest.exists() || std::fs::read(&dest).ok() == std::fs::read(&src).ok() {
            break;
        }
        dest = images.join(format!("{stem}-{n}.{ext}"));
    }
    std::fs::copy(&src, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    Ok(Some(format!("images/{}", dest.file_name().unwrap().to_string_lossy())))
}

/// プレビュー用のプロセス（sd-preview）とのつながり。
struct Preview {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Preview {
    fn spawn() -> Result<Self> {
        let exe = std::env::current_exe().map_err(err)?.with_file_name("sd-preview");
        if !exe.exists() {
            return Err(format!(
                "プレビュー用のプログラムがありません: {}\ncargo build -p sd-preview を実行してください",
                exe.display()
            ));
        }
        let mut child = Command::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        let stdin = child.stdin.take().expect("piped");
        let stdout = BufReader::new(child.stdout.take().expect("piped"));
        Ok(Self { child, stdin, stdout })
    }

    fn request(&mut self, source: &str, path: &Path) -> Result<Vec<String>> {
        let line = serde_json::json!({ "source": source, "path": path });
        writeln!(self.stdin, "{line}").and_then(|_| self.stdin.flush()).map_err(err)?;
        let mut reply = String::new();
        if self.stdout.read_line(&mut reply).map_err(err)? == 0 {
            return Err("プレビュー用のプログラムが終了しました".into());
        }
        let reply: serde_json::Value = serde_json::from_str(&reply).map_err(err)?;
        Ok(reply["errors"]
            .as_array()
            .map(|a| a.iter().filter_map(|e| e.as_str().map(String::from)).collect())
            .unwrap_or_default())
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 本物の Slint で表示する。問題があれば、その一覧を返す。
#[tauri::command]
async fn preview(
    app: AppHandle,
    state: State<'_, Mutex<Option<Preview>>>,
    json: String,
    doc_path: Option<String>,
) -> Result<Vec<String>> {
    let doc = parse(&json)?;
    let font_dir = app.path().app_cache_dir().map_err(err)?.join("fonts");
    let fonts = write_fonts(&font_dir)?;
    let opts = SlintOptions {
        asset_prefix: String::new(),
        font_imports: fonts.iter().map(|p| p.display().to_string()).collect(),
        probe: false,
        preview_window: true,
    };
    let source = match sd_core::to_slint(&doc, &opts) {
        Ok(s) => s,
        Err(issues) => return Ok(issues.iter().map(|i| i.to_string()).collect()),
    };
    // 画像の相対パスは、この（実在しない）ファイルの場所を基準に解決される
    let base = match &doc_path {
        Some(p) => Path::new(p).with_file_name(".slintdesigner-preview.slint"),
        None => font_dir.with_file_name("preview.slint"),
    };

    let mut guard = state.lock().map_err(err)?;
    let alive = guard.as_mut().is_some_and(|p| matches!(p.child.try_wait(), Ok(None)));
    if !alive {
        *guard = Some(Preview::spawn()?);
    }
    let result = guard.as_mut().expect("起動済み").request(&source, &base);
    if result.is_err() {
        *guard = None; // 次回は起動し直す
    }
    result
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(None::<Preview>))
        .invoke_handler(tauri::generate_handler![
            open_document,
            save_document,
            export_slint,
            pick_image,
            preview
        ])
        .run(tauri::generate_context!())
        .expect("アプリを起動できませんでした");
}

#[cfg(test)]
mod tests {
    use super::relative_dir;
    use std::path::Path;

    #[test]
    fn relative_dirs() {
        assert_eq!(relative_dir(Path::new("/a/b"), Path::new("/a/b")), "");
        assert_eq!(relative_dir(Path::new("/a/b/out"), Path::new("/a/b")), "../");
        assert_eq!(relative_dir(Path::new("/a/x"), Path::new("/a/b/c")), "../b/c/");
    }
}
