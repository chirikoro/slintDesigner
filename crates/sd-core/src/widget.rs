//! 同梱部品の決まりごと: 部品ごとの部位と状態、既定の見た目、状態の組み合わせ。

use crate::color::Color;
use crate::model::{Border, Node, NodeKind, Padding, PartStyle, Shadow, Sizing, Widget, WidgetKind};
use std::collections::BTreeMap;

impl WidgetKind {
    /// 部位の名前。先頭が部品そのもの（スライダーは除く）。
    pub fn parts(self) -> &'static [&'static str] {
        match self {
            Self::Button => &["body", "label"],
            Self::Switch => &["track", "knob"],
            Self::Checkbox => &["box", "check"],
            Self::TextInput => &["field", "text", "placeholder"],
            Self::Slider => &["track", "fill", "knob"],
        }
    }

    /// 通常以外の状態の名前。
    pub fn states(self) -> &'static [&'static str] {
        match self {
            Self::Button | Self::Slider => &["hover", "pressed", "disabled"],
            Self::Switch | Self::Checkbox => &["on", "hover", "pressed", "disabled"],
            Self::TextInput => &["focused", "disabled"],
        }
    }

    /// 部位を描く Slint の要素の、部品の ID に付ける接尾辞。`None` は部品そのもの。
    pub fn element(self, part: &str) -> Option<&'static str> {
        match (self, part) {
            (Self::Button, "label") => Some("label"),
            (Self::Switch | Self::Slider, "knob") => Some("knob"),
            (Self::Checkbox, "check") => Some("check"),
            (Self::TextInput, "text") => Some("input"),
            (Self::TextInput, "placeholder") => Some("placeholder"),
            (Self::Slider, "track") => Some("track"),
            (Self::Slider, "fill") => Some("fill"),
            _ => None,
        }
    }

    /// 部品の中で使う要素の ID の接尾辞（ID の重複を調べるため）。
    pub fn element_suffixes(self) -> &'static [&'static str] {
        match self {
            Self::Button => &["ta", "label"],
            Self::Switch => &["ta", "knob"],
            Self::Checkbox => &["ta", "check"],
            Self::TextInput => &["input", "placeholder"],
            Self::Slider => &["ta", "track", "fill", "knob"],
        }
    }

    /// 新しく置くときの大きさ。
    pub fn default_size(self) -> (f32, f32) {
        match self {
            Self::Button => (120.0, 40.0),
            Self::Switch => (44.0, 24.0),
            Self::Checkbox => (20.0, 20.0),
            Self::TextInput => (240.0, 36.0),
            Self::Slider => (200.0, 24.0),
        }
    }

    /// 部位の既定の見た目（通常）。
    pub fn default_part(self, part: &str) -> PartStyle {
        let fill = |c: Color| Some(c.into());
        let blue = Color::rgb(0x25, 0x63, 0xeb);
        let white = Color::rgb(255, 255, 255);
        let shadow = Some(Shadow { x: 0.0, y: 1.0, blur: 3.0, color: Color { r: 0, g: 0, b: 0, a: 0x40 } });
        match (self, part) {
            (Self::Button, "body") => {
                PartStyle { fill: fill(blue), corner_radius: Some(8.0), ..Default::default() }
            }
            (Self::Button, "label") => PartStyle {
                color: Some(white),
                font_size: Some(14.0),
                font_weight: Some(700),
                ..Default::default()
            },
            (Self::Switch, "track") => PartStyle {
                fill: fill(Color::rgb(0xd1, 0xd5, 0xdb)),
                corner_radius: Some(12.0),
                ..Default::default()
            },
            (Self::Switch, "knob") => PartStyle {
                fill: fill(white),
                corner_radius: Some(10.0),
                size: Some(20.0),
                shadow,
                ..Default::default()
            },
            (Self::Checkbox, "box") => PartStyle {
                fill: fill(white),
                corner_radius: Some(4.0),
                border: Some(Border { width: 1.5, color: Color::rgb(0x9c, 0xa3, 0xaf) }),
                ..Default::default()
            },
            (Self::Checkbox, "check") => {
                PartStyle { color: Some(white), stroke_width: Some(2.0), ..Default::default() }
            }
            (Self::TextInput, "field") => PartStyle {
                fill: fill(white),
                corner_radius: Some(6.0),
                border: Some(Border { width: 1.0, color: Color::rgb(0xd1, 0xd5, 0xdb) }),
                ..Default::default()
            },
            (Self::TextInput, "text") => PartStyle {
                color: Some(Color::rgb(0x11, 0x18, 0x27)),
                font_size: Some(14.0),
                font_weight: Some(400),
                ..Default::default()
            },
            (Self::TextInput, "placeholder") => {
                PartStyle { color: Some(Color::rgb(0x9c, 0xa3, 0xaf)), ..Default::default() }
            }
            (Self::Slider, "track") => PartStyle {
                fill: fill(Color::rgb(0xe5, 0xe7, 0xeb)),
                corner_radius: Some(2.0),
                size: Some(4.0),
                ..Default::default()
            },
            (Self::Slider, "fill") => {
                PartStyle { fill: fill(blue), corner_radius: Some(2.0), ..Default::default() }
            }
            (Self::Slider, "knob") => PartStyle {
                fill: fill(white),
                corner_radius: Some(9.0),
                size: Some(18.0),
                border: Some(Border { width: 1.0, color: Color::rgb(0xd1, 0xd5, 0xdb) }),
                shadow,
                ..Default::default()
            },
            _ => PartStyle::default(),
        }
    }

    /// 状態ごとの既定の差分（新しく置くときに使う）。
    pub fn default_state(self, state: &str, part: &str) -> Option<PartStyle> {
        let fill = |c: Color| PartStyle { fill: Some(c.into()), ..Default::default() };
        let blue = Color::rgb(0x25, 0x63, 0xeb);
        Some(match (self, state, part) {
            (Self::Button, "hover", "body") => fill(Color::rgb(0x1d, 0x4e, 0xd8)),
            (Self::Button, "pressed", "body") => fill(Color::rgb(0x1e, 0x40, 0xaf)),
            (Self::Button, "disabled", "body") => fill(Color::rgb(0x93, 0xc5, 0xfd)),
            (Self::Switch, "on", "track") => fill(blue),
            (Self::Switch, "disabled", "track") => fill(Color::rgb(0xe5, 0xe7, 0xeb)),
            (Self::Checkbox, "on", "box") => PartStyle {
                fill: Some(blue.into()),
                border: Some(Border { width: 1.5, color: blue }),
                ..Default::default()
            },
            (Self::Checkbox, "hover", "box") => {
                PartStyle { border: Some(Border { width: 1.5, color: blue }), ..Default::default() }
            }
            (Self::TextInput, "focused", "field") => {
                PartStyle { border: Some(Border { width: 1.0, color: blue }), ..Default::default() }
            }
            (Self::TextInput, "disabled", "field") => fill(Color::rgb(0xf3, 0xf4, 0xf6)),
            (Self::Slider, "disabled", "fill") => fill(Color::rgb(0x93, 0xc5, 0xfd)),
            _ => return None,
        })
    }
}

