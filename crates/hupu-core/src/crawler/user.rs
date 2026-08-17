//! 用户空间 API：查询用户资料与最近回帖列表。

use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use crate::crawler::client::HupuClient;
use crate::models::{UserProfile, UserReplyRecord};

const SPACE_BASE: &str = "https://my.hupu.com/pcmapi/pc/space/v1";

#[derive(Debug, Deserialize)]
struct ApiEnvelope {
    code: i32,
    #[serde(default)]
    internal_code: Option<String>,
    #[serde(default, rename = "internalCode")]
    internal_code_alt: Option<String>,
    #[serde(default)]
    msg: Option<String>,
    data: Option<Value>,
}

/// 从纯数字或 `my.hupu.com/{euid}` URL 解析 euid。
pub fn parse_euid(input: &str) -> Result<String> {
    let input = input.trim();
    if input.chars().all(|c| c.is_ascii_digit()) && input.len() >= 10 {
        return Ok(input.to_string());
    }
    let re = Regex::new(r"my\.hupu\.com/(\d+)").context("正则编译失败")?;
    re.captures(input)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .ok_or_else(|| anyhow!("无法从输入解析 euid: {input}"))
}

/// 获取用户基本资料（昵称、puid、发帖数等）。
pub async fn fetch_user_profile(client: &HupuClient, euid: &str) -> Result<UserProfile> {
    let url = format!("{SPACE_BASE}/getUserInfo?euid={euid}");
    let referer = format!("https://my.hupu.com/{euid}");
    let env: ApiEnvelope = client.get_json(&url, &referer).await?;
    if env.code != 1 {
        anyhow::bail!(
            "获取用户信息失败: {}",
            env.msg.unwrap_or_else(|| format!("code={}", env.code))
        );
    }
    let data = env.data.ok_or_else(|| anyhow!("用户信息为空"))?;
    parse_user_profile(euid, &data)
}

/// 获取用户最近回帖；依次尝试多个 API 端点直到成功（需登录 Cookie）。
pub async fn fetch_user_replies(
    client: &HupuClient,
    euid: &str,
    limit: u32,
) -> Result<Vec<UserReplyRecord>> {
    let referer = format!("https://my.hupu.com/{euid}?tabKey=2");
    let page_size = limit.clamp(1, 30);

    let urls = [
        format!("{SPACE_BASE}/getReplyList?euid={euid}&page=1&pageSize={page_size}&tabKey=2"),
        format!("{SPACE_BASE}/getUserReplyList?euid={euid}&page=1&pageSize={page_size}"),
        format!("{SPACE_BASE}/getPostList?euid={euid}&page=1&pageSize={page_size}&tabKey=2"),
    ];

    let mut errors = Vec::new();
    for url in urls {
        match client.get_json::<ApiEnvelope>(&url, &referer).await {
            Ok(env) => {
                if env.code == 1 {
                    if let Some(data) = env.data {
                        let replies = parse_reply_list(&data, limit)?;
                        if !replies.is_empty() {
                            return Ok(replies);
                        }
                    }
                } else {
                    let internal = env
                        .internal_code
                        .or(env.internal_code_alt)
                        .unwrap_or_default();
                    errors.push(format!(
                        "{}: {} ({})",
                        url.split('/').next_back().unwrap_or("api"),
                        env.msg.unwrap_or_default(),
                        internal
                    ));
                }
            }
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }

    anyhow::bail!(
        "获取回帖列表失败（需登录 Cookie）。\n{}\n\n请确认启动时已填入有效 Cookie。",
        errors.join("\n")
    )
}

fn parse_user_profile(euid: &str, data: &Value) -> Result<UserProfile> {
    Ok(UserProfile {
        euid: euid.to_string(),
        puid: json_str(data, "puid").unwrap_or_default(),
        nickname: json_str(data, "nickname").unwrap_or_else(|| "未知".to_string()),
        bbs_post_count: json_u32(data, "bbs_post_count"),
        bbs_msg_count: json_u32(data, "bbs_msg_count"),
        be_light_count: json_u32(data, "be_light_count"),
        follow_count: json_u32(data, "follow_count"),
        be_follow_count: json_u32(data, "be_follow_count"),
        level: json_u32(data, "level"),
        location: json_str(data, "location_str")
            .or_else(|| json_str(data, "location"))
            .unwrap_or_default(),
        home_url: format!("https://my.hupu.com/{euid}?tabKey=2"),
        header: json_str(data, "header").unwrap_or_default(),
    })
}

fn parse_reply_list(data: &Value, limit: u32) -> Result<Vec<UserReplyRecord>> {
    let list = find_reply_array(data).ok_or_else(|| anyhow!("响应中无回帖列表"))?;
    let mut out = Vec::new();
    for item in list.iter().take(limit as usize) {
        if let Some(record) = parse_reply_item(item) {
            out.push(record);
        }
    }
    Ok(out)
}

fn find_reply_array(data: &Value) -> Option<&Vec<Value>> {
    if let Some(arr) = data.as_array() {
        return Some(arr);
    }
    for key in ["list", "records", "data", "replyList", "postList", "items"] {
        if let Some(arr) = data.get(key).and_then(|v| v.as_array()) {
            return Some(arr);
        }
    }
    None
}

fn parse_reply_item(v: &Value) -> Option<UserReplyRecord> {
    let content = strip_html(
        &json_str(v, "content")
            .or_else(|| json_str(v, "replyContent"))
            .or_else(|| json_str(v, "text"))
            .or_else(|| json_str(v, "quoteContent"))
            .unwrap_or_default(),
    );
    if content.is_empty() {
        return None;
    }

    let tid = json_str(v, "tid")
        .or_else(|| json_str(v, "threadId"))
        .unwrap_or_default();
    let pid = json_str(v, "pid")
        .or_else(|| json_str(v, "replyId"))
        .or_else(|| json_str(v, "id"))
        .unwrap_or_default();
    let thread_title = json_str(v, "title")
        .or_else(|| json_str(v, "threadTitle"))
        .or_else(|| json_str(v, "topicTitle"))
        .unwrap_or_else(|| "（无标题）".to_string());
    let time = json_str(v, "createTimeStr")
        .or_else(|| json_str(v, "createdAtFormat"))
        .or_else(|| json_str(v, "time"))
        .or_else(|| json_str(v, "createTime"))
        .unwrap_or_default();

    let thread_url = json_str(v, "url")
        .or_else(|| json_str(v, "threadUrl"))
        .unwrap_or_else(|| {
            if tid.is_empty() {
                String::new()
            } else {
                format!("https://bbs.hupu.com/{tid}.html")
            }
        });
    let reply_url = if !pid.is_empty() && !tid.is_empty() {
        format!("https://bbs.hupu.com/{tid}.html#{pid}")
    } else {
        thread_url.clone()
    };

    Some(UserReplyRecord {
        content,
        thread_title,
        thread_url,
        reply_url,
        pid,
        tid,
        time,
        lights: json_u32(v, "lights")
            .max(json_u32(v, "lightCount"))
            .max(json_u32(v, "allLightCount")),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_euid_from_url() {
        assert_eq!(
            parse_euid("https://my.hupu.com/25900223922805?tabKey=2").unwrap(),
            "25900223922805"
        );
    }
}
