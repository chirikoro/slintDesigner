//! 技術検証の手順3: Web 側の描画と本物の Slint の描画を比べる。
//!
//! - Slint: 画面を出さずにソフトウェアレンダラーで描き、`probe` で公開した位置と大きさを読む
//! - Web: ヘッドレスの Chrome で `poc/web/render.js` を動かし、画面写真と計測結果を受け取る
//!
//! 比べるもの:
//! - 要素の位置と大きさ（合格基準: 差が 1px 以内）
//! - 文字の行: 文字の領域を行ごとに切り分け、行数と各行の左右端を比べる（改行位置の一致）
//! - 画面全体: 色が大きく異なる画素の割合（参考値）

use crate::browser::{Browser, Workspace};
use crate::server::serve;
use crate::{Generated, compile, error_text, generate};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint_interpreter::{ComponentHandle, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// 位置と大きさの合格基準（px）
const RECT_TOLERANCE: f64 = 1.0;
/// 色の差がこれより大きい画素を「異なる」「インクがある」とみなす（各色 0〜255 の最大差）
const INK_THRESHOLD: i32 = 48;

#[derive(Debug, Clone, Copy, Default)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn max_diff(&self, o: &Rect) -> f64 {
        [self.x - o.x, self.y - o.y, self.w - o.w, self.h - o.h]
            .into_iter()
            .map(f64::abs)
            .fold(0.0, f64::max)
    }
}

struct Image {
    w: u32,
    h: u32,
    rgb: Vec<u8>,
}

impl Image {
    fn px(&self, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * self.w + x) * 3) as usize;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

fn color_diff(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3)
        .map(|i| (a[i] as i32 - b[i] as i32).abs())
        .max()
        .unwrap()
}

// ---------------------------------------------------------------------------
// Slint 側: 画面を出さずに描く

thread_local! {
    static LAST_WINDOW: RefCell<Option<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(None) };
}

struct Headless;

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        LAST_WINDOW.with(|w| *w.borrow_mut() = Some(window.clone()));
        Ok(window)
    }
}

fn render_slint(g: &Generated, ids: &[String]) -> Result<(Image, HashMap<String, Rect>), String> {
    let result = compile(&g.out, g.source.clone(), Some((1, 19)));
    if result.has_errors() {
        return Err(format!(
            "{}: コンパイルできません\n{}",
            g.out.display(),
            error_text(&result)
        ));
    }
    let def = result
        .component(&format!("{}PreviewWindow", g.doc.name))
        .ok_or("コンポーネントが見つかりません")?;
    let instance = def.create().map_err(|e| e.to_string())?;
    let window = LAST_WINDOW
        .with(|w| w.borrow_mut().take())
        .ok_or("Slint のウィンドウが作られていません")?;

    let (w, h) = root_size(&g.doc);
    window.set_size(slint::PhysicalSize::new(w, h));
    instance.show().map_err(|e| e.to_string())?;
    slint::platform::update_timers_and_animations();

    let mut buffer = vec![slint::Rgb8Pixel { r: 0, g: 0, b: 0 }; (w * h) as usize];
    window.request_redraw();
    window.draw_if_needed(|renderer| {
        renderer.render(&mut buffer, w as usize);
    });
    let rgb = buffer.iter().flat_map(|p| [p.r, p.g, p.b]).collect();

    let mut rects = HashMap::new();
    for id in ids {
        let get = |key: &str| -> Result<f64, String> {
            match instance.get_property(&format!("sdp-{id}-{key}")) {
                Ok(Value::Number(n)) => Ok(n),
                other => Err(format!("{id} の {key} を読めません: {other:?}")),
            }
        };
        rects.insert(
            id.clone(),
            Rect {
                x: get("x")?,
                y: get("y")?,
                w: get("w")?,
                h: get("h")?,
            },
        );
    }
    instance.hide().map_err(|e| e.to_string())?;
    Ok((Image { w, h, rgb }, rects))
}

