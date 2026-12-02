// 接入页:Claude Code / Codex 一键接入、移除、状态

import { esc } from '../../lib/format'
import { errorText, ipc } from '../../lib/ipc'
import { toast } from '../../lib/ui'
import { refreshHooks, store } from '../store'
import type { Page } from './page'

function agentCard(id: 'claude' | 'codex', name: string, installed: boolean, path: string, extra: string): string {
  return `
    <section class="card agent">
      <div class="row between">
        <div class="row"><span class="logo ${id}">${id === 'claude' ? 'C' : '⌘'}</span><div><h3>${name}</h3><div class="small muted mono selectable">${esc(path)}</div></div></div>
        <span class="state ${installed ? 'ok' : ''}">${installed ? '✓ 已接入' : '未接入'}</span>
      </div>
      ${extra}
      <div class="row wrap">
        ${installed ? `<button class="btn" data-install="${id}">重新接入</button><button class="btn ghost" data-uninstall="${id}">移除</button>` : `<button class="btn primary" data-install="${id}">一键接入</button>`}
        <button class="btn ghost small" data-reveal-config="${esc(path)}">打开配置所在文件夹</button>
      </div>
    </section>`
}

export const connectPage: Page = {
  id: 'connect',
  title: '接入',
  icon: 'M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1',
  render(root) {
    const h = store.hooks
    if (!h) {
      root.innerHTML = '<div class="empty">读取中…</div>'
      void refreshHooks()
      return
    }
    const codexExtra = `
      ${h.codexStale ? '<div class="banner warn">指挥台换过位置,Codex 里记的路径已经过期,点「重新接入」更新一下。</div>' : ''}
      ${h.exeTemporary ? '<div class="banner warn">指挥台现在是从临时位置运行的(比如直接从安装包里打开)。先把它拖进「应用程序」再接入 Codex,不然路径会失效。</div>' : ''}
      <p class="small muted">接入后在 Codex 里输入 <code>/hooks</code>,把指挥台的钩子标记为信任才会生效(Codex 的安全机制,只需要做一次)。</p>`
    root.innerHTML = `
      <div class="row between page-head"><h2>接入 AI 助手</h2></div>
      <div class="banner ${h.listening ? 'ok' : 'bad'}">${h.listening ? `● 指挥台正在本机 127.0.0.1:${h.port} 接收事件` : `指挥台没能监听端口 ${h.port}:${esc(store.listenError ?? '')}`}</div>
      ${agentCard('claude', 'Claude Code', h.claudeInstalled, h.claudePath, '<p class="small muted">接入后新开的 Claude Code 会话生效;已经开着的会话重启一下就行。</p>')}
      ${agentCard('codex', 'Codex', h.codexInstalled, h.codexPath, codexExtra)}
      <section class="card">
        <h3>接入做了什么</h3>
        <ul class="small muted list">
          <li>在配置文件的 <code>hooks</code> 里加几条带「X-VibeHelm」标记的钩子;你原有的钩子、权限、模型设置一个字不动。</li>
          <li>修改前在同一目录留一份 <code>.vibehelm-backup</code> 备份;配置文件格式有问题时什么都不改。</li>
          <li>「移除」只删带标记的那几条,删完和原来一模一样。</li>
          <li>钩子只把事件发到本机 127.0.0.1;指挥台没开时立刻跳过,不会拖慢助手、也不会报错。</li>
          <li>指挥台只读事件名、项目目录、工具名和参数摘要,不上传任何内容。</li>
        </ul>
      </section>`
  },
  update(root, topic) {
    if (topic === 'hooks') this.render(root)
  },
  async click(el) {
    const target = (el.dataset.install ?? el.dataset.uninstall) as 'claude' | 'codex' | undefined
    try {
      if (el.dataset.install && target) {
        await ipc.hookInstall(target)
        toast(target === 'claude' ? '已接入 Claude Code,新开的会话生效' : '已接入 Codex:在 Codex 里输入 /hooks 信任一下就生效')
      } else if (el.dataset.uninstall && target) {
        await ipc.hookUninstall(target)
        toast('已移除,配置恢复原样')
      } else if (el.dataset.revealConfig) {
        const p = el.dataset.revealConfig
        await ipc.reveal(p).catch(() => ipc.reveal(p.replace(/[\\/][^\\/]*$/, '')))
        return
      }
    } catch (e) {
      toast(errorText(e), 'error')
    }
    await refreshHooks()
  },
}
