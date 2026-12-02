//! 手机推送:有请求等你确认、任务干完、出错时,推到 Bark / 企业微信 / 飞书 / 钉钉 / Telegram / ntfy / 自定义 webhook。
//! 每个渠道怎么拼请求是纯函数(build),发送(send)单独做,方便测试

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Channel {
    /// bark / wecom / feishu / dingtalk / telegram / ntfy / webhook
    pub kind: String,
    /// 推送地址:Bark 的设备链接、机器人 webhook、ntfy 主题地址;Telegram 填机器人 token
    pub target: String,
    /// Telegram 的 chat_id
    pub extra: String,
    pub enabled: bool,
}

pub struct Message {
    pub title: String,
    pub body: String,
    /// 点推送打开的链接(开了手机审批时是审批网页)
    pub url: Option<String>,
    /// 等你确认的推送:更醒目(Bark 时效性通知、ntfy 高优先级)
    pub urgent: bool,
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub url: String,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

fn http_url(s: &str, what: &str) -> Result<String, String> {
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(s.trim_end_matches('/').to_string())
    } else {
        Err(format!("{what}要以 https:// 开头"))
    }
}

/// 纯文本正文:标题 + 内容 + 链接
fn plain(m: &Message) -> String {
    let mut t = format!("{}\n{}", m.title, m.body);
    if let Some(u) = &m.url {
        t.push_str(&format!("\n{u}"));
    }
    t
}

pub fn build(ch: &Channel, m: &Message) -> Result<Request, String> {
    let json_req = |url: String, body: serde_json::Value| Request { url, content_type: "application/json", headers: Vec::new(), body: body.to_string() };
    match ch.kind.as_str() {
        // Bark:填 App 里复制的链接 https://api.day.app/你的key(自建服务器也行)
        "bark" => {
            let base = http_url(&ch.target, "Bark 链接")?;
            let mut body = json!({ "title": m.title, "body": m.body, "group": "VibeHelm", "level": if m.urgent { "timeSensitive" } else { "active" } });
            if let Some(u) = &m.url {
                body["url"] = json!(u);
            }
            Ok(json_req(base, body))
        }
        "wecom" => {
            let url = http_url(&ch.target, "企业微信机器人地址")?;
            let link = m.url.as_ref().map(|u| format!("\n[去审批]({u})")).unwrap_or_default();
            Ok(json_req(url, json!({ "msgtype": "markdown", "markdown": { "content": format!("**{}**\n{}{link}", m.title, m.body) } })))
        }
        "feishu" => Ok(json_req(http_url(&ch.target, "飞书机器人地址")?, json!({ "msg_type": "text", "content": { "text": plain(m) } }))),
        // 钉钉机器人要设「自定义关键词」,填「指挥台」即可(每条推送标题都带)
        "dingtalk" => Ok(json_req(http_url(&ch.target, "钉钉机器人地址")?, json!({ "msgtype": "text", "text": { "content": plain(m) } }))),
        "telegram" => {
            let token = ch.target.trim();
            if token.is_empty() || !token.contains(':') || token.contains('/') {
                return Err("Telegram 机器人 token 格式不对(形如 123456:ABC-…)".into());
            }
            if ch.extra.trim().is_empty() {
                return Err("请填写 Telegram 的 chat_id".into());
            }
            Ok(json_req(format!("https://api.telegram.org/bot{token}/sendMessage"), json!({ "chat_id": ch.extra.trim(), "text": plain(m), "disable_web_page_preview": true })))
        }
        "ntfy" => {
            let url = http_url(&ch.target, "ntfy 主题地址")?;
            // 请求头只能放 ASCII:中文标题按 RFC 2047 编码
            let mut headers = vec![("Title", encode_header(&m.title)), ("Priority", if m.urgent { "high".into() } else { "default".into() }), ("Tags", "robot".into())];
            if let Some(u) = &m.url {
                headers.push(("Click", u.clone()));
            }
            Ok(Request { url, content_type: "text/plain; charset=utf-8", headers, body: m.body.clone() })
        }
        "webhook" => Ok(json_req(http_url(&ch.target, "webhook 地址")?, json!({ "app": "VibeHelm", "title": m.title, "body": m.body, "url": m.url, "urgent": m.urgent }))),
        other => Err(format!("不支持的推送渠道:{other}")),
    }
}

/// 非 ASCII 的请求头值用 =?UTF-8?B?…?= 编码
fn encode_header(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string();
    }
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b = s.as_bytes();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    format!("=?UTF-8?B?{out}?=")
}

/// 本机、局域网地址(自建的 Bark / ntfy)不走代理
fn is_local(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host).trim_matches(['[', ']']);
    host == "localhost"
        || host.ends_with(".local")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
            std::net::IpAddr::V6(v6) => v6.is_loopback(),
        })
}

