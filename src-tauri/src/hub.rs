//! 会话状态中心:把 Claude Code / Codex 钩子发来的事件归并成「每个会话现在在干什么」,
//! 并管理等待审批的请求。纯逻辑、不碰网络,所有时间都由调用方传入,方便单测

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};

use serde::Serialize;
use serde_json::Value;

/// 干活中超过这么久没有任何事件,当它已经停了(终端被直接关掉时收不到结束事件)
pub const WORKING_STALE_MS: u64 = 20 * 60_000;
/// 结束的会话在列表里再留这么久,方便看一眼结果
pub const ENDED_KEEP_MS: u64 = 5 * 60_000;
/// 空闲会话超过这么久没动静就从列表里拿掉
pub const IDLE_KEEP_MS: u64 = 12 * 3_600_000;
/// 摘要、提示词等展示用文字的最大字符数
const TEXT_LIMIT: usize = 240;
/// 审批卡片里展示的工具参数最多这么多字符
const INPUT_LIMIT: usize = 4_000;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Claude,
    Codex,
}

impl Source {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    /// 等你下一条指令
    Idle,
    Working,
    /// 等你确认权限
    Waiting,
    Ended,
}

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub key: String,
    pub source: Source,
    pub id: String,
    pub cwd: String,
    /// cwd 的最后一级目录名
    pub project: String,
    pub transcript: Option<String>,
    pub model: Option<String>,
    pub title: Option<String>,
    pub phase: Phase,
    /// 正在 / 最近用的工具
    pub tool: Option<String>,
    /// 工具的关键参数摘要:命令、文件路径、网址
    pub detail: Option<String>,
    /// 最近一次你发给它的指令
    pub prompt: Option<String>,
    /// 最近一次回复的结尾
    pub reply: Option<String>,
    pub error: Option<String>,
    pub started_at: u64,
    pub updated_at: u64,
    /// 这一轮开始的时间(收到指令时)
    pub turn_started_at: Option<u64>,
    pub tools: u32,
    pub turns: u32,
}

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Pending {
    pub id: u64,
    pub session_key: String,
    pub source: Source,
    pub project: String,
    pub tool: String,
    /// 一句话说明要做什么,如命令本身、要改的文件
    pub summary: String,
    /// 完整参数(截断),审批前可以展开看
    pub input: String,
    pub created_at: u64,
    pub deadline: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Decision {
    Allow,
    Deny,
    /// 不在指挥台处理,交回终端里由助手自己弹确认
    Pass,
}

impl Decision {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "allow" => Some(Self::Allow),
            "deny" => Some(Self::Deny),
            "pass" => Some(Self::Pass),
            _ => None,
        }
    }
}

/// 需要提醒用户的变化,由界面决定要不要弹系统通知
#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Notice {
    #[serde(rename_all = "camelCase")]
    Waiting { session_key: String, project: String, source: Source, tool: String, summary: String },
    #[serde(rename_all = "camelCase")]
    Done { session_key: String, project: String, source: Source, millis: u64, reply: Option<String> },
    #[serde(rename_all = "camelCase")]
    Failed { session_key: String, project: String, source: Source, error: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: u64,
    pub sessions: Vec<Session>,
    pub pending: Vec<Pending>,
}

#[derive(Default)]
pub struct Hub {
    sessions: HashMap<String, Session>,
    pending: Vec<(Pending, Sender<Decision>)>,
    next_id: u64,
    version: u64,
}

/// 按字符截断,不会切坏中文
pub fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn basename(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}

/// 工具参数的一句话摘要:命令、文件、网址、搜索词;都没有就取第一个字符串参数
pub fn summarize(tool: &str, input: &Value) -> Option<String> {
    let pick = |keys: &[&str]| keys.iter().find_map(|k| text(input, k));
    let found = match tool {
        "Bash" | "shell" | "local_shell" | "exec_command" => pick(&["command", "cmd"]).or_else(|| {
            // Codex 的命令可能是数组
            input.get("command").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        }),
        "Edit" | "MultiEdit" | "Write" | "Read" | "NotebookEdit" | "apply_patch" => pick(&["file_path", "notebook_path", "path"]),
        "WebFetch" => pick(&["url"]),
        "WebSearch" | "Grep" | "Glob" => pick(&["query", "pattern"]),
        "Task" | "Agent" => pick(&["description", "prompt"]),
        _ => None,
    };
    found
        .or_else(|| input.as_object()?.values().find_map(|v| v.as_str().map(String::from)))
        .map(|s| clip(&s.replace('\n', " "), TEXT_LIMIT))
}

