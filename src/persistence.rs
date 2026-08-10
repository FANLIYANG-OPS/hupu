use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::{AutoReplyConfig, InboxAutoReplyConfig, PrivateMessageConfig};

pub const DEFAULT_CONFIG_PATH: &str = "config/hupu-config.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPersistConfig {
    pub cookie: String,
    pub auto_reply: AutoReplyConfig,
    pub private_message: PrivateMessageConfig,
    pub inbox_auto_reply: InboxAutoReplyConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_tab: Option<String>,
}

impl Default for AppPersistConfig {
    fn default() -> Self {
        Self {
            cookie: String::new(),
            auto_reply: AutoReplyConfig::default(),
            private_message: PrivateMessageConfig::default(),
            inbox_auto_reply: InboxAutoReplyConfig::default(),
            side_tab: None,
        }
    }
}

pub fn default_config_path() -> PathBuf {
    PathBuf::from(DEFAULT_CONFIG_PATH)
}

pub fn default_config_exists() -> bool {
    default_config_path().is_file()
}

pub fn save_config(path: &Path, config: &AppPersistConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(config)?;
    std::fs::write(path, json).with_context(|| format!("写入配置失败: {}", path.display()))?;
    Ok(())
}

pub fn load_config(path: &Path) -> Result<AppPersistConfig> {
    let data = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    serde_json::from_str(&data).with_context(|| format!("解析配置失败: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_json() {
        let config = AppPersistConfig {
            cookie: "test_cookie=value".to_string(),
            auto_reply: AutoReplyConfig {
                cookie: "test_cookie=value".to_string(),
                thread_url: "https://bbs.hupu.com/123.html".to_string(),
                target_pid: "999".to_string(),
                messages: vec!["hello".to_string()],
                interval_secs: 60,
                max_count: 5,
                rotate_messages: true,
                stop_on_error: false,
            },
            private_message: PrivateMessageConfig {
                cookie: "test_cookie=value".to_string(),
                target_user: "118882239".to_string(),
                messages: vec!["pm1".to_string()],
                interval_secs: 120,
                max_count: 0,
                rotate_messages: false,
                stop_on_error: true,
                device_id: "device123".to_string(),
            },
            inbox_auto_reply: InboxAutoReplyConfig {
                cookie: "test_cookie=value".to_string(),
                tab_key: 2,
                messages: vec!["inbox".to_string()],
                poll_interval_secs: 45,
                rotate_messages: true,
                stop_on_error: false,
                skip_existing_on_start: true,
                target_puids: vec!["118882239".to_string()],
            },
            side_tab: Some("private_message".to_string()),
        };

        let json = serde_json::to_string_pretty(&config).unwrap();
        let loaded: AppPersistConfig = serde_json::from_str(&json).unwrap();
        let loaded_json = serde_json::to_string_pretty(&loaded).unwrap();
        assert_eq!(loaded_json, json);
        assert_eq!(loaded.cookie, config.cookie);
        assert_eq!(loaded.auto_reply, config.auto_reply);
        assert_eq!(loaded.private_message, config.private_message);
        assert_eq!(loaded.inbox_auto_reply, config.inbox_auto_reply);
        assert_eq!(loaded.side_tab, config.side_tab);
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
        assert_eq!(loaded.cookie, config.cookie);
        assert_eq!(loaded.auto_reply.thread_url, config.auto_reply.thread_url);
        assert_eq!(loaded.private_message.device_id, config.private_message.device_id);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
