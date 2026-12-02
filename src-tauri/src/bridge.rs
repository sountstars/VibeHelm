//! 钩子桥:`vibehelm --hook codex`。Codex 只支持命令式钩子,它把事件 JSON 写到标准输入,
//! 这里转发给本机的指挥台,把响应(审批结果)原样打到标准输出。
//! 无论成功失败都以 0 退出:指挥台没开时助手照常工作,不会刷错误

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use crate::http::MAX_BODY;
use crate::server::{ENV_HEADER, MARKER, PORT};

/// 当前终端的信息(和 curl 钩子带的格式一样),用来「跳回终端」;去掉换行,免得拼坏请求头
fn terminal_env() -> String {
    let get = |k: &str| std::env::var(k).unwrap_or_default().replace(['\r', '\n', ';'], " ");
    format!("term={};bundle={};iterm={};tmux={}", get("TERM_PROGRAM"), get("__CFBundleIdentifier"), get("ITERM_SESSION_ID"), get("TMUX_PANE"))
}

/// 转发一条事件,返回指挥台的响应正文;任何失败都返回 None
pub fn forward(port: u16, source: &str, body: &[u8]) -> Option<String> {
    let event = serde_json::from_slice::<serde_json::Value>(body).ok()?.get("hook_event_name")?.as_str()?.to_string();
    // 审批要等人点,最多等 15 分钟;其它事件 5 秒
    let read_timeout = if event == "PermissionRequest" { Duration::from_secs(900) } else { Duration::from_secs(5) };
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(1)).ok()?;
    stream.set_read_timeout(Some(read_timeout)).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok()?;
    let head = format!(
        "POST /hook HTTP/1.1\r\nHost: 127.0.0.1\r\n{MARKER}: {source}\r\n{ENV_HEADER}: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        terminal_env(),
        body.len()
    );
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(body).ok()?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    let (status_line, rest) = text.split_once("\r\n")?;
    if status_line.split_whitespace().nth(1) != Some("200") {
        return None;
    }
    let (_, body) = rest.split_once("\r\n\r\n")?;
    Some(body.to_string())
}

/// 命令行入口:读标准输入、转发、打印响应
pub fn run(source: &str) {
    let mut body = Vec::new();
    let _ = std::io::stdin().take(MAX_BODY as u64).read_to_end(&mut body);
    if let Some(out) = forward(PORT, source, &body) {
        if !out.is_empty() {
            let mut stdout = std::io::stdout();
            let _ = stdout.write_all(out.as_bytes());
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::Decision;
    use crate::server::tests::{start_test, test_shared};

    #[test]
    fn forwards_events_and_approvals() {
        let (shared, _, _) = test_shared(true);
        let port = start_test(shared.clone());
        let out = forward(port, "codex", br#"{"hook_event_name":"SessionStart","session_id":"c1","cwd":"/w/cli","model":"gpt-5.5"}"#);
        assert_eq!(out.as_deref(), Some(""));
        let s = &shared.hub().snapshot().sessions[0];
        assert_eq!((s.key.as_str(), s.model.as_deref()), ("codex:c1", Some("gpt-5.5")));

        let s2 = shared.clone();
        let t = std::thread::spawn(move || forward(port, "codex", br#"{"hook_event_name":"PermissionRequest","session_id":"c1","tool_name":"shell","tool_input":{"command":["rm","x"]}}"#));
        let id = loop {
            if let Some(p) = s2.hub().snapshot().pending.first() {
                assert_eq!(p.summary, "rm x");
                break p.id;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        s2.decide(id, Decision::Deny);
        assert!(t.join().unwrap().unwrap().contains(r#""behavior":"deny""#));
    }

    #[test]
    fn fails_quietly() {
        // 端口上没人、正文不是 JSON:都返回 None,不报错
        assert_eq!(forward(1, "codex", br#"{"hook_event_name":"Stop"}"#), None);
        assert_eq!(forward(1, "codex", b"garbage"), None);
    }
}
