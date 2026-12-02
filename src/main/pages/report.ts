// 战报页:预览当天的分享卡片,一键存到「下载」文件夹

import { drawCard } from '../../lib/card'
import { errorText, ipc } from '../../lib/ipc'
import { toast } from '../../lib/ui'
import { dayKey, lastDays, streak, summarize } from '../../lib/usage'
import { moneyOpts, prices, refreshUsage, store } from '../store'
import type { Page } from './page'

let day = dayKey(Date.now())
let hideProjects = false
let lastSaved = ''

function draw(root: HTMLElement) {
  const canvas = root.querySelector<HTMLCanvasElement>('#card')
  if (!canvas || !store.usage) return
  // 卡片上的数字、项目、模型都只算这一天;连续天数要看全部历史
  const daySummary = summarize(store.usage, prices(), (_, d) => d === day)
  const all = summarize(store.usage, prices())
  const sessions = daySummary.bySession.size
  drawCard(canvas, { day, summary: daySummary, sessions, streak: streak(all.byDay, new Date(`${day}T12:00:00`).getTime()), hideProjects, money: moneyOpts() })
}

export const reportPage: Page = {
  id: 'report',
  title: '战报',
  icon: 'M7 3h10l4 4v14H3V3h4zM8 13h8M8 17h5M8 9h3',
  render(root) {
    const days = lastDays(7).reverse()
    root.innerHTML = `
      <div class="row between page-head"><h2>今日战报</h2></div>
      <div class="report">
        <div class="report-preview"><canvas id="card" width="1080" height="1440" aria-label="战报卡片预览"></canvas></div>
        <aside class="report-side card">
          <label class="field stack"><span>日期</span>
            <select data-day>${days.map((d, i) => `<option value="${d}" ${d === day ? 'selected' : ''}>${i === 0 ? '今天' : i === 1 ? '昨天' : d}</option>`).join('')}</select>
          </label>
          <label class="field"><span>隐藏项目名</span><input type="checkbox" class="switch" data-hide-projects ${hideProjects ? 'checked' : ''} /></label>
          <p class="small muted">发到群里、朋友圈之前,可以把项目名换成「项目 A / B / C」。</p>
          <button class="btn primary" data-save>保存图片</button>
          ${lastSaved ? `<button class="btn ghost small" data-reveal-saved>在文件夹中显示</button>` : ''}
          <p class="small faint">图片存到「下载」文件夹。所有数据都在本机统计,不上传任何地方。</p>
        </aside>
      </div>`
    if (!store.usage || store.usageDays < 7) {
      void refreshUsage(30)
      return
    }
    draw(root)
  },
  update(root, topic) {
    if (topic === 'usage' || topic === 'settings') draw(root)
  },
  change(el, root) {
    if (el.matches('[data-day]')) day = el.value
    if (el.matches('[data-hide-projects]')) hideProjects = (el as HTMLInputElement).checked
    draw(root)
  },
  async click(el, root) {
    if (el.hasAttribute('data-save')) {
      const canvas = root.querySelector<HTMLCanvasElement>('#card')
      if (!canvas) return
      try {
        lastSaved = await ipc.saveImage(`VibeHelm 战报 ${day}`, canvas.toDataURL('image/png'))
        toast(`已保存:${lastSaved}`)
        this.render(root)
      } catch (e) {
        toast(errorText(e), 'error')
      }
    }
    if (el.hasAttribute('data-reveal-saved') && lastSaved) await ipc.reveal(lastSaved).catch((e) => toast(errorText(e), 'error'))
  },
}
