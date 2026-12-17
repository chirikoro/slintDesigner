//! 書き出す前に、モデルが Slint で表現できる形かを確かめる。

use crate::model::*;
use crate::style::{self, RefError, Slot};
use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    /// 問題のある要素。文書全体の問題なら `None`。
    pub node_id: Option<String>,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.node_id {
            Some(id) => write!(f, "[{id}] {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

/// 要素の親の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parent {
    Root,
    Free,
    Stack(Axis),
}

impl Parent {
    pub(crate) fn of(frame: &Frame) -> Self {
        match &frame.layout {
            Layout::Free => Self::Free,
            Layout::Stack(s) => Self::Stack(s.direction),
        }
    }
}

/// Slint で要素 ID に使えない語。
const RESERVED: &[&str] = &["root", "parent", "self", "true", "false"];

/// 書き出すコンポーネント（Rectangle を継承する）がすでに持つプロパティ。公開名には使えない。
const BUILTIN_PROPS: &[&str] = &[
    "x",
    "y",
    "z",
    "width",
    "height",
    "background",
    "opacity",
    "visible",
    "clip",
    "absolute-position",
    "preferred-width",
    "preferred-height",
    "min-width",
    "max-width",
    "min-height",
    "max-height",
    "horizontal-stretch",
    "vertical-stretch",
    "col",
    "row",
    "colspan",
    "rowspan",
    "cache-rendering-hint",
    "dialog-button-role",
    "forward-focus",
];
const BUILTIN_PREFIXES: &[&str] =
    &["border-", "drop-shadow-", "accessible-", "rotation-", "transform-", "sdp-"];

/// 公開名として使えるか。
pub fn is_expose_name(name: &str) -> bool {
    let n = name.replace('_', "-");
    is_ident(name)
        && !RESERVED.contains(&n.as_str())
        && !BUILTIN_PROPS.contains(&n.as_str())
        && !BUILTIN_PREFIXES.iter().any(|p| n.starts_with(p))
}

/// 共有スタイルの名前として使えるか。
pub fn is_style_name(name: &str) -> bool {
    is_ident(name) && !RESERVED.contains(&name.replace('_', "-").as_str())
}

pub fn validate(doc: &Document) -> Vec<Issue> {
    let mut v =
        Validator { issues: Vec::new(), ids: HashSet::new(), exposed: HashSet::new(), styles: &doc.styles };

    if doc.version != FORMAT_VERSION {
        v.doc_issue(format!(
            "保存形式のバージョン {} には対応していません（対応: {FORMAT_VERSION}）",
            doc.version
        ));
    }
    if !is_ident(&doc.name) {
        v.doc_issue(format!("コンポーネント名 {:?} は Slint の名前として使えません", doc.name));
    }
    if doc.font_family.as_deref().is_some_and(|f| f.trim().is_empty()) {
        v.doc_issue("フォント名が空です".into());
    }
    let mut fonts = HashSet::new();
    for f in &doc.fonts {
        if f.trim().is_empty() {
            v.doc_issue("フォントファイルの場所が空です".into());
        } else if !fonts.insert(f) {
            v.doc_issue(format!("フォントファイル {f:?} が2回加えられています"));
        }
    }
    if !matches!(doc.root.kind, NodeKind::Frame(_)) {
        v.issue(&doc.root, "最上位の要素はフレームにしてください");
    }
    if !matches!(doc.root.width, Sizing::Fixed(_)) || !matches!(doc.root.height, Sizing::Fixed(_)) {
        v.issue(&doc.root, "最上位のフレームは、幅と高さを固定にしてください");
    }
    v.styles();
    v.node(&doc.root, Parent::Root);
    v.issues
}

struct Validator<'a> {
    issues: Vec<Issue>,
    ids: HashSet<String>,
    /// 使われた公開名（_ を - にそろえたもの）
    exposed: HashSet<String>,
    styles: &'a Styles,
}

