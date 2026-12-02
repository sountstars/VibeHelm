/// <reference types="vitest/config" />
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'

const page = (name: string) => fileURLToPath(new URL(name, import.meta.url))
const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as { version: string }

export default defineConfig({
  clearScreen: false,
  server: { port: 1440, strictPort: true },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  define: { 'import.meta.env.PACKAGE_VERSION': JSON.stringify(pkg.version) },
  build: {
    // macOS 13 自带 Safari 16;Windows 的 WebView2 是新版 Chromium
    target: ['safari16', 'chrome105'],
    // 两个页面:index.html = 主窗口,panel.html = 点菜单栏图标弹出的面板
    rollupOptions: { input: { main: page('index.html'), panel: page('panel.html') } },
  },
  test: { include: ['tests/**/*.test.ts'] },
})
