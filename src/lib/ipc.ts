// 调 Rust 命令的薄封装,统一类型

import { invoke } from '@tauri-apps/api/core'
import type { HookStatus, PhoneInfo, Settings, Snapshot, UsageReport } from './types'

export const ipc = {
  snapshot: () => invoke<Snapshot>('snapshot'),
  decide: (id: number, decision: 'allow' | 'deny' | 'pass') => invoke<boolean>('decide', { id, decision }),
  decideAll: (decision: 'allow' | 'deny' | 'pass') => invoke<number>('decide_all', { decision }),
  clearSessions: () => invoke<void>('clear_sessions'),
  settings: () => invoke<Settings>('settings_get'),
  saveSettings: (patch: Partial<Settings>) => invoke<Settings>('settings_set', { patch }),
  phoneInfo: () => invoke<PhoneInfo>('phone_info'),
  phoneResetToken: () => invoke<Settings>('phone_reset_token'),
  hookStatus: () => invoke<HookStatus>('hook_status'),
  hookInstall: (target: 'claude' | 'codex') => invoke<void>('hook_install', { target }),
  hookUninstall: (target: 'claude' | 'codex') => invoke<void>('hook_uninstall', { target }),
  usage: (days: number) => invoke<UsageReport>('usage_report', { days }),
  saveImage: (name: string, data: string) => invoke<string>('save_image', { name, data }),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  openMain: (page: string | null = null) => invoke<void>('open_main', { page }),
  hidePanel: () => invoke<void>('hide_panel'),
  quit: () => invoke<void>('quit_app'),
  appInfo: () => invoke<{ version: string; port: number; listenError: string | null }>('app_info'),
}

export const errorText = (e: unknown) => (e instanceof Error ? e.message : typeof e === 'string' ? e : '出错了')

/** 应用主题:auto 跟随系统 */
export function applyTheme(theme: string | undefined) {
  if (theme === 'light' || theme === 'dark') document.documentElement.setAttribute('data-theme', theme)
  else document.documentElement.removeAttribute('data-theme')
}
