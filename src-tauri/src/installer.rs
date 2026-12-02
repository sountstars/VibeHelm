//! 一键接入 / 移除:把指挥台的钩子写进 Claude Code 的 ~/.claude/settings.json
//! 和 Codex 的 ~/.codex/hooks.json。只增删带标记的条目,用户原有的钩子和其它配置一个字不动

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};

use crate::hub::Source;
use crate::server::{ENV_HEADER, MARKER, PORT};

/// Claude Code 接入的事件
const CLAUDE_EVENTS: &[&str] = &[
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
/// 照搬 Claude Code 钩子格式的助手(Qwen Code、CodeBuddy、Factory):只接入最基础的事件,
/// 免得它们不认识 Claude 新加的事件名
const CLAUDE_LIKE_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Notification", "Stop", "SessionEnd"];
/// Codex 支持的事件里用得上的
const CODEX_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "Stop", "SessionEnd"];
/// Gemini CLI 的事件名(进来后由 hub::normalize_event 换成 Claude 的叫法);它不支持挂起等审批
const GEMINI_EVENTS: &[&str] = &["SessionStart", "SessionEnd", "BeforeAgent", "AfterAgent", "BeforeTool", "AfterTool", "Notification"];
/// 审批要挂着等人点,钩子超时给足;其它事件立刻返回
const APPROVAL_TIMEOUT: u64 = 900;
const EVENT_TIMEOUT: u64 = 5;
const BACKUP_EXT: &str = "vibehelm-backup";

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// 环境变量指的目录优先,否则用户目录下的默认位置
fn dir_or_home(var: &str, default: &str) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
        _ => home().map(|h| h.join(default)),
    }
}

/// 各助手的钩子配置文件
pub fn config_path(source: Source) -> Option<PathBuf> {
    Some(match source {
        Source::Claude => dir_or_home("CLAUDE_CONFIG_DIR", ".claude")?.join("settings.json"),
        Source::Codex => dir_or_home("CODEX_HOME", ".codex")?.join("hooks.json"),
        Source::Gemini => home()?.join(".gemini").join("settings.json"),
        Source::Qwen => home()?.join(".qwen").join("settings.json"),
        Source::Codebuddy => home()?.join(".codebuddy").join("settings.json"),
        Source::Factory => home()?.join(".factory").join("settings.json"),
    })
}

fn events(source: Source) -> &'static [&'static str] {
    match source {
        Source::Claude => CLAUDE_EVENTS,
        Source::Codex => CODEX_EVENTS,
        Source::Gemini => GEMINI_EVENTS,
        Source::Qwen | Source::Codebuddy | Source::Factory => CLAUDE_LIKE_EVENTS,
    }
}

/// 这个助手能不能在指挥台里审批
pub fn supports_approval(source: Source) -> bool {
    source != Source::Gemini
}

