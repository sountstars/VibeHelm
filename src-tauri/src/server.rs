//! 本机钩子服务:只监听 127.0.0.1。Claude Code / Codex 的钩子把事件 POST 到 /hook,
//! 权限确认请求会一直挂着,直到你在指挥台(或手机)上点了允许 / 拒绝,或者超时交回终端

use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::http::{self, Request};
use crate::hub::{Decision, Hub, Notice, Source, Terminal};
use crate::settings::Settings;

pub const PORT: u16 = 47960;
/// 钩子请求必须带这个头:浏览器跨站请求带不了自定义头,网页没法冒充助手
pub const MARKER: &str = "X-VibeHelm";
/// 钩子顺手带上的终端信息(TERM_PROGRAM 等),用来「跳回终端」
pub const ENV_HEADER: &str = "X-VibeHelm-Env";

/// 服务产生的变化,由外面决定怎么推给界面、要不要弹通知
pub enum Update {
    Changed,
    Notice(Notice),
}

pub type Emit = Arc<dyn Fn(Update) + Send + Sync>;

#[derive(Clone)]
pub struct Shared {
    pub hub: Arc<Mutex<Hub>>,
    pub settings: Arc<RwLock<Settings>>,
    pub emit: Emit,
}

impl Shared {
    pub fn hub(&self) -> std::sync::MutexGuard<'_, Hub> {
        self.hub.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 处理一条审批,并通知界面刷新
    pub fn decide(&self, id: u64, decision: Decision) -> bool {
        let ok = self.hub().decide(id, decision);
        if ok {
            (self.emit)(Update::Changed);
        }
        ok
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 给助手的审批答复;交回终端时返回 None(空响应 = 钩子没意见,助手照常弹确认)。
/// 「总是允许」把助手自己给的 permission_suggestions 原样作为 updatedPermissions 交回去
pub fn decision_body(decision: Decision, payload: &Value) -> Option<String> {
    let inner = match decision {
        Decision::Allow => json!({ "behavior": "allow" }),
        Decision::AllowAlways => match payload.get("permission_suggestions").filter(|v| v.as_array().is_some_and(|a| !a.is_empty())) {
            Some(s) => json!({ "behavior": "allow", "updatedPermissions": s }),
            None => json!({ "behavior": "allow" }),
        },
        Decision::Deny => json!({ "behavior": "deny", "message": "用户在指挥台 VibeHelm 拒绝了这次操作" }),
        Decision::Pass => return None,
    };
    Some(json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": inner } }).to_string())
}

/// 等审批结果:每秒看一眼对方是否已经断开(助手那边取消了),到点就交回终端
fn wait_decision(shared: &Shared, stream: &TcpStream, id: u64, rx: std::sync::mpsc::Receiver<Decision>, deadline: u64) -> Decision {
    loop {
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(d) => return d,
            Err(RecvTimeoutError::Disconnected) => return Decision::Pass,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if now_ms() >= deadline || http::peer_closed(stream) {
            shared.hub().drop_pending(id);
            (shared.emit)(Update::Changed);
            return Decision::Pass;
        }
    }
}

fn handle_hook(shared: &Shared, stream: &TcpStream, req: &Request) {
    let Some(source) = req.header(MARKER).and_then(Source::parse) else {
        return http::json(stream, 400, r#"{"error":"missing marker"}"#);
    };
    let Ok(payload) = serde_json::from_slice::<Value>(&req.body) else {
        return http::json(stream, 400, r#"{"error":"bad json"}"#);
    };
    let event = payload.get("hook_event_name").and_then(Value::as_str).unwrap_or("");
    let settings = shared.settings();
    let now = now_ms();
    let terminal = req.header(ENV_HEADER).and_then(Terminal::parse);
    if event == "PermissionRequest" && settings.approvals {
        let timeout = u64::from(settings.approval_timeout_secs) * 1000;
        let (id, rx, notice) = {
            let mut hub = shared.hub();
            let opened = hub.open_pending(source, &payload, now, timeout);
            if let Some(t) = terminal {
                hub.set_terminal(source, &payload, t);
            }
            opened
        };
        (shared.emit)(Update::Notice(notice));
        (shared.emit)(Update::Changed);
        let decision = wait_decision(shared, stream, id, rx, now + timeout);
        return match decision_body(decision, &payload) {
            Some(body) => http::json(stream, 200, &body),
            None => http::respond(stream, 200, "text/plain", b""),
        };
    }
    let notices = {
        let mut hub = shared.hub();
        let notices = hub.apply(source, &payload, now);
        if let Some(t) = terminal {
            hub.set_terminal(source, &payload, t);
        }
        notices
    };
    for n in notices {
        (shared.emit)(Update::Notice(n));
    }
    (shared.emit)(Update::Changed);
    http::respond(stream, 200, "text/plain", b"");
}

fn handle(shared: &Shared, stream: TcpStream) {
    let req = match http::read_request(&stream) {
        Ok(r) => r,
        Err(e) if e.contains("过大") => return http::json(&stream, 413, r#"{"error":"too large"}"#),
        Err(_) => return,
    };
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/hook") => handle_hook(shared, &stream, &req),
        // 安装检查和钩子桥用:确认端口上跑的是指挥台
        ("GET", "/health") => http::respond(&stream, 200, "text/plain", b"vibehelm"),
        (_, "/hook") => http::json(&stream, 405, r#"{"error":"method"}"#),
        _ => http::json(&stream, 404, r#"{"error":"not found"}"#),
    }
}

pub fn serve(listener: TcpListener, shared: Shared) {
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            thread::spawn(move || handle(&shared, stream));
        }
    });
}

/// 后台每 30 秒清理一次过期会话
pub fn start_janitor(shared: Shared) {
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(30));
        if shared.hub().tidy(now_ms()) {
            (shared.emit)(Update::Changed);
        }
    });
}

/// 绑定端口失败(被占用)返回错误,界面会提示
pub fn start(shared: Shared) -> Result<(), String> {
    let listener = TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| format!("端口 {PORT} 被占用:{e}"))?;
    serve(listener, shared.clone());
    start_janitor(shared);
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub fn test_shared(approvals: bool) -> (Shared, Arc<AtomicUsize>, Arc<Mutex<Vec<Notice>>>) {
        let changes = Arc::new(AtomicUsize::new(0));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let (c, n) = (changes.clone(), notices.clone());
        let settings = Settings { approvals, approval_timeout_secs: 15, ..Settings::default() }.normalized();
        let shared = Shared {
            hub: Arc::new(Mutex::new(Hub::default())),
            settings: Arc::new(RwLock::new(settings)),
            emit: Arc::new(move |u| match u {
                Update::Changed => {
                    c.fetch_add(1, Ordering::SeqCst);
                }
                Update::Notice(x) => n.lock().unwrap().push(x),
            }),
        };
        (shared, changes, notices)
    }

