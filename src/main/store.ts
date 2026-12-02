// 主窗口的数据:会话快照、设置、接入状态、用量报告。变化时通知当前页面重画

import { listen } from '@tauri-apps/api/event'
import { applyTheme, ipc } from '../lib/ipc'
import { mergePrices } from '../lib/pricing'
import type { HookStatus, Notice, Price, Settings, Snapshot, UpdateInfo, UsageReport } from '../lib/types'

export const store = {
  snap: { version: 0, sessions: [], pending: [] } as Snapshot,
  settings: null as Settings | null,
  hooks: null as HookStatus | null,
  usage: null as UsageReport | null,
  /** 用量报告覆盖的天数 */
  usageDays: 0,
  usageAt: 0,
  usageLoading: false,
  usageError: '',
  listenError: null as string | null,
  version: '',
  update: null as UpdateInfo | null,
}

type Topic = 'hub' | 'settings' | 'hooks' | 'usage' | 'update'
const subs = new Set<(t: Topic) => void>()

export function onChange(fn: (t: Topic) => void) {
  subs.add(fn)
  return () => subs.delete(fn)
}

function emit(t: Topic) {
  for (const fn of subs) fn(t)
}

export const prices = (): Price[] => mergePrices(store.settings?.prices)

export const moneyOpts = () => ({ currency: store.settings?.currency, rate: store.settings?.cnyRate })

export const hide = () => store.settings?.hideDetails ?? false

export async function refreshHooks() {
  store.hooks = await ipc.hookStatus()
  emit('hooks')
}

export async function saveSettings(patch: Partial<Settings>) {
  store.settings = await ipc.saveSettings(patch)
  applyTheme(store.settings.theme)
  emit('settings')
}

/** 读用量:至少覆盖 days 天;一分钟内不重复扫描,除非 force */
export async function refreshUsage(days: number, force = false) {
  const need = Math.max(days, store.usageDays)
  if (!force && store.usage && need <= store.usageDays && Date.now() - store.usageAt < 60_000) return
  if (store.usageLoading) return
  store.usageLoading = true
  emit('usage')
  try {
    store.usage = await ipc.usage(need)
    store.usageDays = need
    store.usageAt = Date.now()
    store.usageError = ''
  } catch (e) {
    store.usageError = e instanceof Error ? e.message : String(e)
  } finally {
    store.usageLoading = false
    emit('usage')
  }
}

export async function init(onNotice: (n: Notice) => void, onNavigate: (page: string) => void) {
  const [snap, settings, info] = await Promise.all([ipc.snapshot(), ipc.settings(), ipc.appInfo()])
  store.snap = snap
  store.settings = settings
  store.listenError = info.listenError
  store.version = info.version
  applyTheme(settings.theme)
  await refreshHooks().catch(() => undefined)
  await listen<Snapshot>('hub', (e) => {
    store.snap = e.payload
    emit('hub')
  })
  await listen<Settings>('settings', (e) => {
    store.settings = e.payload
    applyTheme(e.payload.theme)
    emit('settings')
  })
  await listen<Notice>('notice', (e) => {
    onNotice(e.payload)
    // 一轮干完,用量变了
    if (e.payload.kind === 'done') void refreshUsage(store.usageDays || 30, true)
  })
  await listen<string>('navigate', (e) => onNavigate(e.payload))
}

/** 检查更新:force 为手动检查;自动检查每天最多一次 */
export async function checkUpdate(force = false) {
  const s = store.settings
  if (!force && (!s?.checkUpdates || Date.now() - (s.lastUpdateCheck ?? 0) < 86_400_000)) return
  try {
    store.update = await ipc.checkUpdate()
    emit('update')
  } finally {
    if (!force) await saveSettings({ lastUpdateCheck: Date.now() }).catch(() => undefined)
  }
}
