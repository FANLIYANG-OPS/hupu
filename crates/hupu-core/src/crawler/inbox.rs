//! 主页消息提醒 API：拉取「提到我的 / 评论 / 亮了」等新消息列表。
//!
//! 页面 `https://my.hupu.com/message?tabKey=N` 对应不同 tabKey 的接口。

use anyhow::{anyhow, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::crawler::client::HupuClient;
use crate::crawler::private_message::parse_login_puid;
use crate::models::InboxMessage;

/// my.hupu.com 空间 API 基础路径。
const SPACE_API: &str = "https://my.hupu.com/pcmapi/pc/space/v1";

#[derive(Debug, Deserialize)]
struct ApiEnvelope {
    code: i32,
    #[serde(default, rename = "internalCode")]
    internal_code: Option<String>,
    #[serde(default)]
    msg: Option<String>,
    data: Option<Value>,
}

/// 单次消息拉取结果（仅包含 newList，不含历史 hisList）。
#[derive(Debug, Clone)]
pub struct InboxSnapshot {
    pub tab_name: String,
    pub new_count: u32,
    pub messages: Vec<InboxMessage>,
    /// 分页游标，供后续翻页使用。
    pub page_str: String,
}

/// 根据 tabKey 返回 (API 方法名, 查询参数前缀, 中文标签)。
///
/// tabKey: 1=提到我的, 2=评论, 3=亮了/推荐
pub fn message_tab_api(tab_key: u32) -> (&'static str, &'static str, &'static str) {
    match tab_key {
        2 => ("getReplyRemindList", "plat=2&pageStr=", "评论"),
        3 => ("getLightRemindList", "plat=2&pageStr=", "亮了/推荐"),
        _ => ("getMentionedRemindList", "plate=2&pageStr=", "提到我的"),
    }
}

/// 消息页 Referer URL。
pub fn message_referer(tab_key: u32) -> String {
    format!("https://my.hupu.com/message?tabKey={tab_key}")
}

/// 从 Cookie 解析当前登录用户 puid。
pub fn self_puid_from_cookie(cookie: &str) -> Result<String> {
    parse_login_puid(cookie).ok_or_else(|| anyhow!("Cookie 中缺少登录 puid（u= 字段）"))
}

/// 拉取指定 tab 的新消息列表（`page_str` 为空表示首页）。
pub async fn fetch_inbox_messages(
    client: &HupuClient,
    tab_key: u32,
    page_str: &str,
) -> Result<InboxSnapshot> {
    let self_puid = client
        .cookie()
        .map(self_puid_from_cookie)
        .transpose()?
        .unwrap_or_default();

    let (api_name, path_prefix, tab_name) = message_tab_api(tab_key);
    let referer = message_referer(tab_key);
    let url = format!("{SPACE_API}/{api_name}?{path_prefix}{page_str}");

    let env: ApiEnvelope = client.get_json(&url, &referer).await?;
    if env.code != 1 && env.code != 200 {
        let internal = env.internal_code.unwrap_or_default();
        anyhow::bail!(
            "获取消息失败: {} ({}) [{}]",
            env.msg.unwrap_or_default(),
            internal,
            api_name
        );
    }

    let data = env.data.unwrap_or(Value::Null);
    let next_page_str = json_str(&data, "pageStr").unwrap_or_default();
    let mut messages = Vec::new();

    if let Some(new_list) = data.get("newList").and_then(|v| v.as_array()) {
        for item in new_list {
            if let Some(msg) = parse_remind_item(item, &self_puid, true) {
                messages.push(msg);
            }
        }
    }

    Ok(InboxSnapshot {
        tab_name: tab_name.to_string(),
        new_count: messages.len() as u32,
        messages,
        page_str: next_page_str,
    })
}

/// 将 API 单条提醒 JSON 转为 [`InboxMessage`]；过滤已删除、自己发的消息。
fn parse_remind_item(item: &Value, self_puid: &str, is_new: bool) -> Option<InboxMessage> {
    let content = strip_html(
        &json_str(item, "postContent")
            .or_else(|| json_str(item, "content"))
            .unwrap_or_default(),
    );
    if content.is_empty() || content.contains("该回复已被删除") {
        return None;
    }

    let tid = json_str(item, "tid").unwrap_or_default();
    let pid = json_str(item, "pid").unwrap_or_default();
    if tid.is_empty() || pid.is_empty() {
        return None;
    }

    let fid = json_u32(item, "fid");
    let topic_id = json_u32(item, "topicId");
    if fid == 0 || topic_id == 0 {
        return None;
    }

    let from_puid = json_str(item, "puid").unwrap_or_default();
    if from_puid.is_empty() || from_puid == self_puid {
        return None;
    }

    let msg_id = json_str(item, "id")
        .or_else(|| json_str(item, "msgId"))
        .unwrap_or_else(|| format!("{tid}:{pid}"));

    Some(InboxMessage {
        msg_id,
        from_puid,
        from_nickname: json_str(item, "username")
            .or_else(|| json_str(item, "nickname"))
            .unwrap_or_default(),
        content,
        thread_title: json_str(item, "threadTitle").unwrap_or_default(),
        tid,
        pid,
        fid,
        topic_id,
        is_new,
    })
}

/// 消息是否具备回帖条件（新消息且 tid/pid 完整）。
pub fn is_actionable_message(msg: &InboxMessage) -> bool {
    msg.is_new && !msg.tid.is_empty() && !msg.pid.is_empty()
}

/// 发送者 puid 是否在目标白名单内。
pub fn matches_target_puid(from_puid: &str, targets: &[String]) -> bool {
    !targets.is_empty() && targets.iter().any(|t| t == from_puid)
}

fn strip_html(s: &str) -> String {
    regex::Regex::new(r"<[^>]+>")
        .map(|re| re.replace_all(s, "").trim().to_string())
        .unwrap_or_else(|_| s.trim().to_string())
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|val| match val {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Null => None,
        _ => None,
    })
}