pub fn send(req: &Request) -> Result<(), String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| format!("初始化 TLS 失败:{e}"))?;
    // 有的渠道(Telegram)在国内要走代理:沿用系统的 https_proxy 设置
    let agent = ureq::AgentBuilder::new().tls_connector(std::sync::Arc::new(tls)).timeout(Duration::from_secs(10)).try_proxy_from_env(!is_local(&req.url)).build();
    let mut call = agent.post(&req.url).set("Content-Type", req.content_type).set("User-Agent", concat!("VibeHelm/", env!("CARGO_PKG_VERSION")));
    for (k, v) in &req.headers {
        call = call.set(k, v);
    }
    match call.send_string(&req.body) {
        Ok(resp) => {
            // 企业微信、钉钉、飞书出错时也回 200,错误写在正文里
            let text = resp.into_string().unwrap_or_default();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or(serde_json::Value::Null);
            let code = v.get("errcode").or_else(|| v.get("code")).and_then(serde_json::Value::as_i64).unwrap_or(0);
            if code != 0 && code != 200 {
                let msg = v.get("errmsg").or_else(|| v.get("msg")).or_else(|| v.get("message")).and_then(serde_json::Value::as_str).unwrap_or("未知错误");
                return Err(format!("推送服务返回错误 {code}:{msg}"));
            }
            if v.get("ok") == Some(&serde_json::Value::Bool(false)) {
                return Err(format!("推送服务返回错误:{}", v.get("description").and_then(serde_json::Value::as_str).unwrap_or("未知错误")));
            }
            Ok(())
        }
        Err(ureq::Error::Status(code, resp)) => Err(format!("推送服务返回 {code}:{}", resp.into_string().unwrap_or_default().chars().take(120).collect::<String>())),
        Err(e) => Err(format!("推送失败:{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn msg() -> Message {
        Message { title: "shop 等你确认".into(), body: "Bash:npm test".into(), url: Some("http://192.168.1.5:47961/#tok".into()), urgent: true }
    }

    fn ch(kind: &str, target: &str, extra: &str) -> Channel {
        Channel { kind: kind.into(), target: target.into(), extra: extra.into(), enabled: true }
    }

    #[test]
    fn builds_each_channel() {
        let r = build(&ch("bark", "https://api.day.app/KEY/", ""), &msg()).unwrap();
        assert_eq!(r.url, "https://api.day.app/KEY");
        let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
        assert_eq!((v["level"].as_str(), v["url"].as_str()), (Some("timeSensitive"), Some("http://192.168.1.5:47961/#tok")));

        let r = build(&ch("wecom", "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=x", ""), &msg()).unwrap();
        assert!(r.body.contains("[去审批](http://192.168.1.5:47961/#tok)"));
        let r = build(&ch("feishu", "https://open.feishu.cn/open-apis/bot/v2/hook/x", ""), &msg()).unwrap();
        assert!(r.body.contains(r#""msg_type":"text""#));
        let r = build(&ch("dingtalk", "https://oapi.dingtalk.com/robot/send?access_token=x", ""), &msg()).unwrap();
        assert!(r.body.contains("shop 等你确认"));
        let r = build(&ch("telegram", "123456:ABC-def", "-1001"), &msg()).unwrap();
        assert_eq!(r.url, "https://api.telegram.org/bot123456:ABC-def/sendMessage");
        let r = build(&ch("ntfy", "https://ntfy.sh/my-topic", ""), &msg()).unwrap();
        assert_eq!(r.body, "Bash:npm test");
        assert!(r.headers.contains(&("Priority", "high".into())));
        assert!(r.headers.iter().all(|(_, v)| v.is_ascii()), "请求头只能是 ASCII");
        let r = build(&ch("webhook", "http://127.0.0.1:9/x", ""), &msg()).unwrap();
        assert!(r.body.contains(r#""app":"VibeHelm""#));
    }

    #[test]
    fn rejects_bad_config() {
        assert!(build(&ch("bark", "api.day.app/KEY", ""), &msg()).is_err());
        assert!(build(&ch("telegram", "nonsense", "1"), &msg()).is_err());
        assert!(build(&ch("telegram", "1:a", ""), &msg()).is_err());
        assert!(build(&ch("pigeon", "https://x", ""), &msg()).is_err());
    }

    #[test]
    fn local_addresses_skip_proxy() {
        assert!(is_local("http://127.0.0.1:8080/x"));
        assert!(is_local("http://192.168.1.10/push"));
        assert!(is_local("http://nas.local:2586/topic"));
        assert!(!is_local("https://api.day.app/KEY"));
        assert!(!is_local("https://8.8.8.8/x"));
    }

    #[test]
    fn header_encoding() {
        assert_eq!(encode_header("hi"), "hi");
        assert_eq!(encode_header("等"), "=?UTF-8?B?562J?=");
    }

    /// 本机起一个 HTTP 服务,确认真的发出去了、错误也能读出来
    fn serve_once(status: &'static str, reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/hook", l.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
            String::from_utf8_lossy(&buf[..n]).into_owned()
        });
        (url, h)
    }

    #[test]
    fn sends_and_reports_errors() {
        let (url, h) = serve_once("200 OK", r#"{"errcode":0}"#);
        send(&build(&ch("webhook", &url, ""), &msg()).unwrap()).unwrap();
        let raw = h.join().unwrap();
        assert!(raw.contains("POST /hook") && raw.contains("shop 等你确认"));

        let (url, _h) = serve_once("200 OK", r#"{"errcode":93000,"errmsg":"invalid webhook url"}"#);
        assert_eq!(send(&build(&ch("wecom", &url, ""), &msg()).unwrap()).unwrap_err(), "推送服务返回错误 93000:invalid webhook url");
        let (url, _h) = serve_once("404 Not Found", "nope");
        assert!(send(&build(&ch("webhook", &url, ""), &msg()).unwrap()).unwrap_err().contains("404"));
    }
}
