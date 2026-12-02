<p align="center"><img src="docs/images/icon.png" width="120" alt="指挥台" /></p>

<h1 align="center">指挥台 VibeHelm</h1>

<p align="center"><b>一个菜单栏,盯住你所有的 AI 编程助手。</b><br />Claude Code、Codex、Gemini CLI、Qwen Code、CodeBuddy、Factory —— 谁在干活、谁在等你点「允许」、今天花了多少钱,一眼看清,一键处理,手机上也能批。</p>

<p align="center">简体中文 | <a href="README.en.md">English</a></p>

<p align="center"><img src="docs/images/demo.gif" width="300" alt="演示:在菜单栏面板里批准 Claude 的命令" />&nbsp;&nbsp;<img src="docs/images/sessions-dark.png" width="560" alt="会话总览" /></p>

## 为什么需要它

同时开三四个 AI 编程助手已经很常见了,可它们都藏在各自的终端标签页里:

- Claude 卡在「要不要执行这条命令」等了你十分钟,你却在另一个窗口干等它;
- 不知道哪个会话已经干完了、哪个还在跑、哪个出错了;
- 月底一看账单才知道,原来这么多钱花在了那个小项目上。

指挥台把它们收进菜单栏的一个小面板里。

## 功能

### 🤖 支持 6 种 AI 编程助手

| 助手 | 实时状态 | 一键审批 | 用量统计 |
|---|---|---|---|
| Claude Code | ✅ | ✅ | ✅ |
| Codex | ✅ | ✅ | ✅(含订阅额度) |
| Qwen Code | ✅ | ✅ | — |
| CodeBuddy | ✅ | ✅ | — |
| Factory Droid | ✅ | ✅ | — |
| Gemini CLI | ✅ | —(它的钩子不支持挂起等待) | — |

### 🛰️ 实时会话总览
- 菜单栏图标随状态变化:空闲 / 有会话在干活 / **有请求等你确认**(还会直接显示数量)
- 每个会话一张卡片:项目、模型、正在用的工具和命令、本轮计时、工具调用次数
- **上下文占用条**:快满了提前知道,该 `/compact` 了
- 每个会话花了多少 token、多少钱;一键复制恢复命令(`claude --resume …`)、一键打开项目目录
- **一键跳回终端**:iTerm2 精确切到对应标签页、tmux 切到对应窗格;VS Code / Cursor 聚焦到对应项目窗口;Terminal、Warp、Ghostty 等切到对应应用

### ✅ 一键审批
- Claude Code / Codex 要执行命令、改文件时,面板里直接点 **允许 / 拒绝**,不用切回终端
- **总是允许**:沿用 Claude 自己给的规则建议(比如 `Bash(npm test:*)`),同类命令以后不再问
- 不想在这儿处理就点「回终端」,或者等超时(默认 5 分钟)自动交回终端照常确认
- 多个请求排队时可以「全部允许」
- **全局快捷键**:`⌥⌘A` 允许、`⌥⌘D` 拒绝最早的一条审批,`⌥⌘V` 打开指挥台(Windows 是 `Ctrl+Alt+…`),不用动鼠标

### 📱 手机审批 + 手机推送
- **手机审批(不用装 App)**:开启后扫码,手机浏览器里就能看会话、点允许 / 拒绝;新请求到了手机会震动。只在局域网里工作,带随机口令,可随时换口令让旧二维码失效
- **手机推送**:支持 **Bark、企业微信、飞书、钉钉、Telegram、ntfy、自定义 webhook**。锁屏也能收到「Claude 等你确认」,推送里附带审批链接,点开就能批;每个渠道都能一键发测试

<p align="center"><img src="docs/images/panel.png" width="560" alt="菜单栏面板" /></p>

