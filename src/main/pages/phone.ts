// 手机审批页:开关、二维码、口令

import { esc } from '../../lib/format'
import { errorText, ipc } from '../../lib/ipc'
import type { PhoneInfo } from '../../lib/types'
import { toast } from '../../lib/ui'
import { saveSettings, store } from '../store'
import type { Page } from './page'

let info: PhoneInfo | null = null

async function load(root: HTMLElement, page: Page) {
  try {
    info = await ipc.phoneInfo()
  } catch (e) {
    toast(errorText(e), 'error')
  }
  page.render(root)
}

export const phonePage: Page = {
  id: 'phone',
  title: '手机审批',
  icon: 'M8 2h8a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2zM11 18h2',
  render(root) {
    if (!info) {
      root.innerHTML = '<div class="empty">加载中…</div>'
      void load(root, this)
      return
    }
    const s = store.settings
    const on = s?.phoneEnabled ?? false
    root.innerHTML = `
      <div class="row between page-head"><h2>手机审批</h2></div>
      <section class="card form">
        <label class="field"><span><b>开启手机审批</b><br /><em class="small muted">在局域网开一个小网页,手机扫码就能看会话、点允许 / 拒绝,不用装 App</em></span>
          <input type="checkbox" class="switch" data-phone-toggle ${on ? 'checked' : ''} /></label>
      </section>
      ${
        on
          ? `<section class="card phone">
              ${info.error ? `<div class="banner bad">${esc(info.error)}</div>` : ''}
              <div class="phone-grid">
                <div class="qr">${info.qr ?? '<div class="empty small">二维码生成中</div>'}</div>
                <div class="steps">
                  <h3>三步用起来</h3>
                  <ol>
                    <li>手机连上和这台电脑<b>同一个 Wi-Fi</b></li>
                    <li>用相机扫左边的二维码,在浏览器里打开</li>
                    <li>有请求等你确认时,手机网页会震动提醒,点「允许」或「拒绝」即可</li>
                  </ol>
                  <p class="small muted">建议在手机浏览器里「添加到主屏幕」,下次一点就开。</p>
                  ${info.url ? `<div class="url mono small selectable">${esc(info.url)}</div>` : ''}
                  <div class="row wrap">
                    ${info.url ? '<button class="btn small" data-copy-url>复制网址</button>' : ''}
                    <button class="btn small" data-reset-token>换一个口令</button>
                    <button class="btn ghost small" data-refresh>刷新</button>
                  </div>
                </div>
              </div>
            </section>
            <section class="card form">
              <label class="field"><span>端口</span><input type="number" min="1024" max="65535" value="${s?.phonePort ?? 47961}" data-phone-port /></label>
            </section>
            <p class="small muted">安全说明:网址里 # 后面那串是随机口令,只有扫过码的设备能看、能点;「换一个口令」后旧的二维码立刻失效。只在你信任的网络(家里、公司)里开启;不用时随手关掉。</p>`
          : `<p class="muted">开启后,出门倒杯水、开个会,手机上也能放行 Claude 的「要不要执行这条命令」。</p>`
      }`
  },
  update(root, topic) {
    if (topic === 'settings') void load(root, this)
  },
  async change(el, root) {
    try {
      if (el.matches('[data-phone-toggle]')) await saveSettings({ phoneEnabled: (el as HTMLInputElement).checked })
      if (el.matches('[data-phone-port]')) {
        const port = Number(el.value)
        if (!Number.isInteger(port) || port < 1024 || port > 65535) return toast('端口要在 1024 到 65535 之间', 'error')
        await saveSettings({ phonePort: port })
      }
    } catch (e) {
      toast(errorText(e), 'error')
    }
    await load(root, this)
  },
  async click(el, root) {
    if (el.hasAttribute('data-copy-url') && info?.url) {
      await navigator.clipboard.writeText(info.url)
      toast('网址已复制,可以发到手机上打开')
    }
    if (el.hasAttribute('data-reset-token')) {
      await ipc.phoneResetToken().catch((e) => toast(errorText(e), 'error'))
      toast('已换新口令,旧二维码失效了')
      await load(root, this)
    }
    if (el.hasAttribute('data-refresh')) await load(root, this)
  },
  leave() {
    info = null
  },
}
