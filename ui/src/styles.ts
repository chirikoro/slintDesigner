// 共有スタイルの一覧: 色と文字のスタイルを作り、名前と値を変え、消す。
// 値を変えると、中核がそのスタイルを使っているすべての要素に反映する。

import { colorInput, gradientCss, gradientRows, h, numberInput, type El } from "./controls";
import type { Store } from "./store";
import { isStyleName } from "./wasm/sd_wasm.js";
import { children, type LinearGradient, type Node, type Paint, type Styles } from "./types";

export class StylesPanel {
  private body: El;
  /** グラデーションの編集欄を開いているスタイル */
  private open = new Set<string>();

  constructor(
    private store: Store,
    root: El,
    private notify: { info(m: string): void; warn(m: string): void },
  ) {
    const addColor = h("button", { title: "単色のスタイルを足す" }, "＋色");
    addColor.addEventListener("click", () => this.add("color", "#2563eb"));
    const addGradient = h("button", { title: "グラデーションのスタイルを足す" }, "＋グラデ");
    addGradient.addEventListener("click", () =>
      this.add("color", { linear_gradient: { angle: 90, stops: [{ color: "#3b82f6", position: 0 }, { color: "#ec4899", position: 1 }] } }),
    );
    const addText = h("button", { title: "文字のスタイル（大きさと太さ）を足す" }, "＋文字");
    addText.addEventListener("click", () => this.add("text", { font_size: 16, font_weight: 400 }));
    const head = h("div", { class: "panel-head" }, "共有スタイル", addColor, addGradient, addText);
    this.body = h("div", { class: "styles-body" });
    root.replaceChildren(head, this.body);
    store.subscribe((what) => {
      // 入力中の欄を作り直すと入力が途切れるので、文書の変更でも、一覧の中を操作中なら作り直さない
      if (what === "doc" && !this.body.contains(document.activeElement)) this.render();
    });
    this.render();
  }

  private get styles(): Styles {
    return this.store.doc.styles ?? {};
  }

  /** スタイルの名前の欄を選ぶ（新しく作ったときに、すぐ名前を付けられるように）。 */
  focus(id: string) {
    this.render();
    const input = this.body.querySelector<HTMLInputElement>(`input[data-style="${CSS.escape(id)}"]`);
    input?.scrollIntoView({ block: "nearest" });
    input?.focus();
    input?.select();
  }

  render() {
    const { colors = [], texts = [] } = this.styles;
    const rows: El[] = [];
    if (!colors.length && !texts.length) {
      rows.push(
        h(
          "p",
          { class: "hint" },
          "よく使う色や文字の大きさをスタイルにすると、まとめて変えられます。要素の色の横の「スタイル…」から、今の値でも作れます。",
        ),
      );
    }
    if (colors.length) rows.push(h("div", { class: "styles-group" }, "色"));
    colors.forEach((s, i) => {
      const v = s.values.default;
      const swatch =
        typeof v === "string"
          ? colorInput(v, (c) => this.change((x) => (x.colors![i].values.default = c), true), () => this.commit())
          : this.gradientSwatch(s.id, v.linear_gradient);
      rows.push(this.item(s.id, s.name, swatch, (x) => x.colors!.splice(i, 1)));
      if (typeof v !== "string" && this.open.has(s.id)) {
        const setG = (x: Styles, f: (g: LinearGradient) => void) => {
          const g = structuredClone(v.linear_gradient);
          f(g);
          g.stops.sort((a, b) => a.position - b.position);
          x.colors![i].values.default = { linear_gradient: g } satisfies Paint;
        };
        rows.push(
          h(
            "div",
            { class: "style-detail" },
            ...gradientRows(
              v.linear_gradient,
              (f, live) => this.change((x) => setG(x, f), live),
              (label, ...controls) => h("div", { class: "row" }, h("label", {}, label), h("div", { class: "controls" }, ...controls)),
              () => this.commit(),
            ),
          ),
        );
      }
    });
    if (texts.length) rows.push(h("div", { class: "styles-group" }, "文字"));
    texts.forEach((s, i) => {
      const v = s.values.default;
      const weight = h(
        "select",
        { title: "太さ" },
        h("option", { value: "400", selected: (v.font_weight ?? 400) === 400 }, "標準"),
        h("option", { value: "700", selected: v.font_weight === 700 }, "太字"),
      );
      weight.addEventListener("change", () => this.change((x) => (x.texts![i].values.default.font_weight = Number(weight.value))));
      const size = numberInput(v.font_size, (n) => this.change((x) => (x.texts![i].values.default.font_size = n)), { min: 1, suffix: "px" });
      const item = this.item(s.id, s.name, h("span", { class: "text-style-values" }, size, weight), (x) => x.texts!.splice(i, 1));
      item.classList.add("text");
      rows.push(item);
    });
    this.body.replaceChildren(...rows);
  }

