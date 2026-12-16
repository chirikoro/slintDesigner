// パネルで使う入力部品。プロパティパネルと共有スタイルの一覧で共通。

import type { Color, LinearGradient } from "./types";

export type El = HTMLElement;
type DomNode = globalThis.Node;

export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> & { class?: string } = {},
  ...kids: (DomNode | string)[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  const { class: cls, ...rest } = props;
  if (cls) el.className = cls;
  Object.assign(el, rest);
  el.append(...kids);
  return el;
}

export const round = (v: number) => Math.round(v * 100) / 100;

/** 数値の入力欄。確定（Enter や欄を離れたとき）に onCommit を呼ぶ。 */
export function numberInput(
  value: number,
  onCommit: (v: number) => void,
  opts: { min?: number; step?: number; suffix?: string } = {},
): El {
  const input = h("input", { type: "number", value: String(round(value)), step: String(opts.step ?? 1) });
  if (opts.min !== undefined) input.min = String(opts.min);
  input.addEventListener("change", () => {
    const v = Number(input.value);
    if (input.value !== "" && Number.isFinite(v)) onCommit(v);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") input.blur();
  });
  if (!opts.suffix) return input;
  return h("span", { class: "with-suffix" }, input, h("span", {}, opts.suffix));
}

/** 色（#rrggbbaa）。色の選択中は onLive で見た目だけを更新し、閉じたときに onCommit で確定する。 */
export function colorInput(value: Color, onLive: (c: Color) => void, onCommit: () => void): El {
  const { rgb, alpha } = splitColor(value);
  const picker = h("input", { type: "color", value: rgb });
  const opacity = h("input", { type: "number", min: "0", max: "100", step: "1", value: String(alpha) });
  const current = () => joinColor(picker.value, Number(opacity.value));
  picker.addEventListener("input", () => onLive(current()));
  picker.addEventListener("change", () => {
    onLive(current());
    onCommit();
  });
  opacity.addEventListener("change", () => {
    onLive(current());
    onCommit();
  });
  return h("span", { class: "color" }, picker, h("span", { class: "with-suffix" }, opacity, h("span", {}, "%")));
}

/**
 * グラデーションの編集欄（角度と色の並び）。`change(f, live)` は、f で変えたグラデーションを反映する
 * （live なら操作中の見た目の更新）。`row(label, ...controls)` で1行を作る。
 */
export function gradientRows(
  g: LinearGradient,
  change: (f: (g: LinearGradient) => void, live?: boolean) => void,
  row: (label: string, ...controls: El[]) => El,
  commit: () => void,
): El[] {
  const rows: El[] = [row("角度", numberInput(g.angle, (v) => change((x) => (x.angle = v)), { suffix: "°" }))];
  g.stops.forEach((s, i) => {
    const remove = h("button", { class: "icon", title: "この色を削除", disabled: g.stops.length <= 2 }, "×");
    remove.addEventListener("click", () => change((x) => x.stops.splice(i, 1)));
    rows.push(
      row(
        `色 ${i + 1}`,
        colorInput(s.color, (col) => change((x) => (x.stops[i].color = col), true), commit),
        numberInput(Math.round(s.position * 100), (v) => change((x) => (x.stops[i].position = Math.min(1, Math.max(0, v / 100)))), {
          min: 0,
          suffix: "%",
        }),
        remove,
      ),
    );
  });
  const add = h("button", {}, "色を追加");
  add.addEventListener("click", () => change((x) => x.stops.push({ color: x.stops[x.stops.length - 1].color, position: 1 })));
  rows.push(row("", add));
  return rows;
}

/** グラデーションの見本に使う CSS。 */
export function gradientCss(g: LinearGradient) {
  return `linear-gradient(${g.angle}deg, ${g.stops.map((s) => `${s.color} ${s.position * 100}%`).join(", ")})`;
}

/** `#rrggbb[aa]` を、色と不透明度（%）に分ける。 */
export function splitColor(c: Color) {
  let hex = c.slice(1);
  if (hex.length === 3) hex = [...hex].map((d) => d + d).join("");
  const alpha = hex.length === 8 ? Math.round((parseInt(hex.slice(6), 16) / 255) * 100) : 100;
  return { rgb: `#${hex.slice(0, 6)}`, alpha };
}

export function joinColor(rgb: string, alphaPercent: number): Color {
  const a = Math.round((Math.min(100, Math.max(0, alphaPercent)) / 100) * 255);
  return a === 255 ? rgb : rgb + a.toString(16).padStart(2, "0");
}