impl Hub {
    fn touch(&mut self) {
        self.version += 1;
    }

    fn session_mut(&mut self, source: Source, payload: &Value, now: u64) -> &mut Session {
        let id = text(payload, "session_id").unwrap_or_else(|| "default".into());
        let key = format!("{}:{id}", source.as_str());
        let cwd = text(payload, "cwd");
        let session = self.sessions.entry(key.clone()).or_insert_with(|| Session {
            key,
            source,
            id,
            cwd: String::new(),
            project: String::new(),
            transcript: None,
            model: None,
            title: None,
            phase: Phase::Idle,
            tool: None,
            detail: None,
            prompt: None,
            reply: None,
            error: None,
            started_at: now,
            updated_at: now,
            turn_started_at: None,
            tools: 0,
            turns: 0,
        });
        if let Some(cwd) = cwd {
            session.project = basename(&cwd);
            session.cwd = cwd;
        }
        if let Some(t) = text(payload, "transcript_path") {
            session.transcript = Some(t);
        }
        if let Some(m) = text(payload, "model") {
            session.model = Some(m);
        }
        if let Some(t) = text(payload, "session_title") {
            session.title = Some(clip(&t, 80));
        }
        session.updated_at = now;
        if session.phase == Phase::Ended {
            // 结束后又来了事件(如 /resume):当作重新开始
            session.phase = Phase::Idle;
        }
        session
    }

    fn has_pending(&self, key: &str) -> bool {
        self.pending.iter().any(|(p, _)| p.session_key == key)
    }

    /// 收一条钩子事件,返回需要提醒的变化
    pub fn apply(&mut self, source: Source, payload: &Value, now: u64) -> Vec<Notice> {
        let Some(name) = text(payload, "hook_event_name") else { return Vec::new() };
        let mut notices = Vec::new();
        let tool_name = text(payload, "tool_name");
        let input = payload.get("tool_input").cloned().unwrap_or(Value::Null);
        let s = self.session_mut(source, payload, now);
        match name.as_str() {
            "SessionStart" => {
                if s.phase != Phase::Working {
                    s.phase = Phase::Idle;
                }
            }
            "UserPromptSubmit" => {
                s.phase = Phase::Working;
                s.turn_started_at = Some(now);
                s.turns += 1;
                s.error = None;
                s.prompt = text(payload, "prompt").map(|p| clip(&p.replace('\n', " "), TEXT_LIMIT));
                s.tool = None;
                s.detail = None;
            }
            "PreToolUse" => {
                if s.phase != Phase::Waiting {
                    s.phase = Phase::Working;
                }
                if let Some(t) = &tool_name {
                    s.detail = summarize(t, &input);
                }
                s.tool = tool_name;
            }
            "PostToolUse" | "PostToolUseFailure" => {
                s.phase = Phase::Working;
                s.tools += 1;
            }
            "PermissionRequest" => {
                // 指挥台接管审批时由 open_pending 处理;这里只记状态
                s.phase = Phase::Waiting;
                if let Some(t) = &tool_name {
                    s.detail = summarize(t, &input);
                }
                s.tool = tool_name;
            }
            "Notification" => {
                let kind = text(payload, "notification_type").unwrap_or_default();
                let message = text(payload, "message").unwrap_or_default();
                let permission = kind == "permission_prompt" || (kind.is_empty() && message.to_lowercase().contains("permission"));
                if permission {
                    s.phase = Phase::Waiting;
                    let key = s.key.clone();
                    let (project, tool, summary) = (s.project.clone(), s.tool.clone().unwrap_or_default(), s.detail.clone().unwrap_or(message));
                    // 已经在指挥台里排队审批的,别再提醒一次
                    if !self.has_pending(&key) {
                        notices.push(Notice::Waiting { session_key: key, project, source, tool, summary: clip(&summary, TEXT_LIMIT) });
                    }
                } else if kind == "idle_prompt" && s.phase != Phase::Waiting {
                    s.phase = Phase::Idle;
                }
            }
            "Stop" => {
                let was_busy = matches!(s.phase, Phase::Working | Phase::Waiting);
                s.phase = Phase::Idle;
                s.reply = text(payload, "last_assistant_message").map(|m| clip(&m.replace('\n', " "), TEXT_LIMIT));
                let millis = s.turn_started_at.map(|t| now.saturating_sub(t)).unwrap_or(0);
                s.turn_started_at = None;
                if was_busy {
                    notices.push(Notice::Done { session_key: s.key.clone(), project: s.project.clone(), source, millis, reply: s.reply.clone() });
                }
            }
            "StopFailure" => {
                s.phase = Phase::Idle;
                s.turn_started_at = None;
                let error = text(payload, "error").or_else(|| text(payload, "message")).unwrap_or_else(|| "请求失败".into());
                s.error = Some(clip(&error, TEXT_LIMIT));
                notices.push(Notice::Failed { session_key: s.key.clone(), project: s.project.clone(), source, error: clip(&error, TEXT_LIMIT) });
            }
            "SessionEnd" => {
                s.phase = Phase::Ended;
                s.turn_started_at = None;
                let key = s.key.clone();
                self.resolve_session(&key, Decision::Pass);
            }
            _ => {}
        }
        self.touch();
        notices
    }

