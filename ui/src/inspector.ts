// プロパティパネル: 選択中の要素の値を表示し、変更を中核へ送る。
// 色のように操作中も見た目を更新したい値は、操作の間を1つの Undo 単位にまとめる。

import type { Canvas } from "./canvas";
import { colorInput, gradientRows, h, numberInput, splitColor, type El } from "./controls";
import { widgets } from "./render/canvas.js";
import { exposeTargets, isComponentName, isExposeName } from "./wasm/sd_wasm.js";
import { DEFAULT_FONT, type Fonts } from "./fonts";
import { propsOf, type Store } from "./store";
import { newStyleId } from "./styles";
import {
  isFixed,
  layoutOf,
  children,
  type Color,
  type ColorStyle,
  type DocInfo,
  type Expose,
  type ExposeOption,
  type ExposeTarget,
  type FrameNode,
  type Layout,
  type Node,
  type Paint,
  type PartStyle,
  type Shape,
  type Sizing,
  type Styles,
  type TextStyleValue,
  type WidgetNode,
} from "./types";

const PART_LABEL: Record<string, string> = {
  body: "本体",
  label: "文字",
  track: "土台",
  knob: "つまみ",
  box: "箱",
  check: "チェック印",
  field: "枠",
  text: "文字",
  placeholder: "案内文",
  fill: "塗られた部分",
};
const STATE_LABEL: Record<string, string> = {
  normal: "通常",
  on: "オン",
  hover: "ホバー",
  pressed: "押下",
  focused: "入力中",
  disabled: "無効",
};
const WIDGET_PARTS: Record<WidgetNode["widget"], string[]> = {
  button: ["body", "label"],
  switch: ["track", "knob"],
  checkbox: ["box", "check"],
  text_input: ["field", "text", "placeholder"],
  slider: ["track", "fill", "knob"],
};
const WIDGET_STATES: Record<WidgetNode["widget"], string[]> = {
  button: ["hover", "pressed", "disabled"],
  slider: ["hover", "pressed", "disabled"],
  switch: ["on", "hover", "pressed", "disabled"],
  checkbox: ["on", "hover", "pressed", "disabled"],
  text_input: ["focused", "disabled"],
};

const TARGET_SUFFIX: Record<ExposeTarget, string> = {
  text: "text",
  image: "image",
  visible: "visible",
  enabled: "enabled",
  clicked: "clicked",
  value: "value",
};
const EXPOSE_LABEL: Record<ExposeTarget, string> = {
  text: "文字",
  image: "画像",
  visible: "表示/非表示",
  enabled: "操作できるか",
  clicked: "押されたら知らせる",
  value: "現在の値",
};
const KIND_HINT: Record<ExposeOption["kind"], string> = {
  in: "アプリから変える",
  "in-out": "アプリとやりとり",
  callback: "アプリに知らせる",
};

/** 共有スタイルを使える値の種類（中核の style.rs の Field と同じ名前）。 */
type StyleField = "fill" | "color" | "border" | "shadow" | "text";

export class Inspector {
  private shownId: string | null | undefined = undefined;

  constructor(
    private store: Store,
    private canvas: Canvas,
    private fonts: Fonts,
    private root: El,
    private platform: {
      pickImage(): Promise<string | null>;
      pickFont(): Promise<string | null>;
      notify(message: string): void;
      info(message: string): void;
      /** 共有スタイルの一覧で、そのスタイルの名前の欄を選ぶ。 */
      focusStyle(id: string): void;
    },
  ) {
    store.subscribe((what) => {
      const id = store.primary?.id ?? null;
      // 入力中の欄を作り直すと入力が途切れるので、同じ要素のままなら作り直さない
      if (what === "doc" && id === this.shownId && root.contains(document.activeElement)) return;
      this.render();
    });
  }

  render() {
    const n = this.store.primary;
    if ((n?.id ?? null) !== this.shownId && widgets.previewState.size) {
      // 別の要素を選んだら、部品の状態の確認表示をやめて通常の見た目に戻す
      widgets.previewState.clear();
      this.widgetState.clear();
      this.canvas.render();
    }
    this.shownId = n?.id ?? null;
    if (!n) {
      this.root.replaceChildren(
        h("div", { class: "empty" }, "要素を選ぶと、ここで見た目を調整できます。", h("br"), "ページ全体の大きさは、背景をクリックして選びます。"),
        this.documentSettings(),
      );
      return;
    }
    const parts: El[] = [this.general(n), this.geometry(n)];
    if (n.type === "frame") parts.push(this.layout(n));
    if (n.type === "frame" || n.type === "rect") parts.push(this.shape(n));
    if (n.type === "text") parts.push(this.text(n));
    if (n.type === "image") parts.push(this.image(n));
    if (n.type === "widget") parts.push(this.widgetValues(n), this.widgetLook(n));
    parts.push(this.store.parent(n.id) ? this.expose(n) : this.exposeList());
    this.root.replaceChildren(...parts);
  }

