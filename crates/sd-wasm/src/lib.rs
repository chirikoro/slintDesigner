//! sd-core をブラウザ（TypeScript の画面）から呼ぶための窓口。
//! ロジックは持たず、sd-core の関数を JavaScript の型に合わせて公開するだけにする。

use wasm_bindgen::prelude::*;

/// 文字の改行位置を、Slint と同じ方法で求める。
#[wasm_bindgen]
pub struct TextLayouter(sd_core::TextLayouter);

#[wasm_bindgen]
impl TextLayouter {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self(sd_core::TextLayouter::new())
    }

    /// フォントファイルの中身を登録する。登録できた書体の数を返す。
    #[wasm_bindgen(js_name = registerFont)]
    pub fn register_font(&mut self, data: Vec<u8>) -> usize {
        self.0.register_font(data)
    }

    /// 文字列を行に分ける。`wrap_width` を省くと折り返さない。
    #[wasm_bindgen(js_name = breakLines)]
    pub fn break_lines(
        &mut self,
        text: &str,
        family: &str,
        font_size: f32,
        font_weight: u16,
        wrap_width: Option<f32>,
    ) -> Vec<String> {
        self.0.break_lines(text, family, font_size, font_weight, wrap_width)
    }
}

impl Default for TextLayouter {
    fn default() -> Self {
        Self::new()
    }
}

/// 編集操作と Undo/Redo。画面はドラッグ中もフレームごとにこれを呼ぶ。
#[wasm_bindgen]
pub struct Editor(sd_core::Editor);

fn js_err(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

#[wasm_bindgen]
impl Editor {
    /// 保存形式の JSON から作る。
    #[wasm_bindgen(constructor)]
    pub fn new(json: &str) -> Result<Editor, JsError> {
        Ok(Self(sd_core::Editor::new(sd_core::from_json(json).map_err(js_err)?)))
    }

    /// 連続する変更（ドラッグなど）を1つの Undo 単位にまとめ始める。
    pub fn begin(&mut self) {
        self.0.begin();
    }

    /// まとめた変更を確定する。
    pub fn commit(&mut self) {
        self.0.commit();
    }

    #[wasm_bindgen(js_name = moveTo)]
    pub fn move_to(&mut self, id: &str, x: f32, y: f32) -> Result<(), JsError> {
        self.0.move_to(id, x, y).map_err(js_err)
    }

    /// 複数の要素をまとめてずらす。動かした後の位置を [x0, y0, x1, y1, ...] で返す。
    #[wasm_bindgen(js_name = moveBy)]
    pub fn move_by(&mut self, ids: Vec<String>, dx: f32, dy: f32) -> Result<Vec<f32>, JsError> {
        self.0.move_by(&ids, dx, dy).map_err(js_err)
    }

    #[wasm_bindgen(js_name = setFixedWidth)]
    pub fn set_fixed_width(&mut self, id: &str, width: f32) -> Result<(), JsError> {
        self.0.set_fixed_width(id, width).map_err(js_err)
    }

    pub fn undo(&mut self) -> bool {
        self.0.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.0.redo()
    }

    /// 保存形式の JSON に書き出す。
    #[wasm_bindgen(js_name = toJson)]
    pub fn to_json(&self) -> String {
        sd_core::to_json(self.0.document())
    }
}
