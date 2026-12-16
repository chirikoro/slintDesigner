//! 共有スタイルを使う値の場所と、スタイルの値の書き写し。
//!
//! 要素は `style_refs` に「値の場所 → スタイルの ID」を持ち、値そのものも書き写して持つ。
//! 描画はスタイルを見ずに要素の値だけを使い、書き出しはスタイルを参照する式を書く。
//!
//! 値の場所は文字列で書く:
//! - フレーム・四角形: `fill`（塗り）、`border`（枠線の色）、`shadow`（影の色）
//! - 文字: `color`（色）、`text`（大きさと太さ）
//! - 部品: `parts.<部位>.<値>`（通常の見た目）、`states.<状態>.<部位>.<値>`（状態ごとの差分）。
//!   値の名前は上と同じで、部位によって使えるものが決まる（[`part_fields`]）。

use crate::model::*;

/// スタイルを使える値の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// 塗り。グラデーションのスタイルも使える。
    Fill,
    /// 文字やチェック印の色
    Color,
    /// 枠線の色
    Border,
    /// 影の色
    Shadow,
    /// 文字の大きさと太さ（文字スタイル）
    Text,
}

impl Field {
    pub const ALL: [Field; 5] = [Field::Fill, Field::Color, Field::Border, Field::Shadow, Field::Text];

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }

    /// 値の場所の文字列での名前。
    pub fn key(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Color => "color",
            Self::Border => "border",
            Self::Shadow => "shadow",
            Self::Text => "text",
        }
    }

    /// 画面に出す名前。
    pub fn label(self) -> &'static str {
        match self {
            Self::Fill => "塗り",
            Self::Color => "色",
            Self::Border => "枠線の色",
            Self::Shadow => "影の色",
            Self::Text => "文字",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// 値の場所。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot<'a> {
    /// 部品の状態（`None` は通常）
    pub state: Option<&'a str>,
    /// 部品の部位（部品以外は `None`）
    pub part: Option<&'a str>,
    pub field: Field,
}

impl<'a> Slot<'a> {
    pub fn parse(s: &'a str) -> Option<Self> {
        let segs: Vec<&str> = s.split('.').collect();
        let (state, part, field) = match segs.as_slice() {
            [f] => (None, None, f),
            ["parts", p, f] => (None, Some(*p), f),
            ["states", st, p, f] => (Some(*st), Some(*p), f),
            _ => return None,
        };
        Some(Self { state, part, field: Field::parse(field)? })
    }

    /// 要素のこの場所でスタイルを使えるか（要素の種類・部位・状態が合っているか）。
    pub fn allowed_in(&self, n: &Node) -> bool {
        use Field::*;
        match (&n.kind, self.part, self.state) {
            (NodeKind::Frame(_) | NodeKind::Rect(_), None, None) => {
                matches!(self.field, Fill | Border | Shadow)
            }
            (NodeKind::Text(_), None, None) => matches!(self.field, Color | Text),
            (NodeKind::Widget(w), Some(part), state) => {
                let k = w.widget;
                k.parts().contains(&part)
                    && state.is_none_or(|s| k.states().contains(&s))
                    && part_fields(k, part).contains(&self.field)
            }
            _ => false,
        }
    }
}

/// 値の場所の文字列。
pub fn slot_key(state: Option<&str>, part: Option<&str>, field: Field) -> String {
    match (state, part) {
        (Some(s), Some(p)) => format!("states.{s}.{p}.{}", field.key()),
        (None, Some(p)) => format!("parts.{p}.{}", field.key()),
        _ => field.key().to_string(),
    }
}

/// 部品の部位でスタイルを使える値。
pub fn part_fields(kind: WidgetKind, part: &str) -> &'static [Field] {
    use Field::*;
    match (kind, part) {
        (WidgetKind::Button, "label") | (WidgetKind::TextInput, "text") => &[Color, Text],
        (WidgetKind::TextInput, "placeholder") | (WidgetKind::Checkbox, "check") => &[Color],
        _ => &[Fill, Border, Shadow],
    }
}

/// スタイルの値。
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Paint(Paint),
    Text(TextStyle),
}

/// スタイルを使えないわけ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefError {
    /// その ID のスタイルがない
    Missing,
    /// 場所に合わない種類のスタイル（文字の色にグラデーション、色の場所に文字スタイルなど）
    Kind,
}