impl Validator<'_> {
    fn styles(&mut self) {
        let mut ids = HashSet::new();
        let mut names = HashSet::new();
        let all =
            self.styles.colors.iter().map(|s| (&s.id, &s.name, s.values.keys().collect::<Vec<_>>(), "色"));
        let all = all.chain(
            self.styles.texts.iter().map(|s| (&s.id, &s.name, s.values.keys().collect::<Vec<_>>(), "文字")),
        );
        let mut issues = Vec::new();
        for (id, name, themes, kind) in all {
            if id.is_empty() || !ids.insert(id) {
                issues.push(format!("{kind}スタイル「{name}」の ID が空か、重複しています"));
            }
            if !is_style_name(name) {
                issues.push(format!(
                    "スタイル名「{name}」は使えません（英字で始め、英数字と - だけを使ってください）"
                ));
            } else if !names.insert(name.replace('_', "-")) {
                issues.push(format!("スタイル名「{name}」が重複しています"));
            }
            if themes != [DEFAULT_THEME] {
                issues.push(format!(
                    "{kind}スタイル「{name}」の値は、テーマ「{DEFAULT_THEME}」の値を1つだけ持ってください"
                ));
            }
        }
        for s in &self.styles.colors {
            if let Some(Paint::LinearGradient { linear_gradient: g }) = s.value()
                && let Some(m) = gradient_issue(g)
            {
                issues.push(format!("色スタイル「{}」: {m}", s.name));
            }
        }
        for s in &self.styles.texts {
            if let Some(v) = s.value() {
                if !(v.font_size.is_finite() && v.font_size > 0.0) {
                    issues.push(format!("文字スタイル「{}」: 文字サイズは 0 より大きくしてください", s.name));
                }
                if !(100..=900).contains(&v.font_weight) {
                    issues.push(format!("文字スタイル「{}」: 文字の太さは 100〜900 にしてください", s.name));
                }
            }
        }
        for m in issues {
            self.doc_issue(m);
        }
    }

    /// 要素が使っている共有スタイル。
    fn style_refs(&mut self, n: &Node) {
        for (key, id) in &n.style_refs {
            let Some(slot) = Slot::parse(key).filter(|s| s.allowed_in(n)) else {
                self.issue(n, format!("この要素の「{key}」には共有スタイルを使えません"));
                continue;
            };
            let label = slot.field.label();
            match style::resolve(self.styles, slot.field, id) {
                Err(RefError::Missing) => {
                    self.issue(n, format!("{label}に使っている共有スタイルがありません"))
                }
                Err(RefError::Kind) => self.issue(
                    n,
                    format!(
                        "{label}には、この共有スタイルを使えません（グラデーションは塗りにだけ使えます）"
                    ),
                ),
                // 値は書き写して持つ。書き写せない（枠線がないのに枠線の色など）ときだけ問題にする
                Ok(v) if !style::set(&mut n.clone(), slot, &v) => {
                    self.issue(n, format!("{label}がないため、共有スタイルを使えません"))
                }
                Ok(_) => {}
            }
        }
    }

    fn doc_issue(&mut self, message: String) {
        self.issues.push(Issue { node_id: None, message });
    }

    fn issue(&mut self, node: &Node, message: impl Into<String>) {
        self.issues.push(Issue { node_id: Some(node.id.clone()), message: message.into() });
    }

    fn node(&mut self, n: &Node, parent: Parent) {
        if !is_ident(&n.id) || RESERVED.contains(&n.id.as_str()) {
            self.issue(n, "ID は英字か _ で始め、英数字・-・_ だけを使ってください");
        }
        // Slint の識別子では _ と - が同じ文字として扱われる。
        if !self.ids.insert(n.id.replace('_', "-")) {
            self.issue(n, "ID が重複しています（_ と - は同じ文字として扱われます）");
        }
        if !n.x.is_finite() || !n.y.is_finite() {
            self.issue(n, "位置が数値ではありません");
        }
        if !(0.0..=1.0).contains(&n.opacity) {
            self.issue(n, "不透明度は 0〜1 にしてください");
        }

        for axis in [Axis::Horizontal, Axis::Vertical] {
            self.sizing(n, axis, parent);
        }
        self.expose(n, parent);
        self.style_refs(n);

        match &n.kind {
            NodeKind::Frame(f) => {
                self.shape(n, &f.shape);
                if let Layout::Stack(s) = &f.layout {
                    self.non_negative(n, s.spacing, "間隔");
                    let p = s.padding;
                    for (v, label) in
                        [(p.top, "上余白"), (p.right, "右余白"), (p.bottom, "下余白"), (p.left, "左余白")]
                    {
                        self.non_negative(n, v, label);
                    }
                }
                let child_parent = Parent::of(f);
                for c in &f.children {
                    self.node(c, child_parent);
                }
            }
            NodeKind::Rect(r) => self.shape(n, &r.shape),
            NodeKind::Text(t) => {
                if !(t.font_size.is_finite() && t.font_size > 0.0) {
                    self.issue(n, "文字サイズは 0 より大きくしてください");
                }
                if !(100..=900).contains(&t.font_weight) {
                    self.issue(n, "文字の太さは 100〜900 にしてください");
                }
                if t.wrap && n.width == Sizing::Hug {
                    self.issue(n, "折り返す文字は、幅を「内容に合わせる」以外にしてください");
                }
            }
            NodeKind::Widget(w) => self.widget(n, w),
            NodeKind::Image(i) => {
                if i.src.is_empty() || i.src.starts_with('/') || i.src.contains('\\') {
                    self.issue(n, "画像は文書からの相対パス（/ 区切り）で指定してください");
                }
            }
        }
    }

    fn expose(&mut self, n: &Node, parent: Parent) {
        if parent == Parent::Root && !n.expose.is_empty() {
            self.issue(n, "最上位のフレームは公開できません");
        }
        let mut targets = HashSet::new();
        for e in &n.expose {
            if !n.expose_targets().contains(&e.target) {
                self.issue(n, format!("この要素では「{}」を公開できません", e.target.label()));
            }
            if !targets.insert(e.target) {
                self.issue(n, format!("「{}」が2回公開されています", e.target.label()));
            }
            if !is_expose_name(&e.name) {
                self.issue(
                    n,
                    format!("公開名「{}」は使えません（英字で始め、英数字と - だけを使い、Slint が使っている名前は避けてください）", e.name),
                );
            } else if !self.exposed.insert(e.name.replace('_', "-")) {
                self.issue(n, format!("公開名「{}」が重複しています", e.name));
            }
        }
    }

    fn sizing(&mut self, n: &Node, axis: Axis, parent: Parent) {
        let label = match axis {
            Axis::Horizontal => "幅",
            Axis::Vertical => "高さ",
        };
        match n.sizing(axis) {
            Sizing::Fixed(v) => self.non_negative(n, v, label),
            Sizing::Hug if !n.can_hug() => {
                self.issue(n, format!("この要素の{label}は「内容に合わせる」にできません"))
            }
            Sizing::Fill if !matches!(parent, Parent::Stack(_)) => {
                self.issue(n, format!("{label}の「広げる」は、縦並び・横並びの中でだけ使えます"))
            }
            Sizing::Hug | Sizing::Fill => {}
        }
    }

    fn widget(&mut self, n: &Node, w: &Widget) {
        let k = w.widget;
        // 部品の中で使う要素の ID も、ほかの要素の ID と重ならないようにする
        for suffix in k.element_suffixes() {
            if !self.ids.insert(format!("{}-{suffix}", n.id.replace('_', "-"))) {
                self.issue(
                    n,
                    format!("部品の中で使う ID「{}-{suffix}」が、ほかの要素の ID と重複しています", n.id),
                );
            }
        }
        for part in w.parts.keys() {
            if !k.parts().contains(&part.as_str()) {
                self.issue(n, format!("この部品に「{part}」という部位はありません"));
            }
        }
        for (state, parts) in &w.states {
            if !k.states().contains(&state.as_str()) {
                self.issue(n, format!("この部品に「{state}」という状態はありません"));
            }
            for part in parts.keys() {
                if !k.parts().contains(&part.as_str()) {
                    self.issue(n, format!("この部品に「{part}」という部位はありません"));
                }
            }
        }
        let styles =
            k.parts().iter().map(|p| w.part(p)).chain(w.states.values().flat_map(|m| m.values().cloned()));
        for st in styles {
            let shape = Shape {
                fill: st.fill.clone(),
                corner_radius: st.corner_radius.unwrap_or(0.0),
                border: st.border,
                shadow: st.shadow,
            };
            self.shape(n, &shape);
            if st.font_size.is_some_and(|f| !(f.is_finite() && f > 0.0)) {
                self.issue(n, "文字サイズは 0 より大きくしてください");
            }
            if st.font_weight.is_some_and(|f| !(100..=900).contains(&f)) {
                self.issue(n, "文字の太さは 100〜900 にしてください");
            }
            for (v, label) in [(st.size, "大きさ"), (st.stroke_width, "線の太さ")] {
                if let Some(v) = v {
                    self.non_negative(n, v, label);
                }
            }
        }
        let p = w.padding;
        for (v, label) in [(p.top, "上余白"), (p.right, "右余白"), (p.bottom, "下余白"), (p.left, "左余白")]
        {
            self.non_negative(n, v, label);
        }
        if k == WidgetKind::Slider {
            if !(w.min.is_finite() && w.max.is_finite() && w.min < w.max) {
                self.issue(n, "スライダーの最大は、最小より大きくしてください");
            } else if !(w.min..=w.max).contains(&w.value) {
                self.issue(n, "スライダーの値は、最小と最大の間にしてください");
            }
        }
    }

    fn shape(&mut self, n: &Node, s: &Shape) {
        self.non_negative(n, s.corner_radius, "角丸");
        if let Some(b) = s.border {
            self.non_negative(n, b.width, "枠線の太さ");
        }
        if let Some(sh) = s.shadow {
            self.non_negative(n, sh.blur, "影のぼかし");
            if !sh.x.is_finite() || !sh.y.is_finite() {
                self.issue(n, "影の位置が数値ではありません");
            }
        }
        if let Some(Paint::LinearGradient { linear_gradient: g }) = &s.fill
            && let Some(m) = gradient_issue(g)
        {
            self.issue(n, m);
        }
    }

    fn non_negative(&mut self, n: &Node, v: f32, label: &str) {
        if !(v.is_finite() && v >= 0.0) {
            self.issue(n, format!("{label}は 0 以上の数値にしてください"));
        }
    }
}