  // --- 文書全体の設定 ---

  /** 要素を選んでいないときに出す、文書の名前とフォント。 */
  private documentSettings(): El {
    const info = (): DocInfo => JSON.parse(this.store.editor.documentInfo());
    const set = (change: Partial<DocInfo>) =>
      this.store.edit((ed) => ed.setInfo(JSON.stringify({ ...info(), ...change })));
    const { name: docName, font_family, fonts } = info();

    const name = h("input", {
      type: "text",
      value: docName,
      spellcheck: false,
      title: "書き出すときのコンポーネント名。アプリ側のコードはこの名前で画面を使います",
    });
    name.addEventListener("input", () => name.classList.toggle("invalid", !isComponentName(name.value.trim())));
    name.addEventListener("keydown", (e) => {
      if (e.key === "Enter") name.blur();
    });
    name.addEventListener("change", () => {
      const next = name.value.trim();
      if (next === docName) return;
      if (set({ name: next })) {
        this.platform.notify(`文書名を「${docName}」から「${next}」に変えました。アプリ側のコードも合わせて直してください。`);
      } else {
        name.value = docName; // 使えない名前だった（理由は中核の検証が知らせる）
        name.classList.remove("invalid");
      }
    });

    // フォント: 同梱の書体と、加えたフォントファイルに入っていた書体から選ぶ
    const current = font_family ?? DEFAULT_FONT;
    const options = this.fonts.bundled.map((b) => ({ value: b.family, label: b.label }));
    for (const src of fonts) {
      for (const family of this.fonts.familiesOf(src)) {
        if (!options.some((o) => o.value === family)) options.push({ value: family, label: `${family}（追加）` });
      }
    }
    if (!options.some((o) => o.value === current)) options.push({ value: current, label: `${current}（見つかりません）` });
    const select = h("select", {}, ...options.map((o) => h("option", { value: o.value, selected: o.value === current }, o.label)));
    select.addEventListener("change", () => {
      if (!set({ font_family: select.value })) select.value = current;
    });

    const files = fonts.map((src) => {
      const families = this.fonts.familiesOf(src);
      const remove = h("button", { class: "link", title: "このフォントファイルを文書から外す（ファイルは消しません）" }, "外す");
      remove.addEventListener("click", () => {
        const rest = info().fonts.filter((f) => f !== src);
        const lost =
          families.includes(current) &&
          !this.fonts.bundled.some((b) => b.family === current) &&
          !rest.some((f) => this.fonts.familiesOf(f).includes(current));
        if (set({ fonts: rest, ...(lost ? { font_family: DEFAULT_FONT } : {}) }) && lost) {
          this.platform.info(`「${current}」を使えなくなったので、フォントを ${DEFAULT_FONT} に戻しました`);
        }
      });
      return h(
        "div",
        { class: "font-file", title: src },
        h("span", {}, families.join(", ") || "（読み込み中）"),
        h("span", { class: "muted" }, src.slice(src.lastIndexOf("/") + 1)),
        remove,
      );
    });

    const add = h("button", { title: "手持ちの .ttf / .otf を文書に加えて、その書体を使う" }, "フォントファイルを追加…");
    add.addEventListener("click", async () => {
      try {
        const src = await this.platform.pickFont();
        if (!src) return;
        const families = await this.fonts.loadUser(src);
        const now = info().fonts;
        set({ fonts: now.includes(src) ? now : [...now, src], font_family: families[0] });
      } catch (e) {
        this.platform.notify(e instanceof Error ? e.message : String(e));
      }
    });

    return h(
      "section",
      {},
      h("h3", {}, "文書"),
      this.row("名前", name),
      this.row("フォント", select),
      h(
        "p",
        { class: "hint" },
        "画面のすべての文字に使います。同梱の書体は、書き出すと .slint の隣の fonts/ に置きます。追加したフォントは、文書のフォルダから読み込みます。",
      ),
      ...files,
      add,
    );
  }

  // --- 変更の送り方 ---

  /** 値を変えて確定する（1回の Undo 単位）。 */
  private apply<T extends Node>(n: T, change: (copy: T) => void) {
    const copy = propsOf(n);
    change(copy);
    this.store.edit((ed) => ed.update(n.id, JSON.stringify(copy)));
  }

  /** 操作中の値を反映する。確定は commit で行う。 */
  private live<T extends Node>(n: T, change: (copy: T) => void) {
    const copy = propsOf(this.store.node(n.id) as T);
    change(copy);
    this.store.editor.begin();
    try {
      this.store.editor.update(n.id, JSON.stringify(copy));
    } catch {
      return;
    }
    this.store.changed();
  }

  private commit() {
    this.store.editor.commit();
    // 操作中は作り直さなかった欄（共有スタイルから外れた表示など）を、確定した値で作り直す
    this.render();
  }

  // --- 部品 ---

  private section(title: string, ...rows: El[]) {
    return h("section", {}, h("h3", {}, title), ...rows);
  }

