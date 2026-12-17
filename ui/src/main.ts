// エディタの起動と、ツールバー・キーボード操作・要素の追加。

import init, { Editor, TextLayouter, checkPath, newWidget, widgetPart } from "./wasm/sd_wasm.js";
import { assets, widgets } from "./render/canvas.js";
import { DEFAULT_FONT, Fonts } from "./fonts";
import { Canvas } from "./canvas";
import { Inspector } from "./inspector";
import { Layers } from "./layers";
import { StylesPanel } from "./styles";
import { platform } from "./platform";
import { Store } from "./store";
import { children, type ImageNode, type Node, type WidgetKind } from "./types";

const NEW_DOCUMENT = {
  version: 1,
  name: "Screen",
  font_family: DEFAULT_FONT,
  root: { id: "page", width: { fixed: 480 }, height: { fixed: 360 }, type: "frame", fill: "#ffffff", children: [] },
};

const $ = (sel: string) => document.querySelector<HTMLElement>(sel)!;

function toast(message: string, kind: "error" | "info" | "warn" = "error") {
  const t = $("#toast");
  t.textContent = message;
  t.className = kind;
  t.hidden = false;
  clearTimeout((toast as { timer?: number }).timer);
  (toast as { timer?: number }).timer = window.setTimeout(() => (t.hidden = true), kind === "info" ? 2500 : 6000);
}

