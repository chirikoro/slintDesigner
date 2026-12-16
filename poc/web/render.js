// 技術検証の手順3（比較）用。window.SD_DOC を lib.js で描き、各要素の位置・大きさと
// 文字の行ごとの内容を <pre id="sd-result"> に書き出す。比較ツール（sd-slint compare）が読む。
import { applyLineBreaks, build, loadFonts, loadLayouter, roundTextSize } from "./lib.js";

// 文字要素の各行の内容を、1文字ずつの位置から求める。
function textLines(el) {
  const node = el.firstChild;
  if (!node) return [];
  const range = document.createRange();
  const lines = [];
  let lastTop = null;
  for (let i = 0; i < node.length; i++) {
    range.setStart(node, i);
    range.setEnd(node, i + 1);
    const rects = range.getClientRects();
    if (rects.length === 0) continue; // 改行文字など
    const top = Math.round(rects[0].top);
    if (lastTop === null || Math.abs(top - lastTop) > 2) {
      lines.push("");
      lastTop = top;
    }
    lines[lines.length - 1] += node.data[i];
  }
  return lines.map((l) => l.replace(/\n/g, ""));
}

async function main() {
  const doc = window.SD_DOC;
  const family = doc.font_family || "sans-serif";
  const layouter = await loadLayouter();
  await loadFonts();
  const root = build(doc.root, { kind: "root" }, family);
  document.body.appendChild(root);

  await document.fonts.ready;
  await Promise.all(
    [...document.images].map((img) => (img.complete ? null : new Promise((r) => (img.onload = img.onerror = r))))
  );

  // 幅 → 改行 → 高さ の順に確定させる（高さは改行の結果に、改行は幅に左右される）
  roundTextSize(root, doc, "horizontal");
  applyLineBreaks(root, doc, layouter, family);
  roundTextSize(root, doc, "vertical");

  const origin = root.getBoundingClientRect();
  const elements = {};
  const lines = {};
  for (const el of root.querySelectorAll("[data-id]")) {
    const r = el.getBoundingClientRect();
    elements[el.dataset.id] = { x: r.left - origin.left, y: r.top - origin.top, w: r.width, h: r.height };
    if (el.dataset.type === "text") {
      lines[el.dataset.id] = el.children.length
        ? [...el.children].map((d) => d.textContent)
        : textLines(el);
    }
  }
  const fontsOk = [...document.fonts].every((f) => f.status === "loaded");
  const pre = document.createElement("pre");
  pre.id = "sd-result";
  pre.style.display = "none";
  pre.textContent = JSON.stringify({ elements, lines, fontsOk });
  document.body.appendChild(pre);
}

main().catch((e) => {
  const pre = document.createElement("pre");
  pre.id = "sd-error";
  pre.textContent = String(e && e.stack ? e.stack : e);
  document.body.appendChild(pre);
});
