//! 楼中楼回复 API：解析帖子元数据并调用 `createReply` 接口。

use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::crawler::client::HupuClient;
use crate::crawler::parser;

/// 虎扑 PC 端楼中楼回复接口。
const CREATE_REPLY_URL: &str = "https://bbs.hupu.com/pcmapi/pc/bbs/v1/createReply";

/// 发帖所需的帖子维度信息（从详情页 __NEXT_DATA__ 提取）。
#[derive(Debug, Clone)]
pub struct ThreadMeta {
    pub tid: String,
    pub fid: u32,
    pub topic_id: u32,
    pub title: String,
}

/// createReply 请求体（字段名 camelCase 与接口一致）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateReplyBody {
    fid: u32,
    topic_id: u32,
    video_cover: String,
    video_url: String,
    video_source: String,
    video_preview: String,
    content: String,
    shumei_id: String,
    deviceid: String,
    quote_id: String,
    tid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<ReplyQuoteData>,
}

#[derive(Debug, Clone, Serialize)]
struct ReplyQuoteData {
    atc_content: String,
}

#[derive(Debug, Deserialize)]
struct CreateReplyResponse {
    code: i32,
    #[serde(default, rename = "internalCode")]
    internal_code: String,
    #[serde(default)]
    msg: Option<String>,
    data: Option<CreateReplyData>,
}

#[derive(Debug, Deserialize)]
struct CreateReplyData {
    pid: Option<u64>,
    #[serde(default, rename = "toastMsg")]
    toast_msg: Option<String>,
}

/// 回复成功后的返回信息。
#[derive(Debug, Clone)]
pub struct ReplyResult {
    pub pid: String,
    pub message: String,
}

/// 从帖子 URL 提取 tid（支持 `641054493-5.html` 分页格式）。
pub fn parse_tid_from_url(url: &str) -> Result<String> {
    let re = Regex::new(r"/(\d+)(?:-\d+)?\.html").context("正则编译失败")?;
    re.captures(url)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .ok_or_else(|| anyhow!("无法从 URL 解析 tid: {url}"))
}

/// 请求帖子页并解析 fid、topicId 等发帖必需字段。
pub async fn fetch_thread_meta(client: &HupuClient, thread_url: &str) -> Result<ThreadMeta> {
    let tid = parse_tid_from_url(thread_url)?;
    let url = format!("https://bbs.hupu.com/{tid}.html");
    let html = client.get_text(&url).await?;
    let detail = parser::parse_thread_detail(&html, &url)?;
    let json_str = extract_next_data(&html)?;
    let root: Value = serde_json::from_str(json_str).context("解析 __NEXT_DATA__ 失败")?;
    let thread = root
        .pointer("/props/pageProps/detail/thread")
        .ok_or_else(|| anyhow!("thread 节点不存在"))?;

    let fid = json_u32_field(thread, "fid")
        .or_else(|| {
            thread
                .get("topic")
                .and_then(|t| json_u32_field(t, "fid"))
        })
        .ok_or_else(|| anyhow!("fid 不存在"))?;
    let topic_id = json_u32_field(thread, "topicId")
        .or_else(|| {
            thread
                .get("topic")
                .and_then(|t| json_u32_field(t, "topicId"))
        })
        .ok_or_else(|| anyhow!("topicId 不存在"))?;

    Ok(ThreadMeta {
        tid,
        fid,
        topic_id,
        title: detail.title,
    })
}

/// 对指定 pid 发送楼中楼回复（引用回复）。
///
/// `target_pid` 为被回复楼层 ID；内容会自动包裹 `<p>` 标签。
pub async fn create_reply(
    client: &HupuClient,
    meta: &ThreadMeta,
    target_pid: &str,
    content: &str,
) -> Result<ReplyResult> {
    if client.cookie().is_none() {
        anyhow::bail!("未配置 Cookie，无法发帖");
    }

    let text = content.trim();
    if text.is_empty() {
        anyhow::bail!("回复内容不能为空");
    }

    let html_content = if text.starts_with("<p>") {
        text.to_string()
    } else {
        format!("<p>{text}</p>")
    };

    let referer = format!("https://bbs.hupu.com/{}.html", meta.tid);
    let body = CreateReplyBody {
        fid: meta.fid,
        topic_id: meta.topic_id,
        video_cover: String::new(),
        video_url: String::new(),
        video_source: String::new(),
        video_preview: String::new(),
        content: html_content.clone(),
        shumei_id: String::new(),
        deviceid: String::new(),
        quote_id: target_pid.to_string(),
        tid: meta.tid.clone(),
        pid: Some(target_pid.to_string()),
        data: Some(ReplyQuoteData {
            atc_content: html_content,
        }),
    };

    let resp: CreateReplyResponse = client
        .post_json(CREATE_REPLY_URL, &referer, &body)
        .await?;

    if resp.code != 1 && resp.code != 200 {
        let msg = resp.msg.unwrap_or_else(|| format!("code={}", resp.code));
        anyhow::bail!("回复失败: {msg} (internalCode={})", resp.internal_code);
    }

    let new_pid = resp
        .data
        .as_ref()
        .and_then(|d| d.pid)
        .map(|p| p.to_string())
        .unwrap_or_else(|| "?".to_string());

    Ok(ReplyResult {
        pid: new_pid,
        message: resp
            .data
            .and_then(|d| d.toast_msg)
            .unwrap_or_else(|| "回复成功".to_string()),
    })
}

fn extract_next_data(html: &str) -> Result<&str> {
    let marker = r#"<script id="__NEXT_DATA__" type="application/json">"#;
    let start = html
        .find(marker)
        .ok_or_else(|| anyhow!("未找到 __NEXT_DATA__"))?
        + marker.len();
    let rest = &html[start..];
    let end = rest.find("</script>").unwrap_or(rest.len());
    Ok(rest[..end].trim())
}

fn json_u32_field(v: &Value, key: &str) -> Option<u32> {
    v.get(key).and_then(|val| match val {
        Value::Number(n) => n.as_u64().map(|x| x as u32),
        Value::String(s) => s.parse().ok(),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tid_works() {
        assert_eq!(
            parse_tid_from_url("https://bbs.hupu.com/641054493-5.html#162258").unwrap(),
            "641054493"
        );
    }

    #[test]
    fn json_u32_field_accepts_string() {
        let v: Value = serde_json::json!({ "fid": "1389", "topicId": "184" });
        assert_eq!(json_u32_field(&v, "fid"), Some(1389));
        assert_eq!(json_u32_field(&v, "topicId"), Some(184));
    }
}
