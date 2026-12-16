//! 検証用デザイン（JSON）から `.slint` を生成し、本物の Slint で確かめる。
//!
//! 使い方:
//!   sd-slint check   <デザイン.json>...   生成してコンパイルし、エラーと警告を表示する
//!   sd-slint show    <デザイン.json>      生成してウィンドウに表示する
//!   sd-slint compare <デザイン.json>...   Web 側の描画と本物の Slint の描画を比べる
//!   sd-slint bench   [poc フォルダ]       500要素でのドラッグの速さを測る（既定: poc）
//!
//! compare と bench は `--browser webkit` で WebKit（Tauri の macOS 版と同じエンジン）を使う。既定は Chrome。
//!
//! 生成したファイルは、デザインのフォルダと同じ階層の `out/` に書き出す。

mod bench;
mod browser;
mod compare;
mod server;

use slint_interpreter::{Compiler, ComponentHandle, DiagnosticLevel};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // --browser chrome|webkit（compare と bench で使う。既定は chrome）
    let mut browser = browser::Browser::Chrome;
    if let Some(i) = args.iter().position(|a| a == "--browser") {
        let name = args.get(i + 1).cloned().unwrap_or_default();
        let Some(b) = browser::Browser::parse(&name) else {
            eprintln!("--browser には chrome か webkit を指定してください");
            return ExitCode::FAILURE;
        };
        browser = b;
        args.drain(i..=i + 1);
    }
    let paths = |files: &[String]| files.iter().map(PathBuf::from).collect::<Vec<_>>();
    match args.split_first() {
        Some((cmd, files)) if cmd == "check" && !files.is_empty() => {
            let mut ok = true;
            for f in files {
                ok &= check(Path::new(f)).is_ok();
            }
            if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Some((cmd, [file])) if cmd == "show" => match show(Path::new(file)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        Some((cmd, files)) if cmd == "compare" && !files.is_empty() => {
            match compare::run(&paths(files), browser) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        Some((cmd, rest)) if cmd == "bench" && rest.len() <= 1 => {
            let dir = rest.first().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("poc"));
            match bench::run(&dir, browser) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => {
            eprintln!(
                "使い方: sd-slint check <デザイン.json>... | show <デザイン.json> | compare <デザイン.json>... | bench [poc]"
            );
            ExitCode::FAILURE
        }
    }
}

pub struct Generated {
    pub doc: sd_core::Document,
    /// 書き出した `.slint` のパス
    pub out: PathBuf,
    pub out_dir: PathBuf,
    pub source: String,
    /// 元のデザインの JSON
    pub json: String,
    /// デザインのファイル名（拡張子なし）
    pub stem: String,
    /// 生成に使った設定
    pub opts: sd_core::SlintOptions,
}

/// デザインを読み込み、`.slint` を生成して書き出す。
pub fn generate(design: &Path, probe: bool) -> Result<Generated, String> {
    let json =
        std::fs::read_to_string(design).map_err(|e| format!("{}: 読み込めません: {e}", design.display()))?;
    let doc = sd_core::from_json(&json).map_err(|e| format!("{}: {e}", design.display()))?;

    let design_dir = design.parent().unwrap_or(Path::new("."));
    let dir_name = design_dir
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let out_dir = design_dir.join("..").join("out");

    // リポジトリ直下の fonts/ にあるフォントを読み込む（デザインは poc/fixtures/、生成先は poc/out/）
    let mut font_imports: Vec<String> = std::fs::read_dir(design_dir.join("../../fonts"))
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".ttf") || n.ends_with(".otf"))
        .map(|n| format!("../../fonts/{n}"))
        .collect();
    font_imports.sort();

    // out/ から見たデザインのフォルダ。画像パスはデザインからの相対なので、これを前に付ける。
    let opts = sd_core::SlintOptions {
        asset_prefix: format!("../{dir_name}/"),
        font_imports,
        probe,
        preview_window: true,
        embed_design: false,
    };
    let source = sd_core::to_slint(&doc, &opts).map_err(|issues| {
        let list: Vec<String> = issues.iter().map(|i| format!("  - {i}")).collect();
        format!("{}: 検証エラー\n{}", design.display(), list.join("\n"))
    })?;

    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let stem = design.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let out = out_dir.join(format!("{stem}.slint"));
    std::fs::write(&out, &source).map_err(|e| e.to_string())?;
    Ok(Generated { doc, out, out_dir, source, json, stem, opts })
}

/// エディションはエンジニア側のビルド設定で決まり、`.slint` には書けない。
/// そのため生成コードは、未設定でも最新でも同じように動く必要がある。
const EDITIONS: [Option<(u32, u32)>; 2] = [None, Some((1, 19))];

fn edition_label(edition: Option<(u32, u32)>) -> String {
    match edition {
        Some((major, minor)) => format!("エディション {major}.{minor}"),
        None => "エディション未設定".into(),
    }
}

/// 「エディション未設定」の注意は、未設定で試すこと自体が目的なので数えない。
fn is_edition_notice(message: &str) -> bool {
    message.starts_with("No edition is set")
}

pub fn compile(
    path: &Path,
    source: String,
    edition: Option<(u32, u32)>,
) -> slint_interpreter::CompilationResult {
    let mut compiler = Compiler::default();
    if let Some(e) = edition {
        compiler.set_edition(e);
    }
    spin_on::spin_on(compiler.build_from_source(source, path.to_path_buf()))
}

