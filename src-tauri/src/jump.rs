//! 跳回终端:按钩子带来的终端信息,把会话所在的窗口切到前台。
//! - tmux:选中对应的窗格
//! - iTerm2:精确选中对应的标签页(AppleScript)
//! - VS Code / Cursor 等编辑器:打开项目目录(会聚焦到已经开着的那个窗口)
//! - 其它终端:切到那个应用
//!
//! 都拿不到时打开项目目录

use std::path::Path;
use std::process::Command;

use crate::hub::Terminal;

/// TERM_PROGRAM → macOS 应用标识
pub fn bundle_for(program: &str) -> Option<&'static str> {
    Some(match program {
        "iTerm.app" => "com.googlecode.iterm2",
        "Apple_Terminal" => "com.apple.Terminal",
        "vscode" => "com.microsoft.VSCode",
        "WarpTerminal" => "dev.warp.Warp-Stable",
        "ghostty" => "com.mitchellh.ghostty",
        "WezTerm" => "com.github.wez.wezterm",
        "Hyper" => "co.zeit.hyper",
        "Tabby" => "org.tabby",
        _ => return None,
    })
}

/// 编辑器类应用:用「打开目录」聚焦到对应项目的窗口
fn is_editor(bundle: &str) -> bool {
    ["com.microsoft.VSCode", "com.microsoft.VSCodeInsiders", "com.todesktop.230313mzl4w4u92", "com.exafunction.windsurf", "dev.zed.Zed", "com.trae.app"].contains(&bundle) || bundle.starts_with("com.jetbrains.")
}

/// iTerm2 的 ITERM_SESSION_ID 形如「w0t1p0:UUID」,AppleScript 里的 unique id 是冒号后面那段
pub fn iterm_uuid(session: &str) -> Option<&str> {
    let id = session.rsplit(':').next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(id)
}

/// GUI 应用的 PATH 里通常没有 Homebrew,tmux 要自己找
fn tmux_bin() -> Option<&'static str> {
    ["/opt/homebrew/bin/tmux", "/usr/local/bin/tmux", "/usr/bin/tmux"].into_iter().find(|p| Path::new(p).exists())
}

fn run(cmd: &mut Command) -> bool {
    cmd.output().is_ok_and(|o| o.status.success())
}

/// 跳回去;返回做了什么(给界面提示用)
pub fn jump(terminal: Option<&Terminal>, cwd: &str) -> Result<String, String> {
    let t = terminal.cloned().unwrap_or_default();
    if cfg!(target_os = "macos") {
        let bundle = if t.bundle.is_empty() { bundle_for(&t.program).unwrap_or("").to_string() } else { t.bundle.clone() };
        // tmux:先切窗格,再把外面的终端切到前台
        if !t.tmux.is_empty() && t.tmux.starts_with('%') {
            if let Some(tmux) = tmux_bin() {
                run(Command::new(tmux).args(["select-window", "-t", &t.tmux]));
                run(Command::new(tmux).args(["select-pane", "-t", &t.tmux]));
            }
        }
        if let Some(uuid) = iterm_uuid(&t.iterm).filter(|_| bundle == "com.googlecode.iterm2" || t.program == "iTerm.app") {
            let script = format!(
                r#"tell application "iTerm2"
  activate
  repeat with w in windows
    repeat with tb in tabs of w
      repeat with s in sessions of tb
        if unique id of s is "{uuid}" then
          select w
          tell tb to select
          tell s to select
          return "ok"
        end if
      end repeat
    end repeat
  end repeat
end tell"#
            );
            if run(Command::new("osascript").args(["-e", &script])) {
                return Ok("已切到 iTerm2 里对应的标签页".into());
            }
        }
        if !bundle.is_empty() {
            let mut cmd = Command::new("open");
            cmd.args(["-b", &bundle]);
            if is_editor(&bundle) && Path::new(cwd).is_dir() {
                cmd.arg(cwd);
            }
            if run(&mut cmd) {
                return Ok("已切到会话所在的应用".into());
            }
        }
    }
    if Path::new(cwd).is_dir() {
        let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
        Command::new(opener).arg(cwd).spawn().map_err(|e| e.to_string())?;
        return Ok("找不到会话所在的终端,已打开项目目录".into());
    }
    Err("找不到会话所在的终端".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings() {
        assert_eq!(bundle_for("iTerm.app"), Some("com.googlecode.iterm2"));
        assert_eq!(bundle_for("unknown"), None);
        assert_eq!(iterm_uuid("w0t1p0:9A2B-CC"), Some("9A2B-CC"));
        assert_eq!(iterm_uuid("w0t1p0:bad\"quote"), None, "不让奇怪字符拼进 AppleScript");
        assert!(is_editor("com.microsoft.VSCode"));
        assert!(is_editor("com.jetbrains.WebStorm"));
        assert!(!is_editor("com.googlecode.iterm2"));
    }

    #[test]
    fn missing_everything_errors() {
        assert!(jump(None, "/definitely/not/here").is_err());
    }
}
