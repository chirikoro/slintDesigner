//! 技術検証の手順4: 500要素でのドラッグが 60fps を保てるかを測る。
//!
//! ヘッドレスの Chrome で `poc/web/bench.html` を場面ごとに開き、ページが POST /result で
//! 送ってくる計測結果を受け取る。仮想時間は使わない（実際の時間で測る）。
//!
//! 合格基準（60fps = 1フレーム 16.7ms）:
//! - 1フレームの処理時間（中核の呼び出し＋DOM 更新＋スタイルとレイアウトの再計算）の p95 が 10ms 以下。
//!   描画（ペイントと合成）は含まれないので、その分の余裕を残す。
//! - 落ちたフレーム（間隔が 25ms を超えたもの）が 1% 以下

use crate::browser::{Browser, Workspace};
use crate::server::serve;
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const SCENARIOS: [(&str, &str); 3] = [
    ("move-one", "500要素の中で1つをドラッグ"),
    ("move-many", "100要素をまとめてドラッグ"),
    ("resize-wrap", "折り返す文字166行の縦並びの幅を変え続ける"),
];
const WORK_BUDGET_MS: f64 = 10.0;
const DROPPED_LIMIT: f64 = 0.01;

pub fn run(poc_root: &Path, browser: Browser) -> Result<bool, String> {
    let root = poc_root
        .canonicalize()
        .map_err(|e| format!("{}: {e}", poc_root.display()))?;
    let out_dir = root.join("out");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    if !root.join("../ui/src/wasm/sd_wasm.js").exists() {
        return Err("ui/src/wasm がありません。先に wasm-pack build crates/sd-wasm --release --target web --out-dir ../../ui/src/wasm を実行してください".into());
    }
    let work = Workspace {
        web_dir: root.join("web"),
        chrome_profile: out_dir.join(".chrome-profile"),
    };
    // ページはエディタの描画（ui/）とフォント（fonts/）も読むので、リポジトリ直下から配信する
    let (port, results) = serve(root.join(".."))?;

    let mut rows = Vec::new();
    for (scenario, label) in SCENARIOS {
        print!("{label}（{scenario}）を計測しています…");
        let url = format!("http://127.0.0.1:{port}/poc/web/bench.html?scenario={scenario}");
        let mut child = browser.open(&url, 1280, 800, &work)?;
        let received = results.recv_timeout(Duration::from_secs(120));
        let _ = child.kill();
        let _ = child.wait();
        let body = received.map_err(|_| format!("{scenario}: 120秒待っても結果が届きません"))?;
        let v: serde_json::Value =
            serde_json::from_str(&body).map_err(|e| format!("結果を読めません: {e}"))?;
        if let Some(e) = v["error"].as_str() {
            return Err(format!("{scenario}: ページでエラー: {e}"));
        }
        let ok = passes(&v);
        println!(
            " {}（処理 p95 {:.2}ms、間隔 p50 {:.1}ms、落ちたフレーム {}）",
            if ok { "OK" } else { "NG" },
            v["workMs"]["p95"].as_f64().unwrap_or(f64::NAN),
            v["intervalMs"]["p50"].as_f64().unwrap_or(f64::NAN),
            v["droppedFrames"]
        );
        rows.push((scenario, label, v, ok));
    }

    let path = out_dir.join(format!("bench{}.md", browser.suffix()));
    std::fs::write(&path, report(&rows, browser)).map_err(|e| e.to_string())?;
    println!("結果: {}", path.display());
    Ok(rows.iter().all(|r| r.3))
}

fn passes(v: &serde_json::Value) -> bool {
    let p95 = v["workMs"]["p95"].as_f64().unwrap_or(f64::INFINITY);
    let dropped = v["droppedFrames"].as_f64().unwrap_or(f64::INFINITY);
    let frames = v["frames"].as_f64().unwrap_or(1.0);
    p95 <= WORK_BUDGET_MS
        && dropped / frames <= DROPPED_LIMIT
        && v["undoOk"].as_bool() == Some(true)
}

fn cpu_name() -> String {
    Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "不明".into())
}

fn report(rows: &[(&str, &str, serde_json::Value, bool)], browser: Browser) -> String {
    let mut s = String::new();
    let f = |v: &serde_json::Value| {
        v.as_f64()
            .map(|x| format!("{x:.2}"))
            .unwrap_or_else(|| "-".into())
    };
    let _ = writeln!(s, "# 速さの計測（500要素、{}）\n", browser.label());
    let _ = writeln!(s, "- CPU: {}", cpu_name());
    if let Some(ua) = rows.first().and_then(|r| r.2["userAgent"].as_str()) {
        let _ = writeln!(s, "- ブラウザ: {ua}");
    }
    let _ = writeln!(
        s,
        "- 合格基準: 1フレームの処理時間の p95 が {WORK_BUDGET_MS}ms 以下、落ちたフレーム（間隔 25ms 超）が {}% 以下、ドラッグ全体が1回の Undo で戻る\n",
        DROPPED_LIMIT * 100.0
    );
    let _ = writeln!(
        s,
        "| 場面 | 要素数 | 処理 p50 / p95 / 最大 (ms) | フレーム間隔 p50 / p95 / 最大 (ms) | 落ちたフレーム | WASM 呼び出し/フレーム | Undo | 判定 |"
    );
    let _ = writeln!(s, "|---|---|---|---|---|---|---|---|");
    for (scenario, label, v, ok) in rows {
        let _ = writeln!(
            s,
            "| {label}（{scenario}） | {} | {} / {} / {} | {} / {} / {} | {} / {} | {} | {} | {} |",
            v["elements"],
            f(&v["workMs"]["p50"]),
            f(&v["workMs"]["p95"]),
            f(&v["workMs"]["max"]),
            f(&v["intervalMs"]["p50"]),
            f(&v["intervalMs"]["p95"]),
            f(&v["intervalMs"]["max"]),
            v["droppedFrames"],
            v["frames"],
            v["wasmCallsPerFrame"],
            if v["undoOk"].as_bool() == Some(true) {
                "OK"
            } else {
                "NG"
            },
            if *ok { "OK" } else { "NG" },
        );
    }
    let _ = writeln!(s, "\n準備にかかった時間（ms）:\n");
    let _ = writeln!(
        s,
        "| 場面 | WASM とフォントの読み込み | 文書の読み込み（中核） | DOM の構築と初回の改行 |"
    );
    let _ = writeln!(s, "|---|---|---|---|");
    for (scenario, _, v, _) in rows {
        let _ = writeln!(
            s,
            "| {scenario} | {} | {} | {} |",
            f(&v["wasmAndFontsMs"]),
            f(&v["parseMs"]),
            f(&v["buildMs"])
        );
    }
    s
}
