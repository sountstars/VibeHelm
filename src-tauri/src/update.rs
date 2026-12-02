//! 检查更新:问 GitHub 最新发布的版本号,比当前新就在界面上提示下载

use std::time::Duration;

use serde::Serialize;

pub const RELEASES_API: &str = "https://api.github.com/repos/sountstars/VibeHelm/releases/latest";

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub url: String,
    pub notes: String,
}

/// 「v1.2.3」「1.2.3-beta」→ (1, 2, 3);认不出返回 None
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

pub fn compare(current: &str, release: &serde_json::Value) -> Option<UpdateInfo> {
    let tag = release.get("tag_name")?.as_str()?;
    let newer = parse_version(tag)? > parse_version(current)?;
    Some(UpdateInfo {
        current: current.to_string(),
        latest: tag.trim_start_matches('v').to_string(),
        newer,
        url: release.get("html_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        notes: release.get("body").and_then(|v| v.as_str()).unwrap_or("").chars().take(600).collect(),
    })
}

pub fn check(current: &str) -> Result<UpdateInfo, String> {
    let tls = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    let agent = ureq::AgentBuilder::new().tls_connector(std::sync::Arc::new(tls)).timeout(Duration::from_secs(10)).try_proxy_from_env(true).build();
    let resp = agent
        .get(RELEASES_API)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", concat!("VibeHelm/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => "还没有发布过正式版本".to_string(),
            ureq::Error::Status(code, _) => format!("GitHub 返回 {code}"),
            other => format!("检查更新失败:{other}"),
        })?;
    let v: serde_json::Value = resp.into_json().map_err(|e| e.to_string())?;
    compare(current, &v).ok_or_else(|| "看不懂 GitHub 返回的版本号".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v0.10.2"), Some((0, 10, 2)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("2.0.0-beta.1"), Some((2, 0, 0)));
        assert_eq!(parse_version("latest"), None);
        let rel = json!({ "tag_name": "v0.2.0", "html_url": "https://github.com/x/releases/tag/v0.2.0", "body": "新功能" });
        let u = compare("0.1.9", &rel).unwrap();
        assert!(u.newer);
        assert_eq!(u.latest, "0.2.0");
        assert!(!compare("0.2.0", &rel).unwrap().newer);
        assert!(!compare("0.10.0", &rel).unwrap().newer, "按数字比,不按字符串");
    }
}