  private row(label: string, ...controls: El[]) {
    return h("div", { class: "row" }, h("label", {}, label), h("div", { class: "controls" }, ...controls));
  }

  private number(value: number, onCommit: (v: number) => void, opts: { min?: number; step?: number; suffix?: string } = {}) {
    return numberInput(value, onCommit, opts);
  }

  private select<T extends string>(value: T, options: [T, string][], onChange: (v: T) => void) {
    const sel = h("select", {}, ...options.map(([v, label]) => h("option", { value: v, selected: v === value }, label)));
    sel.addEventListener("change", () => onChange(sel.value as T));
    return sel;
  }

  private check(label: string, value: boolean, onChange: (v: boolean) => void) {
    const input = h("input", { type: "checkbox", checked: value });
    input.addEventListener("change", () => onChange(input.checked));
    return h("label", { class: "check" }, input, label);
  }

  /** 色（#rrggbbaa）。色の選択中は見た目だけを更新し、閉じたときに確定する。 */
  private color(value: Color, onLive: (c: Color) => void, onCommit: () => void) {
    return colorInput(value, onLive, onCommit);
  }

  /** 共有スタイルを使っていれば選ぶ欄だけ、使っていなければ値の欄と選ぶ欄。 */
  private styled<T extends Node>(
    n: T,
    slot: string,
    field: StyleField,
    current: () => Paint | TextStyleValue | undefined,
    controls: El[],
    prepare?: (copy: T) => void,
  ): El[] {
    const picker = this.stylePicker(n, slot, field, current, prepare);
    return n.style_refs?.[slot] ? [picker] : [...controls, picker];
  }

  /**
   * 共有スタイルを選ぶ欄。`slot` は値の場所（例: `fill`、`parts.body.fill`）。
   * スタイルを選ぶと、中核がその値を要素に書き写す。値を直接変えると、中核がスタイルから外す。
   * `prepare` は、参照を付ける前に要素へ値を用意する（部品の状態の差分に、枠線などを書いておくため）。
   * `current` は今の値（「今の値でスタイルを作る」に使う）。
   */
  private stylePicker<T extends Node>(
    n: T,
    slot: string,
    field: StyleField,
    current: () => Paint | TextStyleValue | undefined,
    prepare?: (copy: T) => void,
  ) {
    const styles: Styles = this.store.doc.styles ?? {};
    const isText = field === "text";
    const list: { id: string; name: string }[] = isText
      ? styles.texts ?? []
      : (styles.colors ?? []).filter((s) => field === "fill" || typeof s.values.default === "string");
    const linked = n.style_refs?.[slot];
    const sel = h(
      "select",
      { class: linked ? "style-pick linked" : "style-pick", title: "共有スタイル" },
      h("option", { value: "" }, linked ? "スタイルを外す" : "◇"),
      ...list.map((s) => h("option", { value: s.id, selected: s.id === linked }, `◆ ${s.name}`)),
      h("option", { value: "__new" }, "＋ 今の値でスタイルを作る"),
    );
    if (!linked) {
      sel.value = "";
      sel.title = "共有スタイルを使う";
    } else {
      sel.title = "共有スタイルを使っています。値を直接変えるときは、スタイルを外します。";
    }
    sel.addEventListener("change", () => {
      const v = sel.value;
      const link = (copy: T, id: string) => {
        prepare?.(copy);
        (copy.style_refs ??= {})[slot] = id;
      };
      if (v === "__new") {
        const value = current();
        if (value === undefined) return this.render();
        const id = newStyleId(styles, isText ? "text" : "color");
        const next: Styles = structuredClone(styles);
        if (isText) (next.texts ??= []).push({ id, name: id, values: { default: value as TextStyleValue } });
        else (next.colors ??= []).push({ id, name: id, values: { default: value as Paint } } satisfies ColorStyle);
        const copy = propsOf(this.store.node(n.id) as T);
        link(copy, id);
        const ok = this.store.edit((ed) => {
          ed.setStyles(JSON.stringify(next));
          ed.update(n.id, JSON.stringify(copy));
        });
        if (ok) {
          this.platform.info(`共有スタイル「${id}」を作りました。左下の一覧で名前を付けられます。`);
          this.platform.focusStyle(id);
        }
        return;
      }
      this.apply(n, (c) => {
        if (v) link(c, v);
        else if (c.style_refs) {
          delete c.style_refs[slot];
          if (!Object.keys(c.style_refs).length) delete c.style_refs;
        }
      });
    });
    return sel;
  }

  // --- 各セクション ---

