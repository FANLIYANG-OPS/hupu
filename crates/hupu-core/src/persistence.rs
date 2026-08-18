//! 应用配置的 JSON 持久化。
//!
//! 默认保存路径 [`DEFAULT_CONFIG_PATH`]。账号字段（Cookie/deviceId/PUID）集中在
//! [`AccountConfig`]，各功能块不再重复序列化 cookie。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::models::{
    AccountConfig, AutoReplyConfig, InboxAutoReplyConfig, PmAutoReplyConfig, PrivateMessageConfig,
};

/// 默认配置文件相对路径（相对于程序工作目录）。
pub const DEFAULT_CONFIG_PATH: &str = "config/hupu-config.json";

/// 可序列化的完整应用快照，用于保存/加载用户设置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppPersistConfig {
    #[serde(default)]
    pub account: AccountConfig,
    pub auto_reply: AutoReplyConfig,
    pub private_message: PrivateMessageConfig,
    /// 已废弃的消息回复；导入时可省略，导出时不再写入。
    #[serde(default, skip_serializing)]
    pub inbox_auto_reply: InboxAutoReplyConfig,
    #[serde(default)]
    pub pm_auto_reply: PmAutoReplyConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_tab: Option<String>,
}

impl Default for AppPersistConfig {
    fn default() -> Self {
        Self {
            account: AccountConfig::default(),
            auto_reply: AutoReplyConfig::default(),
            private_message: PrivateMessageConfig::default(),
            inbox_auto_reply: InboxAutoReplyConfig::default(),
            pm_auto_reply: PmAutoReplyConfig::default(),
            side_tab: None,
        }
    }
}

impl AppPersistConfig {
    pub fn hydrate_auto_reply(&self) -> AutoReplyConfig {
        let mut cfg = self.auto_reply.clone();
        cfg.cookie = self.account.cookie.clone();
        cfg
    }

    pub fn hydrate_private_message(&self) -> PrivateMessageConfig {
        let mut cfg = self.private_message.clone();
        cfg.cookie = self.account.cookie.clone();
        cfg.device_id = self.account.device_id.clone();
        if cfg.target_user.is_empty() {
            cfg.target_user = self
                .account
                .target_puids
                .first()
                .cloned()
                .unwrap_or_default();
        }
        cfg
    }

    pub fn hydrate_pm_auto_reply(&self) -> PmAutoReplyConfig {
        let mut cfg = self.pm_auto_reply.clone();
        cfg.cookie = self.account.cookie.clone();
        cfg.device_id = self.account.device_id.clone();
        if cfg.target_puids.is_empty() {
            cfg.target_puids = self.account.target_puids.clone();
        }
        cfg
    }

    pub fn hydrate_inbox_auto_reply(&self) -> InboxAutoReplyConfig {
        let mut cfg = self.inbox_auto_reply.clone();
        cfg.cookie = self.account.cookie.clone();
        if cfg.target_puids.is_empty() {
            cfg.target_puids = self.account.target_puids.clone();
        }
        cfg
    }
}

/// 返回默认配置文件的 [`PathBuf`]。
pub fn default_config_path() -> PathBuf {
    PathBuf::from(DEFAULT_CONFIG_PATH)
}

/// 检查默认配置文件是否已存在于磁盘。
pub fn default_config_exists() -> bool {
    default_config_path().is_file()
}

/// 将配置写入 JSON 文件；若父目录不存在则自动创建。
pub fn save_config(path: &Path, config: &AppPersistConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    std::fs::write(path, json).with_context(|| format!("写入配置失败: {}", path.display()))?;
    Ok(())
}

/// 从 JSON 文件读取并反序列化配置（兼容旧版含顶层 cookie 的格式）。
pub fn load_config(path: &Path) -> Result<AppPersistConfig> {
    let data = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    let mut value: Value = serde_json::from_str(&data)
        .with_context(|| format!("解析配置失败: {}", path.display()))?;
    migrate_legacy_config(&mut value);
    serde_json::from_value(value).with_context(|| format!("解析配置失败: {}", path.display()))
}

