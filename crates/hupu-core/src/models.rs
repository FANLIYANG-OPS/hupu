//! 全局数据模型：抓取结果、配置、状态机与 GUI 事件类型。
//!
//! 可持久化的配置结构体均实现 `Serialize`/`Deserialize`；
//! 运行时事件通过 `tokio::sync::mpsc` 从后台任务传递到 GUI。

use chrono::Local;
use serde::{Deserialize, Serialize};

/// 列表页单条帖子摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadItem {
    pub tid: String,
    pub title: String,
    pub url: String,
    pub lights: u32,
    pub replies: u32,
    pub board: String,
    pub page: u32,
}

/// 详情页单条回复。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplyItem {
    pub pid: String,
    pub author: String,
    pub content: String,
    pub created_at: String,
    pub lights: u32,
}

/// 帖子详情（含正文与回复列表）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThreadDetail {
    pub tid: String,
    pub title: String,
    pub url: String,
    pub author: String,
    pub content: String,
    pub lights: u32,
    pub replies: u32,
    pub created_at: String,
    pub board: String,
    pub reply_items: Vec<ReplyItem>,
}

/// 抓取任务配置（板块 URL、页数、是否抓详情、请求间隔）。
#[derive(Debug, Clone)]
pub struct CrawlConfig {
    pub base_url: String,
    pub max_pages: u32,
    pub fetch_details: bool,
    pub max_details: u32,
    pub delay_ms: u64,
}

impl Default for CrawlConfig {
    fn default() -> Self {
        Self {
            base_url: "https://bbs.hupu.com/all-gambia".to_string(),
            max_pages: 3,
            fetch_details: false,
            max_details: 10,
            delay_ms: 800,
        }
    }
}

/// 抓取引擎向 GUI 发送的进度与结果事件。
#[derive(Debug, Clone)]
pub enum CrawlEvent {
    Started,
    Progress { page: u32, max_pages: u32, message: String },
    Thread(ThreadItem),
    Detail(ThreadDetail),
    Log { message: String },
    Finished { thread_count: usize, detail_count: usize },
    Error { message: String },
    Stopped,
}

/// 抓取任务 UI 状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrawlState {
    Idle,
    Running,
    Stopping,
    Done,
    Error,
}

/// 当前时间的 `HH:MM:SS` 字符串，用于日志前缀。
pub fn now_str() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

/// 去除 HTML 标签，保留纯文本。
pub fn strip_html(html: &str) -> String {
    regex::Regex::new(r"<[^>]+>")
        .map(|re| re.replace_all(html, "").to_string())
        .unwrap_or_else(|_| html.to_string())
}

/// 内置板块预设：(显示名, 列表页 URL)。
pub fn board_presets() -> &'static [(&'static str, &'static str)] {
    &[
        ("步行街", "https://bbs.hupu.com/all-gambia"),
        ("NBA", "https://bbs.hupu.com/all-nba"),
        ("国际足球", "https://bbs.hupu.com/all-soccer"),
        ("电竞", "https://bbs.hupu.com/all-gg"),
        ("CBA", "https://bbs.hupu.com/all-cba"),
        ("影视娱乐", "https://bbs.hupu.com/all-ent"),
        ("社区首页", "https://bbs.hupu.com/"),
    ]
}

/// 根据页码生成分页 URL（第 1 页无后缀，第 N 页为 `{base}-{N}`）。
pub fn page_url(base: &str, page: u32) -> String {
    let base = base.trim().trim_end_matches('/');
    if page <= 1 {
        return base.to_string();
    }
    format!("{base}-{page}")
}

/// 用户空间资料。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub euid: String,
    pub puid: String,
    pub nickname: String,
    pub bbs_post_count: u32,
    pub bbs_msg_count: u32,
    pub be_light_count: u32,
    pub follow_count: u32,
    pub be_follow_count: u32,
    pub level: u32,
    pub location: String,
    pub home_url: String,
    pub header: String,
}

/// 用户单条回帖记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserReplyRecord {
    pub content: String,
    pub thread_title: String,
    pub thread_url: String,
    pub reply_url: String,
    pub pid: String,
    pub tid: String,
    pub time: String,
    pub lights: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserQueryState {
    Idle,
    Loading,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub enum UserQueryEvent {
    Loading,
    Done {
        profile: UserProfile,
        replies: Vec<UserReplyRecord>,
    },
    Error { message: String },
}

/// 账号级共享配置：Cookie、deviceId、目标 PUID（私信/监听共用）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AccountConfig {
    pub cookie: String,
    pub device_id: String,
    #[serde(default)]
    pub target_puids: Vec<String>,
}

