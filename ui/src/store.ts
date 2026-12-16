// エディタの状態。文書の正本は中核（WASM の Editor）が持ち、ここはその写しと選択だけを持つ。
// 変更は必ず中核を通し、結果を写しに取り込み直す。

import type { Editor } from "./wasm/sd_wasm.js";
import { children, type Doc, type Node } from "./types";

type Listener = (what: "doc" | "selection") => void;

export class Store {
  doc!: Doc;
  /** 選択中の要素の ID。最後が主な選択。 */
  selection: string[] = [];
  /** 保存先のパス。まだ保存していなければ null。 */
  path: string | null = null;
  /**
   * 画像の相対パスの基準になるファイル。ふだんは保存先と同じ。
   * 書き出した `.slint` から開いた文書では、保存するまでその `.slint`。
   */
  base: string | null = null;
  dirty = false;

  private byId = new Map<string, Node>();
  private parents = new Map<string, Node>();
  private listeners: Listener[] = [];

  constructor(
    public editor: Editor,
    private onError: (message: string) => void,
  ) {
    this.refresh();
  }

  /** 新しい文書に差し替える。 */
  replace(editor: Editor, path: string | null, base: string | null = path) {
    this.editor.free();
    this.editor = editor;
    this.path = path;
    this.base = base;
    this.dirty = false;
    this.selection = [];
    this.refresh();
    this.emit("doc");
    this.emit("selection");
  }

  subscribe(l: Listener) {
    this.listeners.push(l);
  }

  emit(what: "doc" | "selection") {
    for (const l of this.listeners) l(what);
  }

  /** 中核の文書を写しに取り込み直す。 */
  refresh() {
    this.doc = JSON.parse(this.editor.toJson());
    this.byId.clear();
    this.parents.clear();
    const walk = (n: Node, parent: Node | null) => {
      this.byId.set(n.id, n);
      if (parent) this.parents.set(n.id, parent);
      for (const c of children(n)) walk(c, n);
    };
    walk(this.doc.root, null);
    this.selection = this.selection.filter((id) => this.byId.has(id));
  }

  node(id: string): Node | undefined {
    return this.byId.get(id);
  }

  parent(id: string): Node | undefined {
    return this.parents.get(id);
  }

  /** 最上位から id までの要素の並び（id を含む）。 */
  chain(id: string): Node[] {
    const out: Node[] = [];
    for (let n = this.node(id); n; n = this.parent(n.id)) out.unshift(n);
    return out;
  }

  get primary(): Node | undefined {
    const id = this.selection[this.selection.length - 1];
    return id === undefined ? undefined : this.node(id);
  }

  select(ids: string[]) {
    const same = ids.length === this.selection.length && ids.every((id, i) => id === this.selection[i]);
    if (same) return;
    this.selection = ids;
    this.emit("selection");
  }

  /**
   * 中核への変更をまとめて行う。失敗したら途中の変更を取り消してエラーを表示する。
   * 成功したら写しを更新し、画面に知らせる。
   */
  edit(fn: (e: Editor) => void): boolean {
    this.editor.begin();
    try {
      fn(this.editor);
    } catch (e) {
      this.editor.rollback();
      this.onError(e instanceof Error ? e.message : String(e));
      return false;
    }
    this.editor.commit();
    this.changed();
    return true;
  }

  /** 中核の文書が変わった後に呼ぶ。 */
  changed() {
    this.dirty = true;
    this.refresh();
    this.emit("doc");
    this.emit("selection");
  }

  undo() {
    if (this.editor.undo()) this.changed();
  }

  redo() {
    if (this.editor.redo()) this.changed();
  }
}

/** 子要素を除いた要素の写し（中核の update に渡す形）。 */
export function propsOf<T extends Node>(n: T): T {
  const copy = structuredClone(n);
  if (copy.type === "frame") copy.children = [];
  return copy;
}
