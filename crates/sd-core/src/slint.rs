//! モデルから `.slint` を生成する。
//!
//! 生成するのは見た目だけのファイル。エンジニアはこれを `import` して使い、手では編集しない。

use crate::model::*;
use crate::validate::{Issue, Parent, validate};
use std::fmt::Write as _;

#[derive(Debug, Clone, Default)]
pub struct SlintOptions {
    /// 画像パスの前に付ける文字列。生成ファイルから文書のある場所への相対パス（例: `"../"`）。
    pub asset_prefix: String,
    /// 先頭で読み込むフォントファイル（生成ファイルからの相対パス）。
    pub font_imports: Vec<String>,
    /// 技術検証用。各要素の画面上の位置と大きさを `sdp-<ID>-x/y/w/h` として公開する。
    pub probe: bool,
}

/// 文書を `.slint` に変換する。検証に失敗したら問題の一覧を返す。
pub fn to_slint(doc: &Document, opts: &SlintOptions) -> Result<String, Vec<Issue>> {
    let issues = validate(doc);
    if !issues.is_empty() {
        return Err(issues);
    }
    let NodeKind::Frame(root) = &doc.root.kind else {
        unreachable!("validate が最上位をフレームに限っている");
    };

    let mut w = Writer { out: String::new(), depth: 0, opts };
    w.line("// slintDesigner が生成したファイルです。手で編集しないでください。");
    w.line(&format!("// format-version: {}", doc.version));
    for font in &opts.font_imports {
        w.line(&format!("import {};", string_lit(font)));
    }
    w.line("");

    w.open(&format!("export component {} inherits Window", doc.name));
    for axis in [Axis::Horizontal, Axis::Vertical] {
        if let Sizing::Fixed(v) = doc.root.sizing(axis) {
            w.prop(size_prop(axis), &px(v));
        }
    }
    if let Some(family) = &doc.font_family {
        w.prop("default-font-family", &string_lit(family));
    }
    if let Some(fill) = &root.shape.fill {
        w.prop("background", &paint(fill));
    }
    if opts.probe {
        let mut ids = Vec::new();
        collect_ids(&root.children, &mut ids);
        for id in ids {
            for (key, expr) in
                [("x", "absolute-position.x"), ("y", "absolute-position.y"), ("w", "width"), ("h", "height")]
            {
                w.line(&format!("out property <length> sdp-{id}-{key}: {id}.{expr};"));
            }
        }
    }
    w.frame_body(root);
    w.close();
    Ok(w.out)
}

struct Writer<'a> {
    out: String,
    depth: usize,
    opts: &'a SlintOptions,
}

