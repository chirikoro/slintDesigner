// キャンバス: 文書の描画、選択枠、ポインターでの選択・移動・並べ替え・大きさの変更。
//
// ドラッグで動かしている間は、中核の moveTo を呼んで DOM の位置だけを直す（文書の取り込み直しや
// 再描画はしない）。大きさの変更は文字の折り返しが変わるため、フレームごとに描き直す。

import { applyLineBreaks, build, elementOf, px, roundTextSize } from "./render/canvas.js";
import type { TextLayouter } from "./wasm/sd_wasm.js";
import type { Store } from "./store";
import { isFixed, layoutOf, type Axis, type Node, type Sizing } from "./types";

const DRAG_THRESHOLD = 3;
type Handle = "n" | "ne" | "e" | "se" | "s" | "sw" | "w" | "nw";
const ALL_HANDLES: Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];
const GROW_ONLY: Handle[] = ["e", "se", "s"];

type Drag =
  | { kind: "pending"; id: string; x: number; y: number }
  | { kind: "move"; x: number; y: number; starts: Map<string, { x: number; y: number }> }
  | { kind: "reorder"; id: string; parent: string; dir: Axis; index: number }
  | { kind: "resize"; id: string; handle: Handle; x: number; y: number; start: { x: number; y: number; w: number; h: number } };

export class Canvas {
  private page: HTMLElement | null = null;
  private drag: Drag | null = null;
  private hover: string | null = null;
  private frame = 0;
  private lastEvent: PointerEvent | null = null;

  constructor(
    private store: Store,
    private layouter: TextLayouter,
    private stage: HTMLElement,
    private host: HTMLElement,
    private overlay: HTMLElement,
  ) {
    stage.addEventListener("pointerdown", (e) => this.onDown(e));
    stage.addEventListener("dblclick", (e) => this.onDoubleClick(e));
    window.addEventListener("pointermove", (e) => this.onMove(e));
    window.addEventListener("pointerup", (e) => this.onUp(e));
    stage.addEventListener("pointerleave", () => this.setHover(null));
  }

  get family() {
    return this.store.doc.font_family ?? "Noto Sans JP";
  }

  /** 文書全体を描き直す。 */
  render() {
    const doc = this.store.doc;
    const el = build(doc.root, { kind: "root" }, this.family) as HTMLElement;
    this.host.replaceChildren(el);
    this.page = el;
    roundTextSize(el, doc, "horizontal");
    applyLineBreaks(el, doc, this.layouter, this.family);
    roundTextSize(el, doc, "vertical");
    this.drawOverlay();
  }

  private el(id: string): HTMLElement | null {
    return this.page && (elementOf(this.page, id) as HTMLElement | null);
  }

  /** ステージ左上を原点とした、要素の矩形。 */
  rectOf(id: string) {
    const el = this.el(id);
    if (!el) return null;
    const s = this.stage.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    return { x: r.left - s.left, y: r.top - s.top, w: r.width, h: r.height };
  }

  drawOverlay() {
    const parts: HTMLElement[] = [];
    const box = (id: string, cls: string) => {
      const r = this.rectOf(id);
      if (!r) return null;
      const d = document.createElement("div");
      d.className = cls;
      Object.assign(d.style, { left: px(r.x), top: px(r.y), width: px(r.w), height: px(r.h) });
      parts.push(d);
      return r;
    };
    if (this.hover && !this.store.selection.includes(this.hover)) box(this.hover, "hover-box");
    for (const id of this.store.selection) box(id, "select-box");

    const primary = this.store.primary;
    if (primary && this.store.selection.length === 1 && this.drag?.kind !== "move") {
      const r = this.rectOf(primary.id);
      if (r) {
        for (const h of this.handlesFor(primary)) {
          const d = document.createElement("div");
          d.className = "handle";
          d.dataset.handle = h;
          const hx = h.includes("w") ? 0 : h.includes("e") ? 1 : 0.5;
          const hy = h.includes("n") ? 0 : h.includes("s") ? 1 : 0.5;
          Object.assign(d.style, { left: px(r.x + r.w * hx), top: px(r.y + r.h * hy), cursor: `${h}-resize` });
          parts.push(d);
        }
      }
    }
    if (this.drag?.kind === "reorder") {
      const line = this.reorderLine(this.drag);
      if (line) parts.push(line);
    }
    this.overlay.replaceChildren(...parts);
  }

  private handlesFor(n: Node): Handle[] {
    const parent = this.store.parent(n.id);
    if (!parent) return GROW_ONLY; // 最上位は左上を動かさない
    return layoutOf(parent).mode === "free" ? ALL_HANDLES : GROW_ONLY;
  }

