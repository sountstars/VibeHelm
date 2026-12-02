// 关于页:版本、开源信息、打赏

import { esc } from '../../lib/format'
import { store } from '../store'
import type { Page } from './page'

export const aboutPage: Page = {
  id: 'about',
  title: '关于',
  icon: 'M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zM12 11v6M12 7h.01',
  render(root) {
    root.innerHTML = `
      <div class="about">
        <img src="/logo.png" width="88" height="88" alt="" />
        <h2>指挥台 <span class="grad">VibeHelm</span></h2>
        <p class="muted">版本 ${esc(store.version)} · MIT 开源 · 数据全部留在本机</p>
        <p>一个菜单栏就盯住所有 Claude Code / Codex 会话:谁在干活、谁在等你确认、花了多少钱。</p>
      </div>
      <section class="card donate">
        <img src="/donate-alipay.png" width="150" alt="支付宝收款码" />
        <div>
          <h3>请作者喝杯咖啡 ☕</h3>
          <p class="muted small">指挥台免费、开源,没有付费版,也没有「打赏解锁」的功能。如果它帮你少切了几次终端、少等了几分钟,愿意的话可以用支付宝扫码随意打赏,多少都是心意。</p>
          <p class="muted small">不方便也完全没关系:去 GitHub 点个 ⭐、提个 Issue、或者推荐给同样天天和 AI 结对写代码的朋友,一样很开心。</p>
        </div>
      </section>
      <section class="card">
        <h3>致谢</h3>
        <p class="small muted">界面框架 Tauri;钩子协议来自 Claude Code 和 Codex 的官方文档。价格数据来自 Anthropic 官方定价页,仅供估算。</p>
      </section>`
  },
}