fn migrate_legacy_config(value: &mut Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    if obj.contains_key("account") {
        return;
    }

    let cookie = obj
        .get("cookie")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let device_id = obj
        .get("private_message")
        .and_then(|v| v.get("device_id"))
        .and_then(|v| v.as_str())
        .or_else(|| {
            obj.get("pm_auto_reply")
                .and_then(|v| v.get("device_id"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("")
        .to_string();

    let mut target_puids = Vec::new();
    for key in ["private_message", "pm_auto_reply", "inbox_auto_reply"] {
        if let Some(section) = obj.get(key) {
            if let Some(user) = section.get("target_user").and_then(|v| v.as_str()) {
                if !user.is_empty() && !target_puids.contains(&user.to_string()) {
                    target_puids.push(user.to_string());
                }
            }
            if let Some(arr) = section.get("target_puids").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if !s.is_empty() && !target_puids.contains(&s.to_string()) {
                            target_puids.push(s.to_string());
                        }
                    }
                }
            }
        }
    }

    if cookie.is_empty() {
        for key in ["auto_reply", "private_message", "pm_auto_reply", "inbox_auto_reply"] {
            if let Some(c) = obj
                .get(key)
                .and_then(|v| v.get("cookie"))
                .and_then(|v| v.as_str())
            {
                if !c.is_empty() {
                    obj.insert(
                        "account".to_string(),
                        json!({
                            "cookie": c,
                            "device_id": device_id,
                            "target_puids": target_puids,
                        }),
                    );
                    obj.remove("cookie");
                    return;
                }
            }
        }
    }

    obj.insert(
        "account".to_string(),
        json!({
            "cookie": cookie,
            "device_id": device_id,
            "target_puids": target_puids,
        }),
    );
    obj.remove("cookie");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_json_without_duplicate_cookie() {
        let config = AppPersistConfig {
            account: AccountConfig {
                cookie: "test_cookie=value".to_string(),
                device_id: "device123".to_string(),
                target_puids: vec!["118882239".to_string()],
            },
            auto_reply: AutoReplyConfig {
                cookie: String::new(),
                thread_url: "https://bbs.hupu.com/123.html".to_string(),
                target_pid: "999".to_string(),
                messages: vec!["hello".to_string()],
                interval_secs: 60,
                max_count: 5,
                rotate_messages: true,
                stop_on_error: false,
            },
            private_message: PrivateMessageConfig {
                cookie: String::new(),
                target_user: String::new(),
                messages: vec!["pm1".to_string()],
                interval_secs: 120,
                max_count: 0,
                rotate_messages: false,
                stop_on_error: true,
                device_id: String::new(),
            },
            inbox_auto_reply: InboxAutoReplyConfig {
                cookie: String::new(),
                tab_key: 2,
                messages: vec!["inbox".to_string()],
                poll_interval_secs: 45,
                rotate_messages: true,
                stop_on_error: false,
                skip_existing_on_start: true,
                target_puids: vec![],
            },
            side_tab: Some("private_message".to_string()),
            pm_auto_reply: PmAutoReplyConfig::default(),
        };

        let json = serde_json::to_string_pretty(&config).unwrap();
        assert!(!json.contains("\"cookie\"") || json.matches("\"cookie\"").count() <= 1);
        let loaded: AppPersistConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded.account.cookie, config.account.cookie);
        assert_eq!(
            loaded.hydrate_private_message().device_id,
            "device123"
        );
    }

    #[test]
    fn migrate_legacy_top_level_cookie() {
        let legacy = json!({
            "cookie": "u=1|2|0",
            "auto_reply": {
                "cookie": "u=1|2|0",
                "thread_url": "https://bbs.hupu.com/1.html",
                "target_pid": "1",
                "messages": ["a"],
                "interval_secs": 60,
                "max_count": 0,
                "rotate_messages": true,
                "stop_on_error": false
            },
            "private_message": {
                "cookie": "u=1|2|0",
                "target_user": "118882239",
                "device_id": "dev1",
                "messages": ["b"],
                "interval_secs": 30,
                "max_count": 0,
                "rotate_messages": true,
                "stop_on_error": false
            },
            "inbox_auto_reply": {
                "cookie": "u=1|2|0",
                "tab_key": 1,
                "messages": ["c"],
                "poll_interval_secs": 30,
                "rotate_messages": true,
                "stop_on_error": false,
                "skip_existing_on_start": true,
                "target_puids": ["118882239"]
            },
            "pm_auto_reply": {
                "cookie": "u=1|2|0",
                "device_id": "dev1",
                "messages": ["d"],
                "poll_interval_secs": 5,
                "rotate_messages": true,
                "stop_on_error": false,
                "skip_existing_on_start": true,
                "target_puids": ["118882239"]
            }
        });
        let mut value = legacy;
        migrate_legacy_config(&mut value);
        let loaded: AppPersistConfig = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.account.cookie, "u=1|2|0");
        assert_eq!(loaded.account.device_id, "dev1");
        assert_eq!(loaded.hydrate_private_message().target_user, "118882239");
    }

    #[test]
    fn import_without_inbox_auto_reply() {
        let json = json!({
            "account": {
                "cookie": "u=1",
                "device_id": "dev",
                "target_puids": ["118882239"]
            },
            "auto_reply": {
                "thread_url": "https://bbs.hupu.com/1.html",
                "target_pid": "1",
                "messages": ["a"],
                "interval_secs": 60,
                "max_count": 0,
                "rotate_messages": true,
                "stop_on_error": false
            },
            "private_message": {
                "messages": ["b"],
                "interval_secs": 30,
                "max_count": 0,
                "rotate_messages": true,
                "stop_on_error": false
            },
            "pm_auto_reply": {
                "messages": ["d"],
                "poll_interval_secs": 5,
                "rotate_messages": true,
                "stop_on_error": false,
                "skip_existing_on_start": true
            },
            "side_tab": "pm_auto_reply"
        });
        let loaded: AppPersistConfig = serde_json::from_value(json).unwrap();
        assert_eq!(loaded.side_tab.as_deref(), Some("pm_auto_reply"));
        assert_eq!(loaded.hydrate_pm_auto_reply().messages, vec!["d"]);
    }

    #[test]
    fn save_and_load_file() {
        let dir = std::env::temp_dir().join(format!("hupu-config-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test-config.json");

        let config = AppPersistConfig::default();
        save_config(&path, &config).unwrap();
        let loaded = load_config(&path).unwrap();
        assert_eq!(loaded.account.cookie, config.account.cookie);
        assert_eq!(loaded.auto_reply.thread_url, config.auto_reply.thread_url);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
