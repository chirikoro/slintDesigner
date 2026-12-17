//! 編集操作と Undo/Redo。
//!
//! 画面（TypeScript）は、ドラッグ中もフレームごとにここを呼ぶ。そのため1回の操作で
//! 文書全体を複製・書き出しせず、ID から要素へ直接たどって必要な値だけを変える。
//! ドラッグのように連続する変更は `begin`〜`commit` で1つの Undo 単位にまとめる。

use crate::model::{DocInfo, Document, Node, NodeKind, Sizing, Styles};
use crate::style;
use crate::validate::{Issue, validate};
use std::collections::{HashMap, HashSet};

/// 自由配置での位置と、縦横の大きさの決め方。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub x: f32,
    pub y: f32,
    pub width: Sizing,
    pub height: Sizing,
}

impl Geometry {
    fn of(n: &Node) -> Self {
        Self { x: n.x, y: n.y, width: n.width, height: n.height }
    }

    fn write(self, n: &mut Node) {
        n.x = self.x;
        n.y = self.y;
        n.width = self.width;
        n.height = self.height;
    }
}

/// 元に戻すための記録。変更前と変更後の値を持つ。
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// 位置と大きさ。ドラッグ中はフレームごとに来るので、軽い形で持つ。
    Geometry {
        id: String,
        before: Geometry,
        after: Geometry,
    },
    /// 子要素以外のすべての値。`before`・`after` の子要素は常に空。
    Props {
        id: String,
        before: Box<Node>,
        after: Box<Node>,
    },
    Insert {
        parent: String,
        index: usize,
        node: Box<Node>,
    },
    Remove {
        parent: String,
        index: usize,
        node: Box<Node>,
    },
    /// 共有スタイルの一覧。
    Styles {
        before: Box<Styles>,
        after: Box<Styles>,
    },
    /// 文書の名前とフォント。
    Info {
        before: Box<DocInfo>,
        after: Box<DocInfo>,
    },
}

impl Change {
    fn inverse(&self) -> Self {
        match self.clone() {
            Self::Geometry { id, before, after } => Self::Geometry { id, before: after, after: before },
            Self::Props { id, before, after } => Self::Props { id, before: after, after: before },
            Self::Insert { parent, index, node } => Self::Remove { parent, index, node },
            Self::Remove { parent, index, node } => Self::Insert { parent, index, node },
            Self::Styles { before, after } => Self::Styles { before: after, after: before },
            Self::Info { before, after } => Self::Info { before: after, after: before },
        }
    }

    fn is_structural(&self) -> bool {
        matches!(self, Self::Insert { .. } | Self::Remove { .. })
    }
}

#[derive(Debug, Default)]
struct Transaction {
    changes: Vec<Change>,
}

pub struct Editor {
    doc: Document,
    /// ID → 最上位からの子の番号の並び
    paths: HashMap<String, Vec<usize>>,
    undo: Vec<Transaction>,
    redo: Vec<Transaction>,
    open: Option<Transaction>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    UnknownId(String),
    /// 子要素を持てない要素に子を入れようとした。
    NotAFrame(String),
    /// 最上位の要素は削除・移動できない。
    Root,
    /// 要素を自分の中へ移そうとした。
    IntoItself(String),
    /// ID や種類は `update` では変えられない。
    Immutable(String),
    /// 変更すると文書が書き出せない形になる。変更は取り消してある。
    Invalid(Vec<Issue>),
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownId(id) => write!(f, "要素 {id} が見つかりません"),
            Self::NotAFrame(id) => write!(f, "要素 {id} は子要素を持てません"),
            Self::Root => f.write_str("最上位の要素は削除・移動できません"),
            Self::IntoItself(id) => write!(f, "要素 {id} を自分の中へは移せません"),
            Self::Immutable(id) => write!(f, "要素 {id} の ID と種類は変えられません"),
            Self::Invalid(issues) => {
                let list: Vec<String> = issues.iter().map(|i| i.to_string()).collect();
                write!(f, "{}", list.join("\n"))
            }
        }
    }
}