/// 値の場所で使うスタイルの値。
pub fn resolve(styles: &Styles, field: Field, id: &str) -> Result<Value, RefError> {
    if field == Field::Text {
        return match styles.text(id) {
            Some(s) => s.value().map(|v| Value::Text(*v)).ok_or(RefError::Missing),
            None if styles.color(id).is_some() => Err(RefError::Kind),
            None => Err(RefError::Missing),
        };
    }
    let Some(s) = styles.color(id) else {
        return Err(if styles.text(id).is_some() { RefError::Kind } else { RefError::Missing });
    };
    match s.value() {
        None => Err(RefError::Missing),
        Some(p @ Paint::LinearGradient { .. }) if field == Field::Fill => Ok(Value::Paint(p.clone())),
        Some(Paint::LinearGradient { .. }) => Err(RefError::Kind),
        Some(p) => Ok(Value::Paint(p.clone())),
    }
}

/// 要素の、その場所の今の値。値がない（枠線がないなど）ときは `None`。
pub fn get(n: &Node, slot: Slot) -> Option<Value> {
    use Field::*;
    let solid = |c: crate::Color| Some(Value::Paint(Paint::Solid(c)));
    match &n.kind {
        NodeKind::Frame(Frame { shape, .. }) | NodeKind::Rect(Rect { shape }) => match slot.field {
            Fill => shape.fill.clone().map(Value::Paint),
            Border => solid(shape.border?.color),
            Shadow => solid(shape.shadow?.color),
            Color | Text => None,
        },
        NodeKind::Text(t) => match slot.field {
            Color => solid(t.color),
            Text => Some(Value::Text(TextStyle { font_size: t.font_size, font_weight: t.font_weight })),
            _ => None,
        },
        NodeKind::Widget(w) => {
            let part = slot.part?;
            let ps = match slot.state {
                None => w.parts.get(part),
                Some(s) => w.states.get(s).and_then(|m| m.get(part)),
            }?;
            match slot.field {
                Fill => ps.fill.clone().map(Value::Paint),
                Color => solid(ps.color?),
                Border => solid(ps.border?.color),
                Shadow => solid(ps.shadow?.color),
                Text => {
                    Some(Value::Text(TextStyle { font_size: ps.font_size?, font_weight: ps.font_weight? }))
                }
            }
        }
        NodeKind::Image(_) => None,
    }
}

/// 要素のその場所に値を書き込む。書き込めない（枠線がないところへ枠線の色など）ときは false。
pub fn set(n: &mut Node, slot: Slot, v: &Value) -> bool {
    use Field::*;
    let color = match v {
        Value::Paint(Paint::Solid(c)) => Some(*c),
        _ => None,
    };
    match (&mut n.kind, slot.field, v) {
        (NodeKind::Frame(Frame { shape, .. }) | NodeKind::Rect(Rect { shape }), field, Value::Paint(p)) => {
            match (field, shape) {
                (Fill, s) => s.fill = Some(p.clone()),
                (Border, Shape { border: Some(b), .. }) => b.color = color.expect("枠線には単色だけ"),
                (Shadow, Shape { shadow: Some(sh), .. }) => sh.color = color.expect("影には単色だけ"),
                _ => return false,
            }
            true
        }
        (NodeKind::Text(t), Color, Value::Paint(Paint::Solid(c))) => {
            t.color = *c;
            true
        }
        (NodeKind::Text(t), Text, Value::Text(s)) => {
            t.font_size = s.font_size;
            t.font_weight = s.font_weight;
            true
        }
        (NodeKind::Widget(w), field, v) => {
            let Some(part) = slot.part else { return false };
            // 枠線と影は、幅やぼかしがあるところにだけ色を付けられる
            let exists = match slot.state {
                None => w.parts.get(part),
                Some(s) => w.states.get(s).and_then(|m| m.get(part)),
            };
            let has = |f: fn(&PartStyle) -> bool| exists.is_some_and(f);
            if (field == Border && !has(|p| p.border.is_some()))
                || (field == Shadow && !has(|p| p.shadow.is_some()))
            {
                return false;
            }
            let ps = match slot.state {
                None => w.parts.entry(part.to_string()).or_default(),
                Some(s) => w.states.entry(s.to_string()).or_default().entry(part.to_string()).or_default(),
            };
            match (field, v) {
                (Fill, Value::Paint(p)) => ps.fill = Some(p.clone()),
                (Color, Value::Paint(Paint::Solid(c))) => ps.color = Some(*c),
                (Border, Value::Paint(Paint::Solid(c))) => ps.border.as_mut().expect("確認済み").color = *c,
                (Shadow, Value::Paint(Paint::Solid(c))) => ps.shadow.as_mut().expect("確認済み").color = *c,
                (Text, Value::Text(s)) => {
                    ps.font_size = Some(s.font_size);
                    ps.font_weight = Some(s.font_weight);
                }
                _ => return false,
            }
            true
        }
        _ => false,
    }
}