  /** アプリとの接点: 公開する対象を選び、公開名を付ける。 */
  private expose(n: Node) {
    const options: ExposeOption[] = JSON.parse(exposeTargets(JSON.stringify(propsOf(n))));
    const current = n.expose ?? [];
    const rows: El[] = [h("p", { class: "hint" }, "選んだ値は、アプリ側のコードから読み書きできるようになります。")];
    for (const opt of options) {
      const e = current.find((x) => x.target === opt.target);
      const set = (next: Expose | null) =>
        this.apply(n, (c) => {
          const list = (c.expose ?? []).filter((x) => x.target !== opt.target);
          if (next) list.push(next);
          // 公開できる対象の並び順にそろえる（書き出しの並びも安定する）
          const order = options.map((o) => o.target);
          list.sort((a, b) => order.indexOf(a.target) - order.indexOf(b.target));
          c.expose = list.length ? list : undefined;
        });
      const toggle = this.check(opt.label, !!e, (on) => {
        if (on) set({ target: opt.target, name: this.freeName(`${n.id}-${TARGET_SUFFIX[opt.target]}`) });
        else {
          set(null);
          this.platform.notify(`「${e!.name}」の公開をやめました。アプリ側のコードで使っていたら直してください。`);
        }
      });
      const row = h("div", { class: "expose" }, toggle, h("span", { class: "muted" }, KIND_HINT[opt.kind]));
      if (e) {
        const name = h("input", { type: "text", value: e.name, spellcheck: false, title: "公開名（アプリ側のコードで使う名前）" });
        name.addEventListener("input", () => name.classList.toggle("invalid", !isExposeName(name.value)));
        name.addEventListener("change", () => {
          const next = name.value.trim();
          if (next === e.name) return;
          set({ target: opt.target, name: next });
          if (this.store.node(n.id)?.expose?.some((x) => x.name === next)) {
            this.platform.notify(`公開名を「${e.name}」から「${next}」に変えました。アプリ側のコードも合わせて直してください。`);
          } else {
            name.value = e.name; // 使えない名前だった（理由は中核の検証が知らせる）
            name.classList.remove("invalid");
          }
        });
        row.append(name);
      }
      rows.push(row);
    }
    return this.section("アプリとの接点", ...rows);
  }

  /** ページ全体を選んでいるとき: 公開している接点の一覧。 */
  private exposeList() {
    const items: El[] = [];
    const walk = (n: Node) => {
      for (const e of n.expose ?? []) {
        const label = EXPOSE_LABEL[e.target];
        const b = h("button", { class: "link", title: "この要素を選ぶ" }, n.name || n.id);
        b.addEventListener("click", () => this.store.select([n.id]));
        items.push(h("div", { class: "expose-item" }, h("code", {}, e.name), h("span", { class: "muted" }, label), b));
      }
      children(n).forEach(walk);
    };
    walk(this.store.doc.root);
    if (!items.length) items.push(h("p", { class: "hint" }, "まだありません。要素を選び、「アプリとの接点」で公開する値を選びます。"));
    return this.section("アプリとの接点", ...items);
  }

  /** 文書の中でまだ使われていない公開名。 */
  private freeName(base: string) {
    const used = new Set<string>();
    const walk = (n: Node) => {
      (n.expose ?? []).forEach((e) => used.add(e.name.replaceAll("_", "-")));
      children(n).forEach(walk);
    };
    walk(this.store.doc.root);
    let name = base;
    for (let k = 2; used.has(name.replaceAll("_", "-")) || !isExposeName(name); k++) name = `${base}-${k}`;
    return name;
  }

  private general(n: Node) {
    const name = h("input", { type: "text", value: n.name ?? "", placeholder: n.id });
    name.addEventListener("change", () => this.apply(n, (c) => (c.name = name.value || undefined)));
    const kind =
      n.type === "widget"
        ? { button: "ボタン", switch: "スイッチ", checkbox: "チェックボックス", text_input: "1行入力欄", slider: "スライダー" }[n.widget]
        : { frame: "フレーム", rect: "四角形", text: "文字", image: "画像" }[n.type];
    const rows = [this.row("名前", name), this.row("種類", h("span", { class: "muted" }, `${kind}（ID: ${n.id}）`))];
    if (this.store.parent(n.id)) {
      rows.push(
        this.row(
          "不透明度",
          this.number(Math.round((n.opacity ?? 1) * 100), (v) => this.apply(n, (c) => (c.opacity = Math.min(1, Math.max(0, v / 100)))), {
            min: 0,
            suffix: "%",
          }),
        ),
      );
    }
    return this.section("要素", ...rows);
  }

