//! 虎扑 BBS 页面解析：从 HTML 内嵌 JSON 或 DOM 结构提取帖子数据。
//!
//! 列表页优先解析 `window.$$data`；详情页解析 `__NEXT_DATA__`（Next.js SSR 数据）。

use anyhow::{anyhow, Context, Result};
use regex::Regex;
use serde_json::Value;

use crate::models::{ReplyItem, ThreadDetail, ThreadItem, strip_html};

/// 解析板块列表页，返回当前页的 [`ThreadItem`] 列表。
///
/// 先尝试 `window.$$data` JSON，失败则回退到正则匹配 HTML。
pub fn parse_thread_list(html: &str, page: u32) -> Result<Vec<ThreadItem>> {
    if let Ok(items) = parse_from_embedded_data(html, page) {
        if !items.is_empty() {
            return Ok(items);
        }
    }
    parse_from_html_fallback(html, page)
}

/// 从 `window.$$data=` 后的 JSON 解析帖子列表。
fn parse_from_embedded_data(html: &str, page: u32) -> Result<Vec<ThreadItem>> {
    let json_str = extract_json_after_marker(html, "window.$$data=")
        .ok_or_else(|| anyhow!("未找到 window.$$data"))?;
    let root: Value = serde_json::from_str(json_str).context("解析列表 JSON 失败")?;

    let threads = root
        .pointer("/pageData/threads")
        .and_then(|v| v.as_array())
        .ok_or_else(|| anyhow!("pageData.threads 不存在"))?;

    let mut items = Vec::with_capacity(threads.len());
    for t in threads {
        let tid = json_str_field(t, "tid").unwrap_or_default();
        if tid.is_empty() {
            continue;
        }
        let url = json_str_field(t, "url").unwrap_or_else(|| format!("/{tid}.html"));
        let full_url = if url.starts_with("http") {
            url
        } else {
            format!("https://bbs.hupu.com{url}")
        };

        items.push(ThreadItem {
            tid,
            title: json_str_field(t, "title").unwrap_or_default(),
            url: full_url,
            lights: json_u32_field(t, "lights"),
            replies: json_u32_field(t, "replies"),
            board: t
                .pointer("/topic/name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            page,
        });
    }
    Ok(items)
}

/// HTML 正则回退解析（当内嵌 JSON 缺失时使用）。
fn parse_from_html_fallback(html: &str, page: u32) -> Result<Vec<ThreadItem>> {
    let re = Regex::new(
        r#"<a href="/(\d+)\.html"[^>]*>\s*<span class="t-title">([^<]*)</span></a>\s*<span class="t-lights">(\d+)亮</span>\s*<span class="t-replies">(\d+)回复</span>"#,
    )?;
    let board_re = Regex::new(r#"<div class="t-label"><a[^>]*>([^<]+)</a></div>"#)?;

    let mut items = Vec::new();
    for cap in re.captures_iter(html) {
        let tid = cap.get(1).map(|m| m.as_str()).unwrap_or_default().to_string();
        let title = cap.get(2).map(|m| m.as_str()).unwrap_or_default().to_string();
        let lights: u32 = cap.get(3).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);
        let replies: u32 = cap.get(4).and_then(|m| m.as_str().parse().ok()).unwrap_or(0);

        items.push(ThreadItem {
            tid: tid.clone(),
            title,
            url: format!("https://bbs.hupu.com/{tid}.html"),
            lights,
            replies,
            board: String::new(),
            page,
        });
    }

    if items.is_empty() {
        return Err(anyhow!("HTML 回退解析未找到帖子"));
    }

    for (item, board_cap) in items.iter_mut().zip(board_re.captures_iter(html)) {
        item.board = board_cap
            .get(1)
            .map(|m| m.as_str())
            .unwrap_or("")
            .to_string();
    }

    Ok(items)
}

/// 解析帖子详情页，提取正文、元数据及回复列表。
pub fn parse_thread_detail(html: &str, url: &str) -> Result<ThreadDetail> {
    let json_str = extract_json_after_marker(html, r#"<script id="__NEXT_DATA__" type="application/json">"#)
        .or_else(|| extract_json_after_marker(html, "__NEXT_DATA__"))
        .ok_or_else(|| anyhow!("未找到 __NEXT_DATA__"))?;

    let root: Value = serde_json::from_str(json_str).context("解析详情 JSON 失败")?;
    let detail = root
        .pointer("/props/pageProps/detail")
        .ok_or_else(|| anyhow!("detail 节点不存在"))?;
    let thread = detail
        .get("thread")
        .ok_or_else(|| anyhow!("thread 节点不存在"))?;

    let tid = json_str_field(thread, "tid").unwrap_or_default();
    let title = json_str_field(thread, "title").unwrap_or_default();
    let author = thread
        .get("author")
        .and_then(|a| a.get("puname").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();
    let content_raw = json_str_field(thread, "content").unwrap_or_default();
    let content = strip_html(&content_raw);
    let board = thread
        .get("topic")
        .and_then(|t| t.get("name").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();

    let reply_items = detail
        .pointer("/replies/list")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|r| {
                    let pid = json_str_field(r, "pid")?;
                    let author = r
                        .get("author")
                        .and_then(|a| a.get("puname").and_then(|v| v.as_str()))
                        .unwrap_or("")
                        .to_string();
                    let content_raw = json_str_field(r, "content").unwrap_or_default();
                    Some(ReplyItem {
                        pid,
                        author,
                        content: strip_html(&content_raw),
                        created_at: json_str_field(r, "createdAtFormat")
                            .or_else(|| json_str_field(r, "createdAt"))
                            .unwrap_or_default(),
                        lights: json_u32_field(r, "allLightCount"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(ThreadDetail {
        tid: tid.clone(),
        title,
        url: if url.is_empty() {
            format!("https://bbs.hupu.com/{tid}.html")
        } else {
            url.to_string()
        },
        author,
        content,
        lights: json_u32_field(thread, "lights"),
        replies: json_u32_field(thread, "replies"),
        created_at: json_str_field(thread, "createdAtFormat")
            .or_else(|| json_str_field(thread, "createdAt"))
            .unwrap_or_default(),
        board,
        reply_items,
    })
}

/// 在 HTML 中定位 marker 后的 JSON 片段（至 `</script>` 或结尾）。
fn extract_json_after_marker<'a>(html: &'a str, marker: &str) -> Option<&'a str> {
    let start = html.find(marker)? + marker.len();
    let rest = &html[start..];
    let end = rest.find("</script>").unwrap_or(rest.len());
    let raw = rest[..end].trim().trim_end_matches(';').trim();
    Some(raw)
}

fn json_str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|val| match val {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn json_u32_field(v: &Value, key: &str) -> u32 {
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
    fn strip_html_basic() {
        assert_eq!(strip_html("<p>hello</p>"), "hello");
    }
}