/// 楼中楼自动回复配置（可持久化）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AutoReplyConfig {
    #[serde(default, skip_serializing)]
    pub cookie: String,
    /// 目标帖子 URL。
    pub thread_url: String,
    /// 被回复楼层的 pid（楼中楼引用目标）。
    pub target_pid: String,
    /// 回复文案列表。
    pub messages: Vec<String>,
    /// 两次发送之间的间隔（秒）。
    pub interval_secs: u64,
    /// 最大发送次数，0 表示不限。
    pub max_count: u32,
    /// 是否轮播 messages 中的文案。
    pub rotate_messages: bool,
    /// 出错时是否立即停止任务。
    pub stop_on_error: bool,
}

impl Default for AutoReplyConfig {
    fn default() -> Self {
        Self {
            cookie: String::new(),
            thread_url: "https://bbs.hupu.com/641054493-6.html".to_string(),
            target_pid: "162332".to_string(),
            messages: vec!["急了".to_string()],
            interval_secs: 300,
            max_count: 0,
            rotate_messages: false,
            stop_on_error: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoReplyState {
    Idle,
    Running,
    Stopping,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub enum AutoReplyEvent {
    Started,
    Progress {
        content: String,
        message: String,
    },
    Sent {
        content: String,
        new_pid: String,
        message: String,
        total: u32,
    },
    Waiting {
        secs: u64,
        next_content: String,
    },
    Log { message: String },
    Finished { sent: u32 },
    Error { message: String },
    Stopped { sent: u32 },
}

/// 私信发送配置（可持久化）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrivateMessageConfig {
    #[serde(default, skip_serializing)]
    pub cookie: String,
    /// 目标用户：puid 或 my.hupu.com 主页 URL（运行时从 account 注入）。
    #[serde(default, skip_serializing)]
    pub target_user: String,
    pub messages: Vec<String>,
    pub interval_secs: u64,
    pub max_count: u32,
    pub rotate_messages: bool,
    pub stop_on_error: bool,
    /// 虎扑 sendPm 接口必需的 deviceId（运行时从 account 注入）。
    #[serde(default, skip_serializing)]
    pub device_id: String,
}

impl Default for PrivateMessageConfig {
    fn default() -> Self {
        Self {
            cookie: String::new(),
            target_user: "118882239".to_string(),
            messages: vec![
                "赶紧出来，想你了，别让我找不到你！".to_string(),
                "为啥回的这么慢？赶紧的吧，手机没电了？".to_string(),
                "是小笨嘴吗？还是小笨手？吭声啊！".to_string(),
                "害怕了吗？虎扑都不敢上了？".to_string(),
                "你在害怕什么？当鸵鸟了吗？".to_string(),
                "快出来啊，人呢？躲哪去了？".to_string(),
            ],
            interval_secs: 300,
            max_count: 0,
            rotate_messages: true,
            stop_on_error: true,
            device_id: "WHJMrwNw1k/EZo0gudUaZBDxKw63yPtG9Bn3eZXMgySqkwZKC1ZyP6AVc1izrrF/+N2poP78Tl1GTeJ1wDh+C1MQxGJ5uZlpadCW1tldyDzmQI99+chXEittd60qjXrTpYDPP9igVqipaY5leS0LAOyHkvLSSe4GZsWwmiz0dkI4U7Xnzum/lChxKPHn6xnS1NsYK/pEaSkwVFG5KD9fUVRFOQB3sf95aJ3id8hMq73slIcRLCPvPBA+fVhY185H6BMuR2wgYcQ3eAN6bmZ5qTw==1487582755342".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateMessageState {
    Idle,
    Running,
    Stopping,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub enum PrivateMessageEvent {
    Started,
    TargetResolved {
        puid: String,
        nickname: Option<String>,
    },
    Progress {
        content: String,
        message: String,
    },
    Sent {
        content: String,
        msg_id: String,
        message: String,
        total: u32,
    },
    Waiting {
        secs: u64,
        next_content: String,
    },
    Error { message: String },
    DuplicateSkipped { content: String },
    Finished { sent: u32 },
    Stopped { sent: u32 },
}

/// 主页消息提醒（解析后用于自动回帖）。
#[derive(Debug, Clone)]
pub struct InboxMessage {
    pub msg_id: String,
    pub from_puid: String,
    pub from_nickname: String,
    pub content: String,
    pub thread_title: String,
    pub tid: String,
    pub pid: String,
    pub fid: u32,
    pub topic_id: u32,
    pub is_new: bool,
}

/// 消息自动回复配置（可持久化）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InboxAutoReplyConfig {
    #[serde(default, skip_serializing)]
    pub cookie: String,
    /// 消息 tab：1=提到我的, 2=评论, 3=亮了。
    pub tab_key: u32,
    pub messages: Vec<String>,
    /// 轮询间隔（秒）。
    pub poll_interval_secs: u64,
    pub rotate_messages: bool,
    pub stop_on_error: bool,
    /// 启动时忽略当前 newList，仅回复之后的新消息。
    pub skip_existing_on_start: bool,
    /// 只对这些 PUID 发来的新消息自动回复（运行时从 account 注入）。
    #[serde(default, skip_serializing)]
    pub target_puids: Vec<String>,
}

impl Default for InboxAutoReplyConfig {
    fn default() -> Self {
        Self {
            cookie: String::new(),
            tab_key: 1,
            messages: vec![
                "你好，看到你的消息了。".to_string(),
                "在的，有什么事吗？".to_string(),
                "收到，稍后回复你。".to_string(),
            ],
            poll_interval_secs: 30,
            rotate_messages: true,
            stop_on_error: false,
            skip_existing_on_start: true,
            target_puids: vec!["118882239".to_string()],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboxAutoReplyState {
    Idle,
    Running,
    Stopping,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub enum InboxAutoReplyEvent {
    Started,
    SelfResolved {
        puid: String,
        nickname: Option<String>,
    },
    PollOk {
        sessions: u32,
        candidates: u32,
    },
    NewMessage {
        from_puid: String,
        from_nickname: String,
        content: String,
        msg_id: String,
    },
    ReplySent {
        to_puid: String,
        content: String,
        new_pid: String,
        total: u32,
    },
    SkippedExisting {
        count: u32,
    },
    SkippedFiltered {
        from_puid: String,
        from_nickname: String,
    },
    Waiting {
        secs: u64,
    },
    Error {
        message: String,
    },
    Stopped {
        sent: u32,
    },
}

/// 私信监听自动回复配置（可持久化）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PmAutoReplyConfig {
    #[serde(default, skip_serializing)]
    pub cookie: String,
    #[serde(default, skip_serializing)]
    pub device_id: String,
    pub messages: Vec<String>,
    /// 轮询间隔（秒），默认较短以实现尽快回复。
    pub poll_interval_secs: u64,
    pub rotate_messages: bool,
    pub stop_on_error: bool,
    /// 启动时忽略当前已有私信，仅回复之后的新消息。
    pub skip_existing_on_start: bool,
    /// 监听这些 PUID 发来的私信（运行时从 account 注入）。
    #[serde(default, skip_serializing)]
    pub target_puids: Vec<String>,
}

impl Default for PmAutoReplyConfig {
    fn default() -> Self {
        Self {
            cookie: String::new(),
            device_id: PrivateMessageConfig::default().device_id,
            messages: vec![
                "收到了，马上回你。".to_string(),
                "在的，有什么事？".to_string(),
                "看到私信了。".to_string(),
            ],
            poll_interval_secs: 5,
            rotate_messages: true,
            stop_on_error: false,
            skip_existing_on_start: true,
            target_puids: vec!["118882239".to_string()],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PmAutoReplyState {
    Idle,
    Running,
    Stopping,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub enum PmAutoReplyEvent {
    Started,
    PollOk {
        new_messages: u32,
        replied: u32,
    },
    NewPm {
        from_puid: String,
        from_nickname: String,
        content: String,
        msg_id: String,
    },
    ReplySent {
        to_puid: String,
        content: String,
        pm_msg_id: String,
        total: u32,
    },
    SkippedExisting {
        count: u32,
    },
    DuplicateSkipped {
        content: String,
    },
    Waiting {
        secs: u64,
    },
    Error {
        message: String,
    },
    Stopped {
        sent: u32,
    },
}

/// 将多行文本解析为非空消息列表（忽略空行）。
pub fn parse_message_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .map(|l| l.to_string())
        .collect()
}

/// 解析 PUID 列表：支持换行、逗号、空格分隔的纯数字。
pub fn parse_puid_lines(text: &str) -> Vec<String> {
    text
        .lines()
        .flat_map(|l| l.split([',', '，', ' ']))
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()))
        .map(|l| l.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_url_works() {
        assert_eq!(
            page_url("https://bbs.hupu.com/all-gambia", 1),
            "https://bbs.hupu.com/all-gambia"
        );
        assert_eq!(
            page_url("https://bbs.hupu.com/all-gambia", 2),
            "https://bbs.hupu.com/all-gambia-2"
        );
    }

    #[test]
    fn parse_puid_lines_works() {
        assert_eq!(
            parse_puid_lines("118882239\n96113465"),
            vec!["118882239".to_string(), "96113465".to_string()]
        );
    }
}