impl Widget {
    /// 新しく置く部品。状態ごとの既定の差分も入れておく（利用者が見て、変えられるように）。
    pub fn new(kind: WidgetKind) -> Self {
        let mut states = BTreeMap::new();
        for state in kind.states() {
            let parts: BTreeMap<String, PartStyle> = kind
                .parts()
                .iter()
                .filter_map(|p| kind.default_state(state, p).map(|s| (p.to_string(), s)))
                .collect();
            if !parts.is_empty() {
                states.insert(state.to_string(), parts);
            }
        }
        let (text, placeholder, padding) = match kind {
            WidgetKind::Button => ("ボタン", "", Padding { top: 0.0, right: 16.0, bottom: 0.0, left: 16.0 }),
            WidgetKind::TextInput => {
                ("", "入力してください", Padding { top: 0.0, right: 10.0, bottom: 0.0, left: 10.0 })
            }
            _ => ("", "", Padding::default()),
        };
        Self {
            widget: kind,
            parts: BTreeMap::new(),
            states,
            text: text.into(),
            placeholder: placeholder.into(),
            checked: false,
            min: 0.0,
            max: 100.0,
            value: if kind == WidgetKind::Slider { 50.0 } else { 0.0 },
            enabled: true,
            padding,
        }
    }

    /// 新しく置く部品の要素。
    pub fn new_node(kind: WidgetKind, id: String) -> Node {
        let (w, h) = kind.default_size();
        Node {
            id,
            name: String::new(),
            x: 0.0,
            y: 0.0,
            width: Sizing::Fixed(w),
            height: Sizing::Fixed(h),
            opacity: 1.0,
            expose: Vec::new(),
            style_refs: Default::default(),
            kind: NodeKind::Widget(Self::new(kind)),
        }
    }

    /// 通常の見た目（既定値に、文書で指定した値を重ねたもの）。
    pub fn part(&self, part: &str) -> PartStyle {
        let base = self.widget.default_part(part);
        match self.parts.get(part) {
            Some(p) => base.merged(p),
            None => base,
        }
    }

    /// 状態を順に重ねた見た目。
    pub fn part_in(&self, states: &[&str], part: &str) -> PartStyle {
        let mut style = self.part(part);
        for s in states {
            if let Some(p) = self.states.get(*s).and_then(|m| m.get(part)) {
                style = style.merged(p);
            }
        }
        style
    }
}

