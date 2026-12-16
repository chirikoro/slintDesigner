// 技術検証の手順4（速さ）。500要素の文書でドラッグに相当する操作を毎フレーム行い、
// 1フレームの処理時間とフレームの間隔を測る。結果は POST /result で計測ツール（sd-slint bench）へ送る。
//
// ポインターの操作の代わりに requestAnimationFrame の中で処理する。実際のドラッグでも、
// 画面の更新はフレームに1回にまとめる設計なので、1フレームの仕事量は同じになる。
//
// 場面（?scenario=）:
//   move-one     自由配置の500要素のうち1つをドラッグする（中核の moveTo を1回）
//   move-many    100要素を選んでまとめてドラッグする（中核の moveBy を1回、100要素分の位置を受け取る）
//   resize-wrap  折り返す文字を166行含む縦並びの幅を変え続ける（中核の幅変更＋166個の改行の再計算）
import { Editor, applyLineBreaks, build, elementOf, loadFonts, loadLayouter, px, setLines, textNodes } from "./lib.js";

const WARMUP = 30;
const FRAMES = 300;
const FAMILY = "Noto Sans JP";
const params = new URLSearchParams(location.search);
const scenario = params.get("scenario") || "move-one";

function rootNode(children, extra = {}) {
  return {
    id: "page", width: { fixed: 1200 }, height: { fixed: 780 }, type: "frame", fill: "#ffffff",
    children, ...extra,
  };
}

// 自由配置の500要素（25列 × 20行）。3つに1つは文字、残りは四角形。
function freeDoc() {
  const children = [];
  for (let i = 0; i < 500; i++) {
    const x = (i % 25) * 48 + 4;
    const y = Math.floor(i / 25) * 38 + 4;
    children.push(
      i % 3 === 0
        ? { id: `n${i}`, x, y, width: "hug", height: "hug", type: "text", text: `要素${i}`, font_size: 11, color: "#111827" }
        : { id: `n${i}`, x, y, width: { fixed: 40 }, height: { fixed: 30 }, type: "rect", fill: i % 2 ? "#93c5fd" : "#fca5a5", corner_radius: 4 }
    );
  }
  return { version: 1, name: "BenchFree", font_family: FAMILY, root: rootNode(children) };
}

// 縦並びに166行（各行: 横並び・四角形・折り返す文字）。最上位を含めて500要素。
function wrapDoc() {
  const rows = [];
  for (let i = 0; i < 166; i++) {
    rows.push({
      id: `row${i}`, width: "fill", height: "hug", type: "frame",
      layout: { mode: "stack", direction: "horizontal", spacing: 6 },
      children: [
        { id: `dot${i}`, width: { fixed: 10 }, height: { fixed: 10 }, type: "rect", fill: "#6366f1", corner_radius: 5 },
        { id: `label${i}`, width: "fill", height: "hug", type: "text", wrap: true, font_size: 12, color: "#111827",
          text: `項目${i}: 設定の説明テキストがここに入ります。幅に合わせて折り返されます (option ${i})。` },
      ],
    });
  }
  const list = {
    id: "list", x: 0, y: 0, width: { fixed: 600 }, height: "hug", type: "frame", fill: "#f9fafb",
    layout: { mode: "stack", direction: "vertical", spacing: 2, padding: { top: 8, right: 8, bottom: 8, left: 8 } },
    children: rows,
  };
  return { version: 1, name: "BenchWrap", font_family: FAMILY, root: rootNode([list]) };
}

function countNodes(n) {
  return 1 + (n.children || []).reduce((a, c) => a + countNodes(c), 0);
}

function stats(values) {
  const v = [...values].sort((a, b) => a - b);
  const q = (p) => v[Math.min(v.length - 1, Math.floor(p * v.length))];
  return { p50: q(0.5), p95: q(0.95), max: v[v.length - 1], mean: v.reduce((a, b) => a + b, 0) / v.length };
}