impl Editor {
    /// 読み込んだ文書の、共有スタイルを使っている値は、スタイルの値にそろえる。
    pub fn new(mut doc: Document) -> Self {
        style::sync(&mut doc);
        let mut e = Self { doc, paths: HashMap::new(), undo: Vec::new(), redo: Vec::new(), open: None };
        e.reindex();
        e
    }

    fn reindex(&mut self) {
        fn walk(n: &Node, path: &mut Vec<usize>, out: &mut HashMap<String, Vec<usize>>) {
            out.insert(n.id.clone(), path.clone());
            for (i, c) in n.children().iter().enumerate() {
                path.push(i);
                walk(c, path, out);
                path.pop();
            }
        }
        self.paths.clear();
        walk(&self.doc.root, &mut Vec::new(), &mut self.paths);
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        let mut n = &self.doc.root;
        for &i in self.paths.get(id)? {
            n = &n.children()[i];
        }
        Some(n)
    }

    fn node_mut(&mut self, id: &str) -> Result<&mut Node, EditError> {
        let path = self.paths.get(id).ok_or_else(|| EditError::UnknownId(id.to_string()))?;
        let mut n = &mut self.doc.root;
        for &i in path {
            n = &mut n.children_mut().expect("子を持つのはフレームだけ")[i];
        }
        Ok(n)
    }

    /// 親の ID と、親の中での番号。最上位なら `None`。
    pub fn parent_of(&self, id: &str) -> Option<(String, usize)> {
        let path = self.paths.get(id)?;
        let (&index, parent_path) = path.split_last()?;
        let mut n = &self.doc.root;
        for &i in parent_path {
            n = &n.children()[i];
        }
        Some((n.id.clone(), index))
    }

