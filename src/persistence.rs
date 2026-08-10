//! 应用配置的 JSON 持久化。
//!
//! 默认保存路径 [`DEFAULT_CONFIG_PATH`]，包含 Cookie、三类功能配置及上次侧栏标签。
//! 敏感信息（Cookie）请勿提交到版本库，已在 `.gitignore` 中排除。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::models::{AutoReplyConfig, InboxAutoReplyConfig, PmAutoReplyConfig, PrivateMessageConfig};

/// 默认配置文件相对路径（相对于程序工作目录）。
pub const DEFAULT_CONFIG_PATH: &str = "config/hupu-config.json";

/// 可序列化的完整应用快照，用于保存/加载用户设置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppPersistConfig {
    /// 登录 Cookie，与各子配置中的 cookie 字段保持同步。
    pub cookie: String,
    /// 楼中楼自动回复配置。
    pub auto_reply: AutoReplyConfig,
    /// 私信发送配置（含 deviceId）。
    pub private_message: PrivateMessageConfig,
    /// 主页消息自动回复配置。
    pub inbox_auto_reply: InboxAutoReplyConfig,
    /// 私信监听自动回复配置。
    #[serde(default)]
    pub pm_auto_reply: PmAutoReplyConfig,
    /// 上次使用的侧栏标签名（如 `auto_reply`、`private_message`）。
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
            pm_auto_reply: PmAutoReplyConfig::default(),
            side_tab: None,
        }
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

/// 从 JSON 文件读取并反序列化配置。
pub fn load_config(path: &Path) -> Result<AppPersistConfig> {
    let data = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    serde_json::from_str(&data).with_context(|| format!("解析配置失败: {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证配置经 JSON 序列化/反序列化后字段一致。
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
            pm_auto_reply: PmAutoReplyConfig::default(),
        };

        let json = serde_json::to_string_pretty(&config).unwrap();
        let loaded: AppPersistConfig = serde_json::from_str(&json).unwrap();
        let loaded_json = serde_json::to_string_pretty(&loaded).unwrap();
        assert_eq!(loaded_json, json);
        assert_eq!(loaded.cookie, config.cookie);
        assert_eq!(loaded.auto_reply, config.auto_reply);
        assert_eq!(loaded.private_message, config.private_message);
        assert_eq!(loaded.inbox_auto_reply, config.inbox_auto_reply);
        assert_eq!(loaded.pm_auto_reply.target_puids, config.pm_auto_reply.target_puids);
        assert_eq!(loaded.side_tab, config.side_tab);
    }

    /// 验证文件读写流程。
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