### 💰 用量与花费
- 直接读取 Claude Code / Codex 写在本机的会话记录,**不需要 API Key、不联网**
- 今天 / 7 天 / 30 天 / 90 天的花费柱状图,按模型、项目、助手拆分,缓存命中率一目了然
- 区分 5 分钟和 1 小时缓存写入的不同价格,和 Anthropic 官方计价一致
- 价格表可以自己改,Codex 用的 OpenAI 模型价格也可以自己补上;支持人民币显示和每日预算提醒
- **额度**:Codex 订阅的 5 小时 / 每周额度用了多少、什么时候重置;Claude 近 5 小时、近 7 天的用量对照着看

### 🖼️ 每日战报
- 一键生成当天的分享卡片:花费、token、请求、工具调用、活跃时间轴、项目排行、连续使用天数
- 可以隐藏项目名再分享

### 🔔 通知
- 有请求等你确认、一轮任务干完、出错(限流、网络错误)时弹系统通知
- 「只通知跑了 N 秒以上的任务」:简单问答不打扰
- 隐私模式:通知、面板、手机上都不显示具体命令和提示词,适合投屏
- 有新版本时侧栏提示(每天最多检查一次,可关)

| 用量与额度 | 战报 | 接入 | 推送与快捷键 |
|---|---|---|---|
| <img src="docs/images/usage.png" alt="用量" /> | <img src="docs/images/card.png" alt="战报" /> | <img src="docs/images/connect.png" alt="接入" /> | <img src="docs/images/settings.png" alt="设置" /> |

## 下载安装

到 [Releases](../../releases) 下载:

| 系统 | 文件 |
|---|---|
| macOS 13 及以上(Apple 芯片和 Intel 通用) | `VibeHelm_*_universal.dmg` |
| Windows 10 / 11 | `VibeHelm_*_x64-setup.exe` |
| Windows on ARM | `VibeHelm_*_arm64-setup.exe` |

**macOS 首次打开**:安装包没有苹果签名,第一次打开会提示「无法验证开发者」。请先把应用拖进「应用程序」,然后**右键 → 打开**,再点一次「打开」;或者在终端运行 `xattr -dr com.apple.quarantine /Applications/VibeHelm.app`。

**Windows 首次打开**:如果出现「Windows 已保护你的电脑」,点「更多信息 → 仍要运行」。

## 三步用起来

1. 打开指挥台 →「接入」→ 给你在用的助手点 **一键接入**(Claude Code、Codex、Gemini CLI、Qwen Code、CodeBuddy、Factory)
2. 新开一个 Claude Code 会话(已经开着的重启一下)
3. 点菜单栏的舵轮图标,开始指挥 🎉

> Codex 用户:接入后在 Codex 里输入 `/hooks`,把指挥台的钩子标记为信任才会生效(Codex 的安全机制,只需一次)。

## 它是怎么工作的

