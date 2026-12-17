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

    /// フォントファイルの中身を登録する。入っていた書体を
    /// `[{ "family": 書体名, "weight": 太さ, "italic": 斜体か }]` の JSON で返す（フォントでなければ空）。
    #[wasm_bindgen(js_name = registerFont)]
    pub fn register_font(&mut self, data: Vec<u8>) -> String {
        serde_json::to_string(&self.0.register_font(data)).expect("書体の一覧は JSON にできる")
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

    /// まとめている途中の変更をすべて取り消す。
    pub fn rollback(&mut self) {
        self.0.rollback();
    }

    /// 位置と大きさの決め方を変える。`width`・`height` は保存形式と同じ JSON（`{"fixed": 10}`、`"hug"`、`"fill"`）。
    #[wasm_bindgen(js_name = setGeometry)]
    pub fn set_geometry(
        &mut self,
        id: &str,
        x: f32,
        y: f32,
        width: &str,
        height: &str,
    ) -> Result<(), JsError> {
        let width = serde_json::from_str(width).map_err(js_err)?;
        let height = serde_json::from_str(height).map_err(js_err)?;
        self.0.set_geometry(id, sd_core::editor::Geometry { x, y, width, height }).map_err(js_err)
    }

    /// 子要素以外の値をまとめて置き換える。`json` は要素1つ分の保存形式（子要素は無視する）。
    pub fn update(&mut self, id: &str, json: &str) -> Result<(), JsError> {
        self.0.update(id, serde_json::from_str(json).map_err(js_err)?).map_err(js_err)
    }

    /// 共有スタイルの一覧を置き換える。`json` は保存形式の `styles`。使っている要素には新しい値が反映される。
    /// 消したスタイルを使っていた値は、今の値のままスタイルから外れる。
    #[wasm_bindgen(js_name = setStyles)]
    pub fn set_styles(&mut self, json: &str) -> Result<(), JsError> {
        self.0.set_styles(serde_json::from_str(json).map_err(js_err)?).map_err(js_err)
    }

    /// 要素（子要素を含む JSON）を `parent` の `index` 番目に入れる。
    pub fn insert(&mut self, parent: &str, index: usize, json: &str) -> Result<(), JsError> {
        self.0.insert(parent, index, serde_json::from_str(json).map_err(js_err)?).map_err(js_err)
    }

    pub fn remove(&mut self, id: &str) -> Result<(), JsError> {
        self.0.remove(id).map_err(js_err)
    }

    /// 要素を別の親や位置へ移す。`index` は取り除いた後の並びでの番号。
    #[wasm_bindgen(js_name = moveNode)]
    pub fn move_node(&mut self, id: &str, parent: &str, index: usize) -> Result<(), JsError> {
        self.0.move_node(id, parent, index).map_err(js_err)
    }

    /// 複製してすぐ後ろに置き、新しい ID を返す。
    pub fn duplicate(&mut self, id: &str) -> Result<String, JsError> {
        self.0.duplicate(id).map_err(js_err)
    }

    #[wasm_bindgen(js_name = newId)]
    pub fn new_id(&self, prefix: &str) -> String {
        self.0.new_id(prefix)
    }

    /// 親の ID。最上位なら undefined。
    #[wasm_bindgen(js_name = parentOf)]
    pub fn parent_of(&self, id: &str) -> Option<String> {
        self.0.parent_of(id).map(|(p, _)| p)
    }

    /// 親の中での番号。最上位なら undefined。
    #[wasm_bindgen(js_name = indexOf)]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.0.parent_of(id).map(|(_, i)| i)
    }

    #[wasm_bindgen(js_name = canUndo)]
    pub fn can_undo(&self) -> bool {
        self.0.can_undo()
    }

    #[wasm_bindgen(js_name = canRedo)]
    pub fn can_redo(&self) -> bool {
        self.0.can_redo()
    }

    /// 文書名（書き出すコンポーネント名）。
    #[wasm_bindgen(js_name = documentName)]
    pub fn document_name(&self) -> String {
        self.0.document().name.clone()
    }

    /// 文書の名前とフォント（`{ "name", "font_family", "fonts" }` の JSON）。
    #[wasm_bindgen(js_name = documentInfo)]
    pub fn document_info(&self) -> String {
        serde_json::to_string(&self.0.document().info()).expect("文書の設定は JSON にできる")
    }

    /// 文書の名前とフォントを変える。`json` は `documentInfo` と同じ形。
    #[wasm_bindgen(js_name = setInfo)]
    pub fn set_info(&mut self, json: &str) -> Result<(), JsError> {
        self.0.set_info(serde_json::from_str(json).map_err(js_err)?).map_err(js_err)
    }

    /// `.slint` を生成する。`font_imports` は生成ファイルから見たフォントファイルのパス。
    /// 書き出せない場合は、問題の一覧（改行区切り）をエラーにする。
    #[wasm_bindgen(js_name = toSlint)]
    pub fn to_slint(&self, asset_prefix: &str, font_imports: Vec<String>) -> Result<String, JsError> {
        let opts = sd_core::SlintOptions {
            asset_prefix: asset_prefix.into(),
            font_imports,
            probe: false,
            preview_window: false,
            embed_design: true,
        };
        sd_core::to_slint(self.0.document(), &opts).map_err(|issues| {
            let list: Vec<String> = issues.iter().map(|i| i.to_string()).collect();
            JsError::new(&list.join("\n"))
        })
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

    /// 要素1つ（子要素を含む）を保存形式の JSON にする。
    #[wasm_bindgen(js_name = nodeJson)]
    pub fn node_json(&self, id: &str) -> Option<String> {
        self.0.node(id).map(|n| serde_json::to_string(n).expect("Node は常に JSON にできる"))
    }

    /// 保存形式の JSON に書き出す。
    #[wasm_bindgen(js_name = toJson)]
    pub fn to_json(&self) -> String {
        sd_core::to_json(self.0.document())
    }
}