async function setup() {
  const t0 = performance.now();
  const layouter = await loadLayouter();
  await loadFonts();
  const t1 = performance.now();
  const doc = scenario === "resize-wrap" ? wrapDoc() : freeDoc();
  const json = JSON.stringify(doc);
  const editor = new Editor(json);
  const t2 = performance.now();
  const root = build(doc.root, { kind: "root" }, FAMILY);
  document.body.appendChild(root);
  await document.fonts.ready;
  if (scenario === "resize-wrap") {
    // 計測用: 各行の文字は唯一の「広げる」要素なので、flex: 1 1 0 でも結果の幅は同じになる。
    // 行の差し替えで CSS の推奨幅が変わり、幅が揺れるのを避ける。
    for (const n of textNodes(doc)) elementOf(root, n.id).style.flex = "1 1 0";
    applyLineBreaks(root, doc, layouter, FAMILY, { lockWidth: false });
  }
  root.getBoundingClientRect();
  const t3 = performance.now();
  return {
    doc, editor, layouter, root,
    setup: { wasmAndFontsMs: t1 - t0, parseMs: t2 - t1, buildMs: t3 - t2, elements: countNodes(doc.root) - 1 },
  };
}

// 1フレーム分の処理を返す。返り値の関数は「このフレームで WASM を呼んだ回数」を返す。
function makeStep(ctx) {
  const { doc, editor, layouter, root } = ctx;
  if (scenario === "move-one") {
    const el = elementOf(root, "n0");
    return (i) => {
      const x = 300 + Math.cos(i / 20) * 200;
      const y = 300 + Math.sin(i / 20) * 200;
      editor.moveTo("n0", x, y);
      el.style.left = px(x);
      el.style.top = px(y);
      return 1;
    };
  }
  if (scenario === "move-many") {
    const ids = Array.from({ length: 100 }, (_, i) => `n${i}`);
    const els = ids.map((id) => elementOf(root, id));
    let last = [0, 0];
    return (i) => {
      const target = [Math.cos(i / 20) * 100, Math.sin(i / 20) * 100];
      const pos = editor.moveBy(ids, target[0] - last[0], target[1] - last[1]);
      last = target;
      for (let k = 0; k < els.length; k++) {
        els[k].style.left = px(pos[2 * k]);
        els[k].style.top = px(pos[2 * k + 1]);
      }
      return 1;
    };
  }
  // resize-wrap
  const list = elementOf(root, "list");
  const texts = textNodes(doc).map((n) => [n, elementOf(root, n.id)]);
  return (i) => {
    const w = Math.round(450 + Math.sin(i / 15) * 250);
    editor.setFixedWidth("list", w);
    list.style.width = px(w);
    const widths = texts.map(([, el]) => el.getBoundingClientRect().width); // 1回のレイアウトで全部測る
    texts.forEach(([n, el], k) => {
      setLines(el, layouter.breakLines(n.text, FAMILY, n.font_size, n.font_weight || 400, widths[k]));
    });
    return 1 + texts.length;
  };
}

function runFrames(step, root) {
  return new Promise((resolve) => {
    const work = [];
    const intervals = [];
    let calls = 0;
    let frame = 0;
    let prev = null;
    const tick = (ts) => {
      if (prev !== null && frame > WARMUP) intervals.push(ts - prev);
      prev = ts;
      const t0 = performance.now();
      const c = step(frame);
      // 変更による再計算（スタイルとレイアウト）もこのフレームの仕事に含める
      root.getBoundingClientRect();
      const t1 = performance.now();
      if (frame >= WARMUP) {
        work.push(t1 - t0);
        calls += c;
      }
      frame++;
      if (frame < WARMUP + FRAMES) requestAnimationFrame(tick);
      else resolve({ work, intervals, callsPerFrame: calls / FRAMES });
    };
    requestAnimationFrame(tick);
  });
}

async function main() {
  const ctx = await setup();
  ctx.editor.begin(); // ドラッグ全体を1つの Undo 単位にする
  const r = await runFrames(makeStep(ctx), ctx.root);
  ctx.editor.commit();
  const undone = ctx.editor.undo();
  return {
    scenario,
    ...ctx.setup,
    frames: FRAMES,
    workMs: stats(r.work),
    intervalMs: stats(r.intervals),
    droppedFrames: r.intervals.filter((v) => v > 1000 / 60 * 1.5).length,
    over16ms: r.work.filter((v) => v > 1000 / 60).length,
    wasmCallsPerFrame: r.callsPerFrame,
    undoOk: undone && !ctx.editor.undo(),
    userAgent: navigator.userAgent,
  };
}

main()
  .then((result) => fetch("/result", { method: "POST", body: JSON.stringify(result) }))
  .catch((e) => fetch("/result", { method: "POST", body: JSON.stringify({ scenario, error: String(e && e.stack ? e.stack : e) }) }));
