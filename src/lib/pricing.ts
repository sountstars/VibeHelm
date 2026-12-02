// 价格表和花费估算。内置的是 Anthropic 官方 API 价格(美元 / 百万 token),
// 订阅用户(Pro / Max)实际不按这个扣钱,这里算的是「按 API 计价相当于多少钱」。
// OpenAI 模型价格变动频繁,不内置,用户可以在设置里自己加

import type { Price } from './types'

export const DEFAULT_PRICES: Price[] = [
  { match: 'claude-fable-5', input: 10, output: 50, cacheRead: 0.25, context: 1_000_000 },
  { match: 'claude-mythos-5', input: 10, output: 50, cacheRead: 0.25, context: 1_000_000 },
  { match: 'claude-opus-5-5', input: 4, output: 20, cacheRead: 0.2, context: 1_000_000 },
  { match: 'claude-opus-5', input: 5, output: 25, context: 1_000_000 },
  { match: 'claude-opus-4-8', input: 5, output: 25, context: 1_000_000 },
  { match: 'claude-opus-4-7', input: 5, output: 25, context: 1_000_000 },
  { match: 'claude-opus-4-6', input: 5, output: 25, context: 1_000_000 },
  { match: 'claude-opus-4-5', input: 5, output: 25, context: 200_000 },
  { match: 'claude-opus-4', input: 15, output: 75, context: 200_000 },
  { match: 'claude-sonnet-5-5', input: 2, output: 10, cacheRead: 0.2, context: 1_000_000 },
  { match: 'claude-sonnet-5', input: 2, output: 10, context: 1_000_000 },
  { match: 'claude-sonnet-4-6', input: 3, output: 15, context: 1_000_000 },
  { match: 'claude-sonnet-4', input: 3, output: 15, context: 200_000 },
  { match: 'claude-3-7-sonnet', input: 3, output: 15, context: 200_000 },
  { match: 'claude-haiku-5-5', input: 0.1, output: 0.5, context: 1_000_000 },
  { match: 'claude-haiku-4-5', input: 1, output: 5, context: 200_000 },
  { match: 'claude-3-5-haiku', input: 0.8, output: 4, context: 200_000 },
]

/** 按模型名找价格:取匹配上的最长的一条,避免「claude-opus-5」抢走「claude-opus-5-5」 */
export function priceFor(model: string, table: Price[]): Price | null {
  const m = model.toLowerCase()
  let best: Price | null = null
  for (const p of table) {
    const key = p.match.trim().toLowerCase()
    if (key && m.includes(key) && (!best || key.length > best.match.trim().length)) best = p
  }
  return best
}

export interface Tokens {
  input: number
  output: number
  cacheWrite5m: number
  cacheWrite1h: number
  cacheRead: number
}

/** 一组 token 的花费(美元);没有价格返回 null */
export function costOf(t: Tokens, price: Price | null): number | null {
  if (!price) return null
  const read = price.cacheRead ?? price.input * 0.1
  const w5 = price.cacheWrite5m ?? price.input * 1.25
  const w1 = price.cacheWrite1h ?? price.input * 2
  return (t.input * price.input + t.output * price.output + t.cacheRead * read + t.cacheWrite5m * w5 + t.cacheWrite1h * w1) / 1_000_000
}

/** 合并用户的价格表和内置表:用户的同名条目覆盖内置的 */
export function mergePrices(user: Price[] | undefined): Price[] {
  const list = (user ?? []).filter((p) => p && typeof p.match === 'string' && p.match.trim() && Number.isFinite(p.input) && Number.isFinite(p.output))
  const keys = new Set(list.map((p) => p.match.trim().toLowerCase()))
  return [...list, ...DEFAULT_PRICES.filter((p) => !keys.has(p.match.toLowerCase()))]
}

export function contextWindow(model: string, table: Price[], reported = 0): number {
  if (reported > 0) return reported
  return priceFor(model, table)?.context ?? 0
}