  // --- 選択 ---

  /** ポインターの下の要素から、選ぶ要素を決める。Figma と同じく、まず外側の要素を選び、ダブルクリックで中へ入る。 */
  private pick(target: EventTarget | null, deeper: boolean): string | null {
    const el = target instanceof Element ? target.closest<HTMLElement>("[data-id]") : null;
    if (!el || !this.page?.contains(el)) return null;
    const chain = this.store.chain(el.dataset.id!);
    if (chain.length === 1) return chain[0].id;
    const inner = chain.slice(1);
    const selected = inner.findIndex((n) => this.store.selection.includes(n.id));
    if (deeper) return inner[Math.min(selected + 1, inner.length - 1)].id;
    if (selected >= 0) return inner[selected].id;
    // 選択中の要素と同じ親を持つ要素があれば、それを選ぶ（同じ階層での選び直し）
    const p = this.store.primary;
    const parentId = p && this.store.parent(p.id)?.id;
    const sibling = parentId ? inner.find((n) => this.store.parent(n.id)?.id === parentId) : undefined;
    return (sibling ?? inner[0]).id;
  }

  private setHover(id: string | null) {
    if (this.hover === id) return;
    this.hover = id;
    this.drawOverlay();
  }

  private onDoubleClick(e: MouseEvent) {
    const id = this.pick(e.target, true);
    if (id) this.store.select([id]);
  }

  // --- ポインター操作 ---

  private onDown(e: PointerEvent) {
    if (e.button !== 0) return;
    const handle = (e.target as HTMLElement).dataset?.handle as Handle | undefined;
    const primary = this.store.primary;
    if (handle && primary) {
      const r = this.rectOf(primary.id)!;
      this.drag = {
        kind: "resize",
        id: primary.id,
        handle,
        x: e.clientX,
        y: e.clientY,
        start: { x: primary.x ?? 0, y: primary.y ?? 0, w: r.w, h: r.h },
      };
      this.store.editor.begin();
      e.preventDefault();
      return;
    }
    const id = this.pick(e.target, false);
    if (!id) {
      this.store.select([]);
      return;
    }
    if (e.shiftKey) {
      const sel = this.store.selection.includes(id)
        ? this.store.selection.filter((s) => s !== id)
        : [...this.store.selection, id];
      this.store.select(sel);
      return;
    }
    if (!this.store.selection.includes(id)) this.store.select([id]);
    if (this.store.parent(id)) this.drag = { kind: "pending", id, x: e.clientX, y: e.clientY };
    e.preventDefault();
  }

  private onMove(e: PointerEvent) {
    if (!this.drag) {
      if (this.stage.contains(e.target as globalThis.Node)) this.setHover(this.pick(e.target, false));
      return;
    }
    this.lastEvent = e;
    if (!this.frame) this.frame = requestAnimationFrame(() => this.step());
  }

  /** ドラッグ中の処理は、1フレームに1回にまとめる。 */
  private step() {
    this.frame = 0;
    const e = this.lastEvent;
    const d = this.drag;
    if (!e || !d) return;
    if (d.kind === "pending") {
      if (Math.hypot(e.clientX - d.x, e.clientY - d.y) < DRAG_THRESHOLD) return;
      this.drag = this.startDrag(d);
      if (!this.drag) return;
    }
    const drag = this.drag!;
    switch (drag.kind) {
      case "move": {
        const dx = Math.round(e.clientX - drag.x);
        const dy = Math.round(e.clientY - drag.y);
        for (const [id, s] of drag.starts) {
          this.store.editor.moveTo(id, s.x + dx, s.y + dy);
          const el = this.el(id);
          if (el) {
            el.style.left = px(s.x + dx);
            el.style.top = px(s.y + dy);
          }
        }
        break;
      }
      case "reorder":
        drag.index = this.reorderIndex(drag, e);
        break;
      case "resize":
        this.resizeStep(drag, e);
        return; // 描き直しで選択枠も更新される
    }
    this.drawOverlay();
  }

  private startDrag(d: { id: string; x: number; y: number }): Drag | null {
    const parent = this.store.parent(d.id)!;
    const layout = layoutOf(parent);
    if (layout.mode === "stack") {
      if (this.store.selection.length !== 1) return null;
      return { kind: "reorder", id: d.id, parent: parent.id, dir: layout.direction, index: this.store.editor.indexOf(d.id)! };
    }
    // 自由配置の親を持つ要素だけを動かす
    const starts = new Map<string, { x: number; y: number }>();
    for (const id of this.store.selection) {
      const n = this.store.node(id)!;
      const p = this.store.parent(id);
      if (p && layoutOf(p).mode === "free") starts.set(id, { x: n.x ?? 0, y: n.y ?? 0 });
    }
    if (starts.size === 0) return null;
    this.store.editor.begin();
    return { kind: "move", x: d.x, y: d.y, starts };
  }

