// 比較（render.js）と計測（bench.js）用の窓口。描画はエディタと同じ ui/src/render/canvas.js を使う。
import init, { TextLayouter, Editor, widgetPart, checkPath } from "../../ui/src/wasm/sd_wasm.js";
import { assets, registerFonts, widgets } from "../../ui/src/render/canvas.js";

export * from "../../ui/src/render/canvas.js";
export { Editor };

const FONT_FILES = ["../../fonts/NotoSansJP-Regular.ttf", "../../fonts/NotoSansJP-Bold.ttf"];
// 画像の src は文書（poc/fixtures/*.json）からの相対パス
assets.url = (src) => new URL(src, new URL("../fixtures/", import.meta.url)).href;

export async function loadLayouter() {
  await init();
  widgets.part = widgetPart;
  widgets.checkPath = checkPath();
  return registerFonts(new TextLayouter(), FONT_FILES.map((f) => new URL(f, import.meta.url).href));
}
