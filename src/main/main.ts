// 主窗口:左边导航,右边页面。数据变化时只通知当前页面增量刷新

import '../styles/base.css'
import './main.css'
import { esc } from '../lib/format'
import { errorText, ipc } from '../lib/ipc'
import type { Notice } from '../lib/types'
import { tickTimers, toast } from '../lib/ui'
import { aboutPage } from './pages/about'
import { connectPage } from './pages/connect'
import type { Page } from './pages/page'
import { phonePage } from './pages/phone'
import { reportPage } from './pages/report'
import { sessionsPage } from './pages/sessions'
import { settingsPage } from './pages/settings'
import { usagePage } from './pages/usage'
import { checkUpdate, init, onChange, store } from './store'

const PAGES: Page[] = [sessionsPage, usagePage, reportPage, phonePage, connectPage, settingsPage, aboutPage]

let current: Page = sessionsPage
const app = document.getElementById('app')!

function shell() {
  app.innerHTML = `
    <aside class="side">
      <div class="brand"><img src="/logo.png" alt="" width="30" height="30" /><div><b>指挥台</b><span class="faint small">VibeHelm</span></div></div>
      <nav>
        ${PAGES.map(
          (p) => `<button class="nav" data-page="${p.id}"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="${p.icon}" /></svg><span>${esc(p.title)}</span><i class="badge" data-badge="${p.id}"></i></button>`,
        ).join('')}
      </nav>
      <div class="side-foot small faint" id="side-foot"></div>
    </aside>
    <main class="content" id="page"></main>`
}

function updateSide() {
  const waiting = store.snap.pending.length
  const badge = app.querySelector<HTMLElement>('[data-badge="sessions"]')
  if (badge) {
    badge.textContent = waiting ? String(waiting) : ''
    badge.classList.toggle('on', waiting > 0)
  }
  const h = store.hooks
  const foot = app.querySelector('#side-foot')
  if (foot) {
    const live = store.snap.sessions.filter((s) => s.phase === 'working' || s.phase === 'waiting').length
    const upd = store.update?.newer ? `<button class="update-chip" data-nav="about">✨ 新版本 ${esc(store.update.latest)}</button>` : ''
    foot.innerHTML = upd + (store.listenError
      ? '<span class="bad-text">● 端口被占用</span>'
      : h && !h.agents.some((a) => a.installed)
        ? '<span>○ 还没接入助手</span>'
        : `<span class="ok-text">●</span> ${live ? `${live} 个会话在跑` : '待命中'}`)
  }
}

function go(id: string) {
  const next = PAGES.find((p) => p.id === id) ?? sessionsPage
  current.leave?.()
  current = next
  for (const b of app.querySelectorAll<HTMLButtonElement>('.nav')) b.classList.toggle('active', b.dataset.page === current.id)
  const root = document.getElementById('page')!
  root.dataset.page = current.id
  root.scrollTop = 0
  current.render(root)
  updateSide()
}

function onNotice(n: Notice) {
  // 主窗口在前台时也给个页面内提示(系统通知可能被勿扰模式拦住)
  if (!document.hasFocus()) return
  if (n.kind === 'waiting') toast(`${n.project} 等你确认:${n.tool}`)
  if (n.kind === 'failed') toast(`${n.project} 出错了:${n.error}`, 'error')
}

function bind() {
  app.addEventListener('click', async (e) => {
    const target = e.target as HTMLElement
    // 外部链接:窗口里点了没反应,交给系统浏览器
    const link = target.closest<HTMLAnchorElement>('a[href^="https://"]')
    if (link) {
      e.preventDefault()
      return ipc.openUrl(link.href).catch((err) => toast(errorText(err), 'error'))
    }
    const nav = target.closest<HTMLButtonElement>('.nav')
    if (nav?.dataset.page) return go(nav.dataset.page)
    const jump = target.closest<HTMLElement>('[data-nav]')
    if (jump?.dataset.nav) return go(jump.dataset.nav)
    const el = target.closest<HTMLElement>('button,[data-act]')
    if (!el || (el as HTMLButtonElement).disabled) return
    try {
      await current.click?.(el, document.getElementById('page')!)
    } catch (err) {
      toast(errorText(err), 'error')
    }
  })
  app.addEventListener('change', async (e) => {
    const el = e.target as HTMLInputElement
    try {
      await current.change?.(el, document.getElementById('page')!)
    } catch (err) {
      toast(errorText(err), 'error')
    }
  })
}

async function main() {
  shell()
  bind()
  try {
    await init(onNotice, (page) => go(page))
  } catch (e) {
    toast(errorText(e), 'error')
  }
  onChange((topic) => {
    updateSide()
    current.update?.(document.getElementById('page')!, topic)
  })
  go('sessions')
  // 自动检查更新:失败(没网、被墙)就算了,不打扰
  void checkUpdate().catch(() => undefined)
  setInterval(() => tickTimers(document.getElementById('page')!, Date.now()), 1000)
}

void main()
