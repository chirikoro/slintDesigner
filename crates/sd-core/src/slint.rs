//! モデルから `.slint` を生成する。
//!
//! 生成するのは見た目だけのファイル。エンジニアはこれを `import` して使い、手では編集しない。

use crate::model::*;
use crate::style::{self, Field, PartRefs, part_ref};
use crate::validate::{Issue, Parent, validate};
use crate::widget;
use std::fmt::Write as _;

#[derive(Debug, Clone, Default)]
pub struct SlintOptions {
    /// 画像パスの前に付ける文字列。生成ファイルから文書のある場所への相対パス（例: `"../"`）。
    pub asset_prefix: String,
    /// 先頭で読み込むフォントファイル（生成ファイルからの相対パス）。
    pub font_imports: Vec<String>,
    /// 技術検証用。各要素の画面上の位置と大きさを `sdp-<ID>-x/y/w/h` として公開する。
    pub probe: bool,
    /// 単体で表示する（プレビュー・比較）ため、コンポーネントを包む Window を末尾に足す。
    /// アプリに組み込むファイルには付けない（アプリ側の Window から import して使うため）。
    pub preview_window: bool,
    /// 開き直せるよう、末尾にデザインを同梱する（アプリに組み込むために書き出すファイル）。
    pub embed_design: bool,
}

/// 文書を `.slint` に変換する。検証に失敗したら問題の一覧を返す。
pub fn to_slint(doc: &Document, opts: &SlintOptions) -> Result<String, Vec<Issue>> {
    let issues = validate(doc);
    if !issues.is_empty() {
        return Err(issues);
    }
    // 共有スタイルを使う値を、スタイルの値にそろえてから書く（部品の状態は値を比べて書くため）
    let mut synced;
    let doc = if doc.styles.is_empty() {
        doc
    } else {
        synced = doc.clone();
        style::sync(&mut synced);
        &synced
    };
    let NodeKind::Frame(root) = &doc.root.kind else {
        unreachable!("validate が最上位をフレームに限っている");
    };

    let mut w = Writer {
        out: String::new(),
        depth: 0,
        opts,
        family: doc.font_family.as_deref(),
        styles: &doc.styles,
        global: styles_global(&doc.name),
    };
    w.line("// slintDesigner が生成したファイルです。手で編集しないでください。");
    w.line(&format!("// format-version: {}", doc.version));
    for font in &opts.font_imports {
        w.line(&format!("import {};", string_lit(font)));
    }
    // 利用者が加えたフォントは、画像と同じく文書からの相対パス
    for font in &doc.fonts {
        w.line(&format!("import {};", string_lit(&format!("{}{font}", opts.asset_prefix))));
    }
    w.line("");
    w.styles_global(&doc.name);

    // アプリの画面に部品として組み込めるよう、Window ではなく Rectangle を継承する。
    // Window 専用の default-font-family は使えないので、フォントは文字ごとに指定する。
    // 単体で表示するときは、Window を継承しないコンポーネントを export できない（Slint の制約）。
    let export = if opts.preview_window { "" } else { "export " };
    w.open(&format!("{export}component {} inherits Rectangle", doc.name));
    for axis in [Axis::Horizontal, Axis::Vertical] {
        if let Sizing::Fixed(v) = doc.root.sizing(axis) {
            w.prop(size_prop(axis), &px(v));
        }
    }
    w.shape(&doc.root, &root.shape);
    if root.clip {
        w.prop("clip", "true");
    }
    let mut ids = Vec::new();
    if opts.probe {
        collect_ids(&root.children, &mut ids);
        for id in &ids {
            for (key, expr) in PROBES {
                w.line(&format!("out property <length> sdp-{id}-{key}: {id}.{expr};"));
            }
        }
    }
    let mut exposed = Vec::new();
    collect_exposed(&root.children, &mut exposed);
    if !exposed.is_empty() {
        w.line("");
        w.line("// アプリとの接点");
        for (n, e) in exposed {
            w.exposure(n, e);
        }
        w.line("");
    }
    w.frame_body(root);
    w.close();

    if opts.preview_window {
        w.line("");
        w.line("// 確認用: 単体で表示するためのウィンドウ。アプリに組み込むときは使わない。");
        w.open(&format!("export component {}PreviewWindow inherits Window", doc.name));
        for axis in [Axis::Horizontal, Axis::Vertical] {
            if let Sizing::Fixed(v) = doc.root.sizing(axis) {
                w.prop(size_prop(axis), &px(v));
            }
        }
        for id in &ids {
            for (key, _) in PROBES {
                w.line(&format!("out property <length> sdp-{id}-{key}: inner.sdp-{id}-{key};"));
            }
        }
        w.line(&format!("inner := {} {{ }}", doc.name));
        w.close();
    }
    let mut out = w.out;
    if opts.embed_design {
        crate::embed::append(&mut out, doc, &opts.asset_prefix);
    }
    Ok(out)
}