  private geometry(n: Node) {
    const parent = this.store.parent(n.id);
    const parentLayout = parent ? layoutOf(parent) : null;
    const rows: El[] = [];
    if (parentLayout?.mode === "free") {
      rows.push(
        this.row(
          "位置",
          this.number(n.x ?? 0, (v) => this.apply(n, (c) => (c.x = v)), { suffix: "X" }),
          this.number(n.y ?? 0, (v) => this.apply(n, (c) => (c.y = v)), { suffix: "Y" }),
        ),
      );
    }
    const canHug =
      n.type === "text" || (n.type === "frame" && layoutOf(n).mode === "stack") || (n.type === "widget" && n.widget === "button");
    for (const [axis, key, label] of [
      ["horizontal", "width", "幅"],
      ["vertical", "height", "高さ"],
    ] as const) {
      const s: Sizing = n[key];
      const r = this.canvas.rectOf(n.id);
      const current = r ? (axis === "horizontal" ? r.w : r.h) : 0;
      const options: ["fixed" | "hug" | "fill", string][] = [["fixed", "固定"]];
      if (canHug || s === "hug") options.push(["hug", "内容に合わせる"]);
      if (parentLayout?.mode === "stack" || s === "fill") options.push(["fill", "広げる"]);
      const mode = isFixed(s) ? "fixed" : s;
      const size = this.number(isFixed(s) ? s.fixed : current, (v) => this.apply(n, (c) => (c[key] = { fixed: Math.max(0, v) })), { min: 0 });
      if (!isFixed(s)) (size as HTMLInputElement).disabled = true;
      const sel = this.select(mode, options, (m) =>
        this.apply(n, (c) => (c[key] = m === "fixed" ? { fixed: Math.round(current) } : m)),
      );
      rows.push(this.row(label, size, sel));
    }
    return this.section("位置と大きさ", ...rows);
  }

  private layout(n: FrameNode) {
    const layout = layoutOf(n);
    const mode = layout.mode === "free" ? "free" : layout.direction;
    const rows: El[] = [
      this.row(
        "並べ方",
        this.select(mode, [
          ["free", "自由配置"],
          ["vertical", "縦に並べる"],
          ["horizontal", "横に並べる"],
        ], (m) => this.setLayoutMode(n, m)),
      ),
    ];
    if (layout.mode === "stack") {
      const set = (f: (l: Extract<Layout, { mode: "stack" }>) => void) =>
        this.apply(n, (c) => f(c.layout as Extract<Layout, { mode: "stack" }>));
      const p = layout.padding ?? {};
      rows.push(
        this.row("間隔", this.number(layout.spacing ?? 0, (v) => set((l) => (l.spacing = v)), { min: 0 })),
        this.row(
          "余白",
          ...(["top", "right", "bottom", "left"] as const).map((side) =>
            this.number(p[side] ?? 0, (v) => set((l) => (l.padding = { ...l.padding, [side]: v })), {
              min: 0,
              suffix: { top: "上", right: "右", bottom: "下", left: "左" }[side],
            }),
          ),
        ),
        this.row(
          "揃え",
          this.select(layout.align ?? "start", [
            ["start", "先頭"],
            ["center", "中央"],
            ["end", "末尾"],
            ["space_between", "均等に配置"],
          ], (v) => set((l) => (l.align = v))),
        ),
      );
    }
    rows.push(this.row("", this.check("はみ出した部分を隠す", !!n.clip, (v) => this.apply(n, (c) => (c.clip = v || undefined)))));
    return this.section("中の要素の並べ方", ...rows);
  }

  /**
   * 並べ方を変える。縦横の並びから自由配置へ変えるときは、子要素を今の位置と大きさのまま固定する
   * （「広げる」は自由配置では使えないため）。
   */
  private setLayoutMode(n: FrameNode, m: "free" | "vertical" | "horizontal") {
    const frameRect = this.canvas.rectOf(n.id);
    this.store.edit((ed) => {
      if (m === "free" && layoutOf(n).mode === "stack" && frameRect) {
        for (const c of n.children) {
          const r = this.canvas.rectOf(c.id)!;
          ed.setGeometry(
            c.id,
            Math.round(r.x - frameRect.x),
            Math.round(r.y - frameRect.y),
            JSON.stringify(c.width === "fill" ? { fixed: Math.round(r.w) } : c.width),
            JSON.stringify(c.height === "fill" ? { fixed: Math.round(r.h) } : c.height),
          );
        }
      }
      const copy = propsOf(n);
      copy.layout = m === "free" ? { mode: "free" } : { mode: "stack", direction: m, spacing: 8 };
      if (m !== "free" && layoutOf(n).mode === "stack") {
        const old = layoutOf(n) as Extract<Layout, { mode: "stack" }>;
        copy.layout = { ...old, direction: m };
      }
      ed.update(n.id, JSON.stringify(copy));
    });
  }