impl Writer<'_> {
    fn line(&mut self, s: &str) {
        if !s.is_empty() {
            for _ in 0..self.depth {
                self.out.push_str("    ");
            }
            self.out.push_str(s);
        }
        self.out.push('\n');
    }

    fn open(&mut self, head: &str) {
        self.line(&format!("{head} {{"));
        self.depth += 1;
    }

    fn close(&mut self) {
        self.depth -= 1;
        self.line("}");
    }

    fn prop(&mut self, name: &str, value: &str) {
        self.line(&format!("{name}: {value};"));
    }

    fn frame_body(&mut self, frame: &Frame) {
        let parent = Parent::of(frame);
        let Layout::Stack(stack) = &frame.layout else {
            for child in &frame.children {
                self.node(child, parent);
            }
            return;
        };

        self.open(match stack.direction {
            Axis::Horizontal => "HorizontalLayout",
            Axis::Vertical => "VerticalLayout",
        });
        if stack.spacing != 0.0 {
            self.prop("spacing", &px(stack.spacing));
        }
        let p = stack.padding;
        for (side, v) in [("top", p.top), ("right", p.right), ("bottom", p.bottom), ("left", p.left)] {
            if v != 0.0 {
                self.prop(&format!("padding-{side}"), &px(v));
            }
        }
        // 「広げる」子がいれば余白はすべてその子が受け取るので、揃えは意味を持たない。
        // Slint では alignment が stretch 以外だと子が広がらない。stretch は既定値なので書かない。
        let has_fill = frame
            .children
            .iter()
            .any(|c| c.sizing(stack.direction) == Sizing::Fill);
        if !has_fill {
            let alignment = match stack.align {
                MainAlign::Start => "start",
                MainAlign::Center => "center",
                MainAlign::End => "end",
                MainAlign::SpaceBetween => "space-between",
            };
            self.prop("alignment", alignment);
        }
        for child in &frame.children {
            self.node(child, parent);
        }
        self.close();
    }

    fn node(&mut self, n: &Node, parent: Parent) {
        let element = match n.kind {
            NodeKind::Frame(_) | NodeKind::Rect(_) => "Rectangle",
            NodeKind::Text(_) => "Text",
            NodeKind::Image(_) => "Image",
        };
        self.open(&format!("{} := {element}", n.id));
        self.geometry(n, parent);
        if n.opacity != 1.0 {
            self.prop("opacity", &num(n.opacity));
        }

        match &n.kind {
            NodeKind::Frame(f) => {
                self.shape(&f.shape);
                if f.clip {
                    self.prop("clip", "true");
                }
                self.frame_body(f);
            }
            NodeKind::Rect(r) => self.shape(&r.shape),
            NodeKind::Text(t) => {
                self.prop("text", &string_lit(&t.text));
                self.prop("font-size", &px(t.font_size));
                if t.font_weight != 400 {
                    self.prop("font-weight", &t.font_weight.to_string());
                }
                self.prop("color", &t.color.to_string());
                if t.wrap {
                    self.prop("wrap", "word-wrap");
                }
                match t.align {
                    TextAlign::Left => {}
                    TextAlign::Center => self.prop("horizontal-alignment", "center"),
                    TextAlign::Right => self.prop("horizontal-alignment", "right"),
                }
            }
            NodeKind::Image(i) => {
                let path = format!("{}{}", self.opts.asset_prefix, i.src);
                self.prop("source", &format!("@image-url({})", string_lit(&path)));
                self.prop(
                    "image-fit",
                    match i.fit {
                        ImageFit::Fill => "fill",
                        ImageFit::Contain => "contain",
                        ImageFit::Cover => "cover",
                    },
                );
            }
        }
        self.close();
    }

    fn geometry(&mut self, n: &Node, parent: Parent) {
        match parent {
            Parent::Root | Parent::Free => {
                self.prop("x", &px(n.x));
                self.prop("y", &px(n.y));
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    match n.sizing(axis) {
                        Sizing::Fixed(v) => self.prop(size_prop(axis), &px(v)),
                        // 文字は、大きさを書かなければ Slint が内容に合わせる。
                        Sizing::Hug if matches!(n.kind, NodeKind::Text(_)) => {}
                        Sizing::Hug => self.prop(size_prop(axis), &preferred(axis)),
                        Sizing::Fill => unreachable!("validate が自由配置での「広げる」を禁じている"),
                    }
                }
            }
            Parent::Stack(dir) => {
                for axis in [dir, dir.cross()] {
                    let main = axis == dir;
                    match n.sizing(axis) {
                        Sizing::Fixed(v) => self.prop(size_prop(axis), &px(v)),
                        Sizing::Hug if main => self.prop(stretch_prop(axis), "0"),
                        Sizing::Hug => self.prop(size_prop(axis), &preferred(axis)),
                        Sizing::Fill if main => self.prop(stretch_prop(axis), "1"),
                        // 並べる方向と直交する向きは、Slint では既定で親いっぱいに広がる。
                        Sizing::Fill => {}
                    }
                }
            }
        }
    }

    fn shape(&mut self, shape: &Shape) {
        if let Some(fill) = &shape.fill {
            self.prop("background", &paint(fill));
        }
        if shape.corner_radius != 0.0 {
            self.prop("border-radius", &px(shape.corner_radius));
        }
        if let Some(b) = shape.border {
            self.prop("border-width", &px(b.width));
            self.prop("border-color", &b.color.to_string());
        }
        if let Some(sh) = shape.shadow {
            self.prop("drop-shadow-offset-x", &px(sh.x));
            self.prop("drop-shadow-offset-y", &px(sh.y));
            self.prop("drop-shadow-blur", &px(sh.blur));
            self.prop("drop-shadow-color", &sh.color.to_string());
        }
    }
}

