// ファイル操作とプレビューの窓口。Tauri の中では Rust 側のコマンドを呼び、
// ブラウザで開発しているときは代わりの簡易な方法を使う。

import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export interface Opened {
  path: string | null;
  json: string;
}

export interface Platform {
  readonly name: "tauri" | "browser";
  openDocument(): Promise<Opened | null>;
  /** 保存して保存先を返す。`path` が null か `saveAs` なら保存先を尋ねる。中止したら null。 */
  saveDocument(json: string, path: string | null, saveAs: boolean): Promise<string | null>;
  /** `.slint` を書き出して書き出し先を返す。中止したら null。 */
  exportSlint(json: string, docPath: string | null): Promise<string | null>;
  /** 画像を選び、文書からの相対パスを返す。 */
  pickImage(docPath: string | null): Promise<string | null>;
  /** 画像の src を、キャンバスで読める URL にする。 */
  assetUrl(src: string, docPath: string | null): string;
  /** 本物の Slint で表示する。問題があれば、その一覧を返す。 */
  preview(json: string, docPath: string | null): Promise<string[]>;
}

declare const __REPO_ROOT__: string;

const dirname = (p: string) => p.slice(0, p.lastIndexOf("/"));

class TauriPlatform implements Platform {
  readonly name = "tauri";
  openDocument() {
    return invoke<Opened | null>("open_document");
  }
  saveDocument(json: string, path: string | null, saveAs: boolean) {
    return invoke<string | null>("save_document", { json, path: saveAs ? null : path });
  }
  exportSlint(json: string, docPath: string | null) {
    return invoke<string | null>("export_slint", { json, docPath });
  }
  async pickImage(docPath: string | null) {
    if (!docPath) throw new Error("画像を使う前に、文書を保存してください（画像は文書からの相対パスで持ちます）");
    return invoke<string | null>("pick_image", { docPath });
  }
  assetUrl(src: string, docPath: string | null) {
    return docPath ? convertFileSrc(`${dirname(docPath)}/${src}`) : src;
  }
  preview(json: string, docPath: string | null) {
    return invoke<string[]>("preview", { json, docPath });
  }
}

/** 開発用。画像は poc/fixtures/ からの相対パスとして読む。 */
class BrowserPlatform implements Platform {
  readonly name = "browser";
  openDocument(): Promise<Opened | null> {
    return new Promise((resolve) => {
      const input = document.createElement("input");
      input.type = "file";
      input.accept = ".json,application/json";
      input.addEventListener("change", async () => {
        const f = input.files?.[0];
        resolve(f ? { path: null, json: await f.text() } : null);
      });
      input.click();
    });
  }
  async saveDocument(json: string) {
    download("design.json", json, "application/json");
    return "design.json";
  }
  async exportSlint(): Promise<string | null> {
    throw new Error("ブラウザ版では書き出せません。アプリ（npm run tauri dev）で試してください");
  }
  async pickImage() {
    return prompt("画像のパス（poc/fixtures/ からの相対パス）", "../assets/sample.png");
  }
  assetUrl(src: string) {
    return new URL(src, `${location.origin}/@fs${__REPO_ROOT__}/poc/fixtures/`).href;
  }
  async preview(): Promise<string[]> {
    throw new Error("ブラウザ版ではプレビューできません");
  }
}

function download(name: string, text: string, type: string) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([text], { type }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

export const platform: Platform = "__TAURI_INTERNALS__" in window ? new TauriPlatform() : new BrowserPlatform();
