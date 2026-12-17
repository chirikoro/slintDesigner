//! slintDesigner の中核。
//!
//! データモデル、検証、`.slint` の生成を持つ。WASM でも動かすため、
//! ファイル操作や Slint 本体には依存しない。

pub mod color;
pub mod editor;
pub mod embed;
pub mod fonts;
pub mod model;
pub mod slint;
pub mod style;
pub mod text;
pub mod validate;
pub mod widget;

pub use color::Color;
pub use editor::{EditError, Editor};
pub use embed::{ImportError, Imported, from_slint};
pub use fonts::{BUNDLED_FONTS, BundledFont, DEFAULT_FONT, bundled_font};
pub use model::*;
pub use slint::{Api, ApiKind, SlintOptions, api, to_slint};
pub use text::{FontFace, TextLayouter};
pub use validate::{Issue, validate};

/// JSON から文書を読み込む。
pub fn from_json(json: &str) -> Result<Document, serde_json::Error> {
    serde_json::from_str(json)
}

/// 文書を JSON に書き出す。
pub fn to_json(doc: &Document) -> String {
    serde_json::to_string_pretty(doc).expect("Document は常に JSON にできる")
}