/// 钩子命令:用 curl 把事件 JSON 原样转给指挥台,响应(审批结果)原样打到标准输出。
/// - 指挥台没开时 curl 立刻失败,`|| true` 让钩子静默成功,不会在助手里刷错误
/// - `--noproxy '*'`:用户设了 http_proxy 时,发往本机的请求也不走代理
/// - X-VibeHelm-Env 顺手带上终端信息(TERM_PROGRAM 等),用来「跳回终端」
///
/// Windows 上这些助手也是用 Git Bash 之类的 sh 跑钩子,这条命令通用
pub fn curl_command(source: Source, event: &str) -> String {
    let max = if event == "PermissionRequest" { APPROVAL_TIMEOUT } else { EVENT_TIMEOUT };
    let src = source.as_str();
    format!(
        "curl -s --noproxy '*' --connect-timeout 1 -m {max} -H '{MARKER}: {src}' -H \"{ENV_HEADER}: term=${{TERM_PROGRAM:-}};bundle=${{__CFBundleIdentifier:-}};iterm=${{ITERM_SESSION_ID:-}};tmux=${{TMUX_PANE:-}}\" -H 'Content-Type: application/json' --data-binary @- http://127.0.0.1:{PORT}/hook || true"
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

fn add_ours(settings: &mut Value, source: Source, exe: &Path) -> Result<(), String> {
    let obj = settings.as_object_mut().ok_or("配置文件的顶层不是对象,没有改动")?;
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("配置里的 hooks 不是对象,没有改动")?;
    for event in events(source) {
        let command = if source == Source::Codex { codex_command(exe) } else { curl_command(source, event) };
        let secs = if *event == "PermissionRequest" { APPROVAL_TIMEOUT } else { EVENT_TIMEOUT };
        // Gemini CLI 的超时单位是毫秒,其它都是秒
        let timeout = if source == Source::Gemini { secs * 1000 } else { secs };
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

pub fn install_at(path: &Path, source: Source, exe: &Path) -> Result<(), String> {
    let mut value = read_json(path)?;
    if path.exists() {
        // 改之前留一份原样备份
        fs::copy(path, path.with_extension(format!("json.{BACKUP_EXT}"))).map_err(|e| format!("备份失败,没有改动:{e}"))?;
    }
    // 先去掉旧的再加,重复接入不会叠出多份;程序换了位置也会更新路径
    strip_ours(&mut value);
    add_ours(&mut value, source, exe)?;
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
pub struct AgentStatus {
    pub source: Source,
    pub name: &'static str,
    pub installed: bool,
    pub path: String,
    /// 本机有没有这个助手的配置目录(没装的助手界面上放后面)
    pub present: bool,
    pub approval: bool,
    /// Codex 钩子里的程序路径已过期(应用挪过位置)
    pub stale: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub listening: bool,
    pub port: u16,
    pub agents: Vec<AgentStatus>,
    pub exe_temporary: bool,
}

pub fn status(listening: bool, exe: &Path) -> Status {
    let agents = Source::ALL
        .into_iter()
        .map(|source| {
            let path = config_path(source).unwrap_or_default();
            let installed = installed_at(&path);
            AgentStatus {
                source,
                name: source.display(),
                installed,
                present: path.parent().is_some_and(Path::exists),
                approval: supports_approval(source),
                stale: source == Source::Codex && installed && !codex_path_current(&path, exe),
                path: path.to_string_lossy().into_owned(),
            }
        })
        .collect();
    Status { listening, port: PORT, agents, exe_temporary: exe_is_temporary(exe) }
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
        install_at(&p, Source::Claude, &exe()).unwrap();
        install_at(&p, Source::Claude, &exe()).unwrap();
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
        install_at(&p, Source::Codex, &exe()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "/Applications/VibeHelm.app/Contents/MacOS/vibehelm --hook codex");
        assert!(v["hooks"].get("Notification").is_none(), "Codex 没有 Notification 事件");
        assert!(codex_path_current(&p, &exe()));
        assert!(!codex_path_current(&p, Path::new("/Users/me/Downloads/VibeHelm.app/Contents/MacOS/vibehelm")));
        // 全部移除后整个 hooks 对象也去掉
        uninstall_at(&p).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap().trim(), "{}");

        let broken = temp("broken", Some("{ not json"));
        assert!(install_at(&broken, Source::Claude, &exe()).is_err());
        assert_eq!(fs::read_to_string(&broken).unwrap(), "{ not json");
    }

    #[test]
    fn other_agents_use_their_own_events_and_units() {
        let p = temp("gemini", Some(r#"{"theme":"Dracula"}"#));
        install_at(&p, Source::Gemini, &exe()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&p).unwrap()).unwrap();
        assert_eq!(v["theme"], "Dracula");
        let before_tool = &v["hooks"]["BeforeTool"][0]["hooks"][0];
        assert_eq!(before_tool["timeout"], 5000, "Gemini 的超时是毫秒");
        assert!(before_tool["command"].as_str().unwrap().contains("X-VibeHelm: gemini"));
        assert!(v["hooks"].get("PermissionRequest").is_none());
        assert!(!supports_approval(Source::Gemini));

        let q = temp("qwen", None);
        install_at(&q, Source::Qwen, &exe()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(&q).unwrap()).unwrap();
        assert_eq!(v["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], APPROVAL_TIMEOUT);
        assert!(v["hooks"].get("StopFailure").is_none(), "兼容格式的助手不加 Claude 新事件");
        assert!(v["hooks"]["Stop"][0]["hooks"][0]["command"].as_str().unwrap().contains("X-VibeHelm: qwen"));
        uninstall_at(&q).unwrap();
        assert_eq!(fs::read_to_string(&q).unwrap().trim(), "{}");

        for s in Source::ALL {
            assert!(config_path(s).is_some());
        }
        let st = status(true, &exe());
        assert_eq!(st.agents.len(), 6);
        assert!(st.agents.iter().any(|a| a.source == Source::Gemini && !a.approval));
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
            let cmd = curl_command(Source::Claude, event).replace(&format!(":{PORT}/"), &format!(":{port}/"));
            let mut child = Command::new("sh")
                .arg("-c")
                .arg(cmd)
                .env("TERM_PROGRAM", "iTerm.app")
                .env("ITERM_SESSION_ID", "w0t2p0:SESSION-UUID")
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
        let s = shared.hub().snapshot().sessions[0].clone();
        assert_eq!(s.project, "b");
        // 钩子带来的终端信息
        let t = s.terminal.expect("没收到终端信息");
        assert_eq!((t.program.as_str(), t.iterm.as_str()), ("iTerm.app", "w0t2p0:SESSION-UUID"));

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
        let dead = curl_command(Source::Claude, "Stop").replace(&format!(":{PORT}/"), ":1/");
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
        add_ours(&mut settings, Source::Claude, Path::new("/unused")).unwrap();
        // 测试进程不在真实终端里:手动带上终端信息,确认能经由 Claude Code 传到指挥台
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
                    // VH_ALWAYS=1 时点「总是允许」,验证 Claude Code 真的把规则存下来
                    let d = if std::env::var("VH_ALWAYS").is_ok() { Decision::AllowAlways } else { Decision::Allow };
                    s2.decide(p.id, d);
                    return Some(p);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            None
        });
        let out = Command::new("claude")
            .current_dir(&dir)
            .env("TERM_PROGRAM", "iTerm.app")
            .env("ITERM_SESSION_ID", "w0t0p0:REAL-TEST")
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
        println!("审批:{:?}", pending.as_ref().map(|p| (&p.tool, &p.summary, &p.always)));
        println!("终端:{:?}", s.terminal);
        assert!(stdout.contains("vibehelm-ok-42"), "命令没有被执行");
        assert!(s.turns >= 1 && s.tools >= 1);
        assert_eq!(s.terminal.as_ref().map(|t| t.iterm.as_str()), Some("w0t0p0:REAL-TEST"), "终端信息没传过来");
        let p = pending.expect("没收到审批请求");
        assert_eq!(p.tool, "Bash");
        assert!(p.summary.contains("vh-proof"));
        assert!(dir.join("vh-proof/a.txt").exists(), "批准后命令真的执行了");
        if std::env::var("VH_ALWAYS").is_ok() {
            let local = fs::read_to_string(dir.join(".claude/settings.local.json")).unwrap_or_default();
            println!("Claude 存下的规则:{local}");
            assert!(local.contains("vh-proof"), "「总是允许」的规则没有被 Claude Code 存下来");
        }
        let _ = fs::remove_dir_all(dir);
    }
}
