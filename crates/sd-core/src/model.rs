//! 保存形式（バージョン番号付きの JSON）と同じ形のデータモデル。

use crate::color::Color;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 保存形式のバージョン。形式を変えたら上げる。
pub const FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub version: u32,
    /// 書き出すコンポーネント名。
    pub name: String,
    /// 画面全体で使うフォント名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_family: Option<String>,
    /// 利用者が加えたフォントファイル。画像と同じく、文書のファイルからの相対パス。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<String>,
    /// 共有スタイル（色と文字）。
    #[serde(default, skip_serializing_if = "Styles::is_empty")]
    pub styles: Styles,
    /// 最上位の要素。サイズ固定のフレームに限る。
    pub root: Node,
}

/// 文書の名前とフォント（要素以外の、文書全体の設定）。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DocInfo {
    pub name: String,
    #[serde(default)]
    pub font_family: Option<String>,
    #[serde(default)]
    pub fonts: Vec<String>,
}

impl Document {
    pub fn info(&self) -> DocInfo {
        DocInfo { name: self.name.clone(), font_family: self.font_family.clone(), fonts: self.fonts.clone() }
    }

    pub fn set_info(&mut self, info: DocInfo) {
        self.name = info.name;
        self.font_family = info.font_family;
        self.fonts = info.fonts;
    }
}

/// 今のところ唯一のテーマ。スタイルの値は「テーマ名と値の組」で持ち、後でテーマを増やせるようにする。
pub const DEFAULT_THEME: &str = "default";

/// 共有スタイル。要素は `style_refs` で ID を指して使う。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Styles {
    /// 色（単色またはグラデーション）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<Style<Paint>>,
    /// 文字（大きさと太さ）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<Style<TextStyle>>,
}

impl Styles {
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty() && self.texts.is_empty()
    }

    pub fn color(&self, id: &str) -> Option<&Style<Paint>> {
        self.colors.iter().find(|s| s.id == id)
    }

    pub fn text(&self, id: &str) -> Option<&Style<TextStyle>> {
        self.texts.iter().find(|s| s.id == id)
    }
}

/// 共有スタイル 1つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Style<V> {
    /// 変わらない ID。要素からはこれで指す。
    pub id: String,
    /// 書き出すときの名前（`<文書名>Styles.<name>`）。変えても要素側は直さなくてよい。
    pub name: String,
    /// テーマ名 → 値。今は [`DEFAULT_THEME`] だけ。
    pub values: BTreeMap<String, V>,
}

impl<V> Style<V> {
    /// 今のテーマでの値。検証していない文書では無いこともある。
    pub fn value(&self) -> Option<&V> {
        self.values.get(DEFAULT_THEME)
    }
}

/// 文字スタイルの値。フォントは文書全体で1つ（`font_family`）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TextStyle {
    pub font_size: f32,
    #[serde(default = "default_weight")]
    pub font_weight: u16,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// 変わらない ID。書き出す `.slint` の要素 ID にも使う。
    pub id: String,
    /// レイヤーパネルに出す表示名。ID とは別に変えられる。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// 親が自由配置のときの位置。自動レイアウトの中では使わない。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub x: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub y: f32,
    pub width: Sizing,
    pub height: Sizing,
    /// 不透明度（0〜1）。子要素を含めた全体に掛かる。
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub opacity: f32,
    /// アプリとの接点。アプリ側のコードから読み書きできるようにする値と、知らせる操作。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expose: Vec<Expose>,
    /// 共有スタイルを使う値: 値の場所（例: `fill`、`parts.body.fill`、`states.hover.body.fill`）→ スタイルの ID。
    /// 値そのものも要素に書き写して持つ（描画はスタイルを見なくてよい）。場所の書き方は `style.rs`。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub style_refs: BTreeMap<String, String>,
    #[serde(flatten)]
    pub kind: NodeKind,
}

/// アプリとの接点 1つ。`name` は書き出すコンポーネントのプロパティ名（コールバック名）になる。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expose {
    pub target: ExposeTarget,
    /// 公開名。表示名や ID とは別に持ち、要素の ID を変えなくても変えられる。
    pub name: String,
}

