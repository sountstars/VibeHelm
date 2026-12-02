<p align="center"><img src="docs/images/icon.png" width="120" alt="VibeHelm" /></p>

<h1 align="center">VibeHelm 指挥台</h1>

<p align="center"><b>One menu bar icon for all your AI coding agents — Claude Code, Codex, Gemini CLI, Qwen Code, CodeBuddy and Factory.</b><br />Who's working, who's waiting for your approval, and what it all costs — at a glance. Approve from the panel or your phone.</p>

<p align="center"><a href="README.md">简体中文</a> | English</p>

<p align="center"><img src="docs/images/demo.gif" width="300" alt="Demo" />&nbsp;&nbsp;<img src="docs/images/sessions-dark.png" width="560" alt="Sessions" /></p>

## Features

- **Live sessions**: a menu bar icon that changes when agents are working or waiting for you; per-session cards with project, model, current tool and command, turn timer, tool count, **context window usage**, tokens and cost
- **One-click approvals**: allow / deny permission requests from the panel instead of switching terminals; **always allow** using the agent's own rule suggestion; hand back to the terminal any time, or automatically after a timeout; **global hotkeys** (`⌥⌘A` allow, `⌥⌘D` deny, `⌥⌘V` open)
- **Jump back to the terminal**: the exact iTerm2 tab or tmux pane, the right VS Code / Cursor window, or Terminal / Warp / Ghostty
- **Phone push**: Bark, WeCom, Feishu, DingTalk, Telegram, ntfy or any webhook — with an approval link
- **Quota**: Codex 5-hour / weekly limits with reset times; Claude usage over the last 5 hours / 7 days
- **Six agents**: Claude Code, Codex, Qwen Code, CodeBuddy and Factory (with approvals), Gemini CLI (status only)
- **Phone approvals, no app needed**: scan a QR code and approve from your phone's browser on the same Wi-Fi (random token, rotate any time)
- **Usage and cost**: reads the session logs Claude Code and Codex already write locally — no API key, no network. Daily chart, breakdown by model / project / agent, 5-minute vs 1-hour cache write pricing, editable price table, daily budget
- **Daily report card**: a shareable image of today's spend, tokens, activity timeline and top projects (project names can be hidden)
- **Notifications** for approvals, finished turns (with a minimum duration) and errors; privacy mode hides commands and prompts everywhere

<p align="center"><img src="docs/images/panel.png" width="560" alt="Menu bar panel" /></p>

## Install

Download from [Releases](../../releases): `VibeHelm_*_universal.dmg` for macOS 13+, `VibeHelm_*_x64-setup.exe` / `VibeHelm_*_arm64-setup.exe` for Windows 10 / 11.

The macOS build is not notarized: move it to Applications, then right-click → Open the first time (or run `xattr -dr com.apple.quarantine /Applications/VibeHelm.app`).

## Getting started

1. Open VibeHelm → **Connect** → **Connect Claude Code** (and Codex if you use it)
2. Start a new Claude Code session
3. Click the helm icon in the menu bar

Codex users: after connecting, run `/hooks` in Codex once and mark VibeHelm's hooks as trusted.

## How it works

- Uses the official [hooks](https://code.claude.com/docs/en/hooks) of Claude Code and Codex. Connecting adds a few tagged entries to your config; nothing else is touched, a backup is written first, and removing restores the file exactly. Events only go to `127.0.0.1:47960`; when VibeHelm isn't running the hooks silently no-op.
- Approvals use the `PermissionRequest` hook: VibeHelm holds the request until you decide, then returns `allow` / `deny`. Timing out or choosing "back to terminal" returns nothing, so the agent asks in the terminal as usual.
- Usage is read incrementally from `~/.claude/projects/**/*.jsonl` and `~/.codex/sessions/**/*.jsonl`, de-duplicated by message ID.
- Everything stays on your machine.

## Build from source

Requires Node.js 22+ and Rust 1.87+.

```bash
npm install
npm run tauri dev
npm run tauri build
```

## Buy me a coffee

VibeHelm is free and open source, and will stay that way. If it saves you some terminal switching, you're welcome to buy the author a coffee ☕ via Alipay. Starring the repo or telling a friend helps just as much.

<img src="docs/images/donate-alipay.png" width="260" alt="Alipay QR code" />

## License

[MIT](LICENSE). Claude and Claude Code are trademarks of Anthropic; Codex is a trademark of OpenAI, Gemini of Google, Qwen of Alibaba and CodeBuddy of Tencent. VibeHelm is an independent third-party tool and is not affiliated with them.
