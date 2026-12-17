//! 書き出した `.slint` にデザインを同梱し、開き直すときに取り出す。
//!
//! 生成したコードの後ろに、文書の JSON を行コメントとして付ける。開き直すときはコードを
//! 読み解かず、この JSON を読む。そのため書き出した内容は一切失われない。
//! コードの部分の要約値（ハッシュ）も一緒に書き、書き出した後にコードが手で直されたかを見分ける。

use crate::model::{Document, Node, NodeKind};
use crate::validate::{Issue, validate};

/// デザイン情報の始まりを示す行。後ろに形式の版と、コード部分の要約値が続く。
const MARKER: &str = "// slintDesigner-design:";
/// 同梱の形式の版。
const EMBED_VERSION: &str = "v1";
/// JSON の各行の前に付ける文字列。
const LINE: &str = "//|";

/// 取り出した文書。
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub doc: Document,
    /// 書き出した後に、コードの部分が変わっている（手で直された）か。
    /// 開き直すとその変更は失われ、デザインは書き出した時点のものになる。
    pub edited: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// デザイン情報がない（このツールが書き出したファイルではない）
    NoDesign,
    /// デザイン情報が壊れている
    Broken(String),
    /// 読めたが、文書として正しくない
    Invalid(Vec<Issue>),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoDesign => {
                f.write_str("デザインの情報がありません。slintDesigner が書き出した .slint だけを開けます")
            }
            Self::Broken(e) => write!(f, "デザインの情報が壊れています: {e}"),
            Self::Invalid(issues) => {
                f.write_str("デザインの情報に問題があります:")?;
                for i in issues {
                    write!(f, "\n{i}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// 生成したコード `out` の後ろにデザイン情報を付ける。
/// 画像とフォントのパスは、書き出したファイルからの相対パスに直して入れる（`asset_prefix` を前に付ける）。
pub(crate) fn append(out: &mut String, doc: &Document, asset_prefix: &str) {
    let mut doc = doc.clone();
    if !asset_prefix.is_empty() {
        prefix_images(&mut doc.root, asset_prefix);
        doc.fonts.iter_mut().for_each(|f| *f = format!("{asset_prefix}{f}"));
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push('\n');
    out.push_str(
        "// ---- ここから下は slintDesigner で開き直すためのデザイン情報です。消さないでください ----\n",
    );
    let hash = fnv1a64(&normalize(out));
    out.push_str(&format!("{MARKER} {EMBED_VERSION} fnv1a64={hash:016x}\n"));
    for line in crate::to_json(&doc).lines() {
        out.push_str(LINE);
        if !line.is_empty() {
            out.push(' ');
            out.push_str(line);
        }
        out.push('\n');
    }
}

fn prefix_images(n: &mut Node, prefix: &str) {
    if let NodeKind::Image(img) = &mut n.kind {
        img.src = format!("{prefix}{}", img.src);
    }
    if let Some(children) = n.children_mut() {
        children.iter_mut().for_each(|c| prefix_images(c, prefix));
    }
}

/// 書き出した `.slint` からデザインを取り出す。
/// 画像のパスは、その `.slint` ファイルからの相対パスになっている。
pub fn from_slint(source: &str) -> Result<Imported, ImportError> {
    let source = normalize(source);
    let start = source
        .match_indices(MARKER)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || source.as_bytes()[i - 1] == b'\n')
        .ok_or(ImportError::NoDesign)?;
    let (code, rest) = source.split_at(start);
    let mut lines = rest.lines();
    let header = lines.next().unwrap_or_default()[MARKER.len()..].trim();
    let mut words = header.split_whitespace();
    if words.next() != Some(EMBED_VERSION) {
        return Err(ImportError::Broken(format!(
            "対応していない形式です（{header}）。新しい版の slintDesigner で書き出されたかもしれません"
        )));
    }
    let hash = words
        .next()
        .and_then(|w| w.strip_prefix("fnv1a64="))
        .and_then(|h| u64::from_str_radix(h, 16).ok())
        .ok_or_else(|| ImportError::Broken("コードの要約値がありません".into()))?;

    let mut json = String::new();
    for line in lines {
        let Some(body) = line.strip_prefix(LINE) else { break };
        json.push_str(body.strip_prefix(' ').unwrap_or(body));
        json.push('\n');
    }
    let doc = crate::from_json(&json).map_err(|e| ImportError::Broken(e.to_string()))?;
    let issues = validate(&doc);
    if !issues.is_empty() {
        return Err(ImportError::Invalid(issues));
    }
    Ok(Imported { doc, edited: fnv1a64(code) != hash })
}

/// 改行コードの違い（Windows の CRLF）は変更と見なさない。
fn normalize(s: &str) -> String {
    s.replace("\r\n", "\n")
}

/// 変更を見分けるための要約値。改ざんを防ぐ目的ではないので、単純なもので足りる。
fn fnv1a64(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SlintOptions, from_json, to_slint};

    const DOC: &str = r##"{ "version": 1, "name": "Page", "font_family": "My Font", "fonts": ["fonts/my.ttf"],
        "root": { "id": "page", "name": "画面", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
          "children": [
            { "id": "pic", "name": "写真", "width": {"fixed": 10}, "height": {"fixed": 10}, "type": "image",
              "src": "images/a.png" },
            { "id": "msg", "name": "*/ \"引用\"\n改行", "width": "hug", "height": "hug", "type": "text",
              "text": "こんにちは // */", "font_size": 12, "color": "#000" }
          ] } }"##;

    fn export(doc: &Document, prefix: &str) -> String {
        let opts = SlintOptions { asset_prefix: prefix.into(), embed_design: true, ..Default::default() };
        to_slint(doc, &opts).unwrap()
    }

    #[test]
    fn round_trip_keeps_everything() {
        let doc = from_json(DOC).unwrap();
        let out = export(&doc, "");
        let back = from_slint(&out).unwrap();
        assert_eq!(back, Imported { doc: doc.clone(), edited: false });
        // 開き直した文書を書き出すと、同じファイルになる
        assert_eq!(export(&back.doc, ""), out);
        // Windows の改行でも同じ
        assert!(!from_slint(&out.replace('\n', "\r\n")).unwrap().edited);
    }

    #[test]
    fn image_paths_become_relative_to_the_slint_file() {
        let doc = from_json(DOC).unwrap();
        let out = export(&doc, "../");
        assert!(out.contains("@image-url(\"../images/a.png\")"));
        assert!(out.contains("import \"../fonts/my.ttf\";"), "{out}");
        let back = from_slint(&out).unwrap().doc;
        assert_eq!(back.fonts, ["../fonts/my.ttf"]);
        let NodeKind::Image(img) = &back.root.children()[0].kind else { panic!() };
        assert_eq!(img.src, "../images/a.png");
    }

    #[test]
    fn detects_hand_edits() {
        let out = export(&from_json(DOC).unwrap(), "");
        let edited = out.replacen("width: 200px;", "width: 300px;", 1);
        assert_ne!(edited, out);
        let back = from_slint(&edited).unwrap();
        assert!(back.edited);
        assert_eq!(back.doc, from_json(DOC).unwrap(), "デザインは書き出した時点のもの");
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(from_slint("export component A { }"), Err(ImportError::NoDesign));
        let out = export(&from_json(DOC).unwrap(), "");
        let broken = out.replace("//|   \"name\": \"Page\",", "//|   \"name\": ");
        assert!(matches!(from_slint(&broken), Err(ImportError::Broken(_))));
        let future = out.replace(&format!("{MARKER} v1"), &format!("{MARKER} v2"));
        assert!(matches!(from_slint(&future), Err(ImportError::Broken(_))));
        let invalid = out.replace("\"name\": \"Page\"", "\"name\": \"1bad\"");
        assert!(matches!(from_slint(&invalid), Err(ImportError::Invalid(_))));
    }
}