    /// 登记一条待审批请求;返回编号和等结果用的接收端
    pub fn open_pending(&mut self, source: Source, payload: &Value, now: u64, timeout_ms: u64) -> (u64, Receiver<Decision>, Notice) {
        self.next_id += 1;
        let id = self.next_id;
        let tool = text(payload, "tool_name").unwrap_or_else(|| "工具".into());
        let input = payload.get("tool_input").cloned().unwrap_or(Value::Null);
        let s = self.session_mut(source, payload, now);
        s.phase = Phase::Waiting;
        s.tool = Some(tool.clone());
        s.detail = summarize(&tool, &input);
        let pending = Pending {
            id,
            session_key: s.key.clone(),
            source,
            project: s.project.clone(),
            tool: tool.clone(),
            summary: s.detail.clone().unwrap_or_default(),
            input: clip(&serde_json::to_string_pretty(&input).unwrap_or_default(), INPUT_LIMIT),
            created_at: now,
            deadline: now + timeout_ms,
        };
        let notice = Notice::Waiting { session_key: pending.session_key.clone(), project: pending.project.clone(), source, tool, summary: pending.summary.clone() };
        let (tx, rx) = channel();
        self.pending.push((pending, tx));
        self.touch();
        (id, rx, notice)
    }

    /// 处理一条待审批请求;编号不存在(已超时、已处理)返回 false
    pub fn decide(&mut self, id: u64, decision: Decision) -> bool {
        let Some(i) = self.pending.iter().position(|(p, _)| p.id == id) else { return false };
        let (p, tx) = self.pending.remove(i);
        let _ = tx.send(decision);
        if let Some(s) = self.sessions.get_mut(&p.session_key) {
            if decision != Decision::Pass && !self.pending.iter().any(|(q, _)| q.session_key == p.session_key) {
                s.phase = Phase::Working;
            }
        }
        self.touch();
        true
    }

    /// 等待方超时或连接断开:不再等它
    pub fn drop_pending(&mut self, id: u64) {
        let before = self.pending.len();
        self.pending.retain(|(p, _)| p.id != id);
        if self.pending.len() != before {
            self.touch();
        }
    }

    /// 把某个会话的待审批全部按同一决定处理掉(会话结束时用)
    fn resolve_session(&mut self, key: &str, decision: Decision) {
        let ids: Vec<u64> = self.pending.iter().filter(|(p, _)| p.session_key == key).map(|(p, _)| p.id).collect();
        for id in ids {
            self.decide(id, decision);
        }
    }

    /// 清理过期状态;有变化返回 true
    pub fn tidy(&mut self, now: u64) -> bool {
        let before = self.version;
        let mut removed = Vec::new();
        for s in self.sessions.values_mut() {
            let idle_for = now.saturating_sub(s.updated_at);
            if s.phase == Phase::Working && idle_for > WORKING_STALE_MS {
                s.phase = Phase::Idle;
                s.turn_started_at = None;
                self.version += 1;
            }
            let keep = match s.phase {
                Phase::Ended => ENDED_KEEP_MS,
                Phase::Idle => IDLE_KEEP_MS,
                _ => u64::MAX,
            };
            if idle_for > keep {
                removed.push(s.key.clone());
            }
        }
        for key in removed {
            self.resolve_session(&key, Decision::Pass);
            self.sessions.remove(&key);
            self.version += 1;
        }
        self.version != before
    }