/// コンパイルエラーを文字列にまとめる。
pub fn error_text(result: &slint_interpreter::CompilationResult) -> String {
    result
        .diagnostics()
        .filter(|d| d.level() == DiagnosticLevel::Error)
        .map(|d| {
            let (line, col) = d.line_column();
            format!("{line}:{col} {}", d.message())
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn check(design: &Path) -> Result<(), ()> {
    let g = generate(design, false).map_err(|e| eprintln!("NG  {e}"))?;
    // エンジニアが使う形: アプリ本体と同じ設定で書き出したファイル（Window を含まず、デザインを同梱する）を、
    // アプリの Window から import する。
    let export_opts =
        sd_core::SlintOptions { probe: false, preview_window: false, embed_design: true, ..g.opts.clone() };
    let export_source = sd_core::to_slint(&g.doc, &export_opts).map_err(|_| ())?;
    // 書き出したファイルを開き直せること: 同梱したデザインを取り出し、同じ場所へ書き出すと同じ内容になる
    let reopened = sd_core::from_slint(&export_source).map_err(|e| e.to_string()).and_then(|i| {
        let again = sd_core::SlintOptions { asset_prefix: String::new(), ..export_opts.clone() };
        match sd_core::to_slint(&i.doc, &again) {
            Ok(s) if s == export_source && !i.edited => Ok(()),
            Ok(_) => Err("開き直すと内容が変わります".into()),
            Err(issues) => Err(format!("{issues:?}")),
        }
    });
    match reopened {
        Ok(()) => println!("OK  {}（開き直し）", design.display()),
        Err(e) => {
            println!("NG  {}（開き直し）: {e}", design.display());
            return Err(());
        }
    }
    let export_path = g.out_dir.join(format!("{}.export.slint", g.stem));
    let app_path = g.out_dir.join(format!("{}.app.slint", g.stem));
    // アプリ側から、公開したすべての接点を使う（エンジニアが書くコードと同じ形）
    let (mut decls, mut uses) = (String::new(), String::new());
    for a in sd_core::api(&g.doc) {
        let n = &a.name;
        match a.kind {
            sd_core::ApiKind::Callback => {
                decls += &format!("    callback {n}();\n");
                uses += &format!("        {n} => {{ root.{n}(); }}\n");
            }
            sd_core::ApiKind::In => {
                decls += &format!("    in property <{}> {n};\n", a.ty);
                uses += &format!("        {n}: root.{n};\n");
            }
            sd_core::ApiKind::InOut => {
                decls += &format!("    in-out property <{}> {n};\n", a.ty);
                uses += &format!("        {n} <=> root.{n};\n");
            }
        }
    }
    // 共有スタイルも、アプリ側から読めること
    let mut imports = g.doc.name.clone();
    if !g.doc.styles.is_empty() {
        let global = sd_core::slint::styles_global(&g.doc.name);
        for (i, s) in g.doc.styles.colors.iter().enumerate() {
            decls += &format!("    out property <brush> style-color-{i}: {global}.{};\n", s.name);
        }
        for (i, s) in g.doc.styles.texts.iter().enumerate() {
            decls += &format!("    out property <length> style-text-{i}: {global}.{}.font-size;\n", s.name);
        }
        imports += &format!(", {global}");
    }
    let app_source = format!(
        "import {{ {imports} }} from \"{file}\";\nexport component App inherits Window {{\n{decls}    {name} {{\n{uses}    }}\n}}\n",
        name = g.doc.name,
        file = export_path.file_name().unwrap().to_string_lossy()
    );
    for (path, source) in [(&export_path, &export_source), (&app_path, &app_source)] {
        if let Err(e) = std::fs::write(path, source) {
            eprintln!("NG  {}: {e}", path.display());
            return Err(());
        }
    }
    let mut ok = true;
    let forms = [("単体表示", &g.out, &g.source), ("アプリに組み込み", &app_path, &app_source)];
    for (form, path, source) in forms {
        for edition in EDITIONS {
            let result = compile(path, source.clone(), edition);
            let mut errors = 0;
            let mut warnings = 0;
            let mut lines = Vec::new();
            for d in result.diagnostics().filter(|d| !is_edition_notice(d.message())) {
                let label = match d.level() {
                    DiagnosticLevel::Error => {
                        errors += 1;
                        "エラー"
                    }
                    _ => {
                        warnings += 1;
                        "警告"
                    }
                };
                let (line, col) = d.line_column();
                lines.push(format!("    {label} {line}:{col} {}", d.message()));
            }
            let status = if result.has_errors() { "NG" } else { "OK" };
            println!(
                "{status}  {}（{form}、{}）-> {}（エラー {errors}、警告 {warnings}）",
                design.display(),
                edition_label(edition),
                path.display()
            );
            for l in lines {
                println!("{l}");
            }
            ok &= !result.has_errors();
        }
    }
    if ok { Ok(()) } else { Err(()) }
}

fn show(design: &Path) -> Result<(), String> {
    let g = generate(design, false)?;
    let result = compile(&g.out, g.source, Some((1, 19)));
    if result.has_errors() {
        return Err(format!("{}: コンパイルできません\n{}", g.out.display(), error_text(&result)));
    }
    let def = result
        .component(&format!("{}PreviewWindow", g.doc.name))
        .ok_or_else(|| format!("{} が見つかりません", g.doc.name))?;
    let instance = def.create().map_err(|e| e.to_string())?;
    instance.run().map_err(|e| e.to_string())
}
