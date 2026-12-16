// 技術検証用の Web 側の描画（比較 render.js と計測 bench.js で共有する）。
// 保存形式の JSON を DOM と CSS で描く。
//
// 自動レイアウトは、Slint 1.19 の solve_box_layout（i-slint-core/layout.rs）に合わせている。
// - 並べる方向: 固定・内容に合わせるは伸縮しない。広げるは本来の大きさを起点に余りを受け取る
//   （CSS の flex: 1 1 auto に相当）。
// - 直交方向: 固定・内容に合わせるは先頭に置く。広げるは親いっぱいにする。
// - space-between は、設定した間隔を使わず余りを均等に配る。
//
// 文字の改行位置は CSS に任せず、Rust の中核（WASM）で Slint と同じ parley を使って求める。
import init, { TextLayouter, Editor } from "./pkg/sd_wasm.js";

export { Editor };

export const FONT_FILES = ["../assets/fonts/NotoSansJP-Regular.ttf", "../assets/fonts/NotoSansJP-Bold.ttf"];
export const ASSET_PREFIX = { value: "../fixtures/" }; // ページから見たデザインのフォルダ

export const px = (v) => `${v}px`;
const isFixed = (s) => typeof s === "object" && s !== null && "fixed" in s;
const sizeKey = (axis) => (axis === "horizontal" ? "width" : "height");
const cross = (axis) => (axis === "horizontal" ? "vertical" : "horizontal");
const sizingOf = (node, axis) => (axis === "horizontal" ? node.width : node.height);

// フォントの縦の寸法（hhea の ascent・descent・lineGap と 1em の単位数）。
// Slint（parley）は行の高さをこの値から小数のまま求める。Chrome の line-height: normal は
// 整数に丸めるので、明示的に指定して合わせる。
const FONT_METRICS = {
  "Noto Sans JP": { ascent: 1160, descent: 288, lineGap: 0, unitsPerEm: 1000 },
};

function lineHeight(family, fontSize) {
  const m = FONT_METRICS[family];
  if (!m) return "normal";
  return px((fontSize * (m.ascent + m.descent + m.lineGap)) / m.unitsPerEm);
}

const JUSTIFY = {
  start: "flex-start",
  center: "center",
  end: "flex-end",
  space_between: "space-between",
};

export function build(node, parent, fontFamily) {
  const el = document.createElement(node.type === "image" ? "img" : "div");
  el.dataset.id = node.id;
  el.dataset.type = node.type;
  if (parent.kind === "stack") el.dataset.parentDir = parent.dir;
  const s = el.style;
  s.boxSizing = "border-box";

  // 位置と大きさ
  if (parent.kind === "stack") {
    const main = parent.dir;
    const ms = sizingOf(node, main);
    const cs = sizingOf(node, cross(main));
    if (isFixed(ms)) {
      s.flex = `0 0 ${px(ms.fixed)}`;
      s[sizeKey(main)] = px(ms.fixed);
    } else if (ms === "hug") {
      s.flex = "0 0 auto";
    } else {
      s.flex = "1 1 auto";
      s[main === "horizontal" ? "minWidth" : "minHeight"] = "0";
    }
    if (isFixed(cs)) {
      s[sizeKey(cross(main))] = px(cs.fixed);
      s.alignSelf = "flex-start";
    } else if (cs === "hug") {
      s.alignSelf = "flex-start";
    } else {
      s.alignSelf = "stretch";
    }
  } else {
    s.position = parent.kind === "root" ? "relative" : "absolute";
    if (parent.kind === "free") {
      s.left = px(node.x || 0);
      s.top = px(node.y || 0);
    }
    for (const axis of ["horizontal", "vertical"]) {
      const sz = sizingOf(node, axis);
      if (isFixed(sz)) s[sizeKey(axis)] = px(sz.fixed);
      // 内容に合わせる: 絶対配置の要素は、大きさを書かなければ内容に縮む
    }
  }

  switch (node.type) {
    case "frame": {
      if (node.fill) s.background = node.fill;
      if (node.corner_radius) s.borderRadius = px(node.corner_radius);
      const layout = node.layout || { mode: "free" };
      let childParent;
      if (layout.mode === "stack") {
        s.display = "flex";
        s.flexDirection = layout.direction === "horizontal" ? "row" : "column";
        const align = layout.align || "start";
        s.justifyContent = JUSTIFY[align];
        // Slint の space-between は間隔の設定を使わない
        s.gap = align === "space_between" ? "0" : px(layout.spacing || 0);
        const p = layout.padding || {};
        s.padding = [p.top, p.right, p.bottom, p.left].map((v) => px(v || 0)).join(" ");
        childParent = { kind: "stack", dir: layout.direction };
      } else {
        if (s.position === "") s.position = "relative"; // 子の絶対配置の基準にする
        childParent = { kind: "free" };
      }
      for (const c of node.children || []) el.appendChild(build(c, childParent, fontFamily));
      break;
    }
    case "rect":
      if (node.fill) s.background = node.fill;
      if (node.corner_radius) s.borderRadius = px(node.corner_radius);
      break;
    case "text":
      el.textContent = node.text;
      s.fontFamily = `"${fontFamily}"`;
      s.fontSize = px(node.font_size);
      s.fontWeight = String(node.font_weight || 400);
      s.color = node.color;
      s.lineHeight = lineHeight(fontFamily, node.font_size);
      // Chrome は既定で、続く全角の約物（。「 など）や行末の約物を半角分詰める。Slint は詰めない。
      s.textSpacingTrim = "space-all";
      s.whiteSpace = node.wrap ? "pre-wrap" : "pre";
      // Slint は折り返す文字に parley の OverflowWrap::Anywhere を指定する
      // （i-slint-core/textlayout/sharedparley/shaping.rs）。幅に収まらない長い単語も途中で折り返す。
      if (node.wrap) s.overflowWrap = "anywhere";
      break;
    case "image":
      el.src = ASSET_PREFIX.value + node.src;
      s.objectFit = "fill";
      s.display = "block";
      break;
  }
  return el;
}

