// 每日战报卡片:canvas 画一张 1080×1440 的竖图,适合发朋友圈 / 推特

import { money, modelLabel, tokens, type MoneyOptions } from './format'
import { ranked, tokenSum, type Summary, type Totals } from './usage'

export interface CardInput {
  day: string
  /** 只含这一天数据的汇总 */
  summary: Summary
  /** 当天有用量的会话数 */
  sessions: number
  streak: number
  /** 隐藏项目名(换成「项目 A / B / C」) */
  hideProjects: boolean
  money: MoneyOptions
}

const W = 1080
const H = 1440

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const rad = Math.min(r, w / 2, h / 2)
  ctx.beginPath()
  ctx.moveTo(x + rad, y)
  ctx.arcTo(x + w, y, x + w, y + h, rad)
  ctx.arcTo(x + w, y + h, x, y + h, rad)
  ctx.arcTo(x, y + h, x, y, rad)
  ctx.arcTo(x, y, x + w, y, rad)
  ctx.closePath()
}

/** 文字太长时截断加省略号 */
function fit(ctx: CanvasRenderingContext2D, text: string, max: number): string {
  if (ctx.measureText(text).width <= max) return text
  let t = text
  while (t.length > 1 && ctx.measureText(`${t}…`).width > max) t = t.slice(0, -1)
  return `${t}…`
}

const FONT = '-apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Microsoft YaHei", sans-serif'