async function start() {
  await init();
  widgets.part = widgetPart;
  widgets.checkPath = checkPath();
  const layouter = new TextLayouter();
  const store = new Store(new Editor(JSON.stringify(NEW_DOCUMENT)), (m) => toast(m));
  assets.url = (src: string) => platform.assetUrl(src, store.base);
  const fonts = new Fonts(layouter, assets.url);
  await fonts.ensure(store.doc);

  const canvas = new Canvas(store, layouter, $("#stage"), $("#page-host"), $("#overlay"));
  new Layers(store, $("#layers"));
  const stylesPanel = new StylesPanel(store, $("#styles"), { info: (m) => toast(m, "info"), warn: (m) => toast(m, "warn") });
  const inspector = new Inspector(store, canvas, fonts, $("#inspector"), {
    pickImage: () => pickImage(),
    pickFont: () => platform.pickFont(store.base),
    notify: (m) => toast(m, "warn"),
    info: (m) => toast(m, "info"),
    focusStyle: (id) => stylesPanel.focus(id),
  });
  store.subscribe((what) => {
    if (what === "doc") {
      canvas.render();
      void syncFonts();
    } else canvas.drawOverlay();
    updateToolbar();
  });

  /** 文書で使うフォントがまだなら読み込み、読み込んだら描き直す（文字の幅が変わるため）。 */
  async function syncFonts() {
    const errors: string[] = [];
    try {
      if (await fonts.ensure(store.doc, errors)) {
        canvas.render();
        if (!store.primary) inspector.render(); // 加えたフォントの書体名を一覧に出す
      }
    } catch (e) {
      errors.push(e instanceof Error ? e.message : String(e));
    }
    if (errors.length) toast(errors.join("\n"), "warn");
  }

  // --- 操作 ---

  async function guard(fn: () => Promise<void>) {
    try {
      await fn();
    } catch (e) {
      toast(e instanceof Error ? e.message : String(e));
    }
  }

  const pickImage = () => platform.pickImage(store.base);

  function confirmDiscard() {
    return !store.dirty || confirm("保存していない変更があります。破棄しますか？");
  }

  const actions = {
    new: () => {
      if (confirmDiscard()) store.replace(new Editor(JSON.stringify(NEW_DOCUMENT)), null);
    },
    open: () =>
      guard(async () => {
        if (!confirmDiscard()) return;
        const opened = await platform.openDocument();
        if (!opened) return;
        const message =
          "このファイルは、書き出した後にコードが変更されています。\n" +
          "開くと、その変更は失われ、デザインは書き出した時点のものになります。開きますか？";
        if (opened.edited && !confirm(message)) return;
        store.replace(new Editor(opened.json), opened.path, opened.base);
        if (!opened.path) {
          toast("書き出した .slint からデザインを開きました。保存すると、デザインの文書（.json）として保存します", "info");
        }
      }),
    save: (saveAs = false) =>
      guard(async () => {
        const saved = await platform.saveDocument(store.editor.toJson(), store.path, saveAs, store.base);
        if (!saved) return;
        const { path, moved_images } = saved;
        // 保存先のフォルダが変わると、画像とフォントの相対パスも変わる。保存したファイルと同じ値にそろえる
        if (moved_images.length) {
          const moved = new Map(moved_images);
          const images: ImageNode[] = [];
          const walk = (n: Node) => {
            if (n.type === "image") images.push(n);
            children(n).forEach(walk);
          };
          walk(store.doc.root);
          store.edit((ed) => {
            for (const n of images) {
              const src = moved.get(n.src);
              if (src !== undefined) ed.update(n.id, JSON.stringify({ ...n, src }));
            }
            const info = JSON.parse(ed.documentInfo());
            info.fonts = info.fonts.map((f: string) => moved.get(f) ?? f);
            ed.setInfo(JSON.stringify(info));
          });
        }
        store.path = path;
        store.base = path;
        store.dirty = false;
        updateToolbar();
        toast(`保存しました: ${path}`, "info");
      }),
    export: () =>
      guard(async () => {
        const path = await platform.exportSlint(store.editor.toJson(), store.base);
        if (path) toast(`書き出しました: ${path}`, "info");
      }),
    preview: () =>
      guard(async () => {
        const problems = await platform.preview(store.editor.toJson(), store.base);
        if (problems.length) toast(problems.join("\n"));
      }),
    add: (type: Exclude<Node["type"], "widget">) => guard(() => addNode(type)),
    addWidget: (kind: WidgetKind) => {
      const { parent, index } = insertTarget();
      const id = store.editor.newId(kind.replace("_", "-"));
      const node = JSON.parse(newWidget(kind, id));
      Object.assign(node, offsetIn(parent));
      if (store.edit((ed) => ed.insert(parent.id, index, JSON.stringify(node)))) store.select([id]);
    },
    undo: () => store.undo(),
    redo: () => store.redo(),
    remove: () => {
      const ids = store.selection.filter((id) => store.parent(id));
      // 公開している接点も一緒に消えるので知らせる（元に戻せる）
      const names: string[] = [];
      const walk = (n: Node) => {
        (n.expose ?? []).forEach((e) => names.push(`「${e.name}」`));
        children(n).forEach(walk);
      };
      ids.forEach((id) => walk(store.node(id)!));
      if (ids.length && store.edit((ed) => ids.forEach((id) => ed.remove(id))) && names.length) {
        toast(`公開していた ${names.join("")} も消えました。アプリ側のコードで使っていたら直してください（元に戻すで戻せます）。`, "warn");
      }
    },
    duplicate: () => {
      const ids = store.selection.filter((id) => store.parent(id));
      const created: string[] = [];
      if (ids.length && store.edit((ed) => ids.forEach((id) => created.push(ed.duplicate(id))))) store.select(created);
    },
  };

  /** 選択中のフレームの中（なければ選択中の要素の隣、それもなければページ）に要素を足す。 */
  function insertTarget() {
    const sel = store.primary;
    const parent = sel?.type === "frame" ? sel : sel ? store.parent(sel.id)! : store.doc.root;
    const index = sel && sel.type !== "frame" ? store.editor.indexOf(sel.id)! + 1 : 1e9;
    return { parent, index };
  }

  function offsetIn(parent: Node) {
    const offset = 24 + ((parent.type === "frame" ? parent.children.length : 0) % 6) * 16;
    return { x: offset, y: offset };
  }

  async function addNode(type: Exclude<Node["type"], "widget">) {
    const { parent, index } = insertTarget();
    const id = store.editor.newId(type);
    const base = { id, ...offsetIn(parent) };
    let node: object;
    switch (type) {
      case "frame":
        node = { ...base, width: { fixed: 160 }, height: { fixed: 120 }, type, fill: "#f3f4f6", corner_radius: 8, children: [] };
        break;
      case "rect":
        node = { ...base, width: { fixed: 120 }, height: { fixed: 80 }, type, fill: "#93c5fd", corner_radius: 4 };
        break;
      case "text":
        node = { ...base, width: "hug", height: "hug", type, text: "テキスト", font_size: 16, color: "#111827" };
        break;
      case "image": {
        const src = await pickImage();
        if (!src) return;
        node = { ...base, width: { fixed: 120 }, height: { fixed: 120 }, type, src, fit: "cover" };
        break;
      }
    }
    if (store.edit((ed) => ed.insert(parent.id, index, JSON.stringify(node)))) store.select([id]);
  }

  // --- ツールバー ---

  const toolbar = $("#toolbar");
  const title = document.createElement("span");
  title.className = "title";
  const buttons: Record<string, HTMLButtonElement> = {};
  const group = (...items: [string, string, () => void, string?][]) => {
    const g = document.createElement("div");
    g.className = "group";
    for (const [key, label, fn, hint] of items) {
      const b = document.createElement("button");
      b.textContent = label;
      if (hint) b.title = hint;
      b.addEventListener("click", fn);
      buttons[key] = b;
      g.append(b);
    }
    return g;
  };
  toolbar.append(
    group(["new", "新規", actions.new], ["open", "開く", actions.open, "⌘O"], ["save", "保存", () => actions.save(), "⌘S"], ["export", "書き出す", actions.export, ".slint を書き出す ⌘E"]),
    group(
      ["frame", "フレーム", () => actions.add("frame"), "子要素を入れられる枠"],
      ["rect", "四角形", () => actions.add("rect")],
      ["text", "文字", () => actions.add("text")],
      ["image", "画像", () => actions.add("image")],
    ),
    widgetMenu(),
    group(["undo", "元に戻す", actions.undo, "⌘Z"], ["redo", "やり直す", actions.redo, "⇧⌘Z"]),
    title,
    group(["preview", "Slint で確認", actions.preview, "本物の Slint で表示する ⌘P"]),
  );

  function widgetMenu() {
    const sel = document.createElement("select");
    sel.className = "menu";
    sel.title = "動作の決まった部品を置く";
    const options: [string, string][] = [
      ["", "部品を置く…"],
      ["button", "ボタン"],
      ["switch", "スイッチ"],
      ["checkbox", "チェックボックス"],
      ["text_input", "1行入力欄"],
      ["slider", "スライダー"],
    ];
    for (const [v, label] of options) sel.append(new Option(label, v));
    sel.addEventListener("change", () => {
      if (sel.value) actions.addWidget(sel.value as WidgetKind);
      sel.value = "";
    });
    return sel;
  }

  function updateToolbar() {
    buttons.undo.disabled = !store.editor.canUndo();
    buttons.redo.disabled = !store.editor.canRedo();
    const fileName = (p: string) => p.split("/").pop();
    const name = store.path
      ? fileName(store.path)
      : store.base
        ? `${fileName(store.base)} から開いた文書`
        : "名前のない文書";
    title.textContent = `${name}${store.dirty ? " ●" : ""}`;
    document.title = `${name} — slintDesigner`;
  }

  // --- キーボード ---

  window.addEventListener("keydown", (e) => {
    const t = e.target as HTMLElement;
    const typing = t.closest("input, textarea, select");
    const mod = e.metaKey || e.ctrlKey;
    const key = e.key.toLowerCase();
    if (mod && key === "z" && !typing) {
      e.preventDefault();
      if (e.shiftKey) actions.redo();
      else actions.undo();
      return;
    }
    if (mod && key === "s") {
      e.preventDefault();
      actions.save(e.shiftKey);
      return;
    }
    if (mod && key === "o") {
      e.preventDefault();
      actions.open();
      return;
    }
    if (mod && key === "e") {
      e.preventDefault();
      actions.export();
      return;
    }
    if (mod && key === "p") {
      e.preventDefault();
      actions.preview();
      return;
    }
    if (typing) return;
    if (mod && key === "d") {
      e.preventDefault();
      actions.duplicate();
    } else if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      actions.remove();
    } else if (e.key === "Escape") {
      const p = store.primary && store.parent(store.primary.id);
      store.select(p && p.id !== store.doc.root.id ? [p.id] : []);
    } else if (e.key.startsWith("Arrow")) {
      e.preventDefault();
      const step = e.shiftKey ? 10 : 1;
      const [dx, dy] = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key]!;
      canvas.nudge(dx, dy);
    }
  });

  window.addEventListener("beforeunload", (e) => {
    if (store.dirty) e.preventDefault();
  });

  canvas.render();
  inspector.render();
  updateToolbar();
  // 開発用: ?open=04-settings-like で検証用デザインを開く
  const sample = new URLSearchParams(location.search).get("open");
  if (sample && platform.name === "browser") {
    const res = await fetch(`/@fs${__REPO_ROOT__}/poc/fixtures/${sample}.json`);
    if (res.ok) store.replace(new Editor(await res.text()), null);
  }
}

declare const __REPO_ROOT__: string;

start().catch((e) => {
  document.body.textContent = `起動できませんでした: ${e instanceof Error ? e.stack : e}`;
});