export function textNodes(doc) {
  const texts = [];
  (function walk(n) {
    if (n.type === "text") texts.push(n);
    for (const c of n.children || []) walk(c);
  })(doc.root);
  return texts;
}

export const elementOf = (root, id) => root.querySelector(`[data-id="${CSS.escape(id)}"]`);

// Slint は文字要素の推奨の大きさを整数に切り上げる（i-slint-core/items/text.rs）。
// 「内容に合わせる」になっている向きだけ、今の大きさを切り上げて固定する。
export function roundTextSize(root, doc, axis) {
  const key = axis === "horizontal" ? "width" : "height";
  const targets = textNodes(doc)
    .filter((n) => n[key] === "hug")
    .map((n) => elementOf(root, n.id));
  const sizes = targets.map((el) => el.getBoundingClientRect()[key]); // 先に全部測ってから変える
  targets.forEach((el, i) => (el.style[key] = px(Math.ceil(sizes[i] - 1e-3))));
}

// 折り返す文字を、中核（WASM）が求めた行に置き換える。幅は今の配置で決まった値に固定する。
// 比較では、幅を今の配置で決まった値に固定する（行を差し替えると CSS の推奨幅が変わるため）。
export function applyLineBreaks(root, doc, layouter, family, { lockWidth = true } = {}) {
  const targets = textNodes(doc)
    .filter((n) => n.wrap)
    .map((n) => [n, elementOf(root, n.id)]);
  const widths = targets.map(([, el]) => el.getBoundingClientRect().width); // 先に全部測る
  targets.forEach(([n, el], i) => {
    const w = widths[i];
    if (lockWidth) {
      el.style.width = px(w);
      if (el.dataset.parentDir === "horizontal") el.style.flex = `0 0 ${px(w)}`;
    }
    setLines(el, layouter.breakLines(n.text, family, n.font_size, n.font_weight || 400, w));
  });
}

// 文字要素の中身を、行ごとの div に置き換える。行が前回と同じなら DOM に触れない。返り値は変えたか。
export function setLines(el, lines) {
  const key = lines.join("\n");
  if (el.dataset.lines === key) return false;
  el.dataset.lines = key;
  el.textContent = "";
  for (const line of lines) {
    const div = document.createElement("div");
    div.textContent = line;
    div.style.whiteSpace = "pre";
    el.appendChild(div);
  }
  return true;
}

// @font-face のフォントを、使う前に明示的に読み込む。
// WebKit は文字に使われるまで読み込みを始めないので、document.fonts.ready を待つだけでは
// 読み込み前の代わりのフォントで大きさを測ってしまう（Chrome では起きない）。
export async function loadFonts() {
  await Promise.all([...document.fonts].map((f) => f.load()));
  await document.fonts.ready;
}

export async function loadLayouter() {
  await init();
  const layouter = new TextLayouter();
  for (const f of FONT_FILES) {
    const res = await fetch(new URL(f, import.meta.url));
    if (!res.ok) throw new Error(`${f} を読み込めません`);
    layouter.registerFont(new Uint8Array(await res.arrayBuffer()));
  }
  return layouter;
}
