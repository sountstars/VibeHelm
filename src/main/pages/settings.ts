// 设置页:审批、通知、隐私、外观、开机启动、价格表

import { disable, enable, isEnabled } from '@tauri-apps/plugin-autostart'
import { esc } from '../../lib/format'
import { errorText } from '../../lib/ipc'
import { DEFAULT_PRICES, mergePrices } from '../../lib/pricing'
import type { Price, Settings } from '../../lib/types'
import { toast } from '../../lib/ui'
import { saveSettings, store } from '../store'
import type { Page } from './page'

let autostart: boolean | null = null

const sw = (key: keyof Settings, on: boolean | undefined) => `<input type="checkbox" class="switch" data-key="${key}" ${on ? 'checked' : ''} />`

function priceRows(list: Price[]): string {
  const cell = (i: number, k: keyof Price, v: unknown, w = '') => `<input ${w} data-price="${i}" data-field="${k}" value="${esc(v ?? '')}" ${k === 'match' ? 'spellcheck="false"' : 'type="number" min="0" step="0.01"'} />`
  return list
    .map(
      (p, i) => `<div class="tr price">
        ${cell(i, 'match', p.match)}${cell(i, 'input', p.input)}${cell(i, 'output', p.output)}${cell(i, 'cacheRead', p.cacheRead ?? '', 'placeholder="输入×10%"')}
        <button class="btn ghost small" data-del-price="${i}" title="删除这一行">✕</button>
      </div>`,
    )
    .join('')
}

/** 当前生效的价格表(用户改过就用用户的,否则用内置的) */
const currentPrices = (): Price[] => (store.settings?.prices?.length ? store.settings.prices.map((p) => ({ ...p })) : mergePrices(undefined).map((p) => ({ ...p })))