/// 公開できる対象。要素の種類によって使えるものが決まる（[`Node::expose_targets`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExposeTarget {
    /// 文字（文字要素、ボタンの文字）。アプリから変えられる。
    Text,
    /// 画像。アプリから変えられる。
    Image,
    /// 表示/非表示。アプリから変えられる。
    Visible,
    /// 操作できるか（部品）。アプリから変えられる。
    Enabled,
    /// 押されたら知らせる（ボタン）。
    Clicked,
    /// 部品の現在の値（オン/オフ、入力された文字、数値）。利用者の操作でも変わる。
    Value,
}

impl ExposeTarget {
    /// 画面に出す名前。
    pub fn label(self) -> &'static str {
        match self {
            Self::Text => "文字",
            Self::Image => "画像",
            Self::Visible => "表示/非表示",
            Self::Enabled => "操作できるか",
            Self::Clicked => "押されたら知らせる",
            Self::Value => "現在の値",
        }
    }
}

impl Node {
    pub fn children(&self) -> &[Node] {
        match &self.kind {
            NodeKind::Frame(f) => &f.children,
            _ => &[],
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Node>> {
        match &mut self.kind {
            NodeKind::Frame(f) => Some(&mut f.children),
            _ => None,
        }
    }

    pub fn sizing(&self, axis: Axis) -> Sizing {
        match axis {
            Axis::Horizontal => self.width,
            Axis::Vertical => self.height,
        }
    }

    /// この要素で公開できる対象。
    pub fn expose_targets(&self) -> &'static [ExposeTarget] {
        use ExposeTarget::*;
        match &self.kind {
            NodeKind::Frame(_) | NodeKind::Rect(_) => &[Visible],
            NodeKind::Text(_) => &[Text, Visible],
            NodeKind::Image(_) => &[Image, Visible],
            NodeKind::Widget(w) => match w.widget {
                WidgetKind::Button => &[Text, Clicked, Enabled, Visible],
                _ => &[Value, Enabled, Visible],
            },
        }
    }

    /// 対象を公開しているときの公開名。
    pub fn exposed(&self, target: ExposeTarget) -> Option<&str> {
        self.expose.iter().find(|e| e.target == target).map(|e| e.name.as_str())
    }

    /// 子の大きさから自分の大きさを決められるか（「内容に合わせる」が使えるか）。
    pub fn can_hug(&self) -> bool {
        match &self.kind {
            NodeKind::Text(_) => true,
            NodeKind::Frame(f) => matches!(f.layout, Layout::Stack(_)),
            NodeKind::Widget(w) => w.widget == WidgetKind::Button,
            NodeKind::Rect(_) | NodeKind::Image(_) => false,
        }
    }
}

/// 縦横それぞれの大きさの決め方。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sizing {
    /// 固定（px）
    Fixed(f32),
    /// 内容に合わせる
    Hug,
    /// 親の自動レイアウトの中で広げる
    Fill,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NodeKind {
    Frame(Frame),
    Rect(Rect),
    Text(Text),
    Image(Image),
    /// 同梱部品（ボタン、スイッチなど）。動作は固定で、決まった部位の見た目を状態ごとに変えられる。
    Widget(Widget),
}

/// 同梱部品の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetKind {
    Button,
    Switch,
    Checkbox,
    TextInput,
    Slider,
}

/// 同梱部品。部位の見た目（`parts`）は、省いた値を部品ごとの既定値で補う。
/// 状態（`states`）には、通常との差分だけを持つ。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub widget: WidgetKind,
    /// 部位名 → 通常の見た目
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, PartStyle>,
    /// 状態名 → 部位名 → 通常との差分
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub states: BTreeMap<String, BTreeMap<String, PartStyle>>,
    /// ボタンの文字、入力欄の最初の文字
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// 入力欄が空のときの案内文
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    /// スイッチ・チェックボックスの最初の値
    #[serde(default, skip_serializing_if = "is_false")]
    pub checked: bool,
    /// スライダーの範囲と最初の値
    #[serde(default, skip_serializing_if = "is_zero")]
    pub min: f32,
    #[serde(default = "hundred", skip_serializing_if = "is_hundred")]
    pub max: f32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub value: f32,
    /// 最初から操作できるか
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    /// ボタン・入力欄の内側の余白
    #[serde(default, skip_serializing_if = "is_default")]
    pub padding: Padding,
}

