//! 文字の折り返し。
//!
//! Slint 1.19 は parley 0.12 で文字を組む。Chrome とは改行できる位置の規則が違う
//! （例: Slint は URL の `/` の後で改行できるが、Chrome はしない）ため、
//! 改行位置は Web 側に任せず、Slint と同じ parley を同じ設定で使ってここで決める。
//!
//! 設定は i-slint-core 1.19.1 の `textlayout/sharedparley/shaping.rs` に合わせている。
//! - 文字列は `\n` で段落に分けてから組む
//! - 折り返しあり: WordBreak::Normal と OverflowWrap::Anywhere（収まらない長い単語は途中で折る）
//! - 折り返しなし: WordBreak::KeepAll と TextWrapMode::NoWrap

use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::style::{FontFamily, FontStyle, FontWeight, OverflowWrap, TextWrapMode, WordBreak};
use parley::{FontContext, LayoutContext, StyleProperty};
use std::sync::Arc;

/// フォントファイルに入っていた書体1つ。
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FontFace {
    /// 書体名（.slint の font-family に書く名前）
    pub family: String,
    /// 太さ（100〜900）
    pub weight: u16,
    /// 斜体か
    pub italic: bool,
}

/// 文字の組み方を求める。登録したフォントだけを使い、端末のフォントは使わない
/// （どの端末でも同じ結果にするため）。
pub struct TextLayouter {
    fonts: FontContext,
    layout: LayoutContext<()>,
}

impl Default for TextLayouter {
    fn default() -> Self {
        Self::new()
    }
}

impl TextLayouter {
    pub fn new() -> Self {
        let collection = Collection::new(CollectionOptions { shared: false, system_fonts: false });
        Self {
            fonts: FontContext { collection, source_cache: SourceCache::default() },
            layout: LayoutContext::new(),
        }
    }

    /// フォントファイル（TTF/OTF/TTC）の中身を登録する。入っていた書体を返す（フォントでなければ空）。
    pub fn register_font(&mut self, data: Vec<u8>) -> Vec<FontFace> {
        let found = self.fonts.collection.register_fonts(Blob::new(Arc::new(data)), None);
        let mut faces = Vec::new();
        for (id, infos) in found {
            let family = self.fonts.collection.family_name(id).unwrap_or_default().to_string();
            for info in infos {
                faces.push(FontFace {
                    family: family.clone(),
                    weight: info.weight().value().round().clamp(1.0, 1000.0) as u16,
                    italic: info.style() != FontStyle::Normal,
                });
            }
        }
        faces
    }

    /// 文字列を行に分ける。`wrap_width` が `None` なら折り返さない（`\n` だけで改行する）。
    pub fn break_lines(
        &mut self,
        text: &str,
        family: &str,
        font_size: f32,
        font_weight: u16,
        wrap_width: Option<f32>,
    ) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            if paragraph.is_empty() {
                // parley は空の段落に、文字列の長さを超える範囲の行を返すので組まない
                lines.push(String::new());
                continue;
            }
            let mut builder = self.layout.ranged_builder(&mut self.fonts, paragraph, 1.0, false);
            builder.push_default(FontFamily::named(family));
            builder.push_default(StyleProperty::FontWeight(FontWeight::new(font_weight as f32)));
            builder.push_default(StyleProperty::FontStyle(FontStyle::Normal));
            builder.push_default(StyleProperty::FontSize(font_size));
            if wrap_width.is_some() {
                builder.push_default(StyleProperty::WordBreak(WordBreak::Normal));
                builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
            } else {
                builder.push_default(StyleProperty::WordBreak(WordBreak::KeepAll));
                builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Normal));
                builder.push_default(StyleProperty::TextWrapMode(TextWrapMode::NoWrap));
            }
            let mut layout = builder.build(paragraph);
            layout.break_all_lines(wrap_width);
            let end = paragraph.len();
            lines.extend(layout.lines().map(|line| {
                let r = line.text_range();
                paragraph[r.start.min(end)..r.end.min(end)].to_string()
            }));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layouter() -> Option<TextLayouter> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let regular = std::fs::read(dir.join("NotoSansJP-Regular.ttf")).ok()?;
        let mut t = TextLayouter::new();
        let faces = t.register_font(regular);
        assert_eq!(faces, [FontFace { family: "Noto Sans JP".into(), weight: 400, italic: false }]);
        Some(t)
    }

    #[test]
    fn ignores_files_that_are_not_fonts() {
        assert!(TextLayouter::new().register_font(b"not a font".to_vec()).is_empty());
    }

    #[test]
    fn reads_family_and_weight_of_bundled_fonts() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut t = TextLayouter::new();
        for (file, family, weight) in [
            ("BIZUDPGothic-Bold.ttf", "BIZ UDPGothic", 700),
            ("BIZUDPMincho-Regular.ttf", "BIZ UDPMincho", 400),
            ("ZenMaruGothic-Bold.ttf", "Zen Maru Gothic", 700),
        ] {
            let Ok(data) = std::fs::read(dir.join(file)) else { return };
            let faces = t.register_font(data);
            assert_eq!(faces.len(), 1, "{file}");
            assert_eq!((faces[0].family.as_str(), faces[0].weight), (family, weight), "{file}");
        }
    }

    #[test]
    fn splits_paragraphs_without_wrapping() {
        let Some(mut t) = layouter() else { return };
        let lines = t.break_lines("一行目\n二行目\n\n四行目", "Noto Sans JP", 14.0, 400, None);
        assert_eq!(lines, ["一行目", "二行目", "", "四行目"]);
    }

    #[test]
    fn wraps_japanese_by_width() {
        let Some(mut t) = layouter() else { return };
        // 20px の全角文字は1文字 20px。幅 60px なら3文字ずつ。
        let lines = t.break_lines("あいうえおかき", "Noto Sans JP", 20.0, 400, Some(60.0));
        assert_eq!(lines, ["あいう", "えおか", "き"]);
    }

    #[test]
    fn breaks_long_words_anywhere() {
        let Some(mut t) = layouter() else { return };
        let lines = t.break_lines("internationalization", "Noto Sans JP", 14.0, 400, Some(50.0));
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.concat(), "internationalization");
    }
}