fn gradient_issue(g: &LinearGradient) -> Option<&'static str> {
    if g.stops.len() < 2 {
        return Some("グラデーションには色を2つ以上指定してください");
    }
    if !g.angle.is_finite() {
        return Some("グラデーションの角度が数値ではありません");
    }
    let in_order = g.stops.windows(2).all(|w| w[0].position <= w[1].position);
    if !in_order || g.stops.iter().any(|s| !(0.0..=1.0).contains(&s.position)) {
        return Some("グラデーションの位置は 0〜1 の範囲で、小さい順に並べてください");
    }
    None
}

/// Slint の識別子として使えるか。
pub fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    fn text(id: &str, width: Sizing) -> Node {
        Node {
            id: id.into(),
            name: String::new(),
            x: 0.0,
            y: 0.0,
            width,
            height: Sizing::Hug,
            opacity: 1.0,
            expose: Vec::new(),
            style_refs: Default::default(),
            kind: NodeKind::Text(Text {
                text: "a".into(),
                font_size: 14.0,
                font_weight: 400,
                color: Color::rgb(0, 0, 0),
                wrap: false,
                align: TextAlign::Left,
            }),
        }
    }

    fn doc(layout: Layout, children: Vec<Node>) -> Document {
        Document {
            version: FORMAT_VERSION,
            name: "Page".into(),
            font_family: None,
            fonts: Vec::new(),
            styles: Styles::default(),
            root: Node {
                id: "page".into(),
                name: String::new(),
                x: 0.0,
                y: 0.0,
                width: Sizing::Fixed(100.0),
                height: Sizing::Fixed(100.0),
                opacity: 1.0,
                expose: Vec::new(),
                style_refs: Default::default(),
                kind: NodeKind::Frame(Frame { shape: Shape::default(), clip: false, layout, children }),
            },
        }
    }

    fn messages(d: &Document) -> Vec<String> {
        validate(d).into_iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn accepts_valid_document() {
        assert!(validate(&doc(Layout::Free, vec![text("a", Sizing::Hug)])).is_empty());
    }

    #[test]
    fn rejects_duplicate_and_reserved_ids() {
        let m = messages(&doc(
            Layout::Free,
            vec![text("a", Sizing::Hug), text("a", Sizing::Hug), text("root", Sizing::Hug)],
        ));
        assert!(m.iter().any(|s| s.contains("[a] ID が重複")), "{m:?}");
        assert!(m.iter().any(|s| s.starts_with("[root] ID は")), "{m:?}");
    }

    #[test]
    fn underscore_and_dash_are_the_same_id() {
        let m = messages(&doc(Layout::Free, vec![text("a_b", Sizing::Hug), text("a-b", Sizing::Hug)]));
        assert!(m.iter().any(|s| s.starts_with("[a-b] ID が重複")), "{m:?}");
    }

    #[test]
    fn fill_only_inside_stack() {
        let free = messages(&doc(Layout::Free, vec![text("a", Sizing::Fill)]));
        assert!(free.iter().any(|s| s.contains("「広げる」")), "{free:?}");

        let stack = Layout::Stack(Stack {
            direction: Axis::Vertical,
            spacing: 0.0,
            padding: Padding::default(),
            align: MainAlign::Start,
        });
        assert!(validate(&doc(stack, vec![text("a", Sizing::Fill)])).is_empty());
    }

    #[test]
    fn rejects_hug_on_rect_and_wrap_without_width() {
        let mut rect = text("r", Sizing::Hug);
        rect.kind = NodeKind::Rect(Rect::default());
        let mut wrapped = text("w", Sizing::Hug);
        if let NodeKind::Text(t) = &mut wrapped.kind {
            t.wrap = true;
        }
        let m = messages(&doc(Layout::Free, vec![rect, wrapped]));
        assert!(m.iter().any(|s| s.starts_with("[r] この要素の幅")), "{m:?}");
        assert!(m.iter().any(|s| s.starts_with("[w] 折り返す")), "{m:?}");
    }

    #[test]
    fn expose_rules() {
        let mut a = text("a", Sizing::Hug);
        a.expose = vec![
            Expose { target: ExposeTarget::Text, name: "title".into() },
            Expose { target: ExposeTarget::Image, name: "pic".into() },
        ];
        let mut b = text("b", Sizing::Hug);
        b.expose = vec![
            Expose { target: ExposeTarget::Text, name: "title".into() },
            Expose { target: ExposeTarget::Visible, name: "width".into() },
        ];
        let mut c = text("c", Sizing::Hug);
        c.expose = vec![Expose { target: ExposeTarget::Visible, name: "c-shown".into() }];
        let m = messages(&doc(Layout::Free, vec![a, b, c]));
        assert_eq!(m.len(), 3, "{m:?}");
        assert!(m.iter().any(|s| s.starts_with("[a] この要素では")), "{m:?}");
        assert!(m.iter().any(|s| s.starts_with("[b] 公開名「title」が重複")), "{m:?}");
        assert!(m.iter().any(|s| s.starts_with("[b] 公開名「width」は使えません")), "{m:?}");
        assert!(!is_expose_name("border-color") && !is_expose_name("sdp_a") && is_expose_name("user-name"));
    }

    #[test]
    fn identifiers() {
        assert!(is_ident("save-button_2"));
        assert!(!is_ident("2nd"));
        assert!(!is_ident("保存"));
        assert!(!is_ident(""));
    }

    #[test]
    fn style_rules() {
        let d = crate::from_json(
            r##"{ "version": 1, "name": "P",
                  "styles": {
                    "colors": [ { "id": "c1", "name": "main", "values": { "default": "#000" } },
                                { "id": "c1", "name": "main", "values": { "dark": "#000" } },
                                { "id": "g", "name": "grad", "values": { "default": { "linear_gradient": { "angle": 0,
                                  "stops": [ { "color": "#fff", "position": 0 }, { "color": "#000", "position": 1 } ] } } } } ],
                    "texts": [ { "id": "t1", "name": "self", "values": { "default": { "font_size": 0 } } } ] },
                  "root": { "id": "page", "width": {"fixed": 100}, "height": {"fixed": 100}, "type": "frame",
                    "children": [
                      { "id": "t", "width": "hug", "height": "hug", "type": "text", "text": "a", "font_size": 12, "color": "#fff",
                        "style_refs": { "color": "g", "text": "nope", "fill": "c1" } },
                      { "id": "r", "width": {"fixed": 1}, "height": {"fixed": 1}, "type": "rect",
                        "style_refs": { "border": "c1" } } ] } }"##,
        )
        .unwrap();
        let m = messages(&d);
        for expected in [
            "色スタイル「main」の ID が空か、重複しています",
            "スタイル名「main」が重複しています",
            "色スタイル「main」の値は、テーマ「default」の値を1つだけ持ってください",
            "スタイル名「self」は使えません（英字で始め、英数字と - だけを使ってください）",
            "文字スタイル「self」: 文字サイズは 0 より大きくしてください",
            "[t] 色には、この共有スタイルを使えません（グラデーションは塗りにだけ使えます）",
            "[t] 文字に使っている共有スタイルがありません",
            "[t] この要素の「fill」には共有スタイルを使えません",
            "[r] 枠線の色がないため、共有スタイルを使えません",
        ] {
            assert!(m.iter().any(|x| x == expected), "{expected}\n---\n{m:#?}");
        }
    }
}
