// 两个窗口共用的界面片段:审批卡片、会话行、提示条

import { clock, esc, modelLabel } from './format'
import { SOURCE_NAMES, type Pending, type Session, type Source } from './types'

const PHASE_TEXT = { working: '干活中', waiting: '等你确认', idle: '空闲', ended: '已结束' } as const

export const phaseText = (p: Session['phase']) => PHASE_TEXT[p]

/** 来源小标签:卡片上用短名字 */
export const sourceTag = (s: string) => `<span class="tag ${esc(s)}">${esc((SOURCE_NAMES[s as Source] ?? s).replace(' Code', '').replace(' CLI', ''))}</span>`

/** 审批卡片;hide 为隐私模式:不展示命令内容 */
export function askCard(p: Pending, now: number, hide: boolean, compact = false): string {
  const left = Math.max(0, p.deadline - now)
  const total = Math.max(1, p.deadline - p.createdAt)
  const summary = hide ? '(隐私模式,内容已隐藏)' : p.summary || '(没有参数)'
  return `
    <article class="ask" data-pending="${p.id}" data-sig="ask-${p.id}-${hide ? 1 : 0}">
      <div class="row between">
        <div class="row grow"><b class="ellipsis">${esc(p.project || '未知项目')}</b>${sourceTag(p.source)}</div>
        <span class="small muted num" data-left="${p.deadline}">${clock(left)}</span>
      </div>
      <div class="small muted" style="margin-top:6px">想用 <b style="color:var(--text)">${esc(p.tool)}</b></div>
      <div class="cmd selectable">${esc(summary)}</div>
      ${!compact && !hide && p.input ? `<details class="small"><summary class="muted">完整参数</summary><pre class="mono small selectable">${esc(p.input)}</pre></details>` : ''}
      <div class="acts">
        <button class="btn primary" data-act="allow" data-id="${p.id}">允许</button>
        ${p.always ? `<button class="btn" data-act="always" data-id="${p.id}" title="允许,并且以后都允许:${esc(p.always)}">总是允许</button>` : ''}
        <button class="btn danger" data-act="deny" data-id="${p.id}">拒绝</button>
        <button class="btn ghost small" data-act="pass" data-id="${p.id}" title="不在这里处理,让终端里的助手照常弹确认">回终端</button>
      </div>
      ${p.always && !compact ? `<div class="small faint always-hint">「总是允许」会加规则:<span class="mono">${esc(p.always)}</span></div>` : ''}
      <div class="countdown"><span data-bar="${p.deadline}" data-total="${total}" style="width:${((left / total) * 100).toFixed(1)}%"></span></div>
    </article>`
}

/** 会话正在做什么的一句话 */
export function doing(s: Session, hide: boolean): string {
  if (s.phase === 'waiting') return `等你确认 ${s.tool ?? ''}`
  if (s.phase === 'working') {
    if (s.tool) return hide || !s.detail ? `正在用 ${s.tool}` : `${s.tool} · ${s.detail}`
    return '思考中…'
  }
  if (s.error) return `出错:${s.error}`
  if (hide) return phaseText(s.phase)
  return s.reply || s.prompt || phaseText(s.phase)
}

export function turnTimer(s: Session, now: number): string {
  return s.turnStartedAt && (s.phase === 'working' || s.phase === 'waiting') ? clock(now - s.turnStartedAt) : ''
}

export const modelTag = (m: string | null) => (m ? `<span class="tag">${esc(modelLabel(m))}</span>` : '')

let toastTimer: ReturnType<typeof setTimeout> | null = null

export function toast(msg: string, kind: 'info' | 'error' = 'info') {
  let el = document.getElementById('toast')
  if (!el) {
    el = document.createElement('div')
    el.id = 'toast'
    el.setAttribute('role', 'status')
    document.body.append(el)
  }
  el.textContent = msg
  el.className = `show ${kind}`
  if (toastTimer) clearTimeout(toastTimer)
  toastTimer = setTimeout(() => el!.classList.remove('show'), kind === 'error' ? 5000 : 2400)
}

/** 每秒刷新倒计时和计时器,不重画整块 */
export function tickTimers(root: ParentNode, now: number) {
  for (const el of root.querySelectorAll<HTMLElement>('[data-left]')) el.textContent = clock(Math.max(0, Number(el.dataset.left) - now))
  for (const el of root.querySelectorAll<HTMLElement>('[data-bar]')) {
    const left = Math.max(0, Number(el.dataset.bar) - now)
    el.style.width = `${((left / Number(el.dataset.total)) * 100).toFixed(1)}%`
  }
  for (const el of root.querySelectorAll<HTMLElement>('[data-since]')) el.textContent = clock(now - Number(el.dataset.since))
}

/**
 * 按「签名」增量更新子节点:签名(data-sig)没变的节点原样保留,不打断正在点的按钮;
 * 没有签名的按整段 HTML 比较
 */
export function patchChildren(container: Element, html: string) {
  const next = document.createElement('div')
  next.innerHTML = html
  const fresh = Array.from(next.children)
  const old = Array.from(container.children)
  const sig = (el: Element) => (el as HTMLElement).dataset.sig ?? el.outerHTML
  const keep = new Map<string, Element>()
  for (const el of old) keep.set(sig(el), el)
  const nodes = fresh.map((el) => {
    const same = keep.get(sig(el))
    if (same) {
      keep.delete(sig(el))
      return same
    }
    return el
  })
  // 逐位对齐:已经在正确位置的节点一个都不动,只插入新的、挪动错位的
  nodes.forEach((node, i) => {
    const at = container.children[i]
    if (at !== node) container.insertBefore(node, at ?? null)
  })
  for (const el of keep.values()) el.remove()
}
