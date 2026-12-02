//! 一键接入 / 移除:把指挥台的钩子写进 Claude Code 的 ~/.claude/settings.json
//! 和 Codex 的 ~/.codex/hooks.json。只增删带标记的条目,用户原有的钩子和其它配置一个字不动

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};

use crate::server::{MARKER, PORT};

/// Claude Code 接入的事件
const CLAUDE_EVENTS: [&str; 10] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];
/// Codex 支持的事件里用得上的
const CODEX_EVENTS: [&str; 7] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "Stop", "SessionEnd"];
/// 审批要挂着等人点,钩子超时给足;其它事件立刻返回
const APPROVAL_TIMEOUT: u64 = 900;
const EVENT_TIMEOUT: u64 = 5;
const BACKUP_EXT: &str = "vibehelm-backup";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Claude,
    Codex,
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

pub fn claude_settings_path() -> Option<PathBuf> {
    match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir).join("settings.json")),
        _ => home().map(|h| h.join(".claude").join("settings.json")),
    }
}

pub fn codex_hooks_path() -> Option<PathBuf> {
    match std::env::var_os("CODEX_HOME") {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir).join("hooks.json")),
        _ => home().map(|h| h.join(".codex").join("hooks.json")),
    }
}

/// Claude Code 的钩子命令:用 curl 把事件 JSON 原样转给指挥台,响应(审批结果)原样打到标准输出。
/// 指挥台没开时 curl 立刻失败,`|| true` 让钩子静默成功,不会在助手里刷错误。
/// `--noproxy '*'`:用户设了 http_proxy 时,curl 也不会把本机请求送去代理。
/// Windows 上 Claude Code 也是用 Git Bash 跑钩子,这条命令通用
pub fn claude_command(event: &str) -> String {
    let max = if event == "PermissionRequest" { APPROVAL_TIMEOUT } else { EVENT_TIMEOUT };
    format!(
        "curl -s --noproxy '*' --connect-timeout 1 -m {max} -H '{MARKER}: claude' -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:{PORT}/hook || true"
    )
}

/// Codex 的钩子命令:调用指挥台程序自己的钩子桥模式(程序路径有空格时加引号)
pub fn codex_command(exe: &Path) -> String {
    let path = exe.to_string_lossy();
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path.into_owned() };
    format!("{path} --hook codex")
}

fn is_ours(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|c| c.contains(MARKER) || (c.contains("--hook codex") && c.to_ascii_lowercase().contains("vibehelm")))
}

/// 去掉所有带标记的条目;空掉的匹配组、事件、hooks 对象一并清理
fn strip_ours(settings: &mut Value) {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    for groups in hooks.values_mut() {
        if let Some(groups) = groups.as_array_mut() {
            for g in groups.iter_mut() {
                if let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    list.retain(|h| !is_ours(h));
                }
            }
            groups.retain(|g| g.get("hooks").and_then(Value::as_array).is_none_or(|l| !l.is_empty()));
        }
    }
    hooks.retain(|_, groups| groups.as_array().is_none_or(|a| !a.is_empty()));
    if hooks.is_empty() {
        if let Some(obj) = settings.as_object_mut() {
            obj.remove("hooks");
        }
    }
}

fn has_ours(settings: &Value) -> bool {
    settings.get("hooks").and_then(Value::as_object).is_some_and(|hooks| {
        hooks.values().filter_map(Value::as_array).flatten().filter_map(|g| g.get("hooks").and_then(Value::as_array)).flatten().any(is_ours)
    })
}

