//! 私信 API（`https://my.hupu.com/personalMessage` 页面）。
//!
//! | 用途 | 方法 | 地址 |
//! |------|------|------|
//! | 私信页 HTML（含会话列表 SSR） | GET | `/personalMessage` |
//! | 会话列表 | POST | `/pcmapi/pc/space/v1/pm/getPmList` |
//! | 与某用户的聊天记录 | POST | `/pcmapi/pc/space/v1/pm/getPmDetail` |
//! | 发送私信 | POST | `/pcmapi/pc/space/v1/sendPm` |

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::crawler::client::HupuClient;
use crate::crawler::private_message::parse_login_puid;

/// 私信页 URL，用作 Referer。
pub const PM_PAGE_URL: &str = "https://my.hupu.com/personalMessage";

const PM_LIST_URL: &str = "https://my.hupu.com/pcmapi/pc/space/v1/pm/getPmList";
const PM_DETAIL_URL: &str = "https://my.hupu.com/pcmapi/pc/space/v1/pm/getPmDetail";

#[derive(Debug, Deserialize)]
struct ApiEnvelope {
    code: i32,
    #[serde(default, rename = "internalCode")]
    internal_code: Option<String>,
    #[serde(default)]
    msg: Option<String>,
    data: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PmPageReq {
    page_num: u32,
    page_size: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PmListBody {
    /// 0=全部会话，1=仅未读（与页面「全部/未读」切换一致）。
    unread_list: u32,
    page: PmPageReq,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PmDetailBody {
    /// 对方 PUID（会话对象）。
    from_puid: String,
    page: PmPageReq,
}

/// 私信列表中的会话摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmSession {
    pub sid: String,
    pub puid: String,
    pub nick_name: String,
    pub last_content: String,
    pub last_time: u64,
    pub unread: u32,
    pub is_system: bool,
}

/// 一条私信（`getPmDetail` 的 `pmDetailList` 项）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PmMessage {
    pub msg_id: String,
    pub from_puid: String,
    pub from_nickname: String,
    pub content: String,
    /// 是否为自己发送。
    pub is_self: bool,
}

/// GET 私信页，解析内嵌 `window.$$data.personaList`（首屏会话列表）。
pub async fn fetch_pm_page_sessions(client: &HupuClient) -> Result<Vec<PmSession>> {
    let html = client.get_text(PM_PAGE_URL).await?;
    parse_persona_list_from_html(&html)
}

/// POST `pm/getPmList` 拉取会话列表。
pub async fn fetch_pm_sessions(client: &HupuClient, unread_only: bool) -> Result<Vec<PmSession>> {
    let body = PmListBody {
        unread_list: if unread_only { 1 } else { 0 },
        page: PmPageReq {
            page_num: 1,
            page_size: 20,
        },
    };
    let env: ApiEnvelope = client.post_json(PM_LIST_URL, PM_PAGE_URL, &body).await?;
    ensure_ok(&env, "getPmList")?;
    let data = env.data.ok_or_else(|| anyhow!("getPmList 响应为空"))?;
    parse_session_list(&data)
}

/// POST `pm/getPmDetail` 拉取与 `target_puid` 的聊天记录（最新一页）。
pub async fn fetch_pm_detail(
    client: &HupuClient,
    target_puid: &str,
    page_num: u32,
    page_size: u32,
) -> Result<Vec<PmMessage>> {
    let self_puid = client
        .cookie()
        .and_then(parse_login_puid)
        .unwrap_or_default();

    let body = PmDetailBody {
        from_puid: target_puid.to_string(),
        page: PmPageReq {
            page_num,
            page_size,
        },
    };
    let env: ApiEnvelope = client
        .post_json(PM_DETAIL_URL, PM_PAGE_URL, &body)
        .await?;
    ensure_ok(&env, "getPmDetail")?;
    let data = env.data.ok_or_else(|| anyhow!("getPmDetail 响应为空"))?;
    parse_pm_detail_list(&data, &self_puid)
}

/// 拉取来自 `target_puid` 的私信（过滤掉自己发送的）。
pub async fn fetch_incoming_pm_messages(
    client: &HupuClient,
    target_puid: &str,
) -> Result<Vec<PmMessage>> {
    let messages = fetch_pm_detail(client, target_puid, 1, 30).await?;
    Ok(messages
        .into_iter()
        .filter(|m| is_incoming_pm(m, target_puid))
        .collect())
}

/// 是否为来自目标用户、且需回复的私信。
pub fn is_incoming_pm(msg: &PmMessage, target_puid: &str) -> bool {
    !msg.is_self && !msg.content.is_empty() && msg.from_puid == target_puid
}

fn ensure_ok(env: &ApiEnvelope, api: &str) -> Result<()> {
    if env.code == 1 || env.code == 200 {
        return Ok(());
    }
    anyhow::bail!(
        "{api} 失败: {} ({})",
        env.msg.as_deref().unwrap_or("unknown"),
        env.internal_code.as_deref().unwrap_or("")
    );
}

fn parse_persona_list_from_html(html: &str) -> Result<Vec<PmSession>> {
    let marker = "window.$$data=";
    let start = html
        .find(marker)
        .ok_or_else(|| anyhow!("未找到 window.$$data"))?
        + marker.len();
    let rest = &html[start..];
    let end = rest.find("</script>").unwrap_or(rest.len());
    let json_str = rest[..end].trim().trim_end_matches(';');
    let root: Value = serde_json::from_str(json_str).context("解析 window.$$data 失败")?;
    let list = root
        .get("personaList")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("personaList 不存在"))?;
    Ok(list
        .iter()
        .filter_map(parse_session_item)
        .collect())
}