  private siblingsRects(drag: { id: string; parent: string }) {
    const parent = this.store.node(drag.parent)!;
    if (parent.type !== "frame") return [];
    return parent.children.filter((c) => c.id !== drag.id).map((c) => this.rectOf(c.id)!);
  }

  /** 並べ替え先の番号（ドラッグ中の要素を除いた並びでの番号）。 */
  private reorderIndex(drag: { id: string; parent: string; dir: Axis }, e: PointerEvent) {
    const s = this.stage.getBoundingClientRect();
    const p = drag.dir === "horizontal" ? e.clientX - s.left : e.clientY - s.top;
    const rects = this.siblingsRects(drag);
    return rects.filter((r) => (drag.dir === "horizontal" ? r.x + r.w / 2 : r.y + r.h / 2) < p).length;
  }

  private reorderLine(drag: { id: string; parent: string; dir: Axis; index: number }) {
    const rects = this.siblingsRects(drag);
    const parent = this.rectOf(drag.parent);
    if (!parent) return null;
    const horizontal = drag.dir === "horizontal";
    let pos: number;
    if (rects.length === 0) pos = horizontal ? parent.x + 4 : parent.y + 4;
    else if (drag.index < rects.length) {
      const r = rects[drag.index];
      pos = horizontal ? r.x - 2 : r.y - 2;
    } else {
      const r = rects[rects.length - 1];
      pos = horizontal ? r.x + r.w + 1 : r.y + r.h + 1;
    }
    const line = document.createElement("div");
    line.className = "insert-line";
    Object.assign(
      line.style,
      horizontal
        ? { left: px(pos), top: px(parent.y), width: "2px", height: px(parent.h) }
        : { left: px(parent.x), top: px(pos), width: px(parent.w), height: "2px" },
    );
    return line;
  }

  private resizeStep(drag: Extract<Drag, { kind: "resize" }>, e: PointerEvent) {
    const n = this.store.node(drag.id);
    if (!n) return;
    const dx = Math.round(e.clientX - drag.x);
    const dy = Math.round(e.clientY - drag.y);
    const { start, handle } = drag;
    let { x, y, w, h } = start;
    if (handle.includes("e")) w = start.w + dx;
    if (handle.includes("s")) h = start.h + dy;
    if (handle.includes("w")) {
      w = Math.max(1, start.w - dx);
      x = start.x + start.w - w;
    }
    if (handle.includes("n")) {
      h = Math.max(1, start.h - dy);
      y = start.y + start.h - h;
    }
    const width: Sizing = handle.includes("e") || handle.includes("w") ? { fixed: Math.max(1, w) } : n.width;
    const height: Sizing = handle.includes("n") || handle.includes("s") ? { fixed: Math.max(1, h) } : n.height;
    try {
      this.store.editor.setGeometry(drag.id, x, y, JSON.stringify(width), JSON.stringify(height));
    } catch {
      return; // 書き出せない大きさ（折り返す文字の幅を内容に合わせる等）は無視する
    }
    this.store.changed();
  }

  private onUp(_e: PointerEvent) {
    const d = this.drag;
    this.drag = null;
    if (this.frame) {
      cancelAnimationFrame(this.frame);
      this.frame = 0;
      if (d && d.kind !== "pending") {
        this.drag = d;
        this.step(); // 最後の位置を反映する
        this.drag = null;
      }
    }
    if (!d || d.kind === "pending") return;
    switch (d.kind) {
      case "move":
      case "resize":
        this.store.editor.commit();
        this.store.changed();
        break;
      case "reorder":
        this.store.edit((ed) => ed.moveNode(d.id, d.parent, d.index));
        this.drawOverlay();
        break;
    }
  }

  /** 選択中の、自由配置の要素を矢印キーで動かす。 */
  nudge(dx: number, dy: number) {
    const ids = this.store.selection.filter((id) => {
      const p = this.store.parent(id);
      return p && layoutOf(p).mode === "free";
    });
    if (ids.length) this.store.edit((ed) => void ed.moveBy(ids, dx, dy));
  }
}

export const sizingLabel = (s: Sizing) => (isFixed(s) ? "固定" : s === "hug" ? "内容に合わせる" : "広げる");
