//! 手机审批:在局域网开一个小网页,手机扫码打开就能看会话、点允许 / 拒绝。
//! 默认关闭;开启后所有接口都要带随机口令,口令放在网址的 # 后面,不会出现在请求日志里

use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::http::{self, Request};
use crate::hub::{clip, Decision};
use crate::server::Shared;

const PAGE: &str = include_str!("../assets/phone.html");
/// 长轮询最多挂这么久,超过就返回当前状态
const LONG_POLL: Duration = Duration::from_secs(20);

/// 本机在局域网里的地址。连一个 UDP「地址」只是让系统选出口网卡,不会真的发包
pub fn lan_ip() -> Option<IpAddr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:9").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

/// 二维码 SVG
pub fn qr_svg(text: &str) -> Result<String, String> {
    let code = qrcode::QrCode::new(text.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).quiet_zone(true).build())
}

fn authorized(shared: &Shared, req: &Request) -> bool {
    let token = shared.settings().phone_token;
    req.header("x-token").is_some_and(|t| http::same_secret(t, &token))
}

/// 给手机的状态:隐私模式下去掉命令和提示词
fn state(shared: &Shared) -> Value {
    let hide = shared.settings().hide_details;
    let snap = shared.hub().snapshot();
    let sessions: Vec<Value> = snap
        .sessions
        .iter()
        .map(|s| {
            json!({
                "key": s.key, "source": s.source, "project": s.project, "phase": s.phase,
                "tool": s.tool, "detail": if hide { None } else { s.detail.clone() },
                "prompt": if hide { None } else { s.prompt.clone().map(|p| clip(&p, 80)) },
                "turnStartedAt": s.turn_started_at, "updatedAt": s.updated_at,
            })
        })
        .collect();
    let pending: Vec<Value> = snap
        .pending
        .iter()
        .map(|p| {
            json!({
                "id": p.id, "source": p.source, "project": p.project, "tool": p.tool,
                "summary": if hide { "(已隐藏)".to_string() } else { p.summary.clone() },
                "input": if hide { String::new() } else { clip(&p.input, 1200) },
                "deadline": p.deadline,
            })
        })
        .collect();
    json!({ "version": snap.version, "now": crate::server::now_ms(), "sessions": sessions, "pending": pending })
}

#[derive(Deserialize)]
struct DecideBody {
    id: u64,
    decision: String,
}

