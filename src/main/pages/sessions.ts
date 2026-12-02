// 会话页:待审批 + 实时会话卡片 + 最近的历史会话

import { ago, esc, money, percent, tokens } from '../../lib/format'
import { errorText, ipc, type Decision } from '../../lib/ipc'
import { contextWindow, priceFor } from '../../lib/pricing'
import type { Session, SessionInfo } from '../../lib/types'
import { askCard, doing, modelTag, patchChildren, phaseText, sourceTag, tickTimers, toast, turnTimer } from '../../lib/ui'
import { dayKey, summarize, tokenSum, type Summary } from '../../lib/usage'
import { hide, moneyOpts, prices, refreshHooks, refreshUsage, store } from '../store'
import type { Page } from './page'

/** 恢复会话的命令 */
export function resumeCommand(source: string | null, id: string): string {
  return source === 'codex' ? `codex resume ${id}` : `claude --resume ${id}`
}

let summary: Summary | null = null
let infoById = new Map<string, SessionInfo>()

function computeUsage() {
  if (!store.usage) return
  summary = summarize(store.usage, prices())
  infoById = new Map(store.usage.sessionInfo.map((i) => [i.session, i]))
}

function todayTotals() {
  if (!store.usage) return null
  const day = dayKey(Date.now())
  return summarize(store.usage, prices(), (_, d) => d === day).total
}

/** 会话跑在哪:「iTerm2 · tmux」之类,鼠标悬停在「跳回终端」上时显示 */
function terminalLabel(s: Session): string {
  const t = s.terminal
  if (!t) return '还不知道它在哪个终端(下一次事件后就知道了)'
  const names: Record<string, string> = { 'iTerm.app': 'iTerm2', Apple_Terminal: '终端', vscode: 'VS Code', WarpTerminal: 'Warp', ghostty: 'Ghostty', WezTerm: 'WezTerm' }
  return [names[t.program] ?? (t.program || t.bundle), t.tmux ? `tmux ${t.tmux}` : ''].filter(Boolean).join(' · ')
}

function sessionCard(s: Session, now: number): string {
  const info = infoById.get(s.id)
  const usage = summary?.bySession.get(s.id)
  const model = s.model || info?.model || null
  const window = info ? contextWindow(info.model, prices(), info.window) : 0
  const ctx = info?.context ?? 0
  const pct = percent(ctx, window)
  const priced = usage && priceFor(info?.model ?? model ?? '', prices())
  const sig = JSON.stringify([s.terminal?.program, s.key, s.phase, s.project, model, doing(s, hide()), s.turnStartedAt, s.tools, s.turns, ctx, usage?.cost ?? 0, s.title, Math.floor((now - s.updatedAt) / 60_000)])
  return `
    <article class="scard ${s.phase}" data-sig="${esc(sig)}">
      <div class="row between">
        <div class="row grow">
          <span class="dot ${s.phase}"></span>
          <b class="ellipsis" title="${esc(s.cwd)}">${esc(s.project || '未知项目')}</b>
          ${sourceTag(s.source)}${modelTag(model)}
        </div>
        <span class="phase ${s.phase}">${phaseText(s.phase)}</span>
      </div>
      ${s.title ? `<div class="title ellipsis">${esc(s.title)}</div>` : ''}
      <div class="doing ${s.error ? 'err' : ''}">${esc(doing(s, hide()))}</div>
      <div class="meta small muted">
        <span class="num timer" ${s.turnStartedAt && (s.phase === 'working' || s.phase === 'waiting') ? `data-since="${s.turnStartedAt}"` : ''}>${turnTimer(s, now)}</span>
        <span>${s.turns} 轮 · ${s.tools} 次工具</span>
        ${usage ? `<span class="num">${tokens(tokenSum(usage))} tokens${priced ? ` · ${money(usage.cost, moneyOpts())}` : ''}</span>` : ''}
        <span class="grow"></span>
        <span>${ago(s.updatedAt, now)}</span>
      </div>
      ${
        window
          ? `<div class="ctx" title="上下文占用 ${tokens(ctx)} / ${tokens(window)}"><span style="width:${pct.toFixed(1)}%" class="${pct > 80 ? 'hot' : ''}"></span></div>
             <div class="small faint num ctx-label">上下文 ${pct.toFixed(0)}% · ${tokens(ctx)} / ${tokens(window)}</div>`
          : ''
      }
      <div class="acts">
        <button class="btn ghost small" data-jump="${esc(s.key)}" title="${esc(terminalLabel(s))}">跳回终端</button>
        ${s.cwd ? `<button class="btn ghost small" data-reveal="${esc(s.cwd)}">打开目录</button>` : ''}
        <button class="btn ghost small" data-copy="${esc(resumeCommand(s.source, s.id))}">复制恢复命令</button>
      </div>
    </article>`
}

function historyRows(now: number): string {
  if (!store.usage) return ''
  const live = new Set(store.snap.sessions.map((s) => s.id))
  const weekAgo = now - 7 * 86_400_000
  const list = store.usage.sessionInfo.filter((i) => !live.has(i.session) && i.lastMs >= weekAgo).slice(0, 30)
  if (!list.length) return ''
  return `
    <h3 class="section">最近 7 天</h3>
    <div class="table">
      <div class="tr th"><span>项目</span><span>模型</span><span>最后活动</span><span class="r">tokens</span><span class="r">花费</span><span></span></div>
      ${list
        .map((i) => {
          const u = summary?.bySession.get(i.session)
          const priced = priceFor(i.model, prices())
          return `<div class="tr">
            <span class="row ellipsis"><b class="ellipsis" title="${esc(i.cwd)}">${esc(i.project || '未知项目')}</b>${sourceTag(i.source ?? 'claude')}</span>
            <span class="ellipsis muted">${esc(i.model)}</span>
            <span class="muted">${ago(i.lastMs, now)}</span>
            <span class="r num">${u ? tokens(tokenSum(u)) : '—'}</span>
            <span class="r num">${u && priced ? money(u.cost, moneyOpts()) : '—'}</span>
            <span class="r"><button class="btn ghost small" data-copy="${esc(resumeCommand(i.source, i.session))}">复制恢复命令</button></span>
          </div>`
        })
        .join('')}
    </div>`
}