  /** スタイル 1つの行: 値、名前、使っている数、削除。 */
  private item(id: string, name: string, value: El, remove: (x: Styles) => void) {
    const input = h("input", { type: "text", value: name, spellcheck: false, title: "スタイル名（書き出すコードで使う名前）" });
    input.dataset.style = id;
    input.addEventListener("input", () => input.classList.toggle("invalid", !isStyleName(input.value)));
    input.addEventListener("change", () => this.rename(id, name, input));
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") input.blur();
    });
    const users = usersOf(this.store.doc.root, id);
    const count = h("button", { class: "link", title: "使っている要素を選ぶ", disabled: !users.length }, `${users.length}`);
    count.addEventListener("click", () => this.store.select(users));
    const del = h("button", { class: "icon", title: "このスタイルを消す（使っている値は今の値のまま残る）" }, "×");
    del.addEventListener("click", () => {
      if (!this.store.edit((ed) => ed.setStyles(JSON.stringify(this.next(remove))))) return;
      const used = users.length ? `使っていた ${users.length} か所の要素は、今の値のまま残ります。` : "";
      this.notify.info(`共有スタイル「${name}」を消しました。${used}`);
    });
    return h("div", { class: "style-item" }, value, input, count, del);
  }

  private gradientSwatch(id: string, g: LinearGradient) {
    const b = h("button", { class: "swatch", title: "グラデーションを編集する" });
    b.style.background = gradientCss(g);
    b.classList.toggle("active", this.open.has(id));
    b.addEventListener("click", () => {
      if (!this.open.delete(id)) this.open.add(id);
      this.render();
    });
    return b;
  }

  private rename(id: string, old: string, input: HTMLInputElement) {
    const next = input.value.trim();
    if (next === old) return;
    const ok = this.store.edit((ed) =>
      ed.setStyles(
        JSON.stringify(
          this.next((x) => {
            const s = [...(x.colors ?? []), ...(x.texts ?? [])].find((s) => s.id === id);
            if (s) s.name = next;
          }),
        ),
      ),
    );
    if (ok) {
      this.notify.warn(`スタイル名を「${old}」から「${next}」に変えました。アプリ側のコードで使っていたら直してください。`);
    } else {
      input.value = old; // 使えない名前だった（理由は中核の検証が知らせる）
      input.classList.remove("invalid");
    }
  }

  private add(kind: "color" | "text", value: Paint | { font_size: number; font_weight: number }) {
    const id = newStyleId(this.styles, kind);
    const next = this.next((x) => {
      if (kind === "text") (x.texts ??= []).push({ id, name: id, values: { default: value as { font_size: number } } });
      else (x.colors ??= []).push({ id, name: id, values: { default: value as Paint } });
    });
    if (typeof value !== "string" && kind === "color") this.open.add(id);
    if (this.store.edit((ed) => ed.setStyles(JSON.stringify(next)))) this.focus(id);
  }

  private next(f: (x: Styles) => void): Styles {
    const x = structuredClone(this.styles);
    f(x);
    return x;
  }

  /** スタイルを変える。live なら操作中の見た目の更新（確定は commit）。 */
  private change(f: (x: Styles) => void, live = false) {
    const json = JSON.stringify(this.next(f));
    if (!live) {
      this.store.edit((ed) => ed.setStyles(json));
      return;
    }
    this.store.editor.begin();
    try {
      this.store.editor.setStyles(json);
    } catch {
      return;
    }
    this.store.changed();
  }

  private commit() {
    this.store.editor.commit();
    this.render();
  }
}

/** スタイルを使っている要素の ID。 */
function usersOf(root: Node, id: string): string[] {
  const out: string[] = [];
  const walk = (n: Node) => {
    if (Object.values(n.style_refs ?? {}).includes(id)) out.push(n.id);
    children(n).forEach(walk);
  };
  walk(root);
  return out;
}

/** まだ使われていないスタイルの ID（例: `color-3`）。最初の名前にも使う。 */
export function newStyleId(styles: Styles, prefix: string) {
  const used = new Set([...(styles.colors ?? []), ...(styles.texts ?? [])].flatMap((s) => [s.id, s.name.replaceAll("_", "-")]));
  for (let k = 1; ; k++) if (!used.has(`${prefix}-${k}`)) return `${prefix}-${k}`;
}
