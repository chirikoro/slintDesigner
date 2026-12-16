// WebKit（Tauri の macOS 版が使う WKWebView と同じエンジン）でページを開く。sd-slint から呼ぶ。
//
//   node webkit-run.mjs capture <URL> <幅> <高さ> <画面写真.png>
//     #sd-result が現れるまで待ち、画面写真を撮って、その中身（JSON）を標準出力に書く。
//   node webkit-run.mjs open <URL> <幅> <高さ>
//     ページを開いたまま待つ（計測ページは結果を自分で POST する）。呼び出し元が終了させる。
import { webkit } from "playwright-core";

const [mode, url, w, h, shot] = process.argv.slice(2);
const browser = await webkit.launch({ headless: true });
try {
  const page = await browser.newPage({ viewport: { width: Number(w), height: Number(h) }, deviceScaleFactor: 1 });
  page.on("pageerror", (e) => console.error(`ページのエラー: ${e.message}`));
  await page.goto(url);
  if (mode === "capture") {
    const handle = await page.waitForSelector("#sd-result, #sd-error", { state: "attached", timeout: 60_000 });
    const id = await handle.getAttribute("id");
    const text = await handle.textContent();
    if (id === "sd-error") {
      console.error(text);
      process.exitCode = 1;
    } else {
      await page.screenshot({ path: shot, fullPage: false });
      process.stdout.write(text);
    }
  } else {
    await new Promise((resolve) => setTimeout(resolve, 180_000));
  }
} finally {
  await browser.close();
}
