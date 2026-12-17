// フォントの読み込み。キャンバスの文字（ブラウザの FontFace）と、改行位置を決める中核（TextLayouter）の
// 両方に同じファイルを登録する。同梱フォントは文書で選んだ書体だけを、使うときに読み込む。

import { bundledFonts, type TextLayouter } from "./wasm/sd_wasm.js";
import type { Doc } from "./types";

const FILES = import.meta.glob("../../fonts/*.{ttf,otf}", { query: "?url", import: "default", eager: true }) as Record<
  string,
  string
>;

export const DEFAULT_FONT = "Noto Sans JP";

export interface Bundled {
  family: string;
  /** 画面に出す名前 */
  label: string;
  files: string[];
  license: string;
}

interface Face {
  family: string;
  weight: number;
  italic: boolean;
}

export class Fonts {
  readonly bundled: Bundled[] = JSON.parse(bundledFonts());
  /** 読み込んだファイル（URL）と、入っていた書体 */
  private loaded = new Map<string, Promise<Face[]>>();
  /** 文書に加えたフォントファイル（src）と、入っていた書体名。読めなかったファイルは空。 */
  private user = new Map<string, string[]>();

  constructor(
    private layouter: TextLayouter,
    private assetUrl: (src: string) => string,
  ) {}

  /** 文書で使う書体（選んでいなければ既定の書体）。 */
  static family(doc: Doc) {
    return doc.font_family ?? DEFAULT_FONT;
  }

  /**
   * 文書で使うフォントを読み込む。新しく読み込んだら true（キャンバスを描き直す）。
   * 読めなかったファイルは、その一覧を errors に入れる。
   */
  async ensure(doc: Doc, errors: string[] = []): Promise<boolean> {
    const before = this.loaded.size;
    const bundled = this.bundled.find((b) => b.family === Fonts.family(doc));
    const jobs: Promise<unknown>[] = (bundled?.files ?? []).map((f) => this.load(bundledUrl(f)));
    for (const src of doc.fonts ?? []) {
      jobs.push(
        this.loadUser(src).catch((e) => {
          errors.push(`フォントファイル ${src} を読めません: ${e instanceof Error ? e.message : e}`);
        }),
      );
    }
    await Promise.all(jobs);
    return this.loaded.size !== before;
  }

  /** 文書に加える（加えた）フォントファイルを読み込み、入っていた書体名を返す。 */
  async loadUser(src: string): Promise<string[]> {
    const known = this.user.get(src);
    if (known) return known;
    const faces = await this.load(this.assetUrl(src));
    const families = [...new Set(faces.map((f) => f.family))];
    this.user.set(src, families);
    return families;
  }

  /** 加えたフォントファイルに入っていた書体名（まだ読み込んでいなければ空）。 */
  familiesOf(src: string): string[] {
    return this.user.get(src) ?? [];
  }

  private load(url: string): Promise<Face[]> {
    let p = this.loaded.get(url);
    if (!p) {
      p = (async () => {
        const res = await fetch(url);
        if (!res.ok) throw new Error(`読み込めません（${res.status}）`);
        const data = new Uint8Array(await res.arrayBuffer());
        const faces: Face[] = JSON.parse(this.layouter.registerFont(data));
        if (!faces.length) throw new Error("フォントのファイルではありません");
        for (const f of faces) {
          const face = new FontFace(f.family, data, { weight: String(f.weight), style: f.italic ? "italic" : "normal" });
          document.fonts.add(face);
          // WebKit は使われるまで読み込まないので、描く前に読み込んでおく（文字の大きさを正しく測るため）
          await face.load();
        }
        return faces;
      })();
      this.loaded.set(url, p);
      p.catch(() => this.loaded.delete(url)); // 失敗したら、次は読み直す
    }
    return p;
  }
}

function bundledUrl(file: string): string {
  const url = FILES[`../../fonts/${file}`];
  if (!url) throw new Error(`同梱フォント ${file} がありません`);
  return url;
}
