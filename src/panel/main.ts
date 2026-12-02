// 菜单栏面板:待审批在最上面,下面是所有会话的实时状态和今天的花费

import '../styles/base.css'
import './panel.css'
import { listen } from '@tauri-apps/api/event'
import { esc, money, tokens } from '../lib/format'
import { applyTheme, errorText, ipc, type Decision } from '../lib/ipc'
import { mergePrices } from '../lib/pricing'
import type { Settings, Snapshot } from '../lib/types'
import { askCard, doing, modelTag, patchChildren, sourceTag, tickTimers, toast, turnTimer } from '../lib/ui'
import { dayKey, summarize, tokenSum } from '../lib/usage'

let snap: Snapshot = { version: 0, sessions: [], pending: [] }
let settings: Settings | null = null
let today = { cost: 0, tokens: 0 }
/** Codex 订阅额度,有就显示在花费旁边 */
let quota = ''
let installed = true
let usageAt = 0

const root = document.getElementById('panel')!

function counts() {
  const working = snap.sessions.filter((s) => s.phase === 'working').length
  const waiting = Math.max(snap.pending.length, snap.sessions.filter((s) => s.phase === 'waiting').length)
  return { working, waiting }
}

function render() {
  const now = Date.now()
  const hide = settings?.hideDetails ?? false
  const { working, waiting } = counts()
  const money0 = { currency: settings?.currency, rate: settings?.cnyRate }
  const live = snap.sessions.filter((s) => s.phase !== 'ended')
  const ended = snap.sessions.filter((s) => s.phase === 'ended')
  const sessionRow = (s: Snapshot['sessions'][number]) => `
    <button class="srow ${s.phase}" data-jump="${esc(s.key)}" title="点一下跳回它所在的终端 · ${esc(s.cwd)}" data-sig="${esc(JSON.stringify([s.key, s.phase, s.project, s.model, doing(s, hide), s.turnStartedAt]))}">
      <span class="dot ${s.phase}"></span>
      <span class="grow">
        <span class="row"><b class="ellipsis">${esc(s.project || '未知项目')}</b>${sourceTag(s.source)}${modelTag(s.model)}</span>
        <span class="ellipsis small muted doing">${esc(doing(s, hide))}</span>
      </span>
      <span class="small num timer" ${s.turnStartedAt && (s.phase === 'working' || s.phase === 'waiting') ? `data-since="${s.turnStartedAt}"` : ''}>${turnTimer(s, now)}</span>
    </button>`
  const list = `
      ${snap.pending.length > 1 ? `<div class="row between bulk" data-sig="bulk-${snap.pending.length}"><span class="small muted">${snap.pending.length} 个请求等你确认</span><button class="btn small" data-all="allow">全部允许</button></div>` : ''}
      ${snap.pending.map((p) => askCard(p, now, hide, true)).join('')}
      ${live.map(sessionRow).join('')}
      ${ended.length ? `<div class="small faint sep">刚结束</div>${ended.map(sessionRow).join('')}` : ''}
      ${
        !snap.sessions.length && !snap.pending.length
          ? `<div class="empty">
              <div class="wheel"></div>
              <p>${installed ? '没有进行中的会话' : '还没接入 AI 助手'}</p>
              <p class="small muted">${installed ? '在终端里开一个 Claude Code 或 Codex,这里会实时显示' : '在主界面「接入」里一键接入 Claude Code / Codex'}</p>
              ${installed ? '' : '<button class="btn primary small" data-open="connect">去接入</button>'}
            </div>`
          : ''
      }`
  const existing = root.querySelector('.list')
  if (existing) {
    patchChildren(existing, list)
    patchHead(working, waiting, money0)
    tickTimers(root, now)
    return
  }
  root.innerHTML = `
    <header class="head">
      <div class="brand"><img src="/logo.png" alt="" width="22" height="22" /><b>指挥台</b></div>
      <div class="row">
        <span class="chip ${working ? 'on' : ''}" title="干活中"><i class="dot working"></i>${working}</span>
        <span class="chip ${waiting ? 'warn' : ''}" title="等你确认"><i class="dot waiting"></i>${waiting}</span>
      </div>
    </header>
    <div class="today">
      <span class="muted small">今天</span>
      <b class="grad num">${money(today.cost, money0)}</b>
      <span class="muted small num">${tokens(today.tokens)} tokens</span>
      ${settings?.dailyBudget && today.cost > settings.dailyBudget ? '<span class="tag over">超出预算</span>' : ''}${quota ? `<span class="tag">${quota}</span>` : ''}
    </div>
    <section class="list">${list}
    </section>
    <footer class="foot">
      <button class="btn ghost small" data-open="sessions">打开主界面</button>
      <button class="btn ghost small" data-open="report">今日战报</button>
      <button class="btn ghost small" data-quit title="退出指挥台">退出</button>
    </footer>`
}