// ---------------------------------------------------------------------------
// Web 側: ヘッドレスの Chrome で描く

struct WebResult {
    image: Image,
    rects: HashMap<String, Rect>,
    lines: HashMap<String, Vec<String>>,
    fonts_ok: bool,
}
fn render_web(
    g: &Generated,
    port: u16,
    browser: Browser,
    work: &Workspace,
) -> Result<WebResult, String> {
    let (w, h) = root_size(&g.doc);
    let html_path = g.out_dir.join(format!("{}.web.html", g.stem));
    // JSON を <script> に埋め込むので、</script> で途切れないようにする
    let json = g.json.replace("</", "<\\/");
    let html = format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8">
<style>
@font-face {{ font-family: "Noto Sans JP"; src: url("../../fonts/NotoSansJP-Regular.ttf"); font-weight: 400; }}
@font-face {{ font-family: "Noto Sans JP"; src: url("../../fonts/NotoSansJP-Bold.ttf"); font-weight: 700; }}
html, body {{ margin: 0; padding: 0; background: #fff; }}
</style></head><body>
<script>window.SD_DOC = {json};</script>
<script type="module" src="../web/render.js"></script>
</body></html>
"#
    );
    std::fs::write(&html_path, html).map_err(|e| e.to_string())?;
    // WASM やフォントを読み込むため、file:// ではなく内蔵の HTTP サーバーから開く
    let url = format!("http://127.0.0.1:{port}/poc/out/{}.web.html", g.stem);
    let out_dir = g.out_dir.canonicalize().map_err(|e| e.to_string())?;
    let shot = out_dir.join(format!("{}.web{}.png", g.stem, browser.suffix()));
    let text = browser.capture(&url, w, h, &shot, work)?;
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("計測結果を読めません: {e}"))?;

    let mut rects = HashMap::new();
    for (id, r) in v["elements"].as_object().ok_or("elements がありません")? {
        let f = |k: &str| r[k].as_f64().unwrap_or(f64::NAN);
        rects.insert(
            id.clone(),
            Rect {
                x: f("x"),
                y: f("y"),
                w: f("w"),
                h: f("h"),
            },
        );
    }
    let mut lines = HashMap::new();
    for (id, l) in v["lines"].as_object().ok_or("lines がありません")? {
        let l = l
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap_or("").to_string())
            .collect();
        lines.insert(id.clone(), l);
    }
    let image = read_png(&shot)?;
    if image.w != w || image.h != h {
        return Err(format!(
            "Web 側の画面写真の大きさが {}x{} です（期待: {w}x{h}）",
            image.w, image.h
        ));
    }
    Ok(WebResult {
        image,
        rects,
        lines,
        fonts_ok: v["fontsOk"].as_bool().unwrap_or(false),
    })
}

// ---------------------------------------------------------------------------
// PNG

fn read_png(path: &Path) -> Result<Image, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG が大きすぎます")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let channels = info.color_type.samples();
    let mut rgb = Vec::with_capacity((info.width * info.height * 3) as usize);
    for px in buf[..info.buffer_size()].chunks(channels) {
        match channels {
            3 => rgb.extend_from_slice(px),
            // 透明部分は白の上に重ねる
            4 => {
                let a = px[3] as u32;
                for c in &px[..3] {
                    rgb.push(((*c as u32 * a + 255 * (255 - a)) / 255) as u8);
                }
            }
            1 | 2 => rgb.extend_from_slice(&[px[0]; 3]),
            _ => return Err("対応していない PNG です".into()),
        }
    }
    Ok(Image {
        w: info.width,
        h: info.height,
        rgb,
    })
}