- **会话状态和审批**:通过各家助手官方的钩子(hooks)机制,比如 [Claude Code hooks](https://code.claude.com/docs/en/hooks)。接入时在配置文件里加几条带 `X-VibeHelm` 标记的钩子,事件只发到本机 `127.0.0.1:47960`。
  - 你原有的钩子和配置一个字不动;修改前自动备份为 `.vibehelm-backup`;配置文件格式有问题时不做任何修改
  - 「移除」只删带标记的条目,删完和原来一模一样
  - 指挥台没开时钩子立刻静默跳过,不会拖慢助手、也不会报错
  - 设了 `http_proxy` 也没关系,发往本机的请求不走代理
- **审批**:利用 `PermissionRequest` 钩子 —— 指挥台收到请求后挂起等你点,点完把 `allow` / `deny` 交还给助手;超时或点「回终端」就什么都不返回,助手照常在终端里问你
- **用量**:增量读取 `~/.claude/projects/**/*.jsonl` 和 `~/.codex/sessions/**/*.jsonl`,只读新追加的部分;同一条回复拆成多行的按消息 ID 去重
- **隐私**:所有数据都在本机,不联网、不上报、不需要账号

## 和同类工具比

| | 指挥台 | 终端里的用量统计工具 | 只支持 macOS 的刘海 / 菜单栏应用 | 微信 / Telegram 机器人类 |
|---|---|---|---|---|
| macOS + Windows 图形界面 | ✅ | ➖(命令行) | ❌ | ➖(命令行) |
| 实时会话状态 | ✅ | ➖ | ✅ | ✅ |
| 一键审批 + 总是允许 | ✅ | ❌ | ✅ | ✅ |
| 全局快捷键审批 | ✅ | ❌ | ➖ | ❌ |
| 手机审批(不装 App) | ✅ | ❌ | ➖ | ✅ |
| 手机推送(Bark / 企业微信 / 飞书 / 钉钉 / Telegram / ntfy) | ✅ | ❌ | ❌ | ➖(一两种) |
| 一键跳回终端 | ✅ | ➖ | ✅ | ❌ |
| 6 种助手(含 Qwen Code、CodeBuddy) | ✅ | ➖ | ➖ | ➖ |
| 花费统计(区分缓存档位)+ 额度 | ✅ | ✅ | ➖ | ❌ |
| 每日战报分享卡 | ✅ | ❌ | ❌ | ❌ |
| 中文界面 | ✅ | ➖ | ➖ | ➖ |

## 从源码构建

需要 Node.js 22+、Rust 1.87+。

```bash
npm install
npm run tauri dev       # 开发运行
npm run tauri build     # 打包
```

macOS 通用包:`npm run tauri build -- --target universal-apple-darwin`。

## 项目结构

```
src-tauri/src/
  hub.rs        会话状态中心:事件 → 每个会话在干什么,管理待审批
  server.rs     本机钩子服务(127.0.0.1:47960),审批请求挂起等决定
  installer.rs  一键接入 / 移除(Claude Code settings.json、Codex hooks.json)
  bridge.rs     钩子桥:vibehelm --hook codex
  push.rs       手机推送(Bark / 企业微信 / 飞书 / 钉钉 / Telegram / ntfy / webhook)
  jump.rs       跳回终端
  update.rs     检查更新
  usage.rs      增量读取会话记录,汇总 token
  phone.rs      手机审批的局域网网页
  tray.rs       菜单栏图标和面板
src/
  panel/        菜单栏面板
  main/         主窗口:会话、用量、战报、手机审批、接入、设置
  lib/          价格表、用量汇总、战报卡片
```

## 路线图

- [x] 一键跳回终端(iTerm2 / tmux / VS Code / Cursor 等)
- [x] 更多助手:Gemini CLI、Qwen Code、CodeBuddy、Factory
- [x] 手机推送、全局快捷键、「总是允许」、额度、检查更新
- [ ] Cursor、OpenCode、Kimi CLI
- [ ] Windows Terminal 精确跳到标签页
- [ ] Homebrew / winget 一行安装
- [ ] 应用签名与公证(打开时不再提示「无法验证开发者」)

欢迎提 Issue 和 PR。

## 请作者喝杯咖啡

指挥台免费、开源,以后也一直是,没有付费版,也没有「打赏解锁」的功能。

如果它帮你少切了几次终端、少等了几分钟,愿意的话可以用支付宝扫码请作者喝杯咖啡 ☕,多少都是心意。不方便也完全没关系:点个 ⭐ Star、提个 Issue、或者推荐给同样天天和 AI 结对写代码的朋友,一样很开心。

<img src="docs/images/donate-alipay.png" width="260" alt="支付宝收款码" />

## 许可证

[MIT](LICENSE)。Claude、Claude Code 是 Anthropic 的商标,Codex 是 OpenAI 的商标,Gemini 是 Google 的商标,Qwen 是阿里巴巴的商标,CodeBuddy 是腾讯的商标;本项目是独立的第三方工具,与它们没有关联。