  private shape(n: Node & Shape) {
    const fill = n.fill;
    const kind = fill === undefined ? "none" : typeof fill === "string" ? "solid" : "gradient";
    const rows: El[] = [
      this.row(
        "塗り",
        this.select(kind, [
          ["none", "なし"],
          ["solid", "単色"],
          ["gradient", "グラデーション"],
        ], (k) =>
          this.apply(n, (c) => {
            const base = typeof fill === "string" ? fill : fill?.linear_gradient.stops[0].color ?? "#d1d5db";
            c.fill =
              k === "none"
                ? undefined
                : k === "solid"
                  ? base
                  : { linear_gradient: { angle: 180, stops: [{ color: base, position: 0 }, { color: base.toLowerCase().startsWith("#fff") ? "#93c5fd" : "#ffffff", position: 1 }] } };
          }),
        ),
        ...(fill === undefined ? [] : [this.stylePicker(n, "fill", "fill", () => n.fill)]),
      ),
    ];
    if (n.style_refs?.fill) {
      // 共有スタイルの値を使っている（変えるときはスタイルを外すか、スタイルの一覧で変える）
    } else if (typeof fill === "string") {
      rows.push(this.row("色", this.color(fill, (col) => this.live(n, (c) => (c.fill = col)), () => this.commit())));
    } else if (fill) {
      rows.push(...this.gradient(n, fill));
    }
    rows.push(this.row("角丸", this.number(n.corner_radius ?? 0, (v) => this.apply(n, (c) => (c.corner_radius = v)), { min: 0 })));

    rows.push(
      this.row("", this.check("枠線", !!n.border, (v) => this.apply(n, (c) => (c.border = v ? { width: 1, color: "#111827" } : undefined)))),
    );
    if (n.border) {
      const b = n.border;
      rows.push(
        this.row("枠線の太さ", this.number(b.width, (v) => this.apply(n, (c) => (c.border = { ...b, width: v })), { min: 0 })),
        this.row(
          "枠線の色",
          ...this.styled(n, "border", "border", () => b.color, [
            this.color(b.color, (col) => this.live(n, (c) => (c.border = { ...b, color: col })), () => this.commit()),
          ]),
        ),
      );
    }
    rows.push(
      this.row("", this.check("影", !!n.shadow, (v) => this.apply(n, (c) => (c.shadow = v ? { x: 0, y: 4, blur: 12, color: "#00000040" } : undefined)))),
    );
    if (n.shadow) {
      const sh = n.shadow;
      rows.push(
        this.row(
          "影の位置",
          this.number(sh.x ?? 0, (v) => this.apply(n, (c) => (c.shadow = { ...sh, x: v })), { suffix: "X" }),
          this.number(sh.y ?? 0, (v) => this.apply(n, (c) => (c.shadow = { ...sh, y: v })), { suffix: "Y" }),
        ),
        this.row("ぼかし", this.number(sh.blur ?? 0, (v) => this.apply(n, (c) => (c.shadow = { ...sh, blur: v })), { min: 0 })),
        this.row(
          "影の色",
          ...this.styled(n, "shadow", "shadow", () => sh.color, [
            this.color(sh.color, (col) => this.live(n, (c) => (c.shadow = { ...sh, color: col })), () => this.commit()),
          ]),
        ),
      );
    }
    return this.section("見た目", ...rows);
  }

  private gradient(n: Node & Shape, fill: Exclude<Paint, string>) {
    const g = fill.linear_gradient;
    const setG = (copy: Node & Shape, f: (g: typeof fill.linear_gradient) => void) => {
      const next = structuredClone(g);
      f(next);
      next.stops.sort((a, b) => a.position - b.position);
      copy.fill = { linear_gradient: next };
    };
    return gradientRows(
      g,
      (f, live) => (live ? this.live(n, (c) => setG(c, f)) : this.apply(n, (c) => setG(c, f))),
      (label, ...controls) => this.row(label, ...controls),
      () => this.commit(),
    );
  }

  private text(n: Extract<Node, { type: "text" }>) {
    const area = h("textarea", { value: n.text, rows: 3 });
    area.addEventListener("input", () => this.live(n, (c) => (c.text = area.value)));
    area.addEventListener("change", () => this.commit());
    return this.section(
      "文字",
      this.row("内容", area),
      this.row(
        "大きさ",
        ...this.styled(n, "text", "text", () => ({ font_size: n.font_size, font_weight: n.font_weight ?? 400 }), [
          this.number(n.font_size, (v) => this.apply(n, (c) => (c.font_size = v)), { min: 1 }),
          this.select(String(n.font_weight ?? 400), [
            ["400", "標準"],
            ["700", "太字"],
          ], (v) => this.apply(n, (c) => (c.font_weight = Number(v)))),
        ]),
      ),
      this.row(
        "色",
        ...this.styled(n, "color", "color", () => n.color, [
          this.color(n.color, (col) => this.live(n, (c) => (c.color = col)), () => this.commit()),
        ]),
      ),
      this.row(
        "揃え",
        this.select(n.align ?? "left", [
          ["left", "左"],
          ["center", "中央"],
          ["right", "右"],
        ], (v) => this.apply(n, (c) => (c.align = v === "left" ? undefined : v))),
      ),
      this.row(
        "",
        this.check("幅に収まらないとき折り返す", !!n.wrap, (v) =>
          this.apply(n, (c) => {
            c.wrap = v || undefined;
            // 折り返すには幅が決まっている必要がある
            if (v && c.width === "hug") c.width = { fixed: Math.ceil(this.canvas.rectOf(n.id)?.w ?? 100) };
          }),
        ),
      ),
    );
  }