const PROBES: [(&str, &str); 4] =
    [("x", "absolute-position.x"), ("y", "absolute-position.y"), ("w", "width"), ("h", "height")];

/// 共有スタイルをまとめた `global` の名前。
pub fn styles_global(doc_name: &str) -> String {
    format!("{doc_name}Styles")
}

/// 文字スタイルの値の `struct` の名前。
pub fn text_style_struct(doc_name: &str) -> String {
    format!("{doc_name}TextStyle")
}

struct Writer<'a> {
    out: String,
    depth: usize,
    opts: &'a SlintOptions,
    family: Option<&'a str>,
    styles: &'a Styles,
    /// 共有スタイルの `global` の名前
    global: String,
}

impl Writer<'_> {
    /// 共有スタイルを `global` として書く。アプリ側のコードからも読める。
    fn styles_global(&mut self, doc_name: &str) {
        if self.styles.is_empty() {
            return;
        }
        let text_struct = text_style_struct(doc_name);
        self.line(&format!("// 共有スタイル（テーマ: {DEFAULT_THEME}）"));
        if !self.styles.texts.is_empty() {
            self.open(&format!("export struct {text_struct}"));
            self.line("font-size: length,");
            self.line("font-weight: int,");
            self.close();
            self.line("");
        }
        self.open(&format!("export global {}", self.global));
        let styles = self.styles;
        for s in &styles.colors {
            let v = s.value().expect("検証済み");
            let ty = if matches!(v, Paint::Solid(_)) { "color" } else { "brush" };
            self.line(&format!("out property <{ty}> {}: {};", s.name, paint(v)));
        }
        for s in &styles.texts {
            let v = s.value().expect("検証済み");
            self.line(&format!(
                "out property <{text_struct}> {}: {{ font-size: {}, font-weight: {} }};",
                s.name,
                px(v.font_size),
                v.font_weight
            ));
        }
        self.close();
        self.line("");
    }

    /// 値の場所が共有スタイルを使っていれば、それを指す式（例: `PageStyles.primary`）。
    fn style_ref(&self, n: &Node, slot: &str) -> Option<String> {
        n.style_refs.get(slot).and_then(|id| self.style_expr(id))
    }

    fn style_expr(&self, id: &str) -> Option<String> {
        let name =
            self.styles.color(id).map(|s| &s.name).or_else(|| self.styles.text(id).map(|s| &s.name))?;
        Some(format!("{}.{name}", self.global))
    }

    /// 部品の部位の、状態を重ねたときのスタイル参照。
    fn part_refs(&self, n: &Node, w: &Widget, states: &[&str], part: &str) -> PartRefs {
        style::part_refs(n, w, states, part, |id| self.style_expr(id))
    }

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
        let has_fill = frame.children.iter().any(|c| c.sizing(stack.direction) == Sizing::Fill);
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
            NodeKind::Frame(_) | NodeKind::Rect(_) | NodeKind::Widget(_) => "Rectangle",
            NodeKind::Text(_) => "Text",
            NodeKind::Image(_) => "Image",
        };
        self.open(&format!("{} := {element}", n.id));
        self.geometry(n, parent);
        if n.opacity != 1.0 {
            self.prop("opacity", &num(n.opacity));
        }
        if let Some(v) = Self::bound(n, ExposeTarget::Visible) {
            self.prop("visible", &v);
        }

        match &n.kind {
            NodeKind::Frame(f) => {
                self.shape(n, &f.shape);
                if f.clip {
                    self.prop("clip", "true");
                }
                self.frame_body(f);
            }
            NodeKind::Rect(r) => self.shape(n, &r.shape),
            NodeKind::Text(t) => {
                let text = Self::bound(n, ExposeTarget::Text).unwrap_or_else(|| string_lit(&t.text));
                self.prop("text", &text);
                if let Some(family) = self.family {
                    self.prop("font-family", &string_lit(family));
                }
                if let Some(r) = self.style_ref(n, "text") {
                    self.prop("font-size", &format!("{r}.font-size"));
                    self.prop("font-weight", &format!("{r}.font-weight"));
                } else {
                    self.prop("font-size", &px(t.font_size));
                    if t.font_weight != 400 {
                        self.prop("font-weight", &t.font_weight.to_string());
                    }
                }
                let color = self.style_ref(n, "color").unwrap_or_else(|| t.color.to_string());
                self.prop("color", &color);
                if t.wrap {
                    self.prop("wrap", "word-wrap");
                }
                match t.align {
                    TextAlign::Left => {}
                    TextAlign::Center => self.prop("horizontal-alignment", "center"),
                    TextAlign::Right => self.prop("horizontal-alignment", "right"),
                }
            }
            NodeKind::Widget(w) => self.widget(n, w),
            NodeKind::Image(i) => {
                let source = Self::bound(n, ExposeTarget::Image).unwrap_or_else(|| self.image_url(&i.src));
                self.prop("source", &source);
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
                        Sizing::Fill => {
                            unreachable!("validate が自由配置での「広げる」を禁じている")
                        }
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

    /// 公開している値の宣言（コンポーネントの先頭に書く）。初期値はデザインでの値。
    fn exposure(&mut self, n: &Node, e: &Expose) {
        let who = if n.name.is_empty() { n.id.clone() } else { format!("{}（{}）", n.name, n.id) };
        self.line(&format!("// {who}: {}", e.target.label()));
        let name = &e.name;
        let api = Api::of(n, e);
        let init = match (e.target, &n.kind) {
            (ExposeTarget::Clicked, _) => {
                self.line(&format!("callback {name}();"));
                return;
            }
            (ExposeTarget::Visible, _) => "true".to_string(),
            (ExposeTarget::Text, NodeKind::Text(t)) => string_lit(&t.text),
            (ExposeTarget::Image, NodeKind::Image(i)) => self.image_url(&i.src),
            (_, NodeKind::Widget(w)) => match e.target {
                ExposeTarget::Text => string_lit(&w.text),
                ExposeTarget::Enabled => w.enabled.to_string(),
                _ => match w.widget {
                    WidgetKind::Switch | WidgetKind::Checkbox => w.checked.to_string(),
                    WidgetKind::TextInput => string_lit(&w.text),
                    _ => num(w.value),
                },
            },
            _ => unreachable!("validate が要素の種類に合わない公開を禁じている"),
        };
        let dir = match api.kind {
            ApiKind::In => "in",
            _ => "in-out",
        };
        self.line(&format!("{dir} property <{}> {name}: {init};", api.ty));
    }

    /// 公開していれば `root.<公開名>`、していなければ `None`。
    fn bound(n: &Node, target: ExposeTarget) -> Option<String> {
        n.exposed(target).map(|name| format!("root.{name}"))
    }

    fn image_url(&self, src: &str) -> String {
        let path = format!("{}{}", self.opts.asset_prefix, src);
        format!("@image-url({})", string_lit(&path))
    }

    fn font_family(&mut self) {
        if let Some(family) = self.family {
            self.prop("font-family", &string_lit(family));
        }
    }

    fn props(&mut self, props: &[(&'static str, String)]) {
        for (p, v) in props {
            self.prop(p, v);
        }
    }

    /// 同梱部品。部品そのものの要素（Rectangle）の中に、部位の要素と操作を受ける要素を置く。
    fn widget(&mut self, n: &Node, w: &Widget) {
        let id = n.id.as_str();
        let k = w.widget;
        let normals: Vec<(&str, Vec<(&'static str, String)>)> = k
            .parts()
            .iter()
            .map(|p| (*p, part_props(k, p, &w.part(p), &self.part_refs(n, w, &[], p))))
            .collect();
        let normal = |part: &str| normals.iter().find(|(p, _)| *p == part).expect("部位はある").1.clone();
        for part in k.parts() {
            if k.element(part).is_none() {
                self.props(&normal(part));
            }
        }
        let enabled = Self::bound(n, ExposeTarget::Enabled).unwrap_or_else(|| w.enabled.to_string());
        self.line(&format!("property <bool> enabled: {enabled};"));
        // 部品の現在の値は、公開していればアプリ側の値と双方向につなぐ
        let value = |init: String| match Self::bound(n, ExposeTarget::Value) {
            Some(v) => format!(" <=> {v};"),
            None => format!(": {init};"),
        };
        let touch = |w: &mut Self, handler: &str| {
            w.open(&format!("{id}-ta := TouchArea"));
            w.prop("enabled", &format!("{id}.enabled"));
            w.line(handler);
            w.close();
        };
        match k {
            WidgetKind::Button => {
                self.line("callback clicked();");
                if let Some(cb) = Self::bound(n, ExposeTarget::Clicked) {
                    self.line(&format!("clicked => {{ {cb}(); }}"));
                }
                touch(self, &format!("clicked => {{ {id}.clicked(); }}"));
                self.open("HorizontalLayout");
                self.padding(w.padding);
                self.prop("alignment", "center");
                self.open(&format!("{id}-label := Text"));
                let text = Self::bound(n, ExposeTarget::Text).unwrap_or_else(|| string_lit(&w.text));
                self.prop("text", &text);
                self.font_family();
                self.prop("vertical-alignment", "center");
                self.props(&normal("label"));
                self.close();
                self.close();
            }
            WidgetKind::Switch | WidgetKind::Checkbox => {
                self.line(&format!("property <bool> checked{}", value(w.checked.to_string())));
                touch(self, &format!("clicked => {{ {id}.checked = !{id}.checked; }}"));
                if k == WidgetKind::Switch {
                    self.open(&format!("{id}-knob := Rectangle"));
                    self.prop("y", &format!("({id}.height - self.height) / 2"));
                    self.prop("x", &format!("{id}.checked ? {id}.width - self.width - self.y : self.y"));
                    self.props(&normal("knob"));
                    self.line("animate x { duration: 120ms; easing: ease-out; }");
                } else {
                    self.open(&format!("{id}-check := Path"));
                    self.prop("viewbox-width", "24");
                    self.prop("viewbox-height", "24");
                    self.prop("commands", &string_lit(CHECK_PATH));
                    self.prop("stroke-line-cap", "round");
                    self.prop("visible", &format!("{id}.checked"));
                    self.props(&normal("check"));
                }
                self.close();
            }
            WidgetKind::TextInput => {
                self.line(&format!("property <string> text{}", value(string_lit(&w.text))));
                let (l, r) = (w.padding.left, w.padding.right);
                let text = w.part("text");
                let font_size = match part_ref(&self.part_refs(n, w, &[], "text"), Field::Text) {
                    Some(r) => format!("{r}.font-size"),
                    None => px(text.font_size.unwrap_or(14.0)),
                };
                self.open(&format!("{id}-placeholder := Text"));
                self.prop("x", &px(l));
                self.prop("width", &format!("{id}.width - {}", px(l + r)));
                self.prop("height", "100%");
                self.prop("vertical-alignment", "center");
                if !w.placeholder.is_empty() {
                    self.prop("text", &string_lit(&w.placeholder));
                }
                self.font_family();
                self.prop("font-size", &font_size);
                self.prop("visible", &format!("{id}.text == \"\""));
                self.props(&normal("placeholder"));
                self.close();
                self.open(&format!("{id}-input := TextInput"));
                self.prop("x", &px(l));
                self.prop("width", &format!("{id}.width - {}", px(l + r)));
                self.prop("height", "100%");
                self.prop("vertical-alignment", "center");
                self.prop("enabled", &format!("{id}.enabled"));
                self.line(&format!("text <=> {id}.text;"));
                self.font_family();
                self.props(&normal("text"));
                self.close();
            }
            WidgetKind::Slider => {
                self.line(&format!("property <float> value{}", value(num(w.value))));
                self.line(&format!("property <float> minimum: {};", num(w.min)));
                self.line(&format!("property <float> maximum: {};", num(w.max)));
                self.open(&format!("{id}-track := Rectangle"));
                self.prop("width", "100%");
                self.prop("y", &format!("({id}.height - self.height) / 2"));
                self.props(&normal("track"));
                self.close();
                self.open(&format!("{id}-fill := Rectangle"));
                self.prop("x", "0");
                self.prop("y", &format!("{id}-track.y"));
                self.prop("height", &format!("{id}-track.height"));
                self.prop("width", &format!("{id}-knob.x + {id}-knob.width / 2"));
                self.props(&normal("fill"));
                self.close();
                self.open(&format!("{id}-knob := Rectangle"));
                self.prop("y", &format!("({id}.height - self.height) / 2"));
                self.prop(
                    "x",
                    &format!(
                        "({id}.width - self.width) * ({id}.value - {id}.minimum) / max(0.0001, {id}.maximum - {id}.minimum)"
                    ),
                );
                self.props(&normal("knob"));
                self.close();
                let set = format!(
                    "{id}.value = max({id}.minimum, min({id}.maximum, {id}.minimum + (self.mouse-x - {id}-knob.width / 2) / max(1px, {id}.width - {id}-knob.width) * ({id}.maximum - {id}.minimum)));"
                );
                self.open(&format!("{id}-ta := TouchArea"));
                self.prop("enabled", &format!("{id}.enabled"));
                self.line(&format!(
                    "pointer-event(event) => {{ if event.kind == PointerEventKind.down {{ {set} }} }}"
                ));
                self.line(&format!("moved => {{ if self.pressed {{ {set} }} }}"));
                self.close();
            }
        }

        // 状態: 通常と違う値だけを書く
        let mut blocks = Vec::new();
        for (name, conds, states) in widget::combinations(k) {
            let mut lines = Vec::new();
            for part in k.parts() {
                let base = normal(part);
                let prefix = k.element(part).map(|s| format!("{id}-{s}.")).unwrap_or_default();
                let refs = self.part_refs(n, w, &states, part);
                for (p, v) in part_props(k, part, &w.part_in(&states, part), &refs) {
                    if base.iter().find(|(q, _)| *q == p).map(|(_, b)| b) != Some(&v) {
                        lines.push(format!("{prefix}{p}: {v};"));
                    }
                }
            }
            if !lines.is_empty() {
                let cond: Vec<String> = conds.iter().map(|c| c.expr(id)).collect();
                blocks.push((name, cond.join(" && "), lines));
            }
        }
        if !blocks.is_empty() {
            self.line("states [");
            self.depth += 1;
            for (name, cond, lines) in blocks {
                self.open(&format!("{name} when {cond} :"));
                for l in lines {
                    self.line(&l);
                }
                self.close();
            }
            self.depth -= 1;
            self.line("]");
        }
    }

    fn padding(&mut self, p: Padding) {
        for (side, v) in [("top", p.top), ("right", p.right), ("bottom", p.bottom), ("left", p.left)] {
            if v != 0.0 {
                self.prop(&format!("padding-{side}"), &px(v));
            }
        }
    }

    fn shape(&mut self, n: &Node, shape: &Shape) {
        if let Some(fill) = &shape.fill {
            let v = self.style_ref(n, "fill").unwrap_or_else(|| paint(fill));
            self.prop("background", &v);
        }
        if shape.corner_radius != 0.0 {
            self.prop("border-radius", &px(shape.corner_radius));
        }
        if let Some(b) = shape.border {
            self.prop("border-width", &px(b.width));
            let v = self.style_ref(n, "border").unwrap_or_else(|| b.color.to_string());
            self.prop("border-color", &v);
        }
        if let Some(sh) = shape.shadow {
            self.prop("drop-shadow-offset-x", &px(sh.x));
            self.prop("drop-shadow-offset-y", &px(sh.y));
            self.prop("drop-shadow-blur", &px(sh.blur));
            let v = self.style_ref(n, "shadow").unwrap_or_else(|| sh.color.to_string());
            self.prop("drop-shadow-color", &v);
        }
    }
}

/// 書き出すコンポーネントの接点 1つ。アプリ側のコードから見た形。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Api {
    pub name: String,
    pub kind: ApiKind,
    /// Slint の型（コールバックは空）
    pub ty: &'static str,
    /// 公開している要素の ID
    pub node_id: String,
    pub target: ExposeTarget,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiKind {
    /// アプリから渡す値（`in property`）
    In,
    /// アプリと部品の両方が変える値（`in-out property`）
    InOut,
    /// 知らせる操作（`callback`）
    Callback,
}

impl Api {
    /// 要素の接点 1つを、アプリ側から見た形にする。`e.target` は要素で公開できるものに限る。
    pub fn of(n: &Node, e: &Expose) -> Self {
        let (kind, ty) = match (e.target, &n.kind) {
            (ExposeTarget::Clicked, _) => (ApiKind::Callback, ""),
            (ExposeTarget::Visible | ExposeTarget::Enabled, _) => (ApiKind::In, "bool"),
            (ExposeTarget::Text, _) => (ApiKind::In, "string"),
            (ExposeTarget::Image, _) => (ApiKind::In, "image"),
            (ExposeTarget::Value, NodeKind::Widget(w)) => match w.widget {
                WidgetKind::TextInput => (ApiKind::InOut, "string"),
                WidgetKind::Slider => (ApiKind::InOut, "float"),
                _ => (ApiKind::InOut, "bool"),
            },
            (ExposeTarget::Value, _) => unreachable!("validate が部品以外の値の公開を禁じている"),
        };
        Api { name: e.name.clone(), kind, ty, node_id: n.id.clone(), target: e.target }
    }
}

/// 文書の接点の一覧（要素の並び順）。検証していない文書では、種類に合わない公開を飛ばす。
pub fn api(doc: &Document) -> Vec<Api> {
    let mut exposed = Vec::new();
    collect_exposed(doc.root.children(), &mut exposed);
    exposed
        .into_iter()
        .filter(|(n, e)| n.expose_targets().contains(&e.target))
        .map(|(n, e)| Api::of(n, e))
        .collect()
}

fn collect_exposed<'a>(nodes: &'a [Node], out: &mut Vec<(&'a Node, &'a Expose)>) {
    for n in nodes {
        for e in &n.expose {
            out.push((n, e));
        }
        collect_exposed(n.children(), out);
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

/// チェック印の形（24×24 の座標）。Web 側の描画も同じ形を使う。
pub const CHECK_PATH: &str = "M 6 12.5 L 10 16.5 L 18 8";

/// 部位の見た目を、Slint のプロパティにする。共有スタイルを使う値は、値の代わりにスタイルを指す式を書く。
fn part_props(kind: WidgetKind, part: &str, s: &PartStyle, refs: &PartRefs) -> Vec<(&'static str, String)> {
    let mut v = Vec::new();
    let or = |f: Field, literal: String| part_ref(refs, f).map(str::to_string).unwrap_or(literal);
    match (kind, part) {
        (WidgetKind::Button, "label") | (WidgetKind::TextInput, "text") => {
            if let Some(c) = s.color {
                v.push(("color", or(Field::Color, c.to_string())));
            }
            let text = part_ref(refs, Field::Text);
            if let Some(f) = s.font_size {
                v.push(("font-size", text.map(|r| format!("{r}.font-size")).unwrap_or_else(|| px(f))));
            }
            if let Some(w) = s.font_weight {
                v.push((
                    "font-weight",
                    text.map(|r| format!("{r}.font-weight")).unwrap_or_else(|| w.to_string()),
                ));
            }
        }
        (WidgetKind::TextInput, "placeholder") => {
            if let Some(c) = s.color {
                v.push(("color", or(Field::Color, c.to_string())));
            }
        }
        (WidgetKind::Checkbox, "check") => {
            if let Some(c) = s.color {
                v.push(("stroke", or(Field::Color, c.to_string())));
            }
            if let Some(w) = s.stroke_width {
                v.push(("stroke-width", px(w)));
            }
        }
        _ => {
            if let Some(f) = &s.fill {
                v.push(("background", or(Field::Fill, paint(f))));
            }
            if let Some(r) = s.corner_radius {
                v.push(("border-radius", px(r)));
            }
            if let Some(b) = s.border {
                v.push(("border-width", px(b.width)));
                v.push(("border-color", or(Field::Border, b.color.to_string())));
            }
            if let Some(sh) = s.shadow {
                v.push(("drop-shadow-offset-x", px(sh.x)));
                v.push(("drop-shadow-offset-y", px(sh.y)));
                v.push(("drop-shadow-blur", px(sh.blur)));
                v.push(("drop-shadow-color", or(Field::Shadow, sh.color.to_string())));
            }
            if let Some(size) = s.size {
                if part == "knob" {
                    v.push(("width", px(size)));
                }
                if part == "knob" || part == "track" {
                    v.push(("height", px(size)));
                }
            }
        }
    }
    v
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
        let expected = r#"export component Demo inherits Rectangle {
    width: 200px;
    height: 100px;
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
        font-family: "Noto Sans JP";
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

    #[test]
    fn shared_styles_become_global() {
        let out = generate(
            r##"{ "version": 1, "name": "Demo",
                  "styles": {
                    "colors": [ { "id": "c1", "name": "primary", "values": { "default": "#2563eb" } },
                                { "id": "c2", "name": "hero", "values": { "default": { "linear_gradient": { "angle": 90,
                                  "stops": [ { "color": "#fff", "position": 0 }, { "color": "#000", "position": 1 } ] } } } } ],
                    "texts": [ { "id": "t1", "name": "heading", "values": { "default": { "font_size": 20, "font_weight": 700 } } } ] },
                  "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
                            "style_refs": { "fill": "c2" },
                            "children": [
                              { "id": "t", "width": "hug", "height": "hug", "type": "text", "text": "a",
                                "font_size": 9, "color": "#000", "style_refs": { "color": "c1", "text": "t1" } },
                              { "id": "b", "width": {"fixed": 80}, "height": {"fixed": 30}, "type": "widget", "widget": "button",
                                "style_refs": { "parts.body.fill": "c1", "states.hover.body.fill": "c1" } } ] } }"##,
        );
        for expected in [
            "export struct DemoTextStyle {\n    font-size: length,\n    font-weight: int,\n}",
            "export global DemoStyles {\n    out property <color> primary: #2563eb;\n    out property <brush> hero: @linear-gradient(90deg, #ffffff 0%, #000000 100%);\n    out property <DemoTextStyle> heading: { font-size: 20px, font-weight: 700 };\n}",
            "    background: DemoStyles.hero;",
            "font-size: DemoStyles.heading.font-size;\n        font-weight: DemoStyles.heading.font-weight;\n        color: DemoStyles.primary;",
            "        background: DemoStyles.primary;",
        ] {
            assert!(out.contains(expected), "{expected}\n---\n{out}");
        }
        // ホバーで同じスタイルを使うなら、状態として書かない（通常と同じ式）
        assert!(!out.contains("background: DemoStyles.primary;\n                }"), "{out}");
    }
}