fn write_png(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(rgb).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 文字の行

/// 画像の一部に写っている文字の1行分
#[derive(Debug, Clone, Copy)]
struct Band {
    top: u32,
    bottom: u32,
    left: u32,
    right: u32,
}

/// 領域内の文字を行ごとに切り分ける。背景は領域で最も多い色とする。
fn ink_bands(img: &Image, region: (u32, u32, u32, u32)) -> Vec<Band> {
    let (x0, y0, x1, y1) = region;
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            *counts.entry(img.px(x, y)).or_default() += 1;
        }
    }
    let Some(bg) = counts.into_iter().max_by_key(|(_, n)| *n).map(|(c, _)| c) else {
        return Vec::new();
    };

    let mut bands: Vec<Band> = Vec::new();
    let mut gap = u32::MAX;
    for y in y0..y1 {
        let ink: Vec<u32> = (x0..x1)
            .filter(|&x| color_diff(img.px(x, y), bg) > INK_THRESHOLD)
            .collect();
        if ink.is_empty() {
            gap = gap.saturating_add(1);
            continue;
        }
        let (l, r) = (ink[0], *ink.last().unwrap());
        match bands.last_mut() {
            // 2px 以下のすき間は同じ行とみなす
            Some(b) if gap <= 2 => {
                b.bottom = y;
                b.left = b.left.min(l);
                b.right = b.right.max(r);
            }
            _ => bands.push(Band {
                top: y,
                bottom: y,
                left: l,
                right: r,
            }),
        }
        gap = 0;
    }
    bands
}

struct TextCheck {
    id: String,
    web_lines: usize,
    slint_lines: usize,
    /// 各行の左右端・上端の差の最大（px）
    max_edge_diff: f64,
    threshold: f64,
    web_text: Vec<String>,
}

impl TextCheck {
    fn ok(&self) -> bool {
        self.web_lines == self.slint_lines && self.max_edge_diff <= self.threshold
    }
}

