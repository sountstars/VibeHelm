//! 用量统计:读 Claude Code(~/.claude/projects/**.jsonl)和 Codex(~/.codex/sessions/**.jsonl)
//! 自己写在本机的会话记录,按「半小时 × 来源 × 模型 × 项目 × 会话」汇总 token。
//! 记录文件只会往后追加,所以每个文件记住读到哪了,下次只读新增的部分。金额由界面按价格表算

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use serde::Serialize;
use serde_json::Value;

use crate::hub::Source;

/// 每个统计桶的长度:半小时。界面按本地时区把桶归到天,半小时能照顾到 +5:30 这类时区
pub const BUCKET_SECS: u64 = 1800;
/// 单行超过这个长度直接跳过(粘贴的大文件、图片),用量行都很短
const MAX_LINE: usize = 4 * 1024 * 1024;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub input: u64,
    pub output: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
    pub cache_read: u64,
    pub reasoning: u64,
    pub tools: u64,
    pub requests: u64,
}

impl Counts {
    fn add(&mut self, o: &Counts) {
        self.input += o.input;
        self.output += o.output;
        self.cache_write_5m += o.cache_write_5m;
        self.cache_write_1h += o.cache_write_1h;
        self.cache_read += o.cache_read;
        self.reasoning += o.reasoning;
        self.tools += o.tools;
        self.requests += o.requests;
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Key {
    bucket: u64,
    source: Source,
    model: String,
    project: String,
    session: String,
}

#[derive(Clone, Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub source: Option<Source>,
    pub session: String,
    pub project: String,
    pub cwd: String,
    pub first_ms: u64,
    pub last_ms: u64,
    pub model: String,
    /// 最近一次请求占用的上下文 token
    pub context: u64,
    /// 模型上下文窗口(Codex 记录里有;Claude 由界面按模型推断)
    pub window: u64,
}

/// Codex 订阅额度的一个窗口(5 小时 / 每周)
#[derive(Clone, Serialize, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LimitWindow {
    pub used_percent: f64,
    pub window_minutes: u64,
    /// 重置时间(毫秒时间戳);没给为 0
    pub resets_at: u64,
}

#[derive(Clone, Serialize, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Limits {
    pub primary: Option<LimitWindow>,
    pub secondary: Option<LimitWindow>,
    pub plan: String,
    /// 这份额度信息是什么时候记录的
    pub at: u64,
}

/// Codex token_count 事件里的 rate_limits;字段名兼容新旧版本(resets_at 秒 / resets_in_seconds)
fn parse_limits(v: &Value, ts: u64) -> Option<Limits> {
    let window = |w: &Value| -> Option<LimitWindow> {
        let used = w.get("used_percent")?.as_f64()?;
        let resets_at = match (w.get("resets_at").and_then(Value::as_u64), w.get("resets_in_seconds").and_then(Value::as_u64)) {
            (Some(at), _) => at * 1000,
            (None, Some(secs)) => ts + secs * 1000,
            _ => 0,
        };
        Some(LimitWindow { used_percent: used, window_minutes: u(w, &["window_minutes"]), resets_at })
    };
    let primary = v.get("primary").and_then(window);
    let secondary = v.get("secondary").and_then(window);
    if primary.is_none() && secondary.is_none() {
        return None;
    }
    Some(Limits { primary, secondary, plan: s(v, "plan_type").to_string(), at: ts })
}

#[derive(Default)]
struct FileState {
    limits: Option<Limits>,
    offset: u64,
    /// Claude:同一条回复会拆成多行写入,按 消息 id + 请求 id 去重
    seen: HashSet<String>,
    /// Codex:用量是累计值,记住上一次的总数算增量
    codex_total: Option<Counts>,
    model: String,
    cwd: String,
    session: String,
    agg: HashMap<Key, Counts>,
    sessions: HashMap<String, SessionInfo>,
}

