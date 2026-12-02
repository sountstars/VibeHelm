// 把 Rust 给的「半小时桶」用量汇总成界面要的:按天、按模型、按项目、按会话,并算出花费

import { costOf, priceFor, type Tokens } from './pricing'
import type { Price, Source, UsageReport } from './types'

const BUCKET_MS = 1800 * 1000

export interface Totals extends Tokens {
  reasoning: number
  tools: number
  requests: number
  /** 有价格的部分加起来的花费 */
  cost: number
  /** 有多少 token 没有价格(没算进花费) */
  unpriced: number
}

export const emptyTotals = (): Totals => ({ input: 0, output: 0, cacheWrite5m: 0, cacheWrite1h: 0, cacheRead: 0, reasoning: 0, tools: 0, requests: 0, cost: 0, unpriced: 0 })

export const tokenSum = (t: Tokens) => t.input + t.output + t.cacheWrite5m + t.cacheWrite1h + t.cacheRead

function addRow(t: Totals, row: number[], cost: number | null) {
  t.input += row[5]
  t.output += row[6]
  t.cacheWrite5m += row[7]
  t.cacheWrite1h += row[8]
  t.cacheRead += row[9]
  t.reasoning += row[10]
  t.tools += row[11]
  t.requests += row[12]
  if (cost === null) t.unpriced += row[5] + row[6] + row[7] + row[8] + row[9]
  else t.cost += cost
}

/** 本地时区的日期键:2026-12-01 */
export function dayKey(ms: number): string {
  const d = new Date(ms)
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

/** 最近 n 天的日期键,从旧到新 */
export function lastDays(n: number, now = Date.now()): string[] {
  const out: string[] = []
  const d = new Date(now)
  d.setHours(12, 0, 0, 0)
  for (let i = n - 1; i >= 0; i--) {
    const x = new Date(d)
    x.setDate(d.getDate() - i)
    out.push(dayKey(x.getTime()))
  }
  return out
}

export interface Summary {
  total: Totals
  byDay: Map<string, Totals>
  byModel: Map<string, Totals>
  byProject: Map<string, Totals>
  bySession: Map<string, Totals>
  bySource: Map<Source, Totals>
  /** 一天里每半小时有没有活动(给战报画时间轴):下标 0..47 */
  activeSlots: Map<string, Set<number>>
}

/** filter 返回 false 的行跳过(比如只看某一天、某个项目) */
export function summarize(report: UsageReport, prices: Price[], filter?: (row: number[], day: string) => boolean): Summary {
  const s: Summary = { total: emptyTotals(), byDay: new Map(), byModel: new Map(), byProject: new Map(), bySession: new Map(), bySource: new Map(), activeSlots: new Map() }
  const priceCache = new Map<number, Price | null>()
  const bump = <K>(map: Map<K, Totals>, key: K, row: number[], cost: number | null) => {
    let t = map.get(key)
    if (!t) map.set(key, (t = emptyTotals()))
    addRow(t, row, cost)
  }
  for (const row of report.rows) {
    const start = row[0] * BUCKET_MS
    const day = dayKey(start)
    if (filter && !filter(row, day)) continue
    if (!priceCache.has(row[2])) priceCache.set(row[2], priceFor(report.models[row[2]] ?? '', prices))
    const cost = costOf({ input: row[5], output: row[6], cacheWrite5m: row[7], cacheWrite1h: row[8], cacheRead: row[9] }, priceCache.get(row[2]) ?? null)
    addRow(s.total, row, cost)
    bump(s.byDay, day, row, cost)
    bump(s.byModel, report.models[row[2]] ?? '?', row, cost)
    bump(s.byProject, report.projects[row[3]] || '(未知项目)', row, cost)
    bump(s.bySession, report.sessions[row[4]] ?? '', row, cost)
    bump(s.bySource, row[1] === 1 ? 'codex' : 'claude', row, cost)
    const d = new Date(start)
    const slot = d.getHours() * 2 + (d.getMinutes() >= 30 ? 1 : 0)
    let set = s.activeSlots.get(day)
    if (!set) s.activeSlots.set(day, (set = new Set()))
    set.add(slot)
  }
  return s
}

/** 按花费(没价格时按 token 数)从高到低排序 */
export function ranked<K>(map: Map<K, Totals>): [K, Totals][] {
  return [...map.entries()].sort((a, b) => b[1].cost - a[1].cost || tokenSum(b[1]) - tokenSum(a[1]))
}

/** 连续有用量的天数(到今天为止;今天还没用不算断) */
export function streak(byDay: Map<string, Totals>, now = Date.now()): number {
  const days = lastDays(400, now).reverse()
  let n = 0
  for (let i = 0; i < days.length; i++) {
    const used = (byDay.get(days[i])?.requests ?? 0) > 0
    if (used) n++
    else if (i > 0) break
  }
  return n
}

/** 最近一段时间(毫秒)里某个来源的用量:按半小时桶,桶的开始时间落在窗口里就算 */
export function recent(report: UsageReport, prices: Price[], ms: number, source: 'claude' | 'codex', now = Date.now()): Totals {
  const since = now - ms
  const want = source === 'codex' ? 1 : 0
  return summarize(report, prices, (row) => row[1] === want && row[0] * BUCKET_MS >= since - BUCKET_MS + 1).total
}
