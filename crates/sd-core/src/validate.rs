//! 書き出す前に、モデルが Slint で表現できる形かを確かめる。

use crate::model::*;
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

pub fn validate(doc: &Document) -> Vec<Issue> {
    let mut v = Validator { issues: Vec::new(), ids: HashSet::new() };

    if doc.version != FORMAT_VERSION {
        v.doc_issue(format!(
            "保存形式のバージョン {} には対応していません（対応: {FORMAT_VERSION}）",
            doc.version
        ));
    }
    if !is_ident(&doc.name) {
        v.doc_issue(format!("コンポーネント名 {:?} は Slint の名前として使えません", doc.name));
    }
    if !matches!(doc.root.kind, NodeKind::Frame(_)) {
        v.issue(&doc.root, "最上位の要素はフレームにしてください");
    }
    if !matches!(doc.root.width, Sizing::Fixed(_)) || !matches!(doc.root.height, Sizing::Fixed(_)) {
        v.issue(&doc.root, "最上位のフレームは、幅と高さを固定にしてください");
    }
    v.node(&doc.root, Parent::Root);
    v.issues
}

struct Validator {
    issues: Vec<Issue>,
    ids: HashSet<String>,
}

impl Validator {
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

        match &n.kind {
            NodeKind::Frame(f) => {
                self.shape(n, &f.shape);
                if let Layout::Stack(s) = &f.layout {
                    self.non_negative(n, s.spacing, "間隔");
                    let p = s.padding;
                    for (v, label) in [(p.top, "上余白"), (p.right, "右余白"), (p.bottom, "下余白"), (p.left, "左余白")] {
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
            Sizing::Fill if !matches!(parent, Parent::Stack(_)) => self.issue(
                n,
                format!("{label}の「広げる」は、縦並び・横並びの中でだけ使えます"),
            ),
            Sizing::Hug | Sizing::Fill => {}
        }
    }

    fn widget(&mut self, n: &Node, w: &Widget) {
        let k = w.widget;
        // 部品の中で使う要素の ID も、ほかの要素の ID と重ならないようにする
        for suffix in k.element_suffixes() {
            if !self.ids.insert(format!("{}-{suffix}", n.id.replace('_', "-"))) {
                self.issue(n, format!("部品の中で使う ID「{}-{suffix}」が、ほかの要素の ID と重複しています", n.id));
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
        let styles = k.parts().iter().map(|p| w.part(p)).chain(w.states.values().flat_map(|m| m.values().cloned()));
        for st in styles {
            let shape = Shape { fill: st.fill.clone(), corner_radius: st.corner_radius.unwrap_or(0.0), border: st.border, shadow: st.shadow };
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
        for (v, label) in [(p.top, "上余白"), (p.right, "右余白"), (p.bottom, "下余白"), (p.left, "左余白")] {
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
        if let Some(Paint::LinearGradient { linear_gradient: g }) = &s.fill {
            if g.stops.len() < 2 {
                self.issue(n, "グラデーションには色を2つ以上指定してください");
            }
            if !g.angle.is_finite() {
                self.issue(n, "グラデーションの角度が数値ではありません");
            }
            let in_order = g.stops.windows(2).all(|w| w[0].position <= w[1].position);
            if !in_order || g.stops.iter().any(|s| !(0.0..=1.0).contains(&s.position)) {
                self.issue(n, "グラデーションの位置は 0〜1 の範囲で、小さい順に並べてください");
            }
        }
    }

    fn non_negative(&mut self, n: &Node, v: f32, label: &str) {
        if !(v.is_finite() && v >= 0.0) {
            self.issue(n, format!("{label}は 0 以上の数値にしてください"));
        }
    }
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
            root: Node {
                id: "page".into(),
                name: String::new(),
                x: 0.0,
                y: 0.0,
                width: Sizing::Fixed(100.0),
                height: Sizing::Fixed(100.0),
                opacity: 1.0,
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
    fn identifiers() {
        assert!(is_ident("save-button_2"));
        assert!(!is_ident("2nd"));
        assert!(!is_ident("保存"));
        assert!(!is_ident(""));
    }
}