/// 「2026-02-10T05:19:42.815Z」「2026-02-10T13:19:42+08:00」→ 毫秒时间戳
pub fn parse_time(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = &s[19..];
    let mut ms = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits: String = frac.chars().take_while(char::is_ascii_digit).collect();
        rest = &frac[digits.len()..];
        ms = format!("{:0<3}", &digits[..digits.len().min(3)]).parse().ok()?;
    }
    let offset_min = match rest.chars().next() {
        None | Some('Z') | Some('z') => 0,
        Some(sign @ ('+' | '-')) => {
            let t = &rest[1..];
            let (oh, om) = (t.get(0..2)?.parse::<i64>().ok()?, t.get(3..5).or_else(|| t.get(2..4))?.parse::<i64>().ok()?);
            if sign == '+' { oh * 60 + om } else { -(oh * 60 + om) }
        }
        _ => return None,
    };
    // 公历日期 → 距 1970-01-01 的天数(Howard Hinnant 的 days_from_civil)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + se - offset_min * 60;
    u64::try_from(secs * 1000 + ms).ok()
}

fn basename(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
}

fn u(v: &Value, path: &[&str]) -> u64 {
    path.iter().try_fold(v, |acc, k| acc.get(k)).and_then(Value::as_u64).unwrap_or(0)
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

impl FileState {
    fn record(&mut self, source: Source, ts: u64, model: &str, counts: Counts, context: Option<(u64, u64)>) {
        let key = Key { bucket: ts / 1000 / BUCKET_SECS, source, model: model.to_string(), project: basename(&self.cwd), session: self.session.clone() };
        self.agg.entry(key).or_default().add(&counts);
        let info = self.sessions.entry(self.session.clone()).or_insert_with(|| SessionInfo {
            source: Some(source),
            session: self.session.clone(),
            first_ms: ts,
            ..Default::default()
        });
        info.project = basename(&self.cwd);
        info.cwd = self.cwd.clone();
        info.first_ms = info.first_ms.min(ts);
        if ts >= info.last_ms {
            info.last_ms = ts;
            if !model.is_empty() {
                info.model = model.to_string();
            }
            if let Some((ctx, window)) = context {
                info.context = ctx;
                info.window = window;
            }
        }
    }

    fn claude_line(&mut self, line: &str) {
        // 先用子串过滤:只有助手回复行带用量,其它大行(请求体、附件)不解析
        if !line.contains("\"usage\"") || !line.contains("\"assistant\"") {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        if s(&v, "type") != "assistant" {
            return;
        }
        let Some(msg) = v.get("message") else { return };
        let model = s(msg, "model");
        if model.is_empty() || model.starts_with('<') {
            return; // <synthetic> 之类的本地占位消息
        }
        let Some(ts) = parse_time(s(&v, "timestamp")) else { return };
        if !s(&v, "cwd").is_empty() {
            self.cwd = s(&v, "cwd").to_string();
        }
        let session = s(&v, "sessionId");
        if !session.is_empty() {
            self.session = session.to_string();
        }
        let tools = msg.get("content").and_then(Value::as_array).map(|c| c.iter().filter(|b| s(b, "type") == "tool_use").count() as u64).unwrap_or(0);
        let id = format!("{}:{}", s(msg, "id"), s(&v, "requestId"));
        let first = s(msg, "id").is_empty() || self.seen.insert(id);
        let usage = msg.get("usage").cloned().unwrap_or(Value::Null);
        let (w5, w1) = (u(&usage, &["cache_creation", "ephemeral_5m_input_tokens"]), u(&usage, &["cache_creation", "ephemeral_1h_input_tokens"]));
        let write_total = u(&usage, &["cache_creation_input_tokens"]);
        let counts = if first {
            Counts {
                input: u(&usage, &["input_tokens"]),
                output: u(&usage, &["output_tokens"]),
                // 没有细分时整笔按 5 分钟缓存算
                cache_write_5m: if w5 + w1 == 0 { write_total } else { w5 },
                cache_write_1h: w1,
                cache_read: u(&usage, &["cache_read_input_tokens"]),
                reasoning: u(&usage, &["output_tokens_details", "thinking_tokens"]),
                tools,
                requests: 1,
            }
        } else {
            // 重复行只补上它带的工具调用
            Counts { tools, ..Default::default() }
        };
        let context = u(&usage, &["input_tokens"]) + write_total + u(&usage, &["cache_read_input_tokens"]);
        self.record(Source::Claude, ts, model, counts, first.then_some((context, 0)));
    }

    fn codex_line(&mut self, line: &str) {
        let interesting = ["\"session_meta\"", "\"turn_context\"", "\"token_count\"", "\"function_call\"", "\"custom_tool_call\"", "\"local_shell_call\""];
        if !interesting.iter().any(|k| line.contains(k)) {
            return;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { return };
        let p = v.get("payload").cloned().unwrap_or(Value::Null);
        let ts = parse_time(s(&v, "timestamp"));
        match (s(&v, "type"), s(&p, "type")) {
            ("session_meta", _) => {
                self.session = s(&p, "id").to_string();
                self.cwd = s(&p, "cwd").to_string();
            }
            ("turn_context", _) => {
                if !s(&p, "model").is_empty() {
                    self.model = s(&p, "model").to_string();
                }
                if !s(&p, "cwd").is_empty() {
                    self.cwd = s(&p, "cwd").to_string();
                }
            }
            ("event_msg", "token_count") => {
                let Some(ts) = ts else { return };
                if let Some(l) = p.get("rate_limits").and_then(|r| parse_limits(r, ts)) {
                    if self.limits.as_ref().is_none_or(|old| old.at <= ts) {
                        self.limits = Some(l);
                    }
                }
                let Some(info) = p.get("info").filter(|i| !i.is_null()) else { return };
                let t = info.get("total_token_usage").cloned().unwrap_or(Value::Null);
                // OpenAI 的 input 包含缓存命中部分,拆开记
                let cached = u(&t, &["cached_input_tokens"]);
                let total = Counts {
                    input: u(&t, &["input_tokens"]).saturating_sub(cached),
                    output: u(&t, &["output_tokens"]),
                    cache_read: cached,
                    reasoning: u(&t, &["reasoning_output_tokens"]),
                    ..Default::default()
                };
                let prev = self.codex_total.unwrap_or_default();
                // 总数变小说明是新的计数周期(压缩上下文后),整笔算增量
                let reset = total.input + total.cache_read + total.output < prev.input + prev.cache_read + prev.output;
                let base = if reset { Counts::default() } else { prev };
                let delta = Counts {
                    input: total.input.saturating_sub(base.input),
                    output: total.output.saturating_sub(base.output),
                    cache_read: total.cache_read.saturating_sub(base.cache_read),
                    reasoning: total.reasoning.saturating_sub(base.reasoning),
                    requests: 1,
                    ..Default::default()
                };
                self.codex_total = Some(total);
                if delta.input + delta.output + delta.cache_read == 0 {
                    return; // 只是刷新额度信息的重复事件
                }
                let last = info.get("last_token_usage").cloned().unwrap_or(Value::Null);
                let context = u(&last, &["input_tokens"]);
                let window = u(info, &["model_context_window"]);
                let model = if self.model.is_empty() { "codex".to_string() } else { self.model.clone() };
                self.record(Source::Codex, ts, &model, delta, Some((context, window)));
            }
            ("response_item", "function_call" | "custom_tool_call" | "local_shell_call") => {
                if let Some(ts) = ts {
                    let model = if self.model.is_empty() { "codex".to_string() } else { self.model.clone() };
                    self.record(Source::Codex, ts, &model, Counts { tools: 1, ..Default::default() }, None);
                }
            }
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct Scanner {
    files: HashMap<PathBuf, (Source, FileState)>,
}

/// 递归找 .jsonl,最多 5 层;跳过太久没改过的文件
fn collect(dir: &Path, depth: u32, since: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            if depth < 5 {
                collect(&path, depth + 1, since, out);
            }
        } else if path.extension().is_some_and(|x| x == "jsonl") && meta.modified().is_ok_and(|m| m >= since) {
            out.push(path);
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// 字典:记录里用下标引用,减小传给界面的数据量
    pub models: Vec<String>,
    pub projects: Vec<String>,
    pub sessions: Vec<String>,
    /// [桶, 来源(0=claude 1=codex), 模型, 项目, 会话, input, output, 缓存写5分钟, 缓存写1小时, 缓存读, 推理, 工具调用, 请求数]
    pub rows: Vec<[u64; 13]>,
    pub session_info: Vec<SessionInfo>,
    /// Codex 订阅额度(最近一次记录);API Key 方式登录时没有
    pub codex_limits: Option<Limits>,
    pub files: usize,
    pub millis: u64,
}

impl Scanner {
    fn scan_file(path: &Path, source: Source, state: &mut FileState) {
        let Ok(meta) = fs::metadata(path) else { return };
        if meta.len() < state.offset {
            // 文件被截短或重写:从头来
            *state = FileState::default();
        }
        if meta.len() == state.offset {
            return;
        }
        let Ok(mut f) = File::open(path) else { return };
        if f.seek(SeekFrom::Start(state.offset)).is_err() {
            return;
        }
        let mut reader = BufReader::with_capacity(256 * 1024, f);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let Ok(n) = reader.read_until(b'\n', &mut buf) else { break };
            if n == 0 || buf.last() != Some(&b'\n') {
                break; // 文件末尾半行:等写完了下次再读
            }
            state.offset += n as u64;
            if n > MAX_LINE {
                continue;
            }
            let line = String::from_utf8_lossy(&buf);
            // 只认得 Claude Code 和 Codex 的记录格式;其它助手只做实时状态,不统计用量
            match source {
                Source::Codex => state.codex_line(&line),
                _ => state.claude_line(&line),
            }
        }
    }

    /// 扫描 roots 下最近 days 天改过的记录文件,汇总最近 days 天的用量
    pub fn report(&mut self, roots: &[(Source, PathBuf)], days: u32, now_ms: u64) -> Report {
        let started = Instant::now();
        let since = SystemTime::now() - std::time::Duration::from_secs(u64::from(days) * 86_400);
        let mut paths = Vec::new();
        for (source, root) in roots {
            let mut found = Vec::new();
            collect(root, 0, since, &mut found);
            paths.extend(found.into_iter().map(|p| (*source, p)));
        }
        for (source, path) in &paths {
            let (_, state) = self.files.entry(path.clone()).or_insert_with(|| (*source, FileState::default()));
            Self::scan_file(path, *source, state);
        }
        let min_bucket = (now_ms / 1000).saturating_sub(u64::from(days) * 86_400) / BUCKET_SECS;
        let mut merged: HashMap<Key, Counts> = HashMap::new();
        let mut sessions: HashMap<String, SessionInfo> = HashMap::new();
        for (_, state) in self.files.values() {
            for (k, c) in &state.agg {
                if k.bucket >= min_bucket {
                    merged.entry(k.clone()).or_default().add(c);
                }
            }
            for (id, info) in &state.sessions {
                if info.last_ms / 1000 / BUCKET_SECS >= min_bucket {
                    let e = sessions.entry(id.clone()).or_insert_with(|| info.clone());
                    if info.last_ms > e.last_ms {
                        *e = SessionInfo { first_ms: e.first_ms.min(info.first_ms), ..info.clone() };
                    } else {
                        e.first_ms = e.first_ms.min(info.first_ms);
                    }
                }
            }
        }
        let dict = |list: &mut Vec<String>, map: &mut HashMap<String, u64>, v: &str| -> u64 {
            *map.entry(v.to_string()).or_insert_with(|| {
                list.push(v.to_string());
                (list.len() - 1) as u64
            })
        };
        let (mut models, mut projects, mut session_ids) = (Vec::new(), Vec::new(), Vec::new());
        let (mut mi, mut pi, mut si) = (HashMap::new(), HashMap::new(), HashMap::new());
        let mut rows: Vec<[u64; 13]> = merged
            .iter()
            .map(|(k, c)| {
                [
                    k.bucket,
                    u64::from(k.source == Source::Codex),
                    dict(&mut models, &mut mi, &k.model),
                    dict(&mut projects, &mut pi, &k.project),
                    dict(&mut session_ids, &mut si, &k.session),
                    c.input,
                    c.output,
                    c.cache_write_5m,
                    c.cache_write_1h,
                    c.cache_read,
                    c.reasoning,
                    c.tools,
                    c.requests,
                ]
            })
            .collect();
        rows.sort_unstable();
        let codex_limits = self.files.values().filter_map(|(_, st)| st.limits.clone()).max_by_key(|l| l.at);
        let mut session_info: Vec<SessionInfo> = sessions.into_values().collect();
        session_info.sort_by_key(|i| std::cmp::Reverse(i.last_ms));
        Report { models, projects, sessions: session_ids, rows, session_info, codex_limits, files: paths.len(), millis: started.elapsed().as_millis() as u64 }
    }
}

/// 默认的扫描位置(跟随 CLAUDE_CONFIG_DIR / CODEX_HOME)
pub fn default_roots() -> Vec<(Source, PathBuf)> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".claude")));
    let codex = std::env::var_os("CODEX_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| home.as_ref().map(|h| h.join(".codex")));
    let mut roots = Vec::new();
    if let Some(c) = claude {
        roots.push((Source::Claude, c.join("projects")));
    }
    if let Some(c) = codex {
        roots.push((Source::Codex, c.join("sessions")));
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parses_times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-02-10T05:19:42.815Z"), Some(1_770_700_782_815));
        assert_eq!(parse_time("2026-02-10T13:19:42.815+08:00"), Some(1_770_700_782_815));
        assert_eq!(parse_time("2024-02-29T12:00:00.5Z"), Some(1_709_208_000_500));
        assert_eq!(parse_time("nope"), None);
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vh-usage-{name}-{}", crate::settings::random_token()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn claude_line(id: &str, req: &str, ts: &str, input: u64, output: u64, tool: bool) -> String {
        let content = if tool { r#"[{"type":"tool_use","id":"t","name":"Bash","input":{}}]"# } else { r#"[{"type":"text","text":"ok"}]"# };
        format!(
            r#"{{"type":"assistant","timestamp":"{ts}","cwd":"/Users/me/shop","sessionId":"S1","requestId":"{req}","message":{{"id":"{id}","model":"claude-opus-5-5","content":{content},"usage":{{"input_tokens":{input},"output_tokens":{output},"cache_creation_input_tokens":300,"cache_creation":{{"ephemeral_5m_input_tokens":100,"ephemeral_1h_input_tokens":200}},"cache_read_input_tokens":1000,"output_tokens_details":{{"thinking_tokens":7}}}}}}}}"#
        )
    }

    fn total(r: &Report, col: usize) -> u64 {
        r.rows.iter().map(|row| row[col]).sum()
    }

    #[test]
    fn claude_dedupes_and_reads_incrementally() {
        let root = dir("claude");
        let proj = root.join("-Users-me-shop");
        fs::create_dir_all(&proj).unwrap();
        let file = proj.join("S1.jsonl");
        let now = parse_time("2026-12-01T12:00:00Z").unwrap();
        let mut f = File::create(&file).unwrap();
        // 同一条回复拆成两行(文字 + 工具调用),只记一次用量,但两行的工具调用都算
        writeln!(f, "{}", claude_line("m1", "r1", "2026-12-01T10:00:00Z", 10, 50, false)).unwrap();
        writeln!(f, "{}", claude_line("m1", "r1", "2026-12-01T10:00:01Z", 10, 50, true)).unwrap();
        writeln!(f, r#"{{"type":"user","message":{{"content":"hi"}}}}"#).unwrap();
        writeln!(f, r#"{{"type":"assistant","timestamp":"2026-12-01T10:00:02Z","message":{{"id":"x","model":"<synthetic>","usage":{{"input_tokens":99}}}}}}"#).unwrap();
        drop(f);
        let roots = vec![(Source::Claude, root.clone())];
        let mut sc = Scanner::default();
        let r = sc.report(&roots, 30, now);
        assert_eq!((total(&r, 5), total(&r, 6), total(&r, 7), total(&r, 8), total(&r, 9), total(&r, 10), total(&r, 11), total(&r, 12)), (10, 50, 100, 200, 1000, 7, 1, 1));
        assert_eq!(r.models, ["claude-opus-5-5"]);
        assert_eq!(r.projects, ["shop"]);
        assert_eq!(r.session_info[0].context, 10 + 300 + 1000);

        // 追加一条新回复,外加末尾一个没写完的半行
        let mut f = fs::OpenOptions::new().append(true).open(&file).unwrap();
        writeln!(f, "{}", claude_line("m2", "r2", "2026-12-01T11:00:00Z", 5, 20, false)).unwrap();
        write!(f, r#"{{"type":"assistant","#).unwrap();
        drop(f);
        let r = sc.report(&roots, 30, now);
        assert_eq!((total(&r, 5), total(&r, 6), total(&r, 12)), (15, 70, 2));
        assert_eq!(r.rows.len(), 2, "10 点和 11 点落在不同的半小时桶");

        // 超出统计天数的不算
        let r = sc.report(&roots, 1, now + 3 * 86_400_000);
        assert!(r.rows.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn codex_counts_deltas_and_tools() {
        let root = dir("codex");
        let day = root.join("2026/12/01");
        fs::create_dir_all(&day).unwrap();
        let tc = |ts: &str, input: u64, cached: u64, output: u64| {
            format!(
                r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"cached_input_tokens":{cached},"output_tokens":{output},"reasoning_output_tokens":1,"total_tokens":0}},"last_token_usage":{{"input_tokens":{input}}},"model_context_window":258400}}}}}}"#
            )
        };
        let lines = [
            r#"{"timestamp":"2026-12-01T09:00:00Z","type":"session_meta","payload":{"id":"C1","cwd":"/w/cli"}}"#.to_string(),
            r#"{"timestamp":"2026-12-01T09:00:01Z","type":"turn_context","payload":{"model":"gpt-5.5","cwd":"/w/cli"}}"#.to_string(),
            tc("2026-12-01T09:00:05Z", 1000, 800, 100),
            r#"{"timestamp":"2026-12-01T09:00:06Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#.to_string(),
            tc("2026-12-01T09:00:07Z", 1000, 800, 100),
            r#"{"timestamp":"2026-12-01T09:00:08Z","type":"response_item","payload":{"type":"function_call","name":"shell"}}"#.to_string(),
            tc("2026-12-01T09:00:09Z", 1500, 1100, 160),
            r#"{"timestamp":"2026-12-01T09:00:10Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":{"used_percent":42.5,"window_minutes":300,"resets_in_seconds":3600},"secondary":{"used_percent":12.0,"window_minutes":10080,"resets_at":1796200000},"plan_type":"plus"}}}"#.to_string(),
        ];
        fs::write(day.join("rollout-x.jsonl"), lines.join("\n") + "\n").unwrap();
        let mut sc = Scanner::default();
        let r = sc.report(&[(Source::Codex, root.clone())], 30, parse_time("2026-12-01T12:00:00Z").unwrap());
        // 输入去掉缓存部分;重复的总数不重复计
        assert_eq!((total(&r, 5), total(&r, 9), total(&r, 6), total(&r, 11), total(&r, 12)), (400, 1100, 160, 1, 2));
        assert_eq!(r.models, ["gpt-5.5"]);
        assert_eq!(r.rows[0][1], 1, "来源是 codex");
        let info = &r.session_info[0];
        assert_eq!((info.session.as_str(), info.project.as_str(), info.context, info.window), ("C1", "cli", 1500, 258_400));
        let l = r.codex_limits.as_ref().expect("没读到额度");
        let at = parse_time("2026-12-01T09:00:10Z").unwrap();
        assert_eq!(l.primary, Some(LimitWindow { used_percent: 42.5, window_minutes: 300, resets_at: at + 3_600_000 }));
        assert_eq!(l.secondary.as_ref().map(|w| w.resets_at), Some(1_796_200_000_000));
        assert_eq!(l.plan, "plus");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn missing_roots_are_fine() {
        let mut sc = Scanner::default();
        let r = sc.report(&[(Source::Claude, PathBuf::from("/definitely/not/here"))], 7, 0);
        assert_eq!((r.files, r.rows.len()), (0, 0));
    }
}

/// 在本机真实记录上跑一遍(只读),打印最近 7 天每天的 token 数,用来和别的统计工具对账。
/// 默认不跑:cargo test real_data -- --ignored --nocapture
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn real_data() {
        let roots: Vec<_> = default_roots().into_iter().filter(|(s, _)| *s == Source::Claude).collect();
        let now = crate::server::now_ms();
        let started = Instant::now();
        let r = Scanner::default().report(&roots, 7, now);
        let first = started.elapsed();
        let mut by_day: std::collections::BTreeMap<u64, [u64; 5]> = Default::default();
        // 按 UTC+8 归天
        for row in &r.rows {
            let day = (row[0] * BUCKET_SECS + 8 * 3600) / 86_400;
            let e = by_day.entry(day).or_default();
            for (i, col) in [5, 6, 7, 9].iter().enumerate() {
                e[i] += row[*col];
            }
            e[2] += row[8];
            e[4] += row[12];
        }
        for (day, v) in &by_day {
            println!("day={day} input={} output={} cache_write={} cache_read={} requests={}", v[0], v[1], v[2], v[3], v[4]);
        }
        let mut sc = Scanner::default();
        sc.report(&roots, 7, now);
        let again = Instant::now();
        sc.report(&roots, 7, now);
        println!("files={} first_scan={:?} incremental={:?}", r.files, first, again.elapsed());
    }
}