export function drawCard(canvas: HTMLCanvasElement, input: CardInput) {
  canvas.width = W
  canvas.height = H
  const ctx = canvas.getContext('2d')!
  const { summary: s } = input
  const t: Totals = s.total

  // 背景:深色渐变 + 两团光晕
  const bg = ctx.createLinearGradient(0, 0, W, H)
  bg.addColorStop(0, '#0b1220')
  bg.addColorStop(1, '#0f2a2a')
  ctx.fillStyle = bg
  ctx.fillRect(0, 0, W, H)
  for (const [x, y, r, c] of [[200, 160, 520, 'rgba(45,212,191,0.22)'], [900, 1200, 560, 'rgba(163,230,53,0.14)']] as const) {
    const g = ctx.createRadialGradient(x, y, 0, x, y, r)
    g.addColorStop(0, c)
    g.addColorStop(1, 'rgba(0,0,0,0)')
    ctx.fillStyle = g
    ctx.fillRect(0, 0, W, H)
  }
  const accent = ctx.createLinearGradient(80, 0, 1000, 0)
  accent.addColorStop(0, '#2dd4bf')
  accent.addColorStop(1, '#a3e635')

  // 标题
  ctx.fillStyle = '#e2e8f0'
  ctx.font = `700 40px ${FONT}`
  ctx.fillText('指挥台 · 今日战报', 80, 120)
  ctx.fillStyle = '#8b98ad'
  ctx.font = `500 30px ${FONT}`
  const [y, m, d] = input.day.split('-')
  ctx.fillText(`${y} 年 ${Number(m)} 月 ${Number(d)} 日`, 80, 170)
  if (input.streak > 1) {
    const tag = `🔥 连续 ${input.streak} 天`
    ctx.font = `600 28px ${FONT}`
    const tw = ctx.measureText(tag).width + 40
    roundRect(ctx, W - 80 - tw, 88, tw, 52, 26)
    ctx.fillStyle = 'rgba(163,230,53,0.14)'
    ctx.fill()
    ctx.fillStyle = '#bef264'
    ctx.fillText(tag, W - 80 - tw + 20, 124)
  }

  // 主数字:按 API 计价的花费
  ctx.fillStyle = '#8b98ad'
  ctx.font = `500 30px ${FONT}`
  ctx.fillText('按 API 计价', 80, 270)
  ctx.fillStyle = accent
  ctx.font = `800 150px ${FONT}`
  ctx.fillText(money(t.cost, input.money), 72, 420)
  ctx.fillStyle = '#cbd5e1'
  ctx.font = `500 34px ${FONT}`
  ctx.fillText(`共 ${tokens(tokenSum(t))} tokens · 其中缓存命中 ${tokens(t.cacheRead)}`, 80, 480)

  // 四个小格
  const slots = s.activeSlots.get(input.day)?.size ?? 0
  const tiles: [string, string][] = [
    ['会话', String(input.sessions)],
    ['请求', tokens(t.requests)],
    ['工具调用', tokens(t.tools)],
    ['活跃时长', `${(slots / 2).toFixed(slots % 2 ? 1 : 0)} 小时`],
  ]
  const tw = (W - 160 - 3 * 24) / 4
  tiles.forEach(([label, value], i) => {
    const x = 80 + i * (tw + 24)
    roundRect(ctx, x, 540, tw, 150, 24)
    ctx.fillStyle = 'rgba(255,255,255,0.05)'
    ctx.fill()
    ctx.strokeStyle = 'rgba(255,255,255,0.08)'
    ctx.lineWidth = 2
    ctx.stroke()
    ctx.fillStyle = '#8b98ad'
    ctx.font = `500 26px ${FONT}`
    ctx.fillText(label, x + 24, 590)
    ctx.fillStyle = '#f1f5f9'
    ctx.font = `700 46px ${FONT}`
    ctx.fillText(fit(ctx, value, tw - 40), x + 24, 655)
  })

  // 一天 48 个半小时格子的活动时间轴
  ctx.fillStyle = '#8b98ad'
  ctx.font = `500 26px ${FONT}`
  ctx.fillText('今天什么时候在干活', 80, 760)
  const active = s.activeSlots.get(input.day) ?? new Set<number>()
  const cw = (W - 160) / 48
  for (let i = 0; i < 48; i++) {
    roundRect(ctx, 80 + i * cw + 2, 785, cw - 4, 56, 6)
    ctx.fillStyle = active.has(i) ? accent : 'rgba(255,255,255,0.06)'
    ctx.fill()
  }
  ctx.fillStyle = '#64748b'
  ctx.font = `500 22px ${FONT}`
  for (const [h, label] of [[0, '0 点'], [12, '6 点'], [24, '12 点'], [36, '18 点'], [47, '24 点']] as const) {
    const x = 80 + h * cw
    ctx.fillText(label, h === 47 ? x - 30 : x, 875)
  }

  // 项目排行
  ctx.fillStyle = '#8b98ad'
  ctx.font = `500 26px ${FONT}`
  ctx.fillText('花在哪些项目上', 80, 950)
  const projects = ranked(s.byProject).slice(0, 4)
  const maxCost = Math.max(...projects.map(([, v]) => v.cost || tokenSum(v)), 1)
  projects.forEach(([name, v], i) => {
    const y0 = 985 + i * 76
    const label = input.hideProjects ? `项目 ${String.fromCharCode(65 + i)}` : name
    const ratio = (v.cost || tokenSum(v)) / maxCost
    roundRect(ctx, 80, y0, W - 160, 58, 14)
    ctx.fillStyle = 'rgba(255,255,255,0.04)'
    ctx.fill()
    roundRect(ctx, 80, y0, Math.max(58, (W - 160) * ratio), 58, 14)
    ctx.fillStyle = i === 0 ? 'rgba(45,212,191,0.35)' : 'rgba(45,212,191,0.18)'
    ctx.fill()
    ctx.fillStyle = '#e2e8f0'
    ctx.font = `600 28px ${FONT}`
    ctx.fillText(fit(ctx, label, 600), 104, y0 + 39)
    ctx.textAlign = 'right'
    ctx.fillText(v.cost ? money(v.cost, input.money) : `${tokens(tokenSum(v))} tokens`, W - 104, y0 + 39)
    ctx.textAlign = 'left'
  })
  if (!projects.length) {
    ctx.fillStyle = '#64748b'
    ctx.font = `500 28px ${FONT}`
    ctx.fillText('今天还没有用量,去写点代码吧', 80, 1030)
  }

  // 模型
  const models = ranked(s.byModel).slice(0, 3).map(([name]) => modelLabel(name) || name)
  ctx.fillStyle = '#8b98ad'
  ctx.font = `500 26px ${FONT}`
  ctx.fillText(models.length ? `主力模型:${models.join(' · ')}` : '', 80, 1310)

  // 落款
  ctx.fillStyle = '#475569'
  ctx.font = `500 24px ${FONT}`
  ctx.fillText('VibeHelm 指挥台 · 数据全部在本机统计', 80, 1380)
}