/// Slint の `states` に書く状態の組み合わせ。前にあるほど優先される。
/// (Slint での名前, 条件の種類, 重ねる状態)
pub(crate) fn combinations(kind: WidgetKind) -> Vec<(&'static str, Vec<Cond>, Vec<&'static str>)> {
    use Cond::*;
    match kind {
        WidgetKind::Button | WidgetKind::Slider => vec![
            ("disabled", vec![Disabled], vec!["disabled"]),
            ("pressed", vec![Pressed], vec!["pressed"]),
            ("hover", vec![Hover], vec!["hover"]),
        ],
        WidgetKind::Switch | WidgetKind::Checkbox => vec![
            ("disabled-on", vec![Disabled, On], vec!["on", "disabled"]),
            ("disabled", vec![Disabled], vec!["disabled"]),
            ("pressed-on", vec![Pressed, On], vec!["on", "pressed"]),
            ("pressed", vec![Pressed], vec!["pressed"]),
            ("hover-on", vec![Hover, On], vec!["on", "hover"]),
            ("hover", vec![Hover], vec!["hover"]),
            ("on", vec![On], vec!["on"]),
        ],
        WidgetKind::TextInput => {
            vec![("disabled", vec![Disabled], vec!["disabled"]), ("focused", vec![Focused], vec!["focused"])]
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Cond {
    Disabled,
    Pressed,
    Hover,
    On,
    Focused,
}

impl Cond {
    pub(crate) fn expr(self, id: &str) -> String {
        match self {
            Self::Disabled => format!("!{id}.enabled"),
            Self::Pressed => format!("{id}-ta.pressed"),
            Self::Hover => format!("{id}-ta.has-hover"),
            Self::On => format!("{id}.checked"),
            Self::Focused => format!("{id}-input.has-focus"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, FORMAT_VERSION, Frame, Layout, Shape, SlintOptions, to_slint, validate};

    /// どの部品も、新しく置いたままで検証を通り、書き出せる。
    #[test]
    fn new_widgets_are_valid() {
        let kinds = [
            WidgetKind::Button,
            WidgetKind::Switch,
            WidgetKind::Checkbox,
            WidgetKind::TextInput,
            WidgetKind::Slider,
        ];
        let children = kinds.iter().enumerate().map(|(i, k)| Widget::new_node(*k, format!("w{i}"))).collect();
        let root = Node {
            id: "page".into(),
            name: String::new(),
            x: 0.0,
            y: 0.0,
            width: Sizing::Fixed(400.0),
            height: Sizing::Fixed(400.0),
            opacity: 1.0,
            expose: Vec::new(),
            style_refs: Default::default(),
            kind: NodeKind::Frame(Frame {
                shape: Shape::default(),
                clip: false,
                layout: Layout::Free,
                children,
            }),
        };
        let doc = Document {
            version: FORMAT_VERSION,
            name: "W".into(),
            font_family: None,
            fonts: Vec::new(),
            styles: Default::default(),
            root,
        };
        assert!(validate(&doc).is_empty(), "{:?}", validate(&doc));
        let out = to_slint(&doc, &SlintOptions::default()).unwrap();
        assert!(out.contains("hover when w0-ta.has-hover :"), "{out}");
        assert!(out.contains("on when w1.checked :"), "{out}");
    }

    #[test]
    fn states_merge_in_order() {
        let mut w = Widget::new(WidgetKind::Switch);
        w.states
            .entry("hover".into())
            .or_default()
            .insert("track".into(), PartStyle { corner_radius: Some(2.0), ..Default::default() });
        let s = w.part_in(&["on", "hover"], "track");
        assert_eq!(s.fill, Some(Color::rgb(0x25, 0x63, 0xeb).into()), "オンの色");
        assert_eq!(s.corner_radius, Some(2.0), "ホバーの差分を重ねる");
        assert_eq!(w.part("track").corner_radius, Some(12.0), "通常は既定値");
    }

    #[test]
    fn derived_ids_must_not_collide() {
        let mut doc: Document = crate::from_json(
            r##"{ "version": 1, "name": "W", "root": { "id": "page", "width": {"fixed": 100}, "height": {"fixed": 100}, "type": "frame",
                  "children": [ { "id": "s", "width": {"fixed": 44}, "height": {"fixed": 24}, "type": "widget", "widget": "switch" },
                                { "id": "s-knob", "width": {"fixed": 4}, "height": {"fixed": 4}, "type": "rect" } ] } }"##,
        )
        .unwrap();
        assert!(!validate(&doc).is_empty());
        doc.root.children_mut().unwrap().pop();
        assert!(validate(&doc).is_empty());
    }
}
