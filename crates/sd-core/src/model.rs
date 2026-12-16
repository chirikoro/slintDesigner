//! 保存形式（バージョン番号付きの JSON）と同じ形のデータモデル。
//!
//! 技術検証用の最小版。状態、公開する接点、共有スタイルは後の段階で足す。

use crate::color::Color;
use serde::{Deserialize, Serialize};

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
    /// 最上位の要素。サイズ固定のフレームに限る。
    pub root: Node,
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
    #[serde(flatten)]
    pub kind: NodeKind,
}

impl Node {
    pub fn children(&self) -> &[Node] {
        match &self.kind {
            NodeKind::Frame(f) => &f.children,
            _ => &[],
        }
    }

    pub fn sizing(&self, axis: Axis) -> Sizing {
        match axis {
            Axis::Horizontal => self.width,
            Axis::Vertical => self.height,
        }
    }

    /// 子の大きさから自分の大きさを決められるか（「内容に合わせる」が使えるか）。
    pub fn can_hug(&self) -> bool {
        match &self.kind {
            NodeKind::Text(_) => true,
            NodeKind::Frame(f) => matches!(f.layout, Layout::Stack(_)),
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
}

/// 子要素を持てる枠。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corner_radius: f32,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Color>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corner_radius: f32,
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Image {
    /// 文書からの相対パス。
    pub src: String,
}

fn default_weight() -> u16 {
    400
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