  private image(n: Extract<Node, { type: "image" }>) {
    const pick = h("button", {}, "画像を選ぶ");
    pick.addEventListener("click", async () => {
      const src = await this.platform.pickImage();
      if (src) this.apply(n, (c) => (c.src = src));
    });
    return this.section(
      "画像",
      this.row("ファイル", h("span", { class: "muted path" }, n.src), pick),
      this.row(
        "収め方",
        this.select(n.fit ?? "fill", [
          ["fill", "枠いっぱいに伸ばす"],
          ["contain", "全体を枠に収める"],
          ["cover", "枠を覆う（はみ出しは隠す）"],
        ], (v) => this.apply(n, (c) => (c.fit = v === "fill" ? undefined : v))),
      ),
    );
  }

  // --- 同梱部品 ---

  /** 部品ごとに、プロパティパネルで編集中の状態。 */
  private widgetState = new Map<string, string>();

  private widgetValues(n: WidgetNode) {
    const rows: El[] = [];
    const text = (label: string, value: string, set: (c: WidgetNode, v: string) => void) => {
      const input = h("input", { type: "text", value });
      input.addEventListener("input", () => this.live(n, (c) => set(c, input.value)));
      input.addEventListener("change", () => this.commit());
      rows.push(this.row(label, input));
    };
    const padding = () => {
      const p = n.padding ?? {};
      rows.push(
        this.row(
          "内側の余白",
          this.number(p.left ?? 0, (v) => this.apply(n, (c) => (c.padding = { ...c.padding, left: v })), { min: 0, suffix: "左" }),
          this.number(p.right ?? 0, (v) => this.apply(n, (c) => (c.padding = { ...c.padding, right: v })), { min: 0, suffix: "右" }),
        ),
      );
    };
    switch (n.widget) {
      case "button":
        text("文字", n.text ?? "", (c, v) => (c.text = v));
        padding();
        break;
      case "text_input":
        text("最初の文字", n.text ?? "", (c, v) => (c.text = v || undefined));
        text("案内文", n.placeholder ?? "", (c, v) => (c.placeholder = v || undefined));
        padding();
        break;
      case "switch":
      case "checkbox":
        rows.push(this.row("", this.check("最初はオンにする", !!n.checked, (v) => this.apply(n, (c) => (c.checked = v || undefined)))));
        break;
      case "slider":
        rows.push(
          this.row(
            "範囲",
            this.number(n.min ?? 0, (v) => this.apply(n, (c) => (c.min = v)), { suffix: "最小" }),
            this.number(n.max ?? 100, (v) => this.apply(n, (c) => (c.max = v)), { suffix: "最大" }),
          ),
          this.row("最初の値", this.number(n.value ?? 0, (v) => this.apply(n, (c) => (c.value = v)))),
        );
        break;
    }
    rows.push(
      this.row("", this.check("最初から操作できる", n.enabled !== false, (v) => this.apply(n, (c) => (c.enabled = v ? undefined : false)))),
    );
    return this.section("部品の値", ...rows);
  }

  private widgetLook(n: WidgetNode) {
    const state = this.widgetState.get(n.id) ?? "normal";
    const states = ["normal", ...WIDGET_STATES[n.widget]];
    const stateSelect = this.select(state, states.map((s) => [s, STATE_LABEL[s]] as [string, string]), (v) => {
      this.widgetState.set(n.id, v);
      if (v === "normal") widgets.previewState.delete(n.id);
      else widgets.previewState.set(n.id, v);
      this.canvas.render();
      this.render();
    });
    const rows: El[] = [this.row("状態", stateSelect)];
    if (state !== "normal") {
      rows.push(h("p", { class: "hint" }, `「${STATE_LABEL[state]}」のときに、通常と変える値だけを指定します。キャンバスにはこの状態の見た目が表示されます。`));
    }
    for (const part of WIDGET_PARTS[n.widget]) rows.push(...this.partRows(n, state, part));
    return this.section("部品の見た目", ...rows);
  }

  /** 部位の、今の状態での見た目（既定値と差分を重ねたもの）。 */
  private effective(n: WidgetNode, state: string, part: string): PartStyle {
    return JSON.parse(widgets.part(JSON.stringify(n), part, state === "normal" ? "" : state));
  }

  private setPart(n: WidgetNode, state: string, part: string, patch: Partial<PartStyle>, live = false) {
    const change = (c: WidgetNode) => {
      const target = state === "normal" ? (c.parts ??= {}) : ((c.states ??= {})[state] ??= {});
      target[part] = { ...(target[part] ?? {}), ...patch };
    };
    if (live) this.live(n, change);
    else this.apply(n, change);
  }

