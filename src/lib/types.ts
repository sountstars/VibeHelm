// 和 Rust 端对应的数据类型

export type Source = 'claude' | 'codex' | 'gemini' | 'qwen' | 'codebuddy' | 'factory'

export const SOURCE_NAMES: Record<Source, string> = { claude: 'Claude Code', codex: 'Codex', gemini: 'Gemini CLI', qwen: 'Qwen Code', codebuddy: 'CodeBuddy', factory: 'Factory' }

export interface Terminal {
  program: string
  bundle: string
  iterm: string
  tmux: string
}
export type Phase = 'idle' | 'working' | 'waiting' | 'ended'

export interface Session {
  key: string
  source: Source
  id: string
  cwd: string
  project: string
  transcript: string | null
  model: string | null
  title: string | null
  phase: Phase
  tool: string | null
  detail: string | null
  prompt: string | null
  reply: string | null
  error: string | null
  startedAt: number
  updatedAt: number
  turnStartedAt: number | null
  tools: number
  turns: number
  terminal: Terminal | null
}

export interface Pending {
  id: number
  sessionKey: string
  source: Source
  project: string
  tool: string
  summary: string
  input: string
  /** 「总是允许」会加的规则;null 表示助手没给建议,不显示这个按钮 */
  always: string | null
  createdAt: number
  deadline: number
}

export interface Snapshot {
  version: number
  sessions: Session[]
  pending: Pending[]
}

export type Notice =
  | { kind: 'waiting'; sessionKey: string; project: string; source: Source; tool: string; summary: string }
  | { kind: 'done'; sessionKey: string; project: string; source: Source; millis: number; reply: string | null }
  | { kind: 'failed'; sessionKey: string; project: string; source: Source; error: string }

export interface Price {
  /** 模型名里包含这段文字就用这条价格(不区分大小写),越长的越优先 */
  match: string
  /** 美元 / 百万 token */
  input: number
  output: number
  /** 缓存读取;不填按输入价的 10% */
  cacheRead?: number
  /** 5 分钟缓存写入;不填按输入价的 1.25 倍 */
  cacheWrite5m?: number
  /** 1 小时缓存写入;不填按输入价的 2 倍 */
  cacheWrite1h?: number
  /** 上下文窗口(token) */
  context?: number
}

export type Theme = 'auto' | 'light' | 'dark'

export interface Settings {
  approvals: boolean
  approvalTimeoutSecs: number
  notifyWaiting: boolean
  notifyDone: boolean
  notifyDoneMinSecs: number
  notifyFailed: boolean
  hideDetails: boolean
  push: PushChannel[]
  pushWaiting: boolean
  pushDone: boolean
  pushFailed: boolean
  hotkeys: boolean
  checkUpdates: boolean
  phoneEnabled: boolean
  phonePort: number
  phoneToken: string
  // 下面是界面自己的设置,Rust 原样保存
  theme?: Theme
  /** 用户改过的价格表;没有就用内置的 */
  prices?: Price[]
  /** 每日预算(美元),0 = 不设 */
  dailyBudget?: number
  /** 汇率:显示人民币时用 */
  cnyRate?: number
  currency?: 'usd' | 'cny'
  /** 上次自动检查更新的时间 */
  lastUpdateCheck?: number
}

export type PushKind = 'bark' | 'wecom' | 'feishu' | 'dingtalk' | 'telegram' | 'ntfy' | 'webhook'

export interface PushChannel {
  kind: PushKind
  target: string
  extra: string
  enabled: boolean
}

export interface AgentStatus {
  source: Source
  name: string
  installed: boolean
  path: string
  present: boolean
  approval: boolean
  stale: boolean
}

export interface LimitWindow {
  usedPercent: number
  windowMinutes: number
  resetsAt: number
}

export interface Limits {
  primary: LimitWindow | null
  secondary: LimitWindow | null
  plan: string
  at: number
}

export interface UpdateInfo {
  current: string
  latest: string
  newer: boolean
  url: string
  notes: string
}

export interface HookStatus {
  listening: boolean
  port: number
  agents: AgentStatus[]
  exeTemporary: boolean
}

export interface SessionInfo {
  source: Source | null
  session: string
  project: string
  cwd: string
  firstMs: number
  lastMs: number
  model: string
  context: number
  window: number
}

export interface UsageReport {
  models: string[]
  projects: string[]
  sessions: string[]
  /** [桶, 来源, 模型, 项目, 会话, input, output, 缓存写5分钟, 缓存写1小时, 缓存读, 推理, 工具调用, 请求数] */
  rows: number[][]
  sessionInfo: SessionInfo[]
  codexLimits: Limits | null
  files: number
  millis: number
}

export interface PhoneInfo {
  enabled: boolean
  running: boolean
  url: string | null
  qr: string | null
  error: string | null
}