fn check_text(
    id: &str,
    font_size: f32,
    web: &WebResult,
    slint_img: &Image,
    slint_rect: &Rect,
) -> TextCheck {
    let wr = web.rects[id];
    let (w, h) = (slint_img.w, slint_img.h);
    // 両方の領域を合わせ、1px 広げて調べる
    let clamp = |v: f64, max: u32| v.max(0.0).min(max as f64) as u32;
    let region = (
        clamp(wr.x.min(slint_rect.x).floor() - 1.0, w),
        clamp(wr.y.min(slint_rect.y).floor() - 1.0, h),
        clamp(
            (wr.x + wr.w).max(slint_rect.x + slint_rect.w).ceil() + 1.0,
            w,
        ),
        clamp(
            (wr.y + wr.h).max(slint_rect.y + slint_rect.h).ceil() + 1.0,
            h,
        ),
    );
    let a = ink_bands(&web.image, region);
    let b = ink_bands(slint_img, region);
    let max_edge_diff = a
        .iter()
        .zip(&b)
        .flat_map(|(p, q)| {
            [
                p.left as f64 - q.left as f64,
                p.right as f64 - q.right as f64,
                p.top as f64 - q.top as f64,
            ]
        })
        .map(f64::abs)
        .fold(0.0, f64::max);
    TextCheck {
        id: id.to_string(),
        web_lines: a.len(),
        slint_lines: b.len(),
        max_edge_diff,
        // 改行位置が1文字ずれると、行の端は少なくとも細い文字1つ分（約0.25文字幅）動く
        threshold: (font_size as f64 * 0.2).max(3.0),
        web_text: web.lines.get(id).cloned().unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// 全体

fn root_size(doc: &sd_core::Document) -> (u32, u32) {
    match (doc.root.width, doc.root.height) {
        (sd_core::Sizing::Fixed(w), sd_core::Sizing::Fixed(h)) => {
            (w.round() as u32, h.round() as u32)
        }
        _ => unreachable!("検証で最上位のフレームは固定サイズに限っている"),
    }
}

fn collect(nodes: &[sd_core::Node], out: &mut Vec<sd_core::Node>) {
    for n in nodes {
        out.push(n.clone());
        collect(n.children(), out);
    }
}

struct FixtureResult {
    stem: String,
    rect_diffs: Vec<(String, f64, Rect, Rect)>,
    texts: Vec<TextCheck>,
    pixel_diff_ratio: f64,
    fonts_ok: bool,
}

impl FixtureResult {
    fn rects_ok(&self) -> bool {
        self.rect_diffs
            .iter()
            .all(|(_, d, _, _)| *d <= RECT_TOLERANCE)
    }
    fn texts_ok(&self) -> bool {
        self.texts.iter().all(TextCheck::ok)
    }
}

fn compare_one(
    design: &Path,
    port: u16,
    browser: Browser,
    work: &Workspace,
) -> Result<FixtureResult, String> {
    let g = generate(design, true)?;
    let mut nodes = Vec::new();
    collect(g.doc.root.children(), &mut nodes);
    let ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();

    let (slint_img, slint_rects) = render_slint(&g, &ids)?;
    write_png(
        &g.out_dir.join(format!("{}.slint.png", g.stem)),
        slint_img.w,
        slint_img.h,
        &slint_img.rgb,
    )?;
    let web = render_web(&g, port, browser, work)?;

    let mut rect_diffs: Vec<_> = ids
        .iter()
        .map(|id| {
            let (a, b) = (
                web.rects.get(id).copied().unwrap_or_default(),
                slint_rects[id],
            );
            (id.clone(), a.max_diff(&b), a, b)
        })
        .collect();
    rect_diffs.sort_by(|a, b| b.1.total_cmp(&a.1));

    let texts = nodes
        .iter()
        .filter_map(|n| match &n.kind {
            sd_core::NodeKind::Text(t) => Some(check_text(
                &n.id,
                t.font_size,
                &web,
                &slint_img,
                &slint_rects[&n.id],
            )),
            _ => None,
        })
        .collect();

    // 画面全体の差と、比較画像（Web | Slint | 差）
    let (w, h) = (slint_img.w, slint_img.h);
    let gap = 8;
    let cw = w * 3 + gap * 2;
    let mut canvas = vec![200u8; (cw * h * 3) as usize];
    let mut differ = 0usize;
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (web.image.px(x, y), slint_img.px(x, y));
            let d = color_diff(a, b) > INK_THRESHOLD;
            differ += d as usize;
            let gray = ((a[0] as u32 + a[1] as u32 + a[2] as u32) / 3 / 3 + 170) as u8;
            let diff_px = if d { [230, 30, 30] } else { [gray; 3] };
            for (col, p) in [(0, a), (w + gap, b), (2 * (w + gap), diff_px)] {
                let i = ((y * cw + col + x) * 3) as usize;
                canvas[i..i + 3].copy_from_slice(&p);
            }
        }
    }
    write_png(
        &g.out_dir
            .join(format!("{}.compare{}.png", g.stem, browser.suffix())),
        cw,
        h,
        &canvas,
    )?;

    Ok(FixtureResult {
        stem: g.stem,
        rect_diffs,
        texts,
        pixel_diff_ratio: differ as f64 / (w * h) as f64,
        fonts_ok: web.fonts_ok,
    })
}

/// 比較を実行し、`out/report.md` に結果を書く。すべて合格なら true。
pub fn run(designs: &[PathBuf], browser: Browser) -> Result<bool, String> {
    slint::platform::set_platform(Box::new(Headless)).map_err(|e| format!("{e:?}"))?;
    // デザインのフォルダの1つ上が poc/。ページはエディタの描画（ui/）とフォント（fonts/）も読むので、
    // リポジトリ直下から配信する
    let site_root = designs[0]
        .parent()
        .unwrap_or(Path::new("."))
        .join("..")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let work = Workspace {
        web_dir: site_root.join("web"),
        chrome_profile: site_root.join("out/.chrome-profile"),
    };
    let (port, _results) = serve(site_root.join(".."))?;

    let mut results = Vec::new();
    for d in designs {
        print!("{} を比較しています…", d.display());
        let r = compare_one(d, port, browser, &work)?;
        println!(
            " 位置 {}、改行 {}、異なる画素 {:.2}%",
            if r.rects_ok() { "OK" } else { "NG" },
            if r.texts_ok() { "OK" } else { "NG" },
            r.pixel_diff_ratio * 100.0
        );
        results.push(r);
    }

    let out_dir = designs[0].parent().unwrap_or(Path::new(".")).join("../out");
    let report = report(&results, browser);
    let path = out_dir.join(format!("report{}.md", browser.suffix()));
    std::fs::write(&path, report).map_err(|e| e.to_string())?;
    println!("結果: {}", path.display());
    Ok(results
        .iter()
        .all(|r| r.rects_ok() && r.texts_ok() && r.fonts_ok))
}