export const settingsPage: Page = {
  id: 'settings',
  title: '设置',
  icon: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zm8.5 4a8.5 8.5 0 0 0-.1-1.3l2-1.6-2-3.4-2.4 1a8.6 8.6 0 0 0-2.2-1.3L15.4 3h-4l-.4 2.4a8.6 8.6 0 0 0-2.2 1.3l-2.4-1-2 3.4 2 1.6a8.5 8.5 0 0 0 0 2.6l-2 1.6 2 3.4 2.4-1a8.6 8.6 0 0 0 2.2 1.3l.4 2.4h4l.4-2.4a8.6 8.6 0 0 0 2.2-1.3l2.4 1 2-3.4-2-1.6c.1-.4.1-.9.1-1.3z',
  render(root) {
    const s = store.settings
    if (!s) {
      root.innerHTML = '<div class="empty">加载中…</div>'
      return
    }
    if (autostart === null) void isEnabled().then((v) => ((autostart = v), this.render(root))).catch(() => (autostart = false))
    const opt = (v: string, label: string, cur: string | undefined) => `<option value="${v}" ${cur === v ? 'selected' : ''}>${label}</option>`
    root.innerHTML = `
      <div class="row between page-head"><h2>设置</h2></div>
      <section class="card form">
        <h3>审批</h3>
        <label class="field"><span>在指挥台里确认权限<br /><em class="small muted">关掉后只提醒,确认还是在终端里做</em></span>${sw('approvals', s.approvals)}</label>
        <label class="field"><span>等你多久<br /><em class="small muted">超时自动交回终端,由助手照常弹确认</em></span>
          <select data-key="approvalTimeoutSecs" data-num>${[60, 120, 300, 600, 840].map((v) => opt(String(v), v < 120 ? `${v} 秒` : `${v / 60} 分钟`, String(s.approvalTimeoutSecs))).join('')}</select></label>
      </section>
      <section class="card form">
        <h3>通知</h3>
        <label class="field"><span>有请求等你确认</span>${sw('notifyWaiting', s.notifyWaiting)}</label>
        <label class="field"><span>一轮任务干完</span>${sw('notifyDone', s.notifyDone)}</label>
        <label class="field"><span>只通知跑了这么久以上的任务<br /><em class="small muted">简单问答秒回,就不打扰你了</em></span>
          <select data-key="notifyDoneMinSecs" data-num>${[0, 10, 20, 60, 180].map((v) => opt(String(v), v ? `${v} 秒` : '每次都通知', String(s.notifyDoneMinSecs))).join('')}</select></label>
        <label class="field"><span>出错了(限流、网络错误)</span>${sw('notifyFailed', s.notifyFailed)}</label>
      </section>
      <section class="card form">
        <h3>隐私</h3>
        <label class="field"><span>隐藏具体内容<br /><em class="small muted">通知、面板和手机网页里不显示命令、文件路径和提示词,适合投屏或开会时</em></span>${sw('hideDetails', s.hideDetails)}</label>
      </section>
      <section class="card form">
        <h3>外观与显示</h3>
        <label class="field"><span>主题</span><select data-key="theme">${opt('auto', '跟随系统', s.theme ?? 'auto')}${opt('light', '浅色', s.theme)}${opt('dark', '深色', s.theme)}</select></label>
        <label class="field"><span>金额显示</span><select data-key="currency">${opt('usd', '美元 $', s.currency ?? 'usd')}${opt('cny', '人民币 ¥', s.currency)}</select></label>
        ${s.currency === 'cny' ? `<label class="field"><span>汇率(1 美元 =)</span><input type="number" min="1" max="20" step="0.01" data-key="cnyRate" data-num value="${s.cnyRate ?? 7.2}" /></label>` : ''}
        <label class="field"><span>每日预算(美元)<br /><em class="small muted">超出后面板上会标红提醒;0 表示不设</em></span><input type="number" min="0" step="1" data-key="dailyBudget" data-num value="${s.dailyBudget ?? 0}" /></label>
        <label class="field"><span>开机自动启动<br /><em class="small muted">启动后只待在菜单栏,不弹窗口</em></span><input type="checkbox" class="switch" data-autostart ${autostart ? 'checked' : ''} /></label>
      </section>
      <section class="card form">
        <div class="row between"><h3>价格表(美元 / 百万 token)</h3><div class="row"><button class="btn small" data-add-price>添加一行</button><button class="btn ghost small" data-reset-prices>恢复默认</button></div></div>
        <p class="small muted">模型名里包含「匹配」这段文字就用这一行的价格,越长越优先。内置的是 Anthropic 官方 API 价格;Codex 用的 OpenAI 模型价格请自己补上(比如匹配填 gpt-5)。缓存写入按输入价的 1.25 倍(5 分钟)/ 2 倍(1 小时)估算。</p>
        <div class="table prices">
          <div class="tr th price"><span>匹配</span><span>输入</span><span>输出</span><span>缓存读取</span><span></span></div>
          ${priceRows(currentPrices())}
        </div>
      </section>`
  },
  update(root, topic) {
    if (topic === 'settings' && !root.contains(document.activeElement)) this.render(root)
  },
  async change(el, root) {
    try {
      if (el.matches('[data-autostart]')) {
        const on = (el as HTMLInputElement).checked
        await (on ? enable() : disable())
        autostart = on
        toast(on ? '已设为开机启动' : '已取消开机启动')
        return
      }
      if (el.dataset.price !== undefined) {
        const list = currentPrices()
        const row = list[Number(el.dataset.price)]
        const field = el.dataset.field as keyof Price
        if (!row) return
        if (field === 'match') row.match = el.value.trim()
        else if (el.value === '' && field === 'cacheRead') delete row.cacheRead
        else {
          const v = Number(el.value)
          if (!Number.isFinite(v) || v < 0) return toast('价格要是不小于 0 的数字', 'error')
          ;(row as unknown as Record<string, number>)[field] = v
        }
        await saveSettings({ prices: list.filter((p) => p.match) })
        return
      }
      const key = el.dataset.key as keyof Settings | undefined
      if (!key) return
      let value: unknown = el instanceof HTMLInputElement && el.type === 'checkbox' ? el.checked : el.value
      if (el.hasAttribute('data-num')) {
        value = Number(el.value)
        if (!Number.isFinite(value as number) || (value as number) < 0) return toast('请输入有效的数字', 'error')
      }
      await saveSettings({ [key]: value } as Partial<Settings>)
      if (key === 'currency') this.render(root)
    } catch (e) {
      toast(errorText(e), 'error')
    }
  },
  async click(el, root) {
    try {
      if (el.hasAttribute('data-add-price')) {
        await saveSettings({ prices: [...currentPrices(), { match: 'gpt-5', input: 0, output: 0 }] })
        this.render(root)
      } else if (el.dataset.delPrice !== undefined) {
        const list = currentPrices()
        list.splice(Number(el.dataset.delPrice), 1)
        await saveSettings({ prices: list })
        this.render(root)
      } else if (el.hasAttribute('data-reset-prices')) {
        await saveSettings({ prices: [] })
        this.render(root)
        toast(`已恢复 ${DEFAULT_PRICES.length} 个内置价格`)
      }
    } catch (e) {
      toast(errorText(e), 'error')
    }
  },
}
