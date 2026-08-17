//! 虎扑工具核心业务库：HTTP 爬虫、调度器、配置模型与持久化。
//!
//! 供桌面端 [`hupu-desktop`] 与 Android JNI 层 [`hupu-ffi`] 共用。

pub mod crawler;
pub mod models;
pub mod persistence;

pub use models::*;
pub use persistence::{
    AppPersistConfig, DEFAULT_CONFIG_PATH, default_config_exists, default_config_path, load_config,
    save_config,
};
