//! 设置:存在应用数据目录的 settings.json。Rust 端只关心审批、手机审批这些后端要用的项,
//! 界面自己的设置(主题、价格表…)放在 extra 里原样保存

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// 审批最长等多久(秒);要比写进助手配置里的钩子超时(900 秒)短,留出余量
pub const MAX_APPROVAL_SECS: u32 = 840;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 权限确认交给指挥台处理(关掉后只提醒,确认仍在终端里做)
    pub approvals: bool,
    /// 等你审批多久,超时就交回终端
    pub approval_timeout_secs: u32,
    /// 有会话等你确认时弹通知
    pub notify_waiting: bool,
    /// 一轮任务干完时弹通知
    pub notify_done: bool,
    /// 只有这一轮跑了这么多秒以上才通知「干完了」,免得简单问答也打扰
    pub notify_done_min_secs: u32,
    pub notify_failed: bool,
    /// 隐私:通知和手机网页里不显示命令、提示词等具体内容
    pub hide_details: bool,
    /// 手机推送渠道
    pub push: Vec<crate::push::Channel>,
    pub push_waiting: bool,
    pub push_done: bool,
    pub push_failed: bool,
    /// 全局快捷键:⌥⌘A 允许 / ⌥⌘D 拒绝最早的一条审批,⌥⌘V 打开主窗口
    pub hotkeys: bool,
    /// 启动时检查有没有新版本
    pub check_updates: bool,
    /// 手机审批:在局域网开一个网页
    pub phone_enabled: bool,
    pub phone_port: u16,
    /// 手机网页的访问口令,第一次启动随机生成
    pub phone_token: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            approvals: true,
            approval_timeout_secs: 300,
            notify_waiting: true,
            notify_done: true,
            notify_done_min_secs: 20,
            notify_failed: true,
            hide_details: false,
            push: Vec::new(),
            push_waiting: true,
            push_done: false,
            push_failed: true,
            hotkeys: true,
            check_updates: true,
            phone_enabled: false,
            phone_port: 47961,
            phone_token: String::new(),
            extra: Map::new(),
        }
    }
}

/// 32 位十六进制随机口令。标准库的 RandomState 每次都用系统随机数做种子
pub fn random_token() -> String {
    (0..2)
        .map(|i| {
            let mut h = RandomState::new().build_hasher();
            h.write_u64(i);
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
            format!("{:016x}", h.finish())
        })
        .collect()
}

impl Settings {
    /// 把越界、缺失的值修正到合理范围
    pub fn normalized(mut self) -> Self {
        self.approval_timeout_secs = self.approval_timeout_secs.clamp(15, MAX_APPROVAL_SECS);
        if self.phone_port < 1024 {
            self.phone_port = Self::default().phone_port;
        }
        if self.phone_token.len() < 16 {
            self.phone_token = random_token();
        }
        self
    }

    pub fn load(path: &Path) -> Self {
        let parsed = fs::read_to_string(path).ok().and_then(|s| serde_json::from_str::<Settings>(&s).ok()).unwrap_or_default();
        let fixed = parsed.clone().normalized();
        if fixed != parsed {
            let _ = fixed.save(path);
        }
        fixed
    }

    /// 先写临时文件再改名,写到一半断电也不会留下坏文件
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp: PathBuf = path.with_extension("json.tmp");
        let body = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(&tmp, body).map_err(|e| format!("保存设置失败:{e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("保存设置失败:{e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_token() {
        let s = Settings::default().normalized();
        assert!(s.approvals);
        assert_eq!(s.phone_token.len(), 32);
        assert_ne!(random_token(), random_token());
    }

    #[test]
    fn keeps_ui_fields_and_clamps() {
        let dir = std::env::temp_dir().join(format!("vh-settings-{}", random_token()));
        let path = dir.join("settings.json");
        fs::create_dir_all(&dir).unwrap();
        fs::write(&path, r#"{"approvalTimeoutSecs": 99999, "phonePort": 80, "theme": "dark", "prices": [{"model": "x"}]}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.approval_timeout_secs, MAX_APPROVAL_SECS);
        assert_eq!(s.phone_port, 47961);
        assert_eq!(s.extra.get("theme").and_then(Value::as_str), Some("dark"));
        // 修正后的值写回了文件,界面字段原样保留
        let again: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(again["prices"][0]["model"], "x");
        assert_eq!(again["approvalTimeoutSecs"], MAX_APPROVAL_SECS);
        // 坏文件:回到默认值
        fs::write(&path, "{oops").unwrap();
        assert!(Settings::load(&path).approvals);
        let _ = fs::remove_dir_all(dir);
    }
}