/** 只更新顶部的计数和今天的花费 */
function patchHead(working: number, waiting: number, money0: { currency?: 'usd' | 'cny'; rate?: number }) {
  const chips = root.querySelectorAll<HTMLElement>('.head .chip')
  if (chips.length === 2) {
    chips[0].className = `chip ${working ? 'on' : ''}`
    chips[0].lastChild!.textContent = String(working)
    chips[1].className = `chip ${waiting ? 'warn' : ''}`
    chips[1].lastChild!.textContent = String(waiting)
  }
  const today0 = root.querySelector('.today')
  if (today0) {
    today0.innerHTML = `<span class="muted small">今天</span><b class="grad num">${money(today.cost, money0)}</b><span class="muted small num">${tokens(today.tokens)} tokens</span>${settings?.dailyBudget && today.cost > settings.dailyBudget ? '<span class="tag over">超出预算</span>' : ''}${quota ? `<span class="tag">${quota}</span>` : ''}`
  }
}

async function refreshUsage(force = false) {
  if (!force && Date.now() - usageAt < 60_000) return
  usageAt = Date.now()
  try {
    const report = await ipc.usage(2)
    const day = dayKey(Date.now())
    const s = summarize(report, mergePrices(settings?.prices), (_, d) => d === day)
    today = { cost: s.total.cost, tokens: tokenSum(s.total) }
    const w = report.codexLimits?.primary
    quota = w ? `Codex 额度 ${w.usedPercent.toFixed(0)}%` : ''
    render()
  } catch {
    // 读不到记录文件就不显示花费
  }
}

async function refreshAll() {
  try {
    ;[snap, settings] = await Promise.all([ipc.snapshot(), ipc.settings()])
    const st = await ipc.hookStatus()
    installed = st.agents.some((a) => a.installed)
    applyTheme(settings.theme)
  } catch (e) {
    toast(errorText(e), 'error')
  }
  render()
  void refreshUsage()
}

root.addEventListener('click', async (e) => {
  const el = (e.target as HTMLElement).closest<HTMLElement>('[data-act],[data-open],[data-all],[data-quit],[data-jump]')
  if (!el) return
  try {
    if (el.dataset.act) {
      el.closest('.ask')?.querySelectorAll('button').forEach((b) => ((b as HTMLButtonElement).disabled = true))
      const ok = await ipc.decide(Number(el.dataset.id), el.dataset.act as Decision)
      if (!ok) toast('这条已经处理过或已超时')
    } else if (el.dataset.jump) {
      await ipc.hidePanel()
      await ipc.jumpTo(el.dataset.jump)
    } else if (el.dataset.all) {
      await ipc.decideAll('allow')
    } else if (el.dataset.open) {
      await ipc.openMain(el.dataset.open)
    } else if (el.hasAttribute('data-quit')) {
      await ipc.quit()
    }
  } catch (err) {
    toast(errorText(err), 'error')
  }
})

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape') void ipc.hidePanel()
})

async function main() {
  await refreshAll()
  await listen<Snapshot>('hub', (e) => {
    snap = e.payload
    render()
  })
  await listen<Settings>('settings', (e) => {
    settings = e.payload
    applyTheme(settings.theme)
    render()
  })
  // 一轮干完时用量会变,刷新今天的花费
  await listen('notice', () => void refreshUsage(true))
  await listen('panel-shown', () => void refreshAll())
  setInterval(() => tickTimers(root, Date.now()), 1000)
}

void main()
