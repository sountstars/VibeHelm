// 用量页:按天的花费柱状图 + 按模型 / 项目 / 助手的拆分

import { esc, modelLabel, money, percent, tokens } from '../../lib/format'
import { dayKey, lastDays, ranked, recent, streak, summarize, tokenSum, type Summary, type Totals } from '../../lib/usage'
import type { LimitWindow, UsageReport } from '../../lib/types'
import { moneyOpts, prices, refreshUsage, store } from '../store'
import type { Page } from './page'

const RANGES = [
  [1, '今天'],
  [7, '7 天'],
  [30, '30 天'],
  [90, '90 天'],
] as const

let range = 7

function chart(s: Summary, days: string[]): string {
  const useCost = s.total.cost > 0
  const value = (t: Totals | undefined) => (t ? (useCost ? t.cost : tokenSum(t)) : 0)
  const max = Math.max(...days.map((d) => value(s.byDay.get(d))), useCost ? 0.01 : 1)
  const w = 100 / days.length
  const today = dayKey(Date.now())
  const bars = days
    .map((d, i) => {
      const v = value(s.byDay.get(d))
      const h = (v / max) * 100
      const label = useCost ? money(v, moneyOpts()) : `${tokens(v)} tokens`
      return `<g><title>${d}:${label}</title>
        <rect x="${(i * w + w * 0.18).toFixed(2)}%" y="${(100 - h).toFixed(2)}%" width="${(w * 0.64).toFixed(2)}%" height="${Math.max(h, v > 0 ? 1.5 : 0.6).toFixed(2)}%" rx="3" class="${d === today ? 'today' : ''} ${v > 0 ? '' : 'zero'}" /></g>`
    })
    .join('')
  const step = days.length <= 7 ? 1 : days.length <= 31 ? 5 : 15
  const labels = days
    .map((d, i) => (i % step === 0 || i === days.length - 1 ? `<span style="left:${(i * w + w / 2).toFixed(2)}%">${Number(d.slice(5, 7))}/${Number(d.slice(8))}</span>` : ''))
    .join('')
  return `
    <div class="chart">
      <div class="chart-head row between"><span class="muted small">${useCost ? '每天花费(按 API 价格估算)' : '每天 tokens'}</span><span class="muted small num">最高 ${useCost ? money(max, moneyOpts()) : tokens(max)}</span></div>
      <svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-label="每日用量柱状图">${bars}</svg>
      <div class="axis">${labels}</div>
    </div>`
}

/** 一行全是没价格的 token 时显示「无价格」,不显示误导的 $0 */
const hasPrice = (t: Totals) => t.cost > 0 || t.unpriced < tokenSum(t)

function breakdown(title: string, rows: [string, Totals][], total: Totals, label: (k: string) => string): string {
  if (!rows.length) return ''
  const useCost = total.cost > 0
  return `
    <section class="card">
      <h3>${title}</h3>
      <div class="bars">
        ${rows
          .slice(0, 8)
          .map(([k, t]) => {
            const share = useCost ? percent(t.cost, total.cost) : percent(tokenSum(t), tokenSum(total))
            return `<div class="bar-row">
              <div class="row between"><span class="ellipsis" title="${esc(k)}">${esc(label(k))}</span>
                <span class="num small">${hasPrice(t) ? money(t.cost, moneyOpts()) : '<span class="faint">无价格</span>'} · ${tokens(tokenSum(t))}</span></div>
              <div class="track"><span style="width:${Math.max(share, 1).toFixed(1)}%"></span></div>
            </div>`
          })
          .join('')}
      </div>
    </section>`
}

function resetText(at: number): string {
  if (!at) return ''
  const mins = Math.round((at - Date.now()) / 60_000)
  if (mins <= 0) return '已重置'
  if (mins < 60) return `${mins} 分钟后重置`
  if (mins < 48 * 60) return `${Math.floor(mins / 60)} 小时 ${mins % 60} 分后重置`
  return `${Math.round(mins / 1440)} 天后重置`
}

function windowName(w: LimitWindow): string {
  if (w.windowMinutes === 300) return '5 小时额度'
  if (w.windowMinutes === 10_080) return '每周额度'
  if (w.windowMinutes >= 1440) return `${Math.round(w.windowMinutes / 1440)} 天额度`
  return w.windowMinutes ? `${Math.round(w.windowMinutes / 60)} 小时额度` : '额度'
}

