// 接入页:各家 AI 编程助手一键接入、移除、状态

import { esc } from '../../lib/format'
import { errorText, ipc } from '../../lib/ipc'
import type { AgentStatus, Source } from '../../lib/types'
import { toast } from '../../lib/ui'
import { refreshHooks, store } from '../store'
import type { Page } from './page'

const LOGO: Record<Source, string> = { claude: 'C', codex: '⌘', gemini: 'G', qwen: 'Q', codebuddy: 'B', factory: 'F' }

/** 每个助手接入后要注意的事 */
const NOTES: Record<Source, string> = {
  claude: '接入后新开的 Claude Code 会话生效;已经开着的会话重启一下就行。支持审批。',
  codex: '接入后在 Codex 里输入 <code>/hooks</code>,把指挥台的钩子标记为信任才会生效(Codex 的安全机制,只需一次)。支持审批。',
  gemini: 'Gemini CLI 的钩子不支持「挂起等你批准」,所以只显示实时状态和通知,确认仍在终端里做。',
  qwen: 'Qwen Code 沿用 Claude Code 的钩子格式。新开的会话生效。',
  codebuddy: 'CodeBuddy(腾讯云代码助手 CLI)沿用 Claude Code 的钩子格式。新开的会话生效。',
  factory: 'Factory Droid 沿用 Claude Code 的钩子格式。新开的会话生效。',
}

function agentCard(a: AgentStatus, temporary: boolean): string {
  const warn = [
    a.stale ? '<div class="banner warn">指挥台换过位置,Codex 里记的路径已经过期,点「重新接入」更新一下。</div>' : '',
    a.source === 'codex' && temporary ? '<div class="banner warn">指挥台现在是从临时位置运行的(比如直接从安装包里打开)。先把它拖进「应用程序」再接入 Codex,不然路径会失效。</div>' : '',
  ].join('')
  return `
    <section class="card agent ${a.present || a.installed ? '' : 'absent'}">
      <div class="row between">
        <div class="row grow"><span class="logo ${a.source}">${LOGO[a.source]}</span>
          <div class="grow"><h3>${esc(a.name)} ${a.approval ? '<span class="tag">可审批</span>' : '<span class="tag">只看状态</span>'}</h3><div class="small muted mono selectable ellipsis">${esc(a.path)}</div></div></div>
        <span class="state ${a.installed ? 'ok' : ''}">${a.installed ? '✓ 已接入' : a.present ? '未接入' : '本机没装'}</span>
      </div>
      ${warn}
      <p class="small muted">${NOTES[a.source]}</p>
      <div class="row wrap">
        ${a.installed ? `<button class="btn" data-install="${a.source}">重新接入</button><button class="btn ghost" data-uninstall="${a.source}">移除</button>` : `<button class="btn ${a.present ? 'primary' : ''}" data-install="${a.source}">一键接入</button>`}
        <button class="btn ghost small" data-reveal-config="${esc(a.path)}">打开配置所在文件夹</button>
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
    // 已接入、本机装了的排前面
    const rank = (a: AgentStatus) => (a.installed ? 0 : a.present ? 1 : 2)
    const agents = [...h.agents].sort((a, b) => rank(a) - rank(b))
    root.innerHTML = `
      <div class="row between page-head"><h2>接入 AI 助手</h2></div>
      <div class="banner ${h.listening ? 'ok' : 'bad'}">${h.listening ? `● 指挥台正在本机 127.0.0.1:${h.port} 接收事件` : `指挥台没能监听端口 ${h.port}:${esc(store.listenError ?? '')}`}</div>
      <div class="agents">${agents.map((a) => agentCard(a, h.exeTemporary)).join('')}</div>
      <section class="card">
        <h3>接入做了什么</h3>
        <ul class="small muted list">
          <li>在助手的配置文件里加几条带「X-VibeHelm」标记的钩子;你原有的钩子、权限、模型设置一个字不动。</li>
          <li>修改前在同一目录留一份 <code>.vibehelm-backup</code> 备份;配置文件格式有问题时什么都不改。</li>
          <li>「移除」只删带标记的那几条,删完和原来一模一样。</li>
          <li>钩子只把事件发到本机 127.0.0.1;指挥台没开时立刻跳过,不会拖慢助手、也不会报错;设了代理也不受影响。</li>
          <li>钩子会顺带记下会话所在的终端(TERM_PROGRAM 等),用于「跳回终端」;不上传任何内容。</li>
        </ul>
      </section>`
  },
  update(root, topic) {
    if (topic === 'hooks') this.render(root)
  },
  async click(el) {
    const target = (el.dataset.install ?? el.dataset.uninstall) as Source | undefined
    try {
      if (el.dataset.install && target) {
        await ipc.hookInstall(target)
        toast(target === 'codex' ? '已接入 Codex:在 Codex 里输入 /hooks 信任一下就生效' : `已接入 ${store.hooks?.agents.find((a) => a.source === target)?.name ?? ''},新开的会话生效`)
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