    /// まだ使われていない ID を作る（例: `rect-3`）。
    pub fn new_id(&self, prefix: &str) -> String {
        let used: HashSet<String> = self.paths.keys().map(|k| k.replace('_', "-")).collect();
        let prefix = if crate::validate::is_ident(prefix) { prefix } else { "node" };
        (1..)
            .map(|n| format!("{prefix}-{n}"))
            .find(|id| !used.contains(&id.replace('_', "-")))
            .expect("いつかは空いている")
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || self.open.as_ref().is_some_and(|t| !t.changes.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 連続する変更を1つの Undo 単位にまとめ始める。すでに始まっていれば何もしない。
    pub fn begin(&mut self) {
        self.open.get_or_insert_with(Transaction::default);
    }

    /// まとめた変更を確定する。変更がなければ Undo の履歴に残さない。
    pub fn commit(&mut self) {
        if let Some(t) = self.open.take()
            && !t.changes.is_empty()
        {
            self.undo.push(t);
            self.redo.clear();
        }
    }

    /// まとめている途中の変更をすべて取り消す。
    pub fn rollback(&mut self) {
        if let Some(t) = self.open.take() {
            for c in t.changes.iter().rev() {
                self.apply(&c.inverse());
            }
        }
    }

    /// 変更を記録する。同じ要素の同じ種類の値への連続した変更は、最初の「変更前」を残して1つにまとめる。
    fn record(&mut self, change: Change) {
        let auto = self.open.is_none();
        let t = self.open.get_or_insert_with(Transaction::default);
        let merged = match (t.changes.last_mut(), &change) {
            (Some(Change::Geometry { id, after, .. }), Change::Geometry { id: new_id, after: a, .. })
                if id == new_id =>
            {
                *after = *a;
                true
            }
            (Some(Change::Props { id, after, .. }), Change::Props { id: new_id, after: a, .. })
                if id == new_id =>
            {
                *after = a.clone();
                true
            }
            (Some(Change::Styles { after, .. }), Change::Styles { after: a, .. }) => {
                *after = a.clone();
                true
            }
            (Some(Change::Info { after, .. }), Change::Info { after: a, .. }) => {
                *after = a.clone();
                true
            }
            _ => false,
        };
        if !merged {
            t.changes.push(change);
        }
        if auto {
            self.commit();
        }
    }

    /// 変更を反映し、文書が書き出せる形のままなら記録する。そうでなければ元に戻す。
    fn change_checked(&mut self, change: Change) -> Result<(), EditError> {
        self.apply(&change);
        let issues = validate(&self.doc);
        if !issues.is_empty() {
            self.apply(&change.inverse());
            return Err(EditError::Invalid(issues));
        }
        self.record(change);
        Ok(())
    }

    fn set_geometry_unchecked(&mut self, id: &str, after: Geometry) -> Result<(), EditError> {
        let n = self.node_mut(id)?;
        let before = Geometry::of(n);
        after.write(n);
        self.record(Change::Geometry { id: id.to_string(), before, after });
        Ok(())
    }

    /// 要素を指定した位置へ動かす（親が自由配置のときの位置）。
    /// ドラッグ中にフレームごとに呼ばれるので、文書全体の検証はしない（位置は形を壊さない）。
    pub fn move_to(&mut self, id: &str, x: f32, y: f32) -> Result<(), EditError> {
        let g =
            Geometry { x, y, ..Geometry::of(self.node(id).ok_or_else(|| EditError::UnknownId(id.into()))?) };
        self.set_geometry_unchecked(id, g)
    }

    /// 複数の要素をまとめてずらす（1回の Undo 単位）。動かした後の位置を [x0, y0, x1, y1, ...] の順で返す。
    pub fn move_by(&mut self, ids: &[String], dx: f32, dy: f32) -> Result<Vec<f32>, EditError> {
        if let Some(id) = ids.iter().find(|id| !self.paths.contains_key(id.as_str())) {
            return Err(EditError::UnknownId(id.clone()));
        }
        let auto = self.open.is_none();
        self.begin();
        let mut out = Vec::with_capacity(ids.len() * 2);
        for id in ids {
            let n = self.node(id).expect("確認済み");
            let (x, y) = (n.x + dx, n.y + dy);
            self.move_to(id, x, y)?;
            out.extend([x, y]);
        }
        if auto {
            self.commit();
        }
        Ok(out)
    }

    /// 要素の幅を固定値にする。
    pub fn set_fixed_width(&mut self, id: &str, width: f32) -> Result<(), EditError> {
        let g = Geometry::of(self.node(id).ok_or_else(|| EditError::UnknownId(id.into()))?);
        self.set_geometry(id, Geometry { width: Sizing::Fixed(width), ..g })
    }

    /// 位置と大きさの決め方を変える。書き出せない組み合わせ（自由配置での「広げる」など）は拒む。
    pub fn set_geometry(&mut self, id: &str, g: Geometry) -> Result<(), EditError> {
        let before = Geometry::of(self.node(id).ok_or_else(|| EditError::UnknownId(id.into()))?);
        if before == g {
            return Ok(());
        }
        self.change_checked(Change::Geometry { id: id.to_string(), before, after: g })
    }

    /// 子要素以外の値をまとめて置き換える。`node` の子要素は無視する。ID と種類は変えられない。
    ///
    /// 共有スタイルを使っている値を直接変えたら、その値はスタイルから外す。
    /// 新しくスタイルを使うようにした値には、スタイルの値を書き写す。
    pub fn update(&mut self, id: &str, mut node: Node) -> Result<(), EditError> {
        let current = self.node(id).ok_or_else(|| EditError::UnknownId(id.into()))?;
        if node.id != current.id
            || std::mem::discriminant(&node.kind) != std::mem::discriminant(&current.kind)
        {
            return Err(EditError::Immutable(id.into()));
        }
        let before = Box::new(without_children(current));
        if let Some(c) = node.children_mut() {
            c.clear();
        }
        style::reconcile(&self.doc.styles, &before, &mut node);
        if *before == node {
            return Ok(());
        }
        self.change_checked(Change::Props { id: id.to_string(), before, after: Box::new(node) })
    }

    /// 共有スタイルの一覧を置き換える。使っている要素には新しい値を書き写す。
    /// 消したスタイルを使っていた値は、今の値のままスタイルから外す（1回の Undo 単位）。
    pub fn set_styles(&mut self, styles: Styles) -> Result<(), EditError> {
        if styles == self.doc.styles {
            return Ok(());
        }
        let kept = |id: &str| styles.color(id).is_some() || styles.text(id).is_some();
        let mut detach = Vec::new();
        fn walk(n: &Node, kept: &dyn Fn(&str) -> bool, out: &mut Vec<String>) {
            if n.style_refs.values().any(|id| !kept(id)) {
                out.push(n.id.clone());
            }
            n.children().iter().for_each(|c| walk(c, kept, out));
        }
        walk(&self.doc.root, &kept, &mut detach);

        let auto = self.open.is_none();
        self.begin();
        let result = (|| {
            for id in detach {
                let before = Box::new(without_children(self.node(&id).expect("たどった要素はある")));
                let mut after = before.clone();
                after.style_refs.retain(|_, s| kept(s));
                self.change_checked(Change::Props { id, before, after })?;
            }
            let before = Box::new(self.doc.styles.clone());
            self.change_checked(Change::Styles { before, after: Box::new(styles.clone()) })
        })();
        match (&result, auto) {
            (Err(_), true) => self.rollback(),
            (Ok(()), true) => self.commit(),
            _ => {}
        }
        result
    }

    /// 文書の名前とフォントを変える（1回の Undo 単位）。
    pub fn set_info(&mut self, info: DocInfo) -> Result<(), EditError> {
        let before = Box::new(self.doc.info());
        if *before == info {
            return Ok(());
        }
        let auto = self.open.is_none();
        self.begin();
        let result = self.change_checked(Change::Info { before, after: Box::new(info) });
        match (&result, auto) {
            (Err(_), true) => self.rollback(),
            (Ok(()), true) => self.commit(),
            _ => {}
        }
        result
    }

    /// 要素（子要素を含む）を `parent` の `index` 番目に入れる。
    pub fn insert(&mut self, parent: &str, index: usize, node: Node) -> Result<(), EditError> {
        let p = self.node(parent).ok_or_else(|| EditError::UnknownId(parent.into()))?;
        let NodeKind::Frame(f) = &p.kind else {
            return Err(EditError::NotAFrame(parent.into()));
        };
        let index = index.min(f.children.len());
        self.change_checked(Change::Insert { parent: parent.into(), index, node: Box::new(node) })
    }

    /// 要素を子要素ごと削除する。
    pub fn remove(&mut self, id: &str) -> Result<(), EditError> {
        let (parent, index) = self.parent_of(id).ok_or(if self.paths.contains_key(id) {
            EditError::Root
        } else {
            EditError::UnknownId(id.into())
        })?;
        let node = Box::new(self.node(id).expect("確認済み").clone());
        self.change_checked(Change::Remove { parent, index, node })
    }

    /// 要素を別の親（または同じ親の別の位置）へ移す。`index` は取り除いた後の並びでの番号。
    /// 書き出せない形になる場合は、何も変えずにエラーを返す（1回の Undo 単位）。
    pub fn move_node(&mut self, id: &str, parent: &str, index: usize) -> Result<(), EditError> {
        let (old_parent, old_index) = self.parent_of(id).ok_or(if self.paths.contains_key(id) {
            EditError::Root
        } else {
            EditError::UnknownId(id.into())
        })?;
        let target = self.paths.get(parent).ok_or_else(|| EditError::UnknownId(parent.into()))?;
        if target.starts_with(&self.paths[id]) {
            return Err(EditError::IntoItself(id.into()));
        }
        let NodeKind::Frame(f) = &self.node(parent).expect("確認済み").kind else {
            return Err(EditError::NotAFrame(parent.into()));
        };
        let len_after = f.children.len() - usize::from(parent == old_parent);
        let index = index.min(len_after);
        if parent == old_parent && index == old_index {
            return Ok(());
        }
        let node = Box::new(self.node(id).expect("確認済み").clone());
        let remove = Change::Remove { parent: old_parent, index: old_index, node: node.clone() };
        let insert = Change::Insert { parent: parent.into(), index, node };
        self.apply(&remove);
        self.apply(&insert);
        let issues = validate(&self.doc);
        if !issues.is_empty() {
            self.apply(&insert.inverse());
            self.apply(&remove.inverse());
            return Err(EditError::Invalid(issues));
        }
        let auto = self.open.is_none();
        self.begin();
        self.record(remove);
        self.record(insert);
        if auto {
            self.commit();
        }
        Ok(())
    }

    /// 要素を子要素ごと複製し、すぐ後ろに置く。自由配置なら少しずらす。新しい ID を返す。
    pub fn duplicate(&mut self, id: &str) -> Result<String, EditError> {
        let (parent, index) = self.parent_of(id).ok_or(if self.paths.contains_key(id) {
            EditError::Root
        } else {
            EditError::UnknownId(id.into())
        })?;
        let mut copy = self.node(id).expect("確認済み").clone();
        let mut taken: HashSet<String> = self.paths.keys().map(|k| k.replace('_', "-")).collect();
        fn reid(n: &mut Node, taken: &mut HashSet<String>) {
            let base = n.id.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '_');
            let base = if base.is_empty() { "node" } else { base };
            let id = (1..)
                .map(|k| format!("{base}-{k}"))
                .find(|c| !taken.contains(&c.replace('_', "-")))
                .expect("いつかは空いている");
            taken.insert(id.replace('_', "-"));
            n.id = id;
            if let Some(children) = n.children_mut() {
                for c in children {
                    reid(c, taken);
                }
            }
        }
        reid(&mut copy, &mut taken);
        // 公開名も重ならないようにする
        let mut names: HashSet<String> = HashSet::new();
        fn collect(n: &Node, out: &mut HashSet<String>) {
            out.extend(n.expose.iter().map(|e| e.name.replace('_', "-")));
            n.children().iter().for_each(|c| collect(c, out));
        }
        collect(&self.doc.root, &mut names);
        fn rename(n: &mut Node, names: &mut HashSet<String>) {
            for e in &mut n.expose {
                let base =
                    e.name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-' || c == '_').to_string();
                e.name = (2..)
                    .map(|k| format!("{base}-{k}"))
                    .find(|c| !names.contains(&c.replace('_', "-")))
                    .expect("いつかは空いている");
                names.insert(e.name.replace('_', "-"));
            }
            if let Some(children) = n.children_mut() {
                children.iter_mut().for_each(|c| rename(c, names));
            }
        }
        rename(&mut copy, &mut names);
        if matches!(
            &self.node(&parent).expect("親はある").kind,
            NodeKind::Frame(f) if matches!(f.layout, crate::Layout::Free)
        ) {
            copy.x += 16.0;
            copy.y += 16.0;
        }
        let new_id = copy.id.clone();
        self.insert(&parent, index + 1, copy)?;
        Ok(new_id)
    }

    fn apply(&mut self, change: &Change) {
        match change {
            Change::Geometry { id, after, .. } => {
                after.write(self.node_mut(id).expect("記録した要素はある"));
            }
            Change::Props { id, after, .. } => {
                let n = self.node_mut(id).expect("記録した要素はある");
                let children = n.children_mut().map(std::mem::take);
                *n = (**after).clone();
                if let (Some(slot), Some(children)) = (n.children_mut(), children) {
                    *slot = children;
                }
            }
            Change::Insert { parent, index, node } => {
                let p = self.node_mut(parent).expect("記録した親はある");
                p.children_mut().expect("親はフレーム").insert(*index, (**node).clone());
            }
            Change::Remove { parent, index, .. } => {
                let p = self.node_mut(parent).expect("記録した親はある");
                p.children_mut().expect("親はフレーム").remove(*index);
            }
            Change::Styles { after, .. } => self.doc.styles = (**after).clone(),
            Change::Info { after, .. } => self.doc.set_info((**after).clone()),
        }
        if change.is_structural() {
            self.reindex();
        }
        // 共有スタイルの値を、使っている要素に書き写す（位置と大きさの変更はスタイルに関わらない）
        match change {
            Change::Geometry { .. } | Change::Remove { .. } | Change::Info { .. } => {}
            Change::Props { id, .. } => {
                let styles = std::mem::take(&mut self.doc.styles);
                style::apply(self.node_mut(id).expect("記録した要素はある"), &styles);
                self.doc.styles = styles;
            }
            Change::Insert { .. } | Change::Styles { .. } => style::sync(&mut self.doc),
        }
    }

    /// 直前の操作を取り消す。取り消したら true。
    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some(t) = self.undo.pop() else {
            return false;
        };
        for c in t.changes.iter().rev() {
            self.apply(&c.inverse());
        }
        self.redo.push(t);
        true
    }

