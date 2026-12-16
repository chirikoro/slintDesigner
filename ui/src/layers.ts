// レイヤーパネル: 要素の木を表示し、選択と並べ替えを行う。

import type { Store } from "./store";
import { children, layoutOf, type Node } from "./types";

const ICON: Record<Node["type"], string> = { frame: "▢", rect: "■", text: "T", image: "▨", widget: "◉" };

export class Layers {
  private list: HTMLElement;

  constructor(
    private store: Store,
    root: HTMLElement,
  ) {
    const head = document.createElement("div");
    head.className = "panel-head";
    head.append("レイヤー", this.button("↑", "1つ前へ（自由配置では奥へ）", -1), this.button("↓", "1つ後ろへ（自由配置では手前へ）", 1));
    this.list = document.createElement("div");
    this.list.className = "tree";
    root.replaceChildren(head, this.list);
    store.subscribe(() => this.render());
  }

  private button(label: string, title: string, delta: number) {
    const b = document.createElement("button");
    b.className = "icon";
    b.textContent = label;
    b.title = title;
    b.addEventListener("click", () => this.shift(delta));
    return b;
  }

  /** 選択中の要素を、同じ親の中で前後に動かす。 */
  private shift(delta: number) {
    const n = this.store.primary;
    const parent = n && this.store.parent(n.id);
    if (!n || !parent) return;
    const index = this.store.editor.indexOf(n.id)!;
    const target = index + delta;
    if (target < 0 || target >= children(parent).length) return;
    this.store.edit((ed) => ed.moveNode(n.id, parent.id, target));
  }

  render() {
    const rows: HTMLElement[] = [];
    const walk = (n: Node, depth: number, parent: Node | null) => {
      const row = document.createElement("div");
      row.className = "layer" + (this.store.selection.includes(n.id) ? " selected" : "");
      row.style.paddingLeft = `${8 + depth * 14}px`;
      const icon = document.createElement("span");
      icon.className = "layer-icon";
      icon.textContent = ICON[n.type];
      const label = document.createElement("span");
      label.textContent = n.name || (n.type === "text" ? n.text.split("\n")[0].slice(0, 24) : n.id);
      row.append(icon, label);
      if (n.expose?.length) {
        const mark = document.createElement("span");
        mark.className = "layer-expose";
        mark.textContent = "⇄";
        mark.title = "アプリとの接点: " + n.expose.map((e) => e.name).join(", ");
        row.append(mark);
      }
      if (parent && layoutOf(parent).mode === "stack") row.title = "縦横の並びの中の要素";
      row.addEventListener("click", (e) => {
        if (e.shiftKey) {
          const sel = this.store.selection.includes(n.id)
            ? this.store.selection.filter((s) => s !== n.id)
            : [...this.store.selection, n.id];
          this.store.select(sel);
        } else this.store.select([n.id]);
      });
      rows.push(row);
      for (const c of children(n)) walk(c, depth + 1, n);
    };
    walk(this.store.doc.root, 0, null);
    this.list.replaceChildren(...rows);
  }
}