/// 部位の見た目。すべて省略でき、省いた値は通常の見た目（または部品の既定値）を使う。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PartStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
    /// 文字やチェック印の色
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_weight: Option<u16>,
    /// つまみの大きさ、溝の太さ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    /// チェック印の線の太さ
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke_width: Option<f32>,
}

impl PartStyle {
    /// `over` で指定された値を上書きした見た目。
    pub fn merged(&self, over: &PartStyle) -> PartStyle {
        PartStyle {
            fill: over.fill.clone().or_else(|| self.fill.clone()),
            corner_radius: over.corner_radius.or(self.corner_radius),
            border: over.border.or(self.border),
            shadow: over.shadow.or(self.shadow),
            color: over.color.or(self.color),
            font_size: over.font_size.or(self.font_size),
            font_weight: over.font_weight.or(self.font_weight),
            size: over.size.or(self.size),
            stroke_width: over.stroke_width.or(self.stroke_width),
        }
    }
}

/// 四角形の見た目。フレームと四角形で共通。
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Shape {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Paint>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corner_radius: f32,
    /// 枠線。四角形の内側に描く。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Shadow>,
}

/// 塗り。単色または線形グラデーション。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Paint {
    Solid(Color),
    /// JSON では `{"linear_gradient": {...}}`。
    LinearGradient {
        linear_gradient: LinearGradient,
    },
}

impl From<Color> for Paint {
    fn from(c: Color) -> Self {
        Self::Solid(c)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearGradient {
    /// CSS と同じ向き。0 で下から上、90 で左から右。
    pub angle: f32,
    pub stops: Vec<GradientStop>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    pub color: Color,
    /// 0〜1
    pub position: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Border {
    pub width: f32,
    pub color: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Shadow {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub blur: f32,
    pub color: Color,
}

/// 子要素を持てる枠。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    #[serde(flatten)]
    pub shape: Shape,
    /// はみ出した子要素を切り取る。
    #[serde(default, skip_serializing_if = "is_false")]
    pub clip: bool,
    #[serde(default)]
    pub layout: Layout,
    #[serde(default)]
    pub children: Vec<Node>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Layout {
    /// 自由配置
    #[default]
    Free,
    /// 縦並び・横並び
    Stack(Stack),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stack {
    pub direction: Axis,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub spacing: f32,
    #[serde(default)]
    pub padding: Padding,
    /// 並べる方向の揃え。子に「広げる」があるときは使わない。
    #[serde(default)]
    pub align: MainAlign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    pub fn cross(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MainAlign {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Padding {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Rect {
    #[serde(flatten)]
    pub shape: Shape,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub text: String,
    pub font_size: f32,
    #[serde(default = "default_weight")]
    pub font_weight: u16,
    pub color: Color,
    /// 幅に収まらないとき折り返す。
    #[serde(default)]
    pub wrap: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub align: TextAlign,
}

/// 文字の横方向の揃え。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Image {
    /// 文書からの相対パス。
    pub src: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub fit: ImageFit,
}

/// 画像を枠に収める方法。CSS の object-fit と同じ意味。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    /// 縦横比を変えて枠いっぱいに伸ばす
    #[default]
    Fill,
    /// 縦横比を保って枠に収める
    Contain,
    /// 縦横比を保って枠を覆う（はみ出しは切り取る）
    Cover,
}

fn default_weight() -> u16 {
    400
}

fn hundred() -> f32 {
    100.0
}

fn is_hundred(v: &f32) -> bool {
    *v == 100.0
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

fn one() -> f32 {
    1.0
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

fn is_one(v: &f32) -> bool {
    *v == 1.0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