    /// 取り消した操作をやり直す。やり直したら true。
    pub fn redo(&mut self) -> bool {
        self.commit();
        let Some(t) = self.redo.pop() else {
            return false;
        };
        for c in &t.changes {
            self.apply(c);
        }
        self.undo.push(t);
        true
    }
}

/// 子要素を除いた複製。
pub fn without_children(n: &Node) -> Node {
    let mut copy = Node { kind: n.kind.clone(), ..n.clone() };
    if let Some(c) = copy.children_mut() {
        c.clear();
    }
    copy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::from_json;

    fn editor() -> Editor {
        Editor::new(
            from_json(
                r##"{ "version": 1, "name": "Demo",
                      "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
                                "children": [
                                  { "id": "a", "x": 10, "y": 20, "width": {"fixed": 40}, "height": {"fixed": 20}, "type": "rect" },
                                  { "id": "group", "width": {"fixed": 100}, "height": {"fixed": 50}, "type": "frame",
                                    "children": [ { "id": "b", "x": 1, "y": 2, "width": {"fixed": 4}, "height": {"fixed": 4}, "type": "rect",
                                                    "expose": [ { "target": "visible", "name": "b-shown" } ] } ] } ] } }"##,
            )
            .unwrap(),
        )
    }

    fn pos(e: &Editor, id: &str) -> (f32, f32) {
        let n = e.node(id).unwrap();
        (n.x, n.y)
    }

    #[test]
    fn drag_is_one_undo_step() {
        let mut e = editor();
        e.begin();
        for i in 1..=60 {
            e.move_to("a", 10.0 + i as f32, 20.0).unwrap();
        }
        e.commit();
        assert_eq!(pos(&e, "a"), (70.0, 20.0));
        assert!(e.undo());
        assert_eq!(pos(&e, "a"), (10.0, 20.0));
        assert!(!e.undo(), "ドラッグ全体で1回分");
        assert!(e.redo());
        assert_eq!(pos(&e, "a"), (70.0, 20.0));
    }

    #[test]
    fn move_by_reaches_nested_nodes() {
        let mut e = editor();
        let out = e.move_by(&["a".into(), "b".into()], 5.0, -1.0).unwrap();
        assert_eq!(out, [15.0, 19.0, 6.0, 1.0]);
        assert!(e.undo());
        assert_eq!(pos(&e, "a"), (10.0, 20.0), "まとめて1回分で戻る");
        assert_eq!(pos(&e, "b"), (1.0, 2.0));
        assert!(e.move_by(&["a".into(), "nope".into()], 1.0, 1.0).is_err());
        assert_eq!(pos(&e, "a"), (10.0, 20.0), "失敗したら何も動かさない");
    }

    #[test]
    fn width_change_and_unknown_id() {
        let mut e = editor();
        e.set_fixed_width("group", 150.0).unwrap();
        assert_eq!(e.node("group").unwrap().width, Sizing::Fixed(150.0));
        assert!(e.undo());
        assert_eq!(e.node("group").unwrap().width, Sizing::Fixed(100.0));
        assert_eq!(e.move_to("nope", 0.0, 0.0), Err(EditError::UnknownId("nope".into())));
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut e = editor();
        e.move_to("a", 0.0, 0.0).unwrap();
        e.undo();
        e.move_to("b", 9.0, 9.0).unwrap();
        assert!(!e.redo());
    }

    fn rect(id: &str) -> Node {
        crate::from_json(&format!(
            r#"{{ "version": 1, "name": "X", "root": {{ "id": "{id}", "width": {{"fixed": 10}}, "height": {{"fixed": 10}}, "type": "rect" }} }}"#
        ))
        .unwrap()
        .root
    }

    #[test]
    fn insert_remove_and_undo() {
        let mut e = editor();
        let id = e.new_id("rect");
        assert_eq!(id, "rect-1");
        e.insert("group", 0, rect(&id)).unwrap();
        assert_eq!(e.parent_of("rect-1"), Some(("group".into(), 0)));
        assert_eq!(e.parent_of("b"), Some(("group".into(), 1)), "後ろの要素の番号も更新される");
        assert!(e.insert("a", 0, rect("x")).is_err(), "四角形は子を持てない");
        assert!(matches!(e.insert("group", 0, rect("b")), Err(EditError::Invalid(_))), "ID の重複");
        e.remove("group").unwrap();
        assert!(e.node("b").is_none());
        assert!(e.undo());
        assert_eq!(e.node("b").unwrap().x, 1.0, "子要素ごと戻る");
        assert!(e.undo());
        assert!(e.node("rect-1").is_none());
        assert_eq!(e.remove("page"), Err(EditError::Root));
    }

    #[test]
    fn update_props_merges_and_rejects_invalid() {
        let mut e = editor();
        let mut n = without_children(e.node("group").unwrap());
        n.opacity = 0.5;
        e.begin();
        e.update("group", n.clone()).unwrap();
        n.opacity = 0.25;
        e.update("group", n.clone()).unwrap();
        e.commit();
        assert_eq!(e.node("group").unwrap().children().len(), 1, "子要素は残る");
        n.opacity = 2.0;
        assert!(matches!(e.update("group", n.clone()), Err(EditError::Invalid(_))));
        assert_eq!(e.node("group").unwrap().opacity, 0.25, "不正な値は反映しない");
        n.id = "other".into();
        assert_eq!(e.update("group", n), Err(EditError::Immutable("group".into())));
        assert!(e.undo());
        assert_eq!(e.node("group").unwrap().opacity, 1.0, "連続した変更は1回で戻る");
        assert!(!e.undo());
    }

    #[test]
    fn move_node_between_parents() {
        let mut e = editor();
        e.move_node("a", "group", 1).unwrap();
        assert_eq!(e.parent_of("a"), Some(("group".into(), 1)));
        assert_eq!(e.parent_of("group"), Some(("page".into(), 0)));
        assert_eq!(e.move_node("b", "a", 0), Err(EditError::NotAFrame("a".into())));
        assert_eq!(e.move_node("group", "group", 0), Err(EditError::IntoItself("group".into())));
        assert!(e.undo());
        assert_eq!(e.parent_of("a"), Some(("page".into(), 0)), "1回で元の位置へ");
        // 並べ替え
        e.move_node("a", "page", 1).unwrap();
        assert_eq!(e.parent_of("a"), Some(("page".into(), 1)));
    }

    #[test]
    fn duplicate_gives_new_ids() {
        let mut e = editor();
        let id = e.duplicate("group").unwrap();
        assert_eq!(id, "group-1");
        let copy = e.node(&id).unwrap();
        assert_eq!(copy.children()[0].id, "b-1");
        assert_eq!(copy.children()[0].exposed(crate::ExposeTarget::Visible), Some("b-shown-2"));
        assert_eq!((copy.x, copy.y), (16.0, 16.0));
        assert_eq!(e.parent_of(&id), Some(("page".into(), 2)));
        assert!(crate::validate(e.document()).is_empty());
    }

    #[test]
    fn rejects_clashing_expose_name() {
        let mut e = editor();
        let mut a = crate::editor::without_children(e.node("a").unwrap());
        a.expose = vec![crate::Expose { target: crate::ExposeTarget::Visible, name: "b_shown".into() }];
        assert!(matches!(e.update("a", a), Err(EditError::Invalid(_))));
        assert!(e.node("a").unwrap().expose.is_empty());
    }

    #[test]
    fn rollback_discards_open_changes() {
        let mut e = editor();
        e.begin();
        e.move_to("a", 0.0, 0.0).unwrap();
        e.remove("b").unwrap();
        e.rollback();
        assert_eq!(pos(&e, "a"), (10.0, 20.0));
        assert!(e.node("b").is_some());
        assert!(!e.can_undo());
    }

    fn styled() -> Editor {
        Editor::new(
            from_json(
                r##"{ "version": 1, "name": "Demo",
                      "styles": { "colors": [ { "id": "c1", "name": "primary", "values": { "default": "#2563eb" } } ] },
                      "root": { "id": "page", "width": {"fixed": 200}, "height": {"fixed": 100}, "type": "frame",
                                "children": [
                                  { "id": "a", "width": {"fixed": 40}, "height": {"fixed": 20}, "type": "rect",
                                    "fill": "#000", "style_refs": { "fill": "c1" } },
                                  { "id": "b", "width": {"fixed": 40}, "height": {"fixed": 20}, "type": "rect",
                                    "fill": "#000", "style_refs": { "fill": "c1" } } ] } }"##,
            )
            .unwrap(),
        )
    }

    fn fill(e: &Editor, id: &str) -> String {
        match &e.node(id).unwrap().kind {
            NodeKind::Rect(r) => serde_json::to_string(&r.shape.fill).unwrap(),
            _ => panic!(),
        }
    }

    #[test]
    fn style_change_reaches_every_user_and_undoes() {
        let mut e = styled();
        assert_eq!(fill(&e, "a"), r##""#2563eb""##, "読み込み時にスタイルの値へそろえる");
        let mut styles = e.document().styles.clone();
        styles.colors[0].values.insert("default".into(), crate::Color::rgb(255, 0, 0).into());
        e.set_styles(styles).unwrap();
        assert_eq!((fill(&e, "a"), fill(&e, "b")), (r##""#ff0000""##.into(), r##""#ff0000""##.into()));
        assert!(e.undo());
        assert_eq!(fill(&e, "b"), r##""#2563eb""##);
    }

    #[test]
    fn set_info_changes_name_and_fonts_with_undo() {
        let mut e = styled();
        let before = e.document().info();
        let info = DocInfo {
            name: "Settings".into(),
            font_family: Some("My Font".into()),
            fonts: vec!["f.ttf".into()],
        };
        e.set_info(info.clone()).unwrap();
        assert_eq!(e.document().info(), info);
        assert!(e.undo());
        assert_eq!(e.document().info(), before);
        // Slint の名前として使えない名前や、同じフォントファイルの重複は受け付けない
        for bad in [
            DocInfo { name: "設定".into(), ..before.clone() },
            DocInfo { fonts: vec!["f.ttf".into(), "f.ttf".into()], ..before.clone() },
            DocInfo { font_family: Some(" ".into()), ..before.clone() },
        ] {
            assert!(e.set_info(bad).is_err());
            assert_eq!(e.document().info(), before);
        }
        assert!(!e.can_redo() || e.redo());
    }

    #[test]
    fn editing_a_styled_value_detaches_it() {
        let mut e = styled();
        let mut a = e.node("a").unwrap().clone();
        if let NodeKind::Rect(r) = &mut a.kind {
            r.shape.fill = Some(crate::Color::rgb(0, 255, 0).into());
        }
        e.update("a", a).unwrap();
        assert!(e.node("a").unwrap().style_refs.is_empty());
        assert_eq!(fill(&e, "a"), r##""#00ff00""##);
        // 付け直すとスタイルの値になる
        let mut a = e.node("a").unwrap().clone();
        a.style_refs.insert("fill".into(), "c1".into());
        e.update("a", a).unwrap();
        assert_eq!(fill(&e, "a"), r##""#2563eb""##);
    }

    #[test]
    fn removing_a_style_keeps_values() {
        let mut e = styled();
        e.set_styles(Styles::default()).unwrap();
        assert!(e.node("a").unwrap().style_refs.is_empty());
        assert_eq!(fill(&e, "a"), r##""#2563eb""##, "今の値のまま残る");
        assert!(e.undo(), "1回で戻る");
        assert_eq!(e.node("b").unwrap().style_refs.len(), 1);
        assert_eq!(e.document().styles.colors.len(), 1);
    }

    #[test]
    fn rejects_bad_style() {
        let mut e = styled();
        let mut styles = e.document().styles.clone();
        styles.colors[0].name = "1bad".into();
        assert!(matches!(e.set_styles(styles), Err(EditError::Invalid(_))));
        // グラデーションには変えられない（使っている場所が塗りなので、ここでは通る）
        let mut styles = e.document().styles.clone();
        styles.colors.push(crate::Style {
            id: "c2".into(),
            name: "Primary".into(),
            values: [("default".to_string(), crate::Color::rgb(0, 0, 0).into())].into(),
        });
        assert!(e.set_styles(styles).is_ok(), "大文字小文字は区別する");
        assert_eq!(e.document().styles.colors.len(), 2);
    }
}