fn handle(shared: &Shared, stream: TcpStream) {
    let Ok(req) = http::read_request(&stream) else { return };
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => http::respond(&stream, 200, "text/html; charset=utf-8", PAGE.as_bytes()),
        ("GET", "/api/state") => {
            if !authorized(shared, &req) {
                return http::json(&stream, 401, r#"{"error":"unauthorized"}"#);
            }
            // 长轮询:带上已知版本号时,等到有变化或超时再返回
            if let Some(since) = req.query.get("since").and_then(|v| v.parse::<u64>().ok()) {
                let start = Instant::now();
                while shared.hub().version() == since && start.elapsed() < LONG_POLL {
                    thread::sleep(Duration::from_millis(250));
                }
            }
            http::json(&stream, 200, &state(shared).to_string());
        }
        ("POST", "/api/decide") => {
            if !authorized(shared, &req) {
                return http::json(&stream, 401, r#"{"error":"unauthorized"}"#);
            }
            let Some(body) = serde_json::from_slice::<DecideBody>(&req.body).ok() else {
                return http::json(&stream, 400, r#"{"error":"bad body"}"#);
            };
            let Some(decision) = Decision::parse(&body.decision) else {
                return http::json(&stream, 400, r#"{"error":"bad decision"}"#);
            };
            let ok = shared.decide(body.id, decision);
            http::json(&stream, 200, &json!({ "ok": ok }).to_string());
        }
        _ => http::json(&stream, 404, r#"{"error":"not found"}"#),
    }
}

/// 正在运行的手机网页服务;drop 或 stop 后停止
pub struct PhoneServer {
    stop: Arc<AtomicBool>,
    pub port: u16,
}

impl PhoneServer {
    pub fn start(shared: Shared, port: u16) -> Result<Self, String> {
        let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("手机审批端口 {port} 被占用:{e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        thread::spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let shared = shared.clone();
                        thread::spawn(move || handle(&shared, stream));
                    }
                    Err(_) => thread::sleep(Duration::from_millis(120)),
                }
            }
        });
        Ok(Self { stop, port })
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 应用里持有的开关状态
#[derive(Default)]
pub struct Phone(pub Mutex<Option<PhoneServer>>);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::tests::test_shared;
    use std::io::{Read, Write};

    fn call(port: u16, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let tok = token.map(|t| format!("X-Token: {t}\r\n")).unwrap_or_default();
        write!(s, "{method} {path} HTTP/1.1\r\nHost: x\r\n{tok}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status = out.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        (status, out.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
    }

    #[test]
    fn page_auth_state_and_decide() {
        let (shared, _, _) = test_shared(true);
        let token = shared.settings().phone_token;
        let server = PhoneServer::start(shared.clone(), 0).unwrap();
        let port = server.port;
        let (status, page) = call(port, "GET", "/", None, "");
        assert_eq!(status, 200);
        assert!(page.contains("<html") && page.contains("/api/state"));
        assert_eq!(call(port, "GET", "/api/state", None, "").0, 401);
        assert_eq!(call(port, "GET", "/api/state", Some("wrong-token-wrong-token-12345678"), "").0, 401);

        let req = serde_json::json!({ "hook_event_name": "PermissionRequest", "session_id": "a", "cwd": "/w/app", "tool_name": "Bash", "tool_input": { "command": "make deploy" } });
        let (id, rx, _) = shared.hub().open_pending(crate::hub::Source::Claude, &req, crate::server::now_ms(), 60_000);
        let (status, body) = call(port, "GET", "/api/state", Some(&token), "");
        assert_eq!(status, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["pending"][0]["summary"], "make deploy");
        assert_eq!(v["sessions"][0]["project"], "app");

        assert_eq!(call(port, "POST", "/api/decide", Some(&token), r#"{"id":1,"decision":"maybe"}"#).0, 400);
        let (_, body) = call(port, "POST", "/api/decide", Some(&token), &format!(r#"{{"id":{id},"decision":"allow"}}"#));
        assert_eq!(body, r#"{"ok":true}"#);
        assert_eq!(rx.recv().unwrap(), Decision::Allow);
        let (_, body) = call(port, "POST", "/api/decide", Some(&token), &format!(r#"{{"id":{id},"decision":"deny"}}"#));
        assert_eq!(body, r#"{"ok":false}"#, "已处理的不能再处理");
        server.stop();
    }

    #[test]
    fn hides_details_in_privacy_mode_and_long_polls() {
        let (shared, _, _) = test_shared(true);
        shared.settings.write().unwrap().hide_details = true;
        let token = shared.settings().phone_token;
        let server = PhoneServer::start(shared.clone(), 0).unwrap();
        let req = serde_json::json!({ "hook_event_name": "PermissionRequest", "session_id": "a", "tool_name": "Bash", "tool_input": { "command": "cat ~/.ssh/id_rsa" } });
        let _ = shared.hub().open_pending(crate::hub::Source::Claude, &req, 0, 60_000);
        let (_, body) = call(server.port, "GET", "/api/state", Some(&token), "");
        assert!(!body.contains("id_rsa"));
        let v: Value = serde_json::from_str(&body).unwrap();
        let version = v["version"].as_u64().unwrap();
        // 长轮询:另一个线程制造变化后立刻返回
        let s2 = shared.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            s2.hub().apply(crate::hub::Source::Claude, &serde_json::json!({ "hook_event_name": "UserPromptSubmit", "session_id": "b" }), 1);
        });
        let start = Instant::now();
        let (_, body) = call(server.port, "GET", &format!("/api/state?since={version}"), Some(&token), "");
        assert!(start.elapsed() < Duration::from_secs(5));
        let v: Value = serde_json::from_str(&body).unwrap();
        assert!(v["version"].as_u64().unwrap() > version);
    }

    #[test]
    fn qr_and_ip() {
        let svg = qr_svg("http://192.168.1.5:47961/#abc").unwrap();
        assert!(svg.starts_with("<?xml") || svg.starts_with("<svg"));
        // 没联网时可能拿不到,能拿到就不是回环地址
        if let Some(ip) = lan_ip() {
            assert!(!ip.is_loopback());
        }
    }
}