    pub fn start_test(shared: Shared) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        serve(listener, shared);
        port
    }

    pub fn post(port: u16, source: Option<&str>, body: &str) -> (u16, String) {
        post_with(port, source, "", body)
    }

    pub fn post_with(port: u16, source: Option<&str>, extra_headers: &str, body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let marker = source.map(|v| format!("{MARKER}: {v}\r\n{extra_headers}")).unwrap_or_default();
        write!(s, "POST /hook HTTP/1.1\r\nHost: x\r\n{marker}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = out.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
        (status, body)
    }

    fn wait_pending(shared: &Shared) -> u64 {
        for _ in 0..200 {
            if let Some(p) = shared.hub().snapshot().pending.first() {
                return p.id;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("没等到审批请求");
    }

    #[test]
    fn events_update_hub() {
        let (shared, changes, _) = test_shared(true);
        let port = start_test(shared.clone());
        let (status, body) = post(port, Some("claude"), r#"{"hook_event_name":"UserPromptSubmit","session_id":"a","cwd":"/w/app","prompt":"hi"}"#);
        assert_eq!((status, body.as_str()), (200, ""));
        assert_eq!(shared.hub().snapshot().sessions[0].project, "app");
        assert!(changes.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn records_terminal_from_header() {
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared.clone());
        let env = format!("{ENV_HEADER}: term=iTerm.app;bundle=com.googlecode.iterm2;iterm=w0t0p0:ID-1;tmux=\r\n");
        post_with(port, Some("qwen"), &env, r#"{"hook_event_name":"UserPromptSubmit","session_id":"q","cwd":"/w/q"}"#);
        let s = &shared.hub().snapshot().sessions[0];
        assert_eq!(s.source, Source::Qwen);
        assert_eq!(s.terminal.as_ref().map(|t| t.iterm.as_str()), Some("w0t0p0:ID-1"));
    }

    #[test]
    fn rejects_bad_requests() {
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared);
        assert_eq!(post(port, None, "{}").0, 400, "没有标记头");
        assert_eq!(post(port, Some("cursor"), "{}").0, 400, "不认识的来源");
        assert_eq!(post(port, Some("claude"), "not json").0, 400);
    }

    #[test]
    fn approval_round_trip_allow_and_deny() {
        let (shared, _, notices) = test_shared(true);
        let port = start_test(shared.clone());
        let req = r#"{"hook_event_name":"PermissionRequest","session_id":"a","cwd":"/w/app","tool_name":"Bash","tool_input":{"command":"git push"}}"#;
        let t = thread::spawn(move || post(port, Some("claude"), req));
        let id = wait_pending(&shared);
        assert!(shared.decide(id, Decision::Allow));
        let (status, body) = t.join().unwrap();
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["hookSpecificOutput"]["decision"]["behavior"], "allow");
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PermissionRequest");
        assert!(matches!(notices.lock().unwrap()[0], Notice::Waiting { .. }));

        let t = thread::spawn(move || post(port, Some("codex"), req));
        let id = wait_pending(&shared);
        shared.decide(id, Decision::Deny);
        let v: Value = serde_json::from_str(&t.join().unwrap().1).unwrap();
        assert_eq!(v["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert!(v["hookSpecificOutput"]["decision"]["message"].as_str().unwrap().contains("VibeHelm"));
    }

    #[test]
    fn pass_and_disabled_return_empty() {
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared.clone());
        let req = r#"{"hook_event_name":"PermissionRequest","session_id":"a","tool_name":"Bash","tool_input":{}}"#;
        let t = thread::spawn(move || post(port, Some("claude"), req));
        let id = wait_pending(&shared);
        shared.decide(id, Decision::Pass);
        assert_eq!(t.join().unwrap(), (200, String::new()));

        // 关掉接管审批:立刻放行给终端,不挂起
        let (off, _, _) = test_shared(false);
        let port = start_test(off.clone());
        assert_eq!(post(port, Some("claude"), req), (200, String::new()));
        assert!(off.hub().snapshot().pending.is_empty());
    }

    #[test]
    fn client_disconnect_drops_pending() {
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared.clone());
        let body = r#"{"hook_event_name":"PermissionRequest","session_id":"a","tool_name":"Bash","tool_input":{}}"#;
        {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "POST /hook HTTP/1.1\r\n{MARKER}: claude\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            wait_pending(&shared);
        } // 连接在这里断开,相当于助手取消了钩子
        for _ in 0..100 {
            if shared.hub().snapshot().pending.is_empty() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("断开后待审批没被清掉");
    }

    #[test]
    fn decision_bodies() {
        let p = serde_json::json!({ "permission_suggestions": [{ "type": "addRules", "rules": [{ "toolName": "Bash", "ruleContent": "ls:*" }], "behavior": "allow", "destination": "localSettings" }] });
        assert_eq!(decision_body(Decision::Pass, &p), None);
        assert!(decision_body(Decision::Allow, &p).unwrap().contains(r#""behavior":"allow""#));
        assert!(!decision_body(Decision::Allow, &p).unwrap().contains("updatedPermissions"));
        let v: Value = serde_json::from_str(&decision_body(Decision::AllowAlways, &p).unwrap()).unwrap();
        assert_eq!(v["hookSpecificOutput"]["decision"]["updatedPermissions"][0]["rules"][0]["ruleContent"], "ls:*");
        // 没有建议时「总是允许」退化成普通允许
        assert_eq!(decision_body(Decision::AllowAlways, &Value::Null), decision_body(Decision::Allow, &Value::Null));
    }
}