fn collect_ids<'a>(nodes: &'a [Node], out: &mut Vec<&'a str>) {
    for n in nodes {
        out.push(&n.id);
        collect_ids(n.children(), out);
    }
}

fn size_prop(axis: Axis) -> &'static str {
    match axis {
        Axis::Horizontal => "width",
        Axis::Vertical => "height",
    }
}

fn stretch_prop(axis: Axis) -> &'static str {
    match axis {
        Axis::Horizontal => "horizontal-stretch",
        Axis::Vertical => "vertical-stretch",
    }
}

fn preferred(axis: Axis) -> String {
    format!("self.preferred-{}", size_prop(axis))
}

fn paint(p: &Paint) -> String {
    match p {
        Paint::Solid(c) => c.to_string(),
        Paint::LinearGradient { linear_gradient: g } => {
            let mut out = format!("@linear-gradient({}deg", num(g.angle));
            for s in &g.stops {
                let _ = write!(out, ", {} {}%", s.color, num(s.position * 100.0));
            }
            out.push(')');
            out
        }
    }
}

fn num(v: f32) -> String {
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}")
}

fn px(v: f32) -> String {
    // -0 を 0 にそろえる。f32 の Display は 16.0 を "16" と書く。
    let v = if v == 0.0 { 0.0 } else { v };
    format!("{v}px")
}

