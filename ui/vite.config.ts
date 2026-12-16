import { resolve } from "node:path";
import { defineConfig } from "vite";

// Tauri から開発サーバーを使うため、ポートを固定する。
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // フォント（../fonts）と検証用デザイン（../poc）を読むため、リポジトリ直下まで許可する
    fs: { allow: [".."] },
    watch: { ignored: ["**/src-tauri/**"] },
  },
  // ブラウザで開発するとき、検証用デザインの画像を /@fs/ 経由で読むために使う
  define: { __REPO_ROOT__: JSON.stringify(resolve(__dirname, "..")) },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: { target: "safari16", outDir: "dist" },
});