/** 额度卡片:Codex 有订阅额度就显示进度;Claude 记录里没有额度,显示近 5 小时 / 7 天用了多少 */
export function quotaCard(report: UsageReport): string {
  const p = prices()
  const c5 = recent(report, p, 5 * 3600_000, 'claude')
  const c7 = recent(report, p, 7 * 86_400_000, 'claude')
  const limits = report.codexLimits
  const bar = (w: LimitWindow) => `
    <div class="bar-row">
      <div class="row between"><span>Codex ${windowName(w)}</span><span class="num small">${w.usedPercent.toFixed(0)}% · <span class="muted">${resetText(w.resetsAt)}</span></span></div>
      <div class="track"><span class="${w.usedPercent >= 80 ? 'hot' : ''}" style="width:${Math.min(100, Math.max(1, w.usedPercent)).toFixed(1)}%"></span></div>
    </div>`
  return `
    <section class="card quota">
      <h3>额度</h3>
      <div class="bars">
        <div class="row between"><span>Claude 近 5 小时</span><span class="num small">${tokens(tokenSum(c5))} tokens · ${money(c5.cost, moneyOpts())}</span></div>
        <div class="row between"><span>Claude 近 7 天</span><span class="num small">${tokens(tokenSum(c7))} tokens · ${money(c7.cost, moneyOpts())}</span></div>
        ${limits?.primary ? bar(limits.primary) : ''}
        ${limits?.secondary ? bar(limits.secondary) : ''}
      </div>
      <p class="small faint">${limits ? `Codex 额度来自它最近一次记录(${new Date(limits.at).toLocaleString()})。` : ''}Claude Code 的本地记录里没有订阅额度,这里显示的是同一时间段的用量,方便对照 5 小时 / 每周限额。</p>
    </section>`
}

export const usagePage: Page = {
  id: 'usage',
  title: '用量',
  icon: 'M5 20V10M12 20V4M19 20v-7',
  render(root) {
    const tabs = RANGES.map(([d, label]) => `<button class="seg ${range === d ? 'on' : ''}" data-range="${d}">${label}</button>`).join('')
    const head = `<div class="row between page-head"><h2>用量</h2><div class="segs">${tabs}</div></div>`
    if (!store.usage || store.usageDays < range) {
      root.innerHTML = `${head}<div class="empty">${store.usageError ? `读取失败:${esc(store.usageError)}` : '正在读取本机的会话记录…'}</div>`
      void refreshUsage(Math.max(range, 30))
      return
    }
    const days = lastDays(range)
    const set = new Set(days)
    const s = summarize(store.usage, prices(), (_, d) => set.has(d))
    const all = summarize(store.usage, prices())
    const t = s.total
    const unpricedNote = t.unpriced > 0 ? `<p class="small muted">有 ${tokens(t.unpriced)} tokens 的模型没有价格(比如 Codex 用的 OpenAI 模型),没算进花费,可以在「设置 → 价格表」里补上。</p>` : ''
    const sessions = new Set(store.usage.rows.filter((r) => set.has(dayKey(r[0] * 1800 * 1000))).map((r) => r[4])).size
    root.innerHTML = `
      ${head}
      <div class="kpis">
        <div class="kpi"><span>花费(估算)</span><b class="num grad">${money(t.cost, moneyOpts())}</b></div>
        <div class="kpi"><span>tokens</span><b class="num">${tokens(tokenSum(t))}</b><em class="small muted">缓存命中 ${percent(t.cacheRead, tokenSum(t)).toFixed(0)}%</em></div>
        <div class="kpi"><span>请求 · 工具调用</span><b class="num">${tokens(t.requests)} · ${tokens(t.tools)}</b></div>
        <div class="kpi"><span>会话 · 连续使用</span><b class="num">${sessions} · ${streak(all.byDay)} 天</b></div>
      </div>
      ${range > 1 ? chart(s, days) : ''}
      ${unpricedNote}
      <div class="grid2">
        ${quotaCard(store.usage)}
        ${breakdown('按模型', ranked(s.byModel), t, (k) => modelLabel(k) || k)}
        ${breakdown('按项目', ranked(s.byProject), t, (k) => k)}
        ${breakdown('按助手', ranked(s.bySource) as [string, Totals][], t, (k) => (k === 'codex' ? 'Codex' : 'Claude Code'))}
        <section class="card">
          <h3>token 构成</h3>
          <div class="mix">
            ${[
              ['输入', t.input],
              ['输出', t.output],
              ['缓存写入', t.cacheWrite5m + t.cacheWrite1h],
              ['缓存读取', t.cacheRead],
            ]
              .map(([label, v]) => `<div class="row between"><span class="muted">${label}</span><span class="num">${tokens(v as number)}</span></div>`)
              .join('')}
            <div class="row between"><span class="muted">其中思考</span><span class="num">${tokens(t.reasoning)}</span></div>
          </div>
        </section>
      </div>
      <p class="small faint">读取了 ${store.usage.files} 个本机会话记录文件,用时 ${store.usage.millis} 毫秒。花费按 API 价格估算;Pro / Max 订阅实际按套餐计费,这里的数字可以看作「省下了多少」。</p>`
  },
  update(root, topic) {
    if (topic === 'usage' || topic === 'settings') this.render(root)
  },
  click(el, root) {
    if (el.dataset.range) {
      range = Number(el.dataset.range)
      this.render(root)
    }
  },
}
