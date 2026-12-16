//! 比較と計測に使うブラウザ。
//!
//! - Chrome: インストール済みの Google Chrome をヘッドレスで起動する
//! - WebKit: Tauri の macOS 版が使う WKWebView と同じエンジン。Playwright（poc/web/webkit-run.mjs）で操作する

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Browser {
    Chrome,
    WebKit,
}

impl Browser {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "chrome" => Some(Self::Chrome),
            "webkit" => Some(Self::WebKit),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::WebKit => "WebKit",
        }
    }

    /// 出力ファイル名に付ける印。Chrome は付けない（これまでの名前のまま）。
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Chrome => "",
            Self::WebKit => "-webkit",
        }
    }

    /// 比較用のページを開き、画面写真を撮って、#sd-result の中身（JSON）を返す。
    pub fn capture(
        self,
        url: &str,
        w: u32,
        h: u32,
        shot: &Path,
        work: &Workspace,
    ) -> Result<String, String> {
        match self {
            Self::Chrome => {
                chrome_output(
                    work,
                    url,
                    w,
                    h,
                    &[
                        "--virtual-time-budget=10000".into(),
                        format!("--screenshot={}", shot.display()),
                    ],
                )?;
                let dom = chrome_output(
                    work,
                    url,
                    w,
                    h,
                    &["--virtual-time-budget=10000".into(), "--dump-dom".into()],
                )?;
                if let Some(i) = dom.find(r#"id="sd-error""#) {
                    let tail = &dom[i..];
                    return Err(format!(
                        "Web 側の描画が失敗しました: {}",
                        &tail[..tail.len().min(800)]
                    ));
                }
                let start = dom.find(r#"id="sd-result""#).ok_or(
                    "Web 側の計測結果がありません（render.js が失敗した可能性があります）",
                )?;
                let body = &dom[start..];
                let body = &body[body.find('>').unwrap() + 1..];
                let body = &body[..body.find("</pre>").ok_or("計測結果の終わりがありません")?];
                Ok(body
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&"))
            }
            Self::WebKit => {
                let output = webkit_command(work, "capture", url, w, h)
                    .arg(shot)
                    .output()
                    .map_err(|e| format!("node を起動できません: {e}"))?;
                if !output.status.success() {
                    return Err(format!(
                        "WebKit での描画が失敗しました: {}",
                        String::from_utf8_lossy(&output.stderr)
                    ));
                }
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            }
        }
    }

    /// 計測用のページを開いたままにする。呼び出し元が終了させる。
    pub fn open(self, url: &str, w: u32, h: u32, work: &Workspace) -> Result<Child, String> {
        let mut cmd = match self {
            Self::Chrome => {
                let mut c = chrome_command(work, w, h);
                c.args([
                    "--disable-background-timer-throttling",
                    "--disable-renderer-backgrounding",
                    "--disable-backgrounding-occluded-windows",
                ])
                .arg(url);
                c
            }
            Self::WebKit => webkit_command(work, "open", url, w, h),
        };
        cmd.stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{} を起動できません: {e}", self.label()))
    }
}

/// ブラウザを動かすのに使う場所。
pub struct Workspace {
    /// poc/web（webkit-run.mjs がある）
    pub web_dir: PathBuf,
    /// Chrome 専用のプロファイル（ユーザーの Chrome の設定に触れないため）
    pub chrome_profile: PathBuf,
}

pub(crate) fn chrome_path() -> String {
    std::env::var("CHROME").unwrap_or_else(|_| {
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".to_string()
    })
}

fn chrome_command(work: &Workspace, w: u32, h: u32) -> Command {
    let mut c = Command::new(chrome_path());
    c.args([
        "--headless=new",
        "--hide-scrollbars",
        "--force-device-scale-factor=1",
        "--no-first-run",
        "--no-default-browser-check",
    ])
    .arg(format!("--user-data-dir={}", work.chrome_profile.display()))
    .arg(format!("--window-size={w},{h}"));
    c
}

fn chrome_output(
    work: &Workspace,
    url: &str,
    w: u32,
    h: u32,
    extra: &[String],
) -> Result<String, String> {
    let output = chrome_command(work, w, h)
        .arg("--disable-gpu")
        .args(extra)
        .arg(url)
        .output()
        .map_err(|e| {
            format!("Chrome を起動できません（環境変数 CHROME で場所を指定できます）: {e}")
        })?;
    if !output.status.success() {
        return Err(format!(
            "Chrome が失敗しました: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn webkit_command(work: &Workspace, mode: &str, url: &str, w: u32, h: u32) -> Command {
    let mut c = Command::new("node");
    c.current_dir(&work.web_dir).arg("webkit-run.mjs").args([
        mode,
        url,
        &w.to_string(),
        &h.to_string(),
    ]);
    c
}