    pub fn clear(&mut self) {
        for (_, tx) in self.pending.drain(..) {
            let _ = tx.send(Decision::Pass);
        }
        self.sessions.clear();
        self.touch();
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn snapshot(&self) -> Snapshot {
        let rank = |p: Phase| match p {
            Phase::Waiting => 0,
            Phase::Working => 1,
            Phase::Idle => 2,
            Phase::Ended => 3,
        };
        let mut sessions: Vec<Session> = self.sessions.values().cloned().collect();
        sessions.sort_by(|a, b| rank(a.phase).cmp(&rank(b.phase)).then(b.updated_at.cmp(&a.updated_at)));
        Snapshot { version: self.version, sessions, pending: self.pending.iter().map(|(p, _)| p.clone()).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ev(name: &str, extra: Value) -> Value {
        let mut v = json!({ "hook_event_name": name, "session_id": "s1", "cwd": "/Users/me/code/shop", "transcript_path": "/t.jsonl" });
        if let (Some(o), Some(e)) = (v.as_object_mut(), extra.as_object()) {
            for (k, val) in e {
                o.insert(k.clone(), val.clone());
            }
        }
        v
    }

    fn phase(hub: &Hub) -> Phase {
        hub.snapshot().sessions[0].phase
    }

    #[test]
    fn turn_lifecycle_and_done_notice() {
        let mut hub = Hub::default();
        hub.apply(Source::Claude, &ev("SessionStart", json!({ "model": "claude-opus-5-5", "source": "startup" })), 0);
        assert_eq!(phase(&hub), Phase::Idle);
        hub.apply(Source::Claude, &ev("UserPromptSubmit", json!({ "prompt": "修一下登录\n的 bug" })), 1_000);
        let s = &hub.snapshot().sessions[0];
        assert_eq!((s.phase, s.project.as_str(), s.prompt.as_deref()), (Phase::Working, "shop", Some("修一下登录 的 bug")));
        hub.apply(Source::Claude, &ev("PreToolUse", json!({ "tool_name": "Bash", "tool_input": { "command": "npm test" } })), 2_000);
        assert_eq!(hub.snapshot().sessions[0].detail.as_deref(), Some("npm test"));
        hub.apply(Source::Claude, &ev("PostToolUse", json!({ "tool_name": "Bash" })), 3_000);
        let n = hub.apply(Source::Claude, &ev("Stop", json!({ "last_assistant_message": "修好了" })), 61_000);
        assert_eq!(n, vec![Notice::Done { session_key: "claude:s1".into(), project: "shop".into(), source: Source::Claude, millis: 60_000, reply: Some("修好了".into()) }]);
        let s = &hub.snapshot().sessions[0];
        assert_eq!((s.phase, s.tools, s.turns), (Phase::Idle, 1, 1));
        // 空闲时重复的 Stop 不再提醒
        assert!(hub.apply(Source::Claude, &ev("Stop", json!({})), 62_000).is_empty());
    }

    #[test]
    fn approval_allow_deny_and_pass() {
        let mut hub = Hub::default();
        hub.apply(Source::Claude, &ev("UserPromptSubmit", json!({})), 0);
        let req = ev("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "rm -rf build" } }));
        let (id, rx, notice) = hub.open_pending(Source::Claude, &req, 10, 60_000);
        assert!(matches!(notice, Notice::Waiting { ref summary, .. } if summary == "rm -rf build"));
        let snap = hub.snapshot();
        assert_eq!((snap.pending.len(), snap.sessions[0].phase, snap.pending[0].deadline), (1, Phase::Waiting, 60_010));
        assert!(hub.decide(id, Decision::Allow));
        assert_eq!(rx.recv().unwrap(), Decision::Allow);
        assert_eq!(phase(&hub), Phase::Working);
        assert!(!hub.decide(id, Decision::Deny), "处理过的不能再处理");

        let (id2, rx2, _) = hub.open_pending(Source::Claude, &req, 20, 60_000);
        hub.decide(id2, Decision::Pass);
        assert_eq!(rx2.recv().unwrap(), Decision::Pass);
        assert_eq!(phase(&hub), Phase::Waiting, "交回终端后仍在等用户");
    }

    #[test]
    fn notification_does_not_double_alert_pending() {
        let mut hub = Hub::default();
        let req = ev("PermissionRequest", json!({ "tool_name": "Write", "tool_input": { "file_path": "/a/b.ts", "content": "x" } }));
        let (_id, _rx, _) = hub.open_pending(Source::Claude, &req, 0, 60_000);
        let n = hub.apply(Source::Claude, &ev("Notification", json!({ "notification_type": "permission_prompt", "message": "Claude needs your permission" })), 5);
        assert!(n.is_empty());
        // 没走指挥台审批的会话:提醒一次
        let other = json!({ "hook_event_name": "Notification", "session_id": "s2", "cwd": "/x/api", "notification_type": "permission_prompt", "message": "needs permission" });
        let n = hub.apply(Source::Claude, &other, 6);
        assert!(matches!(&n[..], [Notice::Waiting { project, .. }] if project == "api"));
    }

    #[test]
    fn session_end_releases_pending_and_tidy_removes() {
        let mut hub = Hub::default();
        let req = ev("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "ls" } }));
        let (_id, rx, _) = hub.open_pending(Source::Claude, &req, 0, 60_000);
        hub.apply(Source::Claude, &ev("SessionEnd", json!({ "reason": "prompt_input_exit" })), 100);
        assert_eq!(rx.recv().unwrap(), Decision::Pass);
        assert!(hub.snapshot().pending.is_empty());
        assert_eq!(phase(&hub), Phase::Ended);
        assert!(!hub.tidy(100 + ENDED_KEEP_MS));
        assert!(hub.tidy(101 + ENDED_KEEP_MS));
        assert!(hub.snapshot().sessions.is_empty());
    }

    #[test]
    fn stale_working_becomes_idle() {
        let mut hub = Hub::default();
        hub.apply(Source::Codex, &ev("UserPromptSubmit", json!({})), 0);
        assert!(hub.tidy(WORKING_STALE_MS + 1));
        assert_eq!(phase(&hub), Phase::Idle);
        assert_eq!(hub.snapshot().sessions[0].key, "codex:s1");
    }

    #[test]
    fn failure_and_ordering() {
        let mut hub = Hub::default();
        hub.apply(Source::Claude, &json!({ "hook_event_name": "UserPromptSubmit", "session_id": "a", "cwd": "/p/one" }), 0);
        let n = hub.apply(Source::Claude, &json!({ "hook_event_name": "StopFailure", "session_id": "a", "error": "rate_limit" }), 5);
        assert!(matches!(&n[..], [Notice::Failed { error, .. }] if error == "rate_limit"));
        hub.apply(Source::Claude, &json!({ "hook_event_name": "UserPromptSubmit", "session_id": "b", "cwd": "/p/two" }), 10);
        let req = json!({ "hook_event_name": "PermissionRequest", "session_id": "c", "cwd": "/p/three", "tool_name": "Bash", "tool_input": {} });
        let _keep = hub.open_pending(Source::Claude, &req, 20, 1000);
        let order: Vec<String> = hub.snapshot().sessions.iter().map(|s| s.project.clone()).collect();
        assert_eq!(order, ["three", "two", "one"], "等确认 > 干活中 > 空闲");
    }

    #[test]
    fn summaries_and_clipping() {
        assert_eq!(summarize("Edit", &json!({ "file_path": "/src/a.ts", "old_string": "x" })).as_deref(), Some("/src/a.ts"));
        assert_eq!(summarize("shell", &json!({ "command": ["git", "status"] })).as_deref(), Some("git status"));
        assert_eq!(summarize("mcp__x__y", &json!({ "q": "天气" })).as_deref(), Some("天气"));
        assert_eq!(summarize("Bash", &json!({})), None);
        assert_eq!(clip("一二三四五", 3), "一二三…");
        assert_eq!(basename("C:\\work\\proj\\"), "proj");
        assert_eq!(Source::parse(" Codex "), Some(Source::Codex));
        assert_eq!(Decision::parse("pass"), Some(Decision::Pass));
    }
}