fn report(results: &[FixtureResult], browser: Browser) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Web（{}）と Slint の描画比較\n", browser.label());
    let _ = writeln!(
        s,
        "合格基準: 位置と大きさの差が {RECT_TOLERANCE}px 以内、文字の行数が一致し、各行の端の差が基準以内。\n"
    );
    let _ = writeln!(
        s,
        "| デザイン | 位置の最大差 | 位置 | 改行 | 異なる画素 | Web のフォント |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|");
    for r in results {
        let max = r.rect_diffs.first().map(|d| d.1).unwrap_or(0.0);
        let _ = writeln!(
            s,
            "| {} | {:.2}px | {} | {} | {:.2}% | {} |",
            r.stem,
            max,
            ok(r.rects_ok()),
            ok(r.texts_ok()),
            r.pixel_diff_ratio * 100.0,
            if r.fonts_ok {
                "読み込み済み"
            } else {
                "未読み込み"
            }
        );
    }

    for r in results {
        let _ = writeln!(s, "\n## {}\n", r.stem);
        let _ = writeln!(
            s,
            "比較画像: `{}.compare{}.png`（左から Web、Slint、差）\n",
            r.stem,
            browser.suffix()
        );

        let bad: Vec<_> = r
            .rect_diffs
            .iter()
            .filter(|d| d.1 > RECT_TOLERANCE)
            .collect();
        if bad.is_empty() {
            let _ = writeln!(s, "位置と大きさ: すべて {RECT_TOLERANCE}px 以内\n");
        } else {
            let _ = writeln!(s, "位置と大きさが {RECT_TOLERANCE}px を超えてずれた要素:\n");
            let _ = writeln!(
                s,
                "| 要素 | 最大差 | Web (x, y, w, h) | Slint (x, y, w, h) |"
            );
            let _ = writeln!(s, "|---|---|---|---|");
            for (id, d, a, b) in bad {
                let _ = writeln!(s, "| {id} | {d:.2}px | {} | {} |", fmt_rect(a), fmt_rect(b));
            }
            let _ = writeln!(s);
        }

        if !r.texts.is_empty() {
            let _ = writeln!(
                s,
                "| 文字 | 行数 Web / Slint | 行端の最大差 / 基準 | 判定 | Web の行 |"
            );
            let _ = writeln!(s, "|---|---|---|---|---|");
            for t in &r.texts {
                let _ = writeln!(
                    s,
                    "| {} | {} / {} | {:.0}px / {:.1}px | {} | {} |",
                    t.id,
                    t.web_lines,
                    t.slint_lines,
                    t.max_edge_diff,
                    t.threshold,
                    ok(t.ok()),
                    t.web_text
                        .iter()
                        .map(|l| format!("「{l}」"))
                        .collect::<Vec<_>>()
                        .join(" ")
                        .replace('|', "\\|")
                );
            }
        }
    }
    s
}

fn ok(b: bool) -> &'static str {
    if b { "OK" } else { "NG" }
}

fn fmt_rect(r: &Rect) -> String {
    format!("{:.1}, {:.1}, {:.1}, {:.1}", r.x, r.y, r.w, r.h)
}