  private partRows(n: WidgetNode, state: string, part: string): El[] {
    const st = this.effective(n, state, part);
    const set = (patch: Partial<PartStyle>) => this.setPart(n, state, part, patch);
    // 共有スタイルを選ぶ欄。参照を付ける前に、今の見た目の値をこの部位（この状態）に書いておく
    const pick = (field: StyleField, current: () => Paint | TextStyleValue | undefined, ...controls: El[]) => {
      const slot = state === "normal" ? `parts.${part}.${field}` : `states.${state}.${part}.${field}`;
      const keys: (keyof PartStyle)[] = field === "text" ? ["font_size", "font_weight"] : [field];
      return this.styled(n, slot, field, current, controls, (c) => {
        const target = state === "normal" ? (c.parts ??= {}) : ((c.states ??= {})[state] ??= {});
        const p = (target[part] ??= {});
        for (const k of keys) (p as Record<string, unknown>)[k] ??= st[k];
      });
    };
    const liveColor = (key: "color" | "fill") => (col: string) => this.setPart(n, state, part, { [key]: col }, true);
    const overridden = state !== "normal" && !!n.states?.[state]?.[part];
    const title = h("div", { class: "part-title" }, PART_LABEL[part]);
    if (overridden) {
      const reset = h("button", { class: "link", title: "この部位の、この状態での変更を消して通常に戻す" }, "変更を消す");
      reset.addEventListener("click", () => this.apply(n, (c) => delete c.states?.[state]?.[part]));
      title.append(reset);
    }
    const rows: El[] = [title];
    const textLike = (n.widget === "button" && part === "label") || (n.widget === "text_input" && part === "text");
    if (textLike) {
      rows.push(
        this.row("色", ...pick("color", () => st.color, this.color(st.color ?? "#000000", liveColor("color"), () => this.commit()))),
        this.row(
          "文字",
          ...pick(
            "text",
            () => ({ font_size: st.font_size ?? 14, font_weight: st.font_weight ?? 400 }),
            this.number(st.font_size ?? 14, (v) => set({ font_size: v }), { min: 1 }),
            this.select(String(st.font_weight ?? 400), [
              ["400", "標準"],
              ["700", "太字"],
            ], (v) => set({ font_weight: Number(v) })),
          ),
        ),
      );
      return rows;
    }
    if (part === "placeholder") {
      rows.push(this.row("色", ...pick("color", () => st.color, this.color(st.color ?? "#9ca3af", liveColor("color"), () => this.commit()))));
      return rows;
    }
    if (part === "check") {
      rows.push(
        this.row("色", ...pick("color", () => st.color, this.color(st.color ?? "#ffffff", liveColor("color"), () => this.commit()))),
        this.row("線の太さ", this.number(st.stroke_width ?? 2, (v) => set({ stroke_width: v }), { min: 0, step: 0.5 })),
      );
      return rows;
    }
    // 四角形の部位
    const fill = typeof st.fill === "string" ? st.fill : "#00000000";
    rows.push(this.row("塗り", ...pick("fill", () => st.fill, this.color(fill, liveColor("fill"), () => this.commit()))));
    rows.push(this.row("角丸", this.number(st.corner_radius ?? 0, (v) => set({ corner_radius: v }), { min: 0 })));
    if (part === "knob" || (n.widget === "slider" && part === "track")) {
      rows.push(this.row(part === "knob" ? "大きさ" : "太さ", this.number(st.size ?? 0, (v) => set({ size: v }), { min: 0 })));
    }
    const b = st.border && st.border.width > 0 ? st.border : null;
    rows.push(this.row("", this.check("枠線", !!b, (v) => set({ border: v ? { width: 1, color: "#9ca3af" } : { width: 0, color: "#00000000" } }))));
    if (b) {
      rows.push(
        this.row(
          "枠線",
          this.number(b.width, (v) => set({ border: { ...b, width: v } }), { min: 0, step: 0.5 }),
          ...pick(
            "border",
            () => b.color,
            this.color(b.color, (col) => this.setPart(n, state, part, { border: { ...b, color: col } }, true), () => this.commit()),
          ),
        ),
      );
    }
    const sh = st.shadow && splitColor(st.shadow.color).alpha > 0 ? st.shadow : null;
    rows.push(
      this.row("", this.check("影", !!sh, (v) => set({ shadow: v ? { x: 0, y: 1, blur: 3, color: "#00000040" } : { x: 0, y: 0, blur: 0, color: "#00000000" } }))),
    );
    if (sh) {
      rows.push(
        this.row(
          "影",
          this.number(sh.x ?? 0, (v) => set({ shadow: { ...sh, x: v } }), { suffix: "X" }),
          this.number(sh.y ?? 0, (v) => set({ shadow: { ...sh, y: v } }), { suffix: "Y" }),
          this.number(sh.blur ?? 0, (v) => set({ shadow: { ...sh, blur: v } }), { min: 0, suffix: "ぼかし" }),
        ),
        this.row(
          "影の色",
          ...pick(
            "shadow",
            () => sh.color,
            this.color(sh.color, (col) => this.setPart(n, state, part, { shadow: { ...sh, color: col } }, true), () => this.commit()),
          ),
        ),
      );
    }
    return rows;
  }
}
