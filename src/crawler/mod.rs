//! 爬虫与虎扑 API 交互模块。
//!
//! 子模块职责：
//! - [`client`]：HTTP 客户端、Cookie / CSRF 请求头
//! - [`parser`]：BBS 列表页与详情页 HTML/JSON 解析
//! - [`engine`]：帖子列表/详情抓取调度
//! - [`reply`]：楼中楼回复 API（createReply）
//! - [`reply_scheduler`]：定时自动回复循环
//! - [`pm_inbox`]：私信会话记录 API
//! - [`pm_auto_reply_scheduler`]：监听指定 PUID 私信并自动回复
//! - [`private_message`]：私信 sendPm API
//! - [`private_message_scheduler`]：定时私信循环
//! - [`inbox`]：主页消息提醒 API（提到/评论/亮了）
//! - [`inbox_auto_reply_scheduler`]：轮询新消息并自动回帖
//! - [`user`]：用户资料与回帖列表查询

pub mod client;
pub mod engine;
pub mod inbox;
pub mod inbox_auto_reply_scheduler;
pub mod parser;
pub mod pm_auto_reply_scheduler;
pub mod pm_inbox;
pub mod private_message;
pub mod private_message_scheduler;
pub mod reply;
pub mod reply_scheduler;
pub mod user;