function onboarding(): string {
  const h = store.hooks
  if (!h || h.agents.some((a) => a.installed)) return ''
  return `
    <section class="hero-card">
      <div>
        <h2>先接入你的 AI 助手</h2>
        <p class="muted">一键把指挥台加进 Claude Code / Codex 的钩子配置,原有配置不动,随时可以移除。接入后新开的会话就会出现在这里。</p>
      </div>
      <div class="row wrap">
        <button class="btn primary" data-install="claude">接入 Claude Code</button>
        <button class="btn" data-install="codex">接入 Codex</button>
        <button class="btn ghost" data-nav="connect">了解详情</button>
      </div>
    </section>`
}

export const sessionsPage: Page = {
  id: 'sessions',
  title: '会话',
  icon: 'M4 6h16M4 12h16M4 18h10',
  render(root) {
    computeUsage()
    const t = todayTotals()
    const working = store.snap.sessions.filter((s) => s.phase === 'working').length
    const waiting = Math.max(store.snap.pending.length, store.snap.sessions.filter((s) => s.phase === 'waiting').length)
    root.innerHTML = `
      ${store.listenError ? `<div class="banner bad">${esc(store.listenError)}。指挥台收不到助手的事件,请关掉占用端口的程序后重启指挥台。</div>` : ''}
      <div class="kpis">
        <div class="kpi"><span>干活中</span><b class="num" id="k-working">${working}</b></div>
        <div class="kpi ${waiting ? 'warn' : ''}"><span>等你确认</span><b class="num" id="k-waiting">${waiting}</b></div>
        <div class="kpi"><span>今天花费</span><b class="num grad" id="k-cost">${t ? money(t.cost, moneyOpts()) : '…'}</b></div>
        <div class="kpi"><span>今天 tokens</span><b class="num" id="k-tokens">${t ? tokens(tokenSum(t)) : '…'}</b></div>
      </div>
      ${onboarding()}
      <section id="asks" class="asks"></section>
      <div class="row between section-head">
        <h3 class="section">进行中</h3>
        ${store.snap.sessions.length ? '<button class="btn ghost small" data-clear>清空列表</button>' : ''}
      </div>
      <section id="live" class="cards"></section>
      <section id="history"></section>`
    this.update!(root, 'hub')
    void refreshUsage(30)
  },
  update(root, topic) {
    if (topic === 'hooks' || topic === 'settings') return this.render(root)
    computeUsage()
    const now = Date.now()
    const asks = root.querySelector('#asks')
    const live = root.querySelector('#live')
    if (!asks || !live) return this.render(root)
    patchChildren(asks, store.snap.pending.map((p) => askCard(p, now, hide())).join(''))
    const sessions = store.snap.sessions
    patchChildren(
      live,
      sessions.length
        ? sessions.map((s) => sessionCard(s, now)).join('')
        : `<div class="empty" data-sig="empty">没有进行中的会话。在终端里开一个 Claude Code 或 Codex,这里会实时显示它在干什么。</div>`,
    )
    const working = sessions.filter((s) => s.phase === 'working').length
    const waiting = Math.max(store.snap.pending.length, sessions.filter((s) => s.phase === 'waiting').length)
    const set = (id: string, v: string) => {
      const el = root.querySelector(`#${id}`)
      if (el && el.textContent !== v) el.textContent = v
    }
    set('k-working', String(working))
    set('k-waiting', String(waiting))
    root.querySelector('#k-waiting')?.parentElement?.classList.toggle('warn', waiting > 0)
    const t = todayTotals()
    if (t) {
      set('k-cost', money(t.cost, moneyOpts()))
      set('k-tokens', tokens(tokenSum(t)))
    }
    const history = root.querySelector('#history')
    if (history && topic !== 'hub') history.innerHTML = historyRows(now)
    if (history && !history.innerHTML.trim()) history.innerHTML = historyRows(now)
    tickTimers(root, now)
  },
  async click(el) {
    if (el.dataset.act) {
      el.closest('.ask')?.querySelectorAll('button').forEach((b) => ((b as HTMLButtonElement).disabled = true))
      const ok = await ipc.decide(Number(el.dataset.id), el.dataset.act as Decision)
      if (!ok) toast('这条已经处理过或已超时')
      return
    }
    if (el.dataset.jump) return toast(await ipc.jumpTo(el.dataset.jump))
    if (el.dataset.reveal) return ipc.reveal(el.dataset.reveal).catch((e) => toast(errorText(e), 'error'))
    if (el.dataset.copy) {
      await navigator.clipboard.writeText(el.dataset.copy)
      return toast(`已复制:${el.dataset.copy}`)
    }
    if (el.hasAttribute('data-clear')) return ipc.clearSessions()
    if (el.dataset.install) {
      try {
        await ipc.hookInstall(el.dataset.install as 'claude' | 'codex')
        await refreshHooks()
        toast(el.dataset.install === 'claude' ? '已接入 Claude Code,新开的会话生效' : '已接入 Codex:在 Codex 里输入 /hooks 信任一下就生效')
      } catch (e) {
        toast(errorText(e), 'error')
      }
    }
  },
}