/// 同梱部品の部位の見た目を、状態を重ねて求める（JSON）。`states` はカンマ区切りの状態名。
/// 既定値の補完と状態の重ね方を、書き出しと同じ中核のコードで行うため。
#[wasm_bindgen(js_name = widgetPart)]
pub fn widget_part(node_json: &str, part: &str, states: &str) -> Result<String, JsError> {
    let node: sd_core::Node = serde_json::from_str(node_json).map_err(js_err)?;
    let sd_core::NodeKind::Widget(w) = &node.kind else {
        return Err(JsError::new("同梱部品ではありません"));
    };
    let states: Vec<&str> = states.split(',').filter(|s| !s.is_empty()).collect();
    Ok(serde_json::to_string(&w.part_in(&states, part)).expect("PartStyle は常に JSON にできる"))
}

/// チェック印の形（SVG の path と同じ書き方、24×24 の座標）。
#[wasm_bindgen(js_name = checkPath)]
pub fn check_path() -> String {
    sd_core::slint::CHECK_PATH.to_string()
}

/// 新しく置く同梱部品の要素（JSON）。`kind` は button、switch、checkbox、text_input、slider。
#[wasm_bindgen(js_name = newWidget)]
pub fn new_widget(kind: &str, id: &str) -> Result<String, JsError> {
    let kind: sd_core::WidgetKind =
        serde_json::from_value(serde_json::Value::String(kind.into())).map_err(js_err)?;
    Ok(serde_json::to_string(&sd_core::Widget::new_node(kind, id.into())).expect("Node は常に JSON にできる"))
}

/// 要素で公開できる対象。`[{"target": "text", "label": "文字", "kind": "in", "type": "string"}, ...]`
#[wasm_bindgen(js_name = exposeTargets)]
pub fn expose_targets(node_json: &str) -> Result<String, JsError> {
    let node: sd_core::Node = serde_json::from_str(node_json).map_err(js_err)?;
    let list: Vec<serde_json::Value> = node
        .expose_targets()
        .iter()
        .map(|&t| {
            let a = sd_core::Api::of(&node, &sd_core::Expose { target: t, name: String::new() });
            serde_json::json!({
                "target": t,
                "label": t.label(),
                "kind": match a.kind {
                    sd_core::ApiKind::In => "in",
                    sd_core::ApiKind::InOut => "in-out",
                    sd_core::ApiKind::Callback => "callback",
                },
                "type": a.ty,
            })
        })
        .collect();
    Ok(serde_json::Value::Array(list).to_string())
}

/// 公開名として使えるか（重複は確かめない）。
#[wasm_bindgen(js_name = isExposeName)]
pub fn is_expose_name(name: &str) -> bool {
    sd_core::validate::is_expose_name(name)
}

/// 文書名（書き出すコンポーネント名）として使えるか。
#[wasm_bindgen(js_name = isComponentName)]
pub fn is_component_name(name: &str) -> bool {
    sd_core::validate::is_ident(name)
}

/// 同梱しているフォント（`[{ "family", "label", "files", "license" }]` の JSON）。
#[wasm_bindgen(js_name = bundledFonts)]
pub fn bundled_fonts() -> String {
    serde_json::to_string(sd_core::BUNDLED_FONTS).expect("フォントの一覧は JSON にできる")
}

/// 共有スタイルの名前として使えるか（重複は確かめない）。
#[wasm_bindgen(js_name = isStyleName)]
pub fn is_style_name(name: &str) -> bool {
    sd_core::validate::is_style_name(name)
}

/// 書き出した `.slint` から、同梱したデザインを取り出す。
/// `{ "json": 文書の JSON, "edited": 書き出した後にコードが直されたか }` の JSON を返す。
#[wasm_bindgen(js_name = importSlint)]
pub fn import_slint(source: &str) -> Result<String, JsError> {
    let imported = sd_core::from_slint(source).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(serde_json::json!({ "json": sd_core::to_json(&imported.doc), "edited": imported.edited }).to_string())
}