/// 文書のすべての要素に、使っているスタイルの値を書き写す。使えない参照はそのままにする（検証で見つかる）。
pub fn sync(doc: &mut Document) {
    fn walk(n: &mut Node, styles: &Styles) {
        apply(n, styles);
        if let Some(children) = n.children_mut() {
            children.iter_mut().for_each(|c| walk(c, styles));
        }
    }
    let Document { styles, root, .. } = doc;
    if styles.is_empty() && !has_refs(root) {
        return;
    }
    walk(root, styles);
}

fn has_refs(n: &Node) -> bool {
    !n.style_refs.is_empty() || n.children().iter().any(has_refs)
}

/// 要素 1つ（子要素は含まない）に、使っているスタイルの値を書き写す。
pub fn apply(n: &mut Node, styles: &Styles) {
    if n.style_refs.is_empty() {
        return;
    }
    let refs = std::mem::take(&mut n.style_refs);
    for (key, id) in &refs {
        if let Some(slot) = Slot::parse(key).filter(|s| s.allowed_in(n))
            && let Ok(v) = resolve(styles, slot.field, id)
        {
            set(n, slot, &v);
        }
    }
    n.style_refs = refs;
}

/// 要素を変えるときの参照の扱い。`before` から続いている参照は、値が直接変えられていたら外す。
/// 新しく付けた参照は、スタイルの値を書き写す。
pub fn reconcile(styles: &Styles, before: &Node, after: &mut Node) {
    let refs = std::mem::take(&mut after.style_refs);
    let mut kept = refs.clone();
    for (key, id) in &refs {
        let Some(slot) = Slot::parse(key).filter(|s| s.allowed_in(after)) else { continue };
        let Ok(v) = resolve(styles, slot.field, id) else { continue };
        if before.style_refs.get(key) == Some(id) {
            if get(after, slot).as_ref() != Some(&v) {
                kept.remove(key);
            }
        } else {
            set(after, slot, &v);
        }
    }
    after.style_refs = kept;
}

/// スタイルを使っている値の場所の数。
pub fn usage(root: &Node, id: &str) -> usize {
    root.style_refs.values().filter(|r| *r == id).count()
        + root.children().iter().map(|c| usage(c, id)).sum::<usize>()
}

/// 部位のスタイル参照（[`Field`] の順）。書き出しで、値の代わりに書く式を持つ。
pub(crate) type PartRefs = [Option<String>; 5];

/// 部品の部位の、状態を重ねたときのスタイル参照。後の状態ほど優先（[`Widget::part_in`] と同じ）。
pub(crate) fn part_refs(
    n: &Node,
    w: &Widget,
    states: &[&str],
    part: &str,
    expr: impl Fn(&str) -> Option<String>,
) -> PartRefs {
    let mut refs: PartRefs = Default::default();
    for f in Field::ALL {
        refs[f.index()] = n.style_refs.get(&slot_key(None, Some(part), f)).and_then(|id| expr(id));
    }
    for s in states {
        let Some(diff) = w.states.get(*s).and_then(|m| m.get(part)) else { continue };
        let set = [
            diff.fill.is_some(),
            diff.color.is_some(),
            diff.border.is_some(),
            diff.shadow.is_some(),
            diff.font_size.is_some() || diff.font_weight.is_some(),
        ];
        for f in Field::ALL {
            if set[f.index()] {
                refs[f.index()] = n.style_refs.get(&slot_key(Some(s), Some(part), f)).and_then(|id| expr(id));
            }
        }
    }
    refs
}