/// Slint の文字列リテラルにする。
fn string_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_json;

    fn generate(json: &str) -> String {
        to_slint(&from_json(json).unwrap(), &SlintOptions::default()).unwrap()
    }

    #[test]
    fn escapes_strings() {
        assert_eq!(string_lit(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(string_lit("一行目\n二行目\t"), r#""一行目\n二行目\u{9}""#);
        // \{ は Slint では式の埋め込みになるので、\ は必ず二重にする。
        assert_eq!(string_lit(r"\{x}"), r#""\\{x}""#);
    }

    #[test]
    fn formats_lengths() {
        assert_eq!(px(16.0), "16px");
        assert_eq!(px(0.5), "0.5px");
        assert_eq!(px(-0.0), "0px");
    }

    #[test]
    fn free_layout() {
        let out = generate(
            r##"{ "version": 1, "name": "Demo", "font_family": "Noto Sans JP",
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100},
                            "type": "frame", "fill": "#fff",
                            "children": [
                              { "id": "box", "x": 8, "y": 4.5, "width": {"fixed": 40}, "height": {"fixed": 20},
                                "type": "rect", "fill": "#3b82f680", "corner_radius": 4 },
                              { "id": "label", "x": 60, "y": 8, "width": "hug", "height": "hug",
                                "type": "text", "text": "こんにちは", "font_size": 14, "font_weight": 700,
                                "color": "#111827" } ] } }"##,
        );
        let expected = r#"export component Demo inherits Window {
    width: 200px;
    height: 100px;
    default-font-family: "Noto Sans JP";
    background: #ffffff;
    box := Rectangle {
        x: 8px;
        y: 4.5px;
        width: 40px;
        height: 20px;
        background: #3b82f680;
        border-radius: 4px;
    }
    label := Text {
        x: 60px;
        y: 8px;
        text: "こんにちは";
        font-size: 14px;
        font-weight: 700;
        color: #111827;
    }
}
"#;
        assert!(out.ends_with(expected), "{out}");
    }

    #[test]
    fn stack_with_fill_child_omits_alignment() {
        let out = generate(
            r##"{ "version": 1, "name": "Demo",
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100},
                            "type": "frame",
                            "layout": { "mode": "stack", "direction": "horizontal", "spacing": 8,
                                        "padding": { "left": 12, "right": 12 }, "align": "center" },
                            "children": [
                              { "id": "icon", "width": {"fixed": 24}, "height": {"fixed": 24}, "type": "rect" },
                              { "id": "label", "width": "fill", "height": "hug",
                                "type": "text", "text": "a", "font_size": 14, "color": "#000" } ] } }"##,
        );
        let expected = r#"    HorizontalLayout {
        spacing: 8px;
        padding-right: 12px;
        padding-left: 12px;
        icon := Rectangle {
            width: 24px;
            height: 24px;
        }
        label := Text {
            horizontal-stretch: 1;
            height: self.preferred-height;
"#;
        assert!(out.contains(expected), "{out}");
    }

    #[test]
    fn stack_without_fill_keeps_alignment() {
        let out = generate(
            r##"{ "version": 1, "name": "Demo",
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100},
                            "type": "frame", "layout": { "mode": "stack", "direction": "vertical", "align": "space_between" },
                            "children": [
                              { "id": "a", "width": "hug", "height": "hug",
                                "type": "text", "text": "a", "font_size": 14, "color": "#000" } ] } }"##,
        );
        assert!(out.contains("alignment: space-between;"), "{out}");
        assert!(out.contains("vertical-stretch: 0;\n            width: self.preferred-width;"), "{out}");
    }

    #[test]
    fn probe_exposes_geometry() {
        let doc = from_json(
            r##"{ "version": 1, "name": "Demo",
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
                            "children": [ { "id": "box", "width": {"fixed": 40}, "height": {"fixed": 20}, "type": "rect" } ] } }"##,
        )
        .unwrap();
        let opts = SlintOptions { probe: true, ..Default::default() };
        let out = to_slint(&doc, &opts).unwrap();
        assert!(out.contains("out property <length> sdp-box-x: box.absolute-position.x;"), "{out}");
        assert!(out.contains("out property <length> sdp-box-h: box.height;"), "{out}");
        assert!(!out.contains("sdp-page-"), "最上位は出さない: {out}");
    }

    #[test]
    fn shape_styles() {
        let out = generate(
            r##"{ "version": 1, "name": "Demo",
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
                            "children": [
                              { "id": "card", "width": {"fixed": 40}, "height": {"fixed": 20}, "type": "frame",
                                "opacity": 0.5, "clip": true,
                                "fill": { "linear_gradient": { "angle": 90, "stops": [
                                    { "color": "#f00", "position": 0 }, { "color": "#0000ff80", "position": 0.25 } ] } },
                                "border": { "width": 1, "color": "#000" },
                                "shadow": { "y": 2, "blur": 8, "color": "#00000040" } },
                              { "id": "t", "width": {"fixed": 40}, "height": "hug", "type": "text", "text": "a",
                                "font_size": 14, "color": "#000", "align": "center" },
                              { "id": "img", "width": {"fixed": 40}, "height": {"fixed": 40}, "type": "image",
                                "src": "a.png", "fit": "cover" } ] } }"##,
        );
        for expected in [
            "opacity: 0.5;",
            "background: @linear-gradient(90deg, #ff0000 0%, #0000ff80 25%);",
            "border-width: 1px;\n        border-color: #000000;",
            "drop-shadow-offset-x: 0px;\n        drop-shadow-offset-y: 2px;\n        drop-shadow-blur: 8px;\n        drop-shadow-color: #00000040;",
            "clip: true;",
            "horizontal-alignment: center;",
            "image-fit: cover;",
        ] {
            assert!(out.contains(expected), "{expected}\n---\n{out}");
        }
    }

    #[test]
    fn rejects_invalid_document() {
        let doc = from_json(
            r##"{ "version": 1, "name": "Demo",
                  "root": { "id": "page", "width": "fill", "height": {"fixed": 100}, "type": "rect" } }"##,
        )
        .unwrap();
        let issues = to_slint(&doc, &SlintOptions::default()).unwrap_err();
        assert!(issues.len() >= 2, "{issues:?}");
    }
}