fn json_u32(v: &Value, key: &str) -> u32 {
    v.get(key)
        .and_then(|val| match val {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.parse().ok(),
            _ => None,
        })
        .unwrap_or(0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_mentioned_remind_item() {
        let item = json!({
            "id": 44108849,
            "puid": 118882239,
            "username": "虎扑JR0701784367",
            "postContent": "骗你村里发小的钱什么时候还啊",
            "threadTitle": "上海高中生一个人1万元穷游河南",
            "tid": 641540110,
            "pid": 113603,
            "fid": 1580,
            "topicId": 64
        });
        let msg = parse_remind_item(&item, "96113465", true).unwrap();
        assert_eq!(msg.tid, "641540110");
        assert_eq!(msg.pid, "113603");
        assert!(is_actionable_message(&msg));
    }

    #[test]
    fn skip_self_or_deleted() {
        let deleted = json!({
            "id": 1,
            "puid": 118882239,
            "postContent": "该回复已被删除",
            "tid": 1,
            "pid": 2,
            "fid": 3,
            "topicId": 4
        });
        assert!(parse_remind_item(&deleted, "96113465", true).is_none());

        let self_msg = json!({
            "id": 2,
            "puid": 96113465,
            "postContent": "自己",
            "tid": 1,
            "pid": 2,
            "fid": 3,
            "topicId": 4
        });
        assert!(parse_remind_item(&self_msg, "96113465", true).is_none());
    }

    #[test]
    fn tab_api_mapping() {
        assert_eq!(message_tab_api(1).0, "getMentionedRemindList");
        assert_eq!(message_tab_api(2).0, "getReplyRemindList");
        assert_eq!(message_tab_api(3).0, "getLightRemindList");
    }

    #[test]
    fn target_puid_filter() {
        let targets = vec!["118882239".to_string(), "96113465".to_string()];
        assert!(matches_target_puid("118882239", &targets));
        assert!(!matches_target_puid("999", &targets));
        assert!(!matches_target_puid("118882239", &[]));
    }
}