pub(crate) fn part_ref(refs: &PartRefs, f: Field) -> Option<&str> {
    refs[f.index()].as_deref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, from_json};

    fn doc() -> Document {
        from_json(
            r##"{ "version": 1, "name": "P",
                  "styles": {
                    "colors": [
                      { "id": "c1", "name": "primary", "values": { "default": "#2563eb" } },
                      { "id": "g1", "name": "hero", "values": { "default":
                        { "linear_gradient": { "angle": 90, "stops": [
                          { "color": "#fff", "position": 0 }, { "color": "#000", "position": 1 } ] } } } } ],
                    "texts": [ { "id": "t1", "name": "heading", "values": { "default": { "font_size": 20, "font_weight": 700 } } } ] },
                  "root": { "id": "page", "width": {"fixed": 100}, "height": {"fixed": 100}, "type": "frame",
                    "style_refs": { "fill": "g1" },
                    "children": [
                      { "id": "t", "width": "hug", "height": "hug", "type": "text", "text": "a",
                        "font_size": 12, "color": "#000", "style_refs": { "color": "c1", "text": "t1" } },
                      { "id": "b", "width": {"fixed": 80}, "height": {"fixed": 30}, "type": "widget", "widget": "button",
                        "style_refs": { "parts.body.fill": "c1", "states.hover.label.text": "t1" } } ] } }"##,
        )
        .unwrap()
    }

    #[test]
    fn parses_slots() {
        assert_eq!(Slot::parse("fill"), Some(Slot { state: None, part: None, field: Field::Fill }));
        assert_eq!(
            Slot::parse("states.hover.body.border"),
            Some(Slot { state: Some("hover"), part: Some("body"), field: Field::Border })
        );
        for bad in ["", "fil", "parts.body", "parts.body.fill.x", "states.hover.fill"] {
            assert_eq!(Slot::parse(bad), None, "{bad}");
        }
        assert_eq!(slot_key(Some("hover"), Some("body"), Field::Fill), "states.hover.body.fill");
    }

    #[test]
    fn sync_writes_style_values() {
        let mut d = doc();
        sync(&mut d);
        let NodeKind::Frame(f) = &d.root.kind else { panic!() };
        assert!(matches!(f.shape.fill, Some(Paint::LinearGradient { .. })));
        let NodeKind::Text(t) = &f.children[0].kind else { panic!() };
        assert_eq!((t.font_size, t.font_weight, t.color.to_string().as_str()), (20.0, 700, "#2563eb"));
        let NodeKind::Widget(w) = &f.children[1].kind else { panic!() };
        assert_eq!(w.parts["body"].fill, Some(Paint::Solid(Color::rgb(0x25, 0x63, 0xeb))));
        assert_eq!(w.states["hover"]["label"].font_size, Some(20.0));
    }

    #[test]
    fn gradient_only_for_fill() {
        let d = doc();
        assert!(resolve(&d.styles, Field::Fill, "g1").is_ok());
        assert_eq!(resolve(&d.styles, Field::Color, "g1"), Err(RefError::Kind));
        assert_eq!(resolve(&d.styles, Field::Color, "t1"), Err(RefError::Kind));
        assert_eq!(resolve(&d.styles, Field::Text, "c1"), Err(RefError::Kind));
        assert_eq!(resolve(&d.styles, Field::Fill, "nope"), Err(RefError::Missing));
    }

    #[test]
    fn reconcile_detaches_edited_and_links_new() {
        let mut d = doc();
        sync(&mut d);
        let before = d.root.children()[0].clone();
        // 色を直接変えた → color の参照は外れる。文字スタイルはそのまま
        let mut after = before.clone();
        if let NodeKind::Text(t) = &mut after.kind {
            t.color = Color::rgb(1, 2, 3);
        }
        reconcile(&d.styles, &before, &mut after);
        assert_eq!(after.style_refs.keys().collect::<Vec<_>>(), ["text"]);
        // 新しく付けた参照 → 値が書き写される
        let mut relinked = after.clone();
        relinked.style_refs.insert("color".into(), "c1".into());
        reconcile(&d.styles, &after, &mut relinked);
        let NodeKind::Text(t) = &relinked.kind else { panic!() };
        assert_eq!(t.color, Color::rgb(0x25, 0x63, 0xeb));
        assert_eq!(relinked.style_refs.len(), 2);
    }

    #[test]
    fn border_color_needs_border() {
        let mut d = doc();
        let n = &mut d.root.children_mut().unwrap()[1];
        let slot = Slot::parse("parts.body.border").unwrap();
        assert!(!set(n, slot, &Value::Paint(Paint::Solid(Color::rgb(0, 0, 0)))));
        let NodeKind::Widget(w) = &n.kind else { panic!() };
        assert!(!w.parts.contains_key("body"), "書き込めないときは空の部位を作らない");
    }
}