fn add_ours(settings: &mut Value, target: Target, exe: &Path) -> Result<(), String> {
    let obj = settings.as_object_mut().ok_or("配置文件的顶层不是对象,没有改动")?;
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("配置里的 hooks 不是对象,没有改动")?;
    let events: &[&str] = match target {
        Target::Claude => &CLAUDE_EVENTS,
        Target::Codex => &CODEX_EVENTS,
    };
    for event in events {
        let command = match target {
            Target::Claude => claude_command(event),
            Target::Codex => codex_command(exe),
        };
        let timeout = if *event == "PermissionRequest" { APPROVAL_TIMEOUT } else { EVENT_TIMEOUT };
        let entry = json!({ "matcher": "", "hooks": [{ "type": "command", "command": command, "timeout": timeout }] });
        let groups = hooks.entry(*event).or_insert_with(|| json!([]));
        groups.as_array_mut().ok_or_else(|| format!("配置里 hooks.{event} 不是数组,没有改动"))?.push(entry);
    }
    Ok(())
}

fn read_json(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(raw) if raw.trim().is_empty() => Ok(json!({})),
        Ok(raw) => serde_json::from_str(&raw).map_err(|e| format!("{} 解析失败,没有改动:{e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("读取 {} 失败:{e}", path.display())),
    }
}

/// 先写临时文件再改名,写到一半断电也不会把原文件写坏
fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败:{e}"))?;
    }
    let mut text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    text.push('\n');
    let tmp = path.with_extension("vibehelm-tmp");
    fs::write(&tmp, text).map_err(|e| format!("写入失败:{e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("写入失败:{e}"))
}

pub fn install_at(path: &Path, target: Target, exe: &Path) -> Result<(), String> {
    let mut value = read_json(path)?;
    if path.exists() {
        // 改之前留一份原样备份
        fs::copy(path, path.with_extension(format!("json.{BACKUP_EXT}"))).map_err(|e| format!("备份失败,没有改动:{e}"))?;
    }
    // 先去掉旧的再加,重复接入不会叠出多份;程序换了位置也会更新路径
    strip_ours(&mut value);
    add_ours(&mut value, target, exe)?;
    write_json(path, &value)
}

pub fn uninstall_at(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let mut value = read_json(path)?;
    if !has_ours(&value) {
        return Ok(());
    }
    strip_ours(&mut value);
    write_json(path, &value)
}

pub fn installed_at(path: &Path) -> bool {
    read_json(path).is_ok_and(|v| has_ours(&v))
}

/// 已接入的钩子里记的程序路径是不是当前这个(应用挪过位置后要重新接入)
pub fn codex_path_current(path: &Path, exe: &Path) -> bool {
    let want = codex_command(exe);
    read_json(path).is_ok_and(|v| {
        v.get("hooks").and_then(Value::as_object).is_some_and(|hooks| {
            hooks.values().filter_map(Value::as_array).flatten().filter_map(|g| g.get("hooks").and_then(Value::as_array)).flatten().filter(|h| is_ours(h)).all(|h| h.get("command").and_then(Value::as_str) == Some(want.as_str()))
        })
    })
}

/// 程序是不是在临时位置运行(直接从 dmg 里打开、macOS 的隔离转移目录):
/// 这时写进 Codex 的路径之后会失效,提示用户先把应用拖进「应用程序」
pub fn exe_is_temporary(exe: &Path) -> bool {
    let p = exe.to_string_lossy();
    p.starts_with("/Volumes/") || p.contains("/AppTranslocation/") || p.contains("/target/debug/")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub listening: bool,
    pub port: u16,
    pub claude_installed: bool,
    pub claude_path: String,
    pub codex_installed: bool,
    pub codex_path: String,
    /// Codex 钩子里的程序路径已过期
    pub codex_stale: bool,
    pub exe_temporary: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str, content: Option<&str>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vh-install-{name}-{}", crate::settings::random_token()));
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        if let Some(c) = content {
            fs::write(&p, c).unwrap();
        }
        p
    }

    const EXISTING: &str = r#"{
  "model": "opus",
  "hooks": {
    "Stop": [{ "matcher": "", "hooks": [{ "type": "command", "command": "say done" }] }]
  },
  "permissions": { "allow": ["Bash(ls)"] }
}"#;

    fn exe() -> PathBuf {
        PathBuf::from("/Applications/VibeHelm.app/Contents/MacOS/vibehelm")
    }

    #[test]
    fn install_keeps_existing_is_idempotent_and_uninstall_restores() {
        let p = temp("claude", Some(EXISTING));
        install_at(&p, Target::Claude, &exe()).unwrap();
        install_at(&p, Target::Claude, &exe()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        // 原有配置和钩子都在,键顺序不变
        assert_eq!(v["model"], "opus");
        assert_eq!(v.as_object().unwrap().keys().next().unwrap(), "model");
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "say done");
        // 重复接入只有一份
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
        let perm = &v["hooks"]["PermissionRequest"][0]["hooks"][0];
        assert_eq!(perm["timeout"], APPROVAL_TIMEOUT);
        assert!(perm["command"].as_str().unwrap().contains("-m 900"));
        assert!(v["hooks"]["PreToolUse"][0]["hooks"][0]["command"].as_str().unwrap().contains("-m 5"));
        assert!(installed_at(&p));
        assert!(p.with_extension("json.vibehelm-backup").exists());

        uninstall_at(&p).unwrap();
        let after: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        let original: Value = serde_json::from_str(EXISTING).unwrap();
        assert_eq!(after, original, "移除后和原来一模一样");
        assert!(!installed_at(&p));
    }

    #[test]
    fn missing_file_is_created_and_broken_file_untouched() {
        let p = temp("new", None);
        install_at(&p, Target::Codex, &exe()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "/Applications/VibeHelm.app/Contents/MacOS/vibehelm --hook codex");
        assert!(v["hooks"].get("Notification").is_none(), "Codex 没有 Notification 事件");
        assert!(codex_path_current(&p, &exe()));
        assert!(!codex_path_current(&p, Path::new("/Users/me/Downloads/VibeHelm.app/Contents/MacOS/vibehelm")));
        // 全部移除后整个 hooks 对象也去掉
        uninstall_at(&p).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap().trim(), "{}");

        let broken = temp("broken", Some("{ not json"));
        assert!(install_at(&broken, Target::Claude, &exe()).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), "{ not json");
    }

    #[test]
    fn quotes_paths_with_spaces_and_spots_temporary_locations() {
        assert_eq!(codex_command(Path::new("C:\\Program Files\\VibeHelm\\vibehelm.exe")), "\"C:\\Program Files\\VibeHelm\\vibehelm.exe\" --hook codex");
        assert!(exe_is_temporary(Path::new("/Volumes/VibeHelm/VibeHelm.app/Contents/MacOS/vibehelm")));
        assert!(!exe_is_temporary(&exe()));
    }

    #[test]
    fn real_curl_hook_reaches_server_and_returns_decision() {
        use crate::hub::Decision;
        use crate::server::tests::{start_test, test_shared};
        use std::io::Write;
        use std::process::{Command, Stdio};
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared.clone());
        let run = move |event: &str, body: &str| {
            // 用真正写进配置的命令,只把端口换成测试端口;故意设一个连不上的代理,确认本机请求不走代理
            let cmd = claude_command(event).replace(&format!(":{PORT}/"), &format!(":{port}/"));
            let mut child = Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .env("http_proxy", "http://127.0.0.1:1")
                .env("HTTP_PROXY", "http://127.0.0.1:1")
                .env("all_proxy", "http://127.0.0.1:1")
                .env_remove("no_proxy")
                .env_remove("NO_PROXY")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(body.as_bytes()).unwrap();
            child.wait_with_output().unwrap()
        };
        let out = run("UserPromptSubmit", r#"{"hook_event_name":"UserPromptSubmit","session_id":"x","cwd":"/a/b"}"#);
        assert!(out.status.success() && out.stdout.is_empty());
        assert_eq!(shared.hub().snapshot().sessions[0].project, "b");

        let s2 = shared.clone();
        let t = std::thread::spawn(move || run("PermissionRequest", r#"{"hook_event_name":"PermissionRequest","session_id":"x","tool_name":"Bash","tool_input":{"command":"ls"}}"#));
        let id = loop {
            if let Some(p) = s2.hub().snapshot().pending.first() {
                break p.id;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        s2.decide(id, Decision::Allow);
        let out = t.join().unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(v["hookSpecificOutput"]["decision"]["behavior"], "allow");

        // 指挥台没开:命令静默成功,立刻返回
        let dead = claude_command("Stop").replace(&format!(":{PORT}/"), ":1/");
        let start = std::time::Instant::now();
        let out = Command::new("sh").arg("-c").arg(dead).stdin(Stdio::null()).output().unwrap();
        assert!(out.status.success() && out.stdout.is_empty());
        assert!(start.elapsed() < std::time::Duration::from_secs(3));
    }
}

/// 真机联调:用真的 Claude Code 跑一轮,钩子用接入时写的同一套命令(通过 --settings 临时加载,
/// 不改用户的配置文件),审批在测试里自动点「允许」。会花一点点 token,默认不跑:
/// cargo test real_claude -- --ignored --nocapture
#[cfg(test)]
mod real {
    use super::*;
    use crate::hub::Decision;
    use crate::server::tests::{start_test, test_shared};
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    #[ignore]
    fn real_claude_code_round_trip() {
        let (shared, _, notices) = test_shared(true);
        let port = start_test(shared.clone());
        let dir = std::env::temp_dir().join(format!("vh-real-{}", crate::settings::random_token()));
        fs::create_dir_all(&dir).unwrap();
        let mut settings = json!({});
        add_ours(&mut settings, Target::Claude, Path::new("/unused")).unwrap();
        let text = serde_json::to_string(&settings).unwrap().replace(&format!(":{PORT}/"), &format!(":{port}/"));
        let file = dir.join("vibehelm-test-settings.json");
        fs::write(&file, text).unwrap();

        // 后台自动批准第一个审批
        let s2 = shared.clone();
        let approver = std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(150) {
                // 先取出来再处理:if let 里的锁要到块结束才释放,在块里再加锁会锁死
                let first = s2.hub().snapshot().pending.first().cloned();
                if let Some(p) = first {
                    println!("收到审批:{} {}", p.tool, p.summary);
                    s2.decide(p.id, Decision::Allow);
                    return Some(p);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            None
        });
        let out = Command::new("claude")
            .current_dir(&dir)
            .args(["-p", "Run this exact shell command with the Bash tool and then reply with its output only: mkdir -p vh-proof && touch vh-proof/a.txt && echo vibehelm-ok-$((40+2))", "--model", "haiku", "--permission-mode", "default", "--settings"])
            .arg(&file)
            .output()
            .expect("没找到 claude 命令");
        let stdout = String::from_utf8_lossy(&out.stdout);
        println!("claude 输出:{stdout}");
        println!("stderr:{}", String::from_utf8_lossy(&out.stderr));
        let pending = approver.join().unwrap();
        let snap = shared.hub().snapshot();
        let s = snap.sessions.iter().find(|s| s.cwd.contains("vh-real-")).expect("没收到会话事件");
        println!("会话:phase={:?} tools={} turns={} model={:?} tool={:?} detail={:?}", s.phase, s.tools, s.turns, s.model, s.tool, s.detail);
        println!("提醒:{:?}", notices.lock().unwrap());
        println!("审批:{:?}", pending.as_ref().map(|p| (&p.tool, &p.summary)));
        assert!(stdout.contains("vibehelm-ok-42"), "命令没有被执行");
        assert!(s.turns >= 1 && s.tools >= 1);
        let p = pending.expect("没收到审批请求");
        assert_eq!(p.tool, "Bash");
        assert!(p.summary.contains("vh-proof"));
        assert!(dir.join("vh-proof/a.txt").exists(), "批准后命令真的执行了");
        let _ = fs::remove_dir_all(dir);
    }
}
