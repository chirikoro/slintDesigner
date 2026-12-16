//! 編集操作と Undo/Redo。
//!
//! 画面（TypeScript）は、ドラッグ中もフレームごとにここを呼ぶ。そのため1回の操作で
//! 文書全体を複製・書き出しせず、ID から要素へ直接たどって必要な値だけを変える。
//! ドラッグのように連続する変更は `begin`〜`commit` で1つの Undo 単位にまとめる。

use crate::model::{Document, Node, Sizing};
use std::collections::HashMap;

/// 元に戻すための記録。変更前と変更後の値を持つ。
#[derive(Debug, Clone, PartialEq)]
enum Change {
    Position { id: String, before: (f32, f32), after: (f32, f32) },
    Width { id: String, before: Sizing, after: Sizing },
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
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownId(id) => write!(f, "要素 {id} が見つかりません"),
        }
    }
}

impl Editor {
    pub fn new(doc: Document) -> Self {
        let mut paths = HashMap::new();
        fn walk(n: &Node, path: &mut Vec<usize>, out: &mut HashMap<String, Vec<usize>>) {
            out.insert(n.id.clone(), path.clone());
            for (i, c) in n.children().iter().enumerate() {
                path.push(i);
                walk(c, path, out);
                path.pop();
            }
        }
        walk(&doc.root, &mut Vec::new(), &mut paths);
        Self { doc, paths, undo: Vec::new(), redo: Vec::new(), open: None }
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
            let crate::NodeKind::Frame(f) = &mut n.kind else {
                unreachable!("子を持つのはフレームだけ")
            };
            n = &mut f.children[i];
        }
        Ok(n)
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

    /// 変更を記録する。同じ要素の同じ値への連続した変更は、最初の「変更前」を残して1つにまとめる。
    fn record(&mut self, change: Change) {
        let auto = self.open.is_none();
        let t = self.open.get_or_insert_with(Transaction::default);
        let merged = t.changes.iter_mut().rev().find_map(|c| match (c, &change) {
            (Change::Position { id, after, .. }, Change::Position { id: new_id, after: a, .. })
                if id == new_id =>
            {
                *after = *a;
                Some(())
            }
            (Change::Width { id, after, .. }, Change::Width { id: new_id, after: a, .. })
                if id == new_id =>
            {
                *after = *a;
                Some(())
            }
            _ => None,
        });
        if merged.is_none() {
            t.changes.push(change);
        }
        if auto {
            self.commit();
        }
    }

    /// 要素を指定した位置へ動かす（親が自由配置のときの位置）。
    pub fn move_to(&mut self, id: &str, x: f32, y: f32) -> Result<(), EditError> {
        let n = self.node_mut(id)?;
        let before = (n.x, n.y);
        n.x = x;
        n.y = y;
        self.record(Change::Position { id: id.to_string(), before, after: (x, y) });
        Ok(())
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
        let n = self.node_mut(id)?;
        let before = n.width;
        n.width = Sizing::Fixed(width);
        self.record(Change::Width { id: id.to_string(), before, after: Sizing::Fixed(width) });
        Ok(())
    }

    fn apply(&mut self, change: &Change, forward: bool) {
        match change {
            Change::Position { id, before, after } => {
                let (x, y) = if forward { *after } else { *before };
                let n = self.node_mut(id).expect("記録した要素は消えない");
                n.x = x;
                n.y = y;
            }
            Change::Width { id, before, after } => {
                let w = if forward { *after } else { *before };
                self.node_mut(id).expect("記録した要素は消えない").width = w;
            }
        }
    }

    /// 直前の操作を取り消す。取り消したら true。
    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some(t) = self.undo.pop() else { return false };
        for c in t.changes.iter().rev() {
            self.apply(c, false);
        }
        self.redo.push(t);
        true
    }

    /// 取り消した操作をやり直す。やり直したら true。
    pub fn redo(&mut self) -> bool {
        self.commit();
        let Some(t) = self.redo.pop() else { return false };
        for c in &t.changes {
            self.apply(c, true);
        }
        self.undo.push(t);
        true
    }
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
                                    "children": [ { "id": "b", "x": 1, "y": 2, "width": {"fixed": 4}, "height": {"fixed": 4}, "type": "rect" } ] } ] } }"##,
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
}