fn parse_session_list(data: &Value) -> Result<Vec<PmSession>> {
    let list = data
        .get("dataList")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("dataList 不存在"))?;
    Ok(list.iter().filter_map(parse_session_item).collect())
}

fn parse_session_item(item: &Value) -> Option<PmSession> {
    let puid = json_str(item, "puid")?;
    Some(PmSession {
        sid: json_str(item, "sid").unwrap_or_default(),
        puid,
        nick_name: json_str(item, "nickName")
            .or_else(|| json_str(item, "nickname"))
            .unwrap_or_default(),
        last_content: strip_html(&json_str(item, "content").unwrap_or_default()),
        last_time: json_u64(item, "lastTime"),
        unread: json_u32(item, "unread"),
        is_system: json_u32(item, "isSystem") == 1,
    })
}

fn parse_pm_detail_list(data: &Value, self_puid: &str) -> Result<Vec<PmMessage>> {
    let list = data
        .get("pmDetailList")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("pmDetailList 不存在"))?;
    Ok(list
        .iter()
        .filter_map(|item| parse_pm_detail_item(item, self_puid))
        .collect())
}

fn parse_pm_detail_item(item: &Value, self_puid: &str) -> Option<PmMessage> {
    let sender = json_str(item, "puid")?;
    let content = strip_html(&json_str(item, "content").unwrap_or_default());
    if content.is_empty() {
        return None;
    }
    let is_self = !self_puid.is_empty() && sender == self_puid;
    Some(PmMessage {
        msg_id: json_str(item, "pmid")
            .or_else(|| json_str(item, "msgId"))
            .unwrap_or_else(|| format!("{sender}:{}", json_u64(item, "createTime"))),
        from_puid: sender,
        from_nickname: json_str(item, "nickName")
            .or_else(|| json_str(item, "nickname"))
            .unwrap_or_default(),
        content,
        is_self,
    })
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

fn json_u64(v: &Value, key: &str) -> u64 {
    v.get(key)
        .and_then(|val| match val {
            Value::Number(n) => n.as_u64(),
            Value::String(s) => s.parse().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_pm_detail_incoming() {
        let item = json!({
            "pmid": "4307226999",
            "puid": "118882239",
            "content": "在吗",
            "createTime": 1786348000,
            "nickName": "虎扑JR0701784367"
        });
        let msg = parse_pm_detail_item(&item, "96113465").unwrap();
        assert_eq!(msg.from_puid, "118882239");
        assert!(!msg.is_self);
        assert!(is_incoming_pm(&msg, "118882239"));
    }

    #[test]
    fn parse_pm_detail_self() {
        let item = json!({
            "pmid": "4307226755",
            "puid": "96113465",
            "content": "我发的",
            "createTime": 1786347446,
            "nickName": "me"
        });
        let msg = parse_pm_detail_item(&item, "96113465").unwrap();
        assert!(msg.is_self);
        assert!(!is_incoming_pm(&msg, "118882239"));
    }

    #[test]
    fn parse_session_from_list() {
        let item = json!({
            "sid": 116178342,
            "puid": 118882239,
            "content": "hello",
            "lastTime": 1786347649,
            "unread": 1,
            "isSystem": 0,
            "nickName": "虎扑JR"
        });
        let s = parse_session_item(&item).unwrap();
        assert_eq!(s.puid, "118882239");
        assert_eq!(s.unread, 1);
    }
}
