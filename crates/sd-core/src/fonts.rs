//! ツールに同梱するフォント。ファイルはリポジトリ直下の `fonts/` にある（どれも SIL OFL 1.1）。
//! 書き出すときは、文書で選んだ書体のファイルとライセンスだけを `.slint` の隣の `fonts/` に置く。

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BundledFont {
    /// 書体名（フォントファイルに書かれている名前。.slint の font-family に書く）
    pub family: &'static str,
    /// 画面に出す名前
    pub label: &'static str,
    /// フォントファイル（太さ 400・700）
    pub files: &'static [&'static str],
    /// ライセンスのファイル
    pub license: &'static str,
}

/// 文書でフォントを選んでいないときに使う書体。
pub const DEFAULT_FONT: &str = "Noto Sans JP";

pub const BUNDLED_FONTS: &[BundledFont] = &[
    BundledFont {
        family: "Noto Sans JP",
        label: "Noto Sans JP",
        files: &["NotoSansJP-Regular.ttf", "NotoSansJP-Bold.ttf"],
        license: "OFL.txt",
    },
    BundledFont {
        family: "BIZ UDPGothic",
        label: "BIZ UDPゴシック",
        files: &["BIZUDPGothic-Regular.ttf", "BIZUDPGothic-Bold.ttf"],
        license: "OFL-BIZUDPGothic.txt",
    },
    BundledFont {
        family: "BIZ UDPMincho",
        label: "BIZ UDP明朝",
        files: &["BIZUDPMincho-Regular.ttf", "BIZUDPMincho-Bold.ttf"],
        license: "OFL-BIZUDPMincho.txt",
    },
    BundledFont {
        family: "Zen Maru Gothic",
        label: "Zen 丸ゴシック",
        files: &["ZenMaruGothic-Regular.ttf", "ZenMaruGothic-Bold.ttf"],
        license: "OFL-ZenMaruGothic.txt",
    },
];

/// 同梱している書体なら、その情報。
pub fn bundled_font(family: &str) -> Option<&'static BundledFont> {
    BUNDLED_FONTS.iter().find(|f| f.family == family)
}

/// 文書で使う書体（選んでいなければ既定の書体）。
pub fn font_family(doc: &crate::Document) -> &str {
    doc.font_family.as_deref().unwrap_or(DEFAULT_FONT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_files_exist_and_carry_the_family_name() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fonts");
        let mut t = crate::TextLayouter::new();
        for f in BUNDLED_FONTS {
            assert!(dir.join(f.license).exists(), "{}", f.license);
            for file in f.files {
                let data = std::fs::read(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
                let faces = t.register_font(data);
                assert!(faces.iter().all(|x| x.family == f.family), "{file}: {faces:?}");
            }
        }
        assert!(bundled_font(DEFAULT_FONT).is_some());
    }
}
