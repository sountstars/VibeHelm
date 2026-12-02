// 文字格式化和转义

/** 会话里的路径、命令、提示词都是外部数据,拼进 HTML 前一律转义 */
export function esc(v: unknown): string {
  return String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!)
}

/** 1234 → 1.2K,1234567 → 1.23M */
export function tokens(n: number): string {
  if (!Number.isFinite(n) || n <= 0) return '0'
  if (n < 1000) return String(Math.round(n))
  if (n < 1_000_000) return `${(n / 1000).toFixed(n < 10_000 ? 1 : 0)}K`
  if (n < 1_000_000_000) return `${(n / 1_000_000).toFixed(n < 10_000_000 ? 2 : 1)}M`
  return `${(n / 1_000_000_000).toFixed(2)}B`
}

export interface MoneyOptions {
  currency?: 'usd' | 'cny'
  rate?: number
}

export function money(usd: number, o: MoneyOptions = {}): string {
  const cny = o.currency === 'cny'
  const v = cny ? usd * (o.rate && o.rate > 0 ? o.rate : 7.2) : usd
  const sign = cny ? '¥' : '$'
  if (!Number.isFinite(v) || v <= 0) return `${sign}0`
  if (v < 0.01) return `<${sign}0.01`
  if (v < 100) return `${sign}${v.toFixed(2)}`
  return `${sign}${Math.round(v).toLocaleString('en-US')}`
}

export function duration(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000))
  if (s < 60) return `${s} 秒`
  if (s < 3600) return `${Math.floor(s / 60)} 分 ${s % 60} 秒`
  return `${Math.floor(s / 3600)} 小时 ${Math.floor((s % 3600) / 60)} 分`
}

/** 计时器样式:03:25、1:02:03 */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000))
  const h = Math.floor(s / 3600)
  const pad = (x: number) => String(x).padStart(2, '0')
  return `${h ? `${h}:` : ''}${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}`
}

export function ago(ts: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - ts) / 1000))
  if (s < 10) return '刚刚'
  if (s < 60) return `${s} 秒前`
  if (s < 3600) return `${Math.floor(s / 60)} 分钟前`
  if (s < 86400) return `${Math.floor(s / 3600)} 小时前`
  return `${Math.floor(s / 86400)} 天前`
}

export function percent(part: number, whole: number): number {
  return whole > 0 ? Math.min(100, Math.max(0, (part / whole) * 100)) : 0
}

/** 模型名缩短一点给卡片用:claude-opus-5-5 → Opus 5.5 */
export function modelLabel(model: string | null | undefined): string {
  if (!model) return ''
  const m = model.match(/claude-(opus|sonnet|haiku|fable|mythos)-(\d+)(?:-(\d+))?/i)
  if (m) return `${m[1][0].toUpperCase()}${m[1].slice(1)} ${m[2]}${m[3] && m[3].length <= 2 ? `.${m[3]}` : ''}`
  return model.replace(/^claude-/, '')
}
