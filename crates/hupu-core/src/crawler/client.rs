//! HTTP 客户端封装：模拟浏览器请求头，支持 Cookie 与 CSRF 鉴权。
//!
//! 虎扑 BBS 与 my.hupu.com 空间 API 共用此客户端；需登录的操作须传入有效 Cookie。

use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, ORIGIN, REFERER, USER_AGENT};
use serde::de::DeserializeOwned;

/// 模拟 Chrome 的 User-Agent，降低被识别为脚本的风险。
const USER_AGENT_STR: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// 虎扑 HTTP 客户端，内置 gzip、Cookie 存储与超时设置。
pub struct HupuClient {
    inner: reqwest::Client,
    /// 用户登录 Cookie，写入请求头 `Cookie` 及 `csrfToken`。
    cookie: Option<String>,
}

impl HupuClient {
    /// 创建无 Cookie 的匿名客户端（用于公开页面抓取）。
    pub fn new() -> Result<Self> {
        Self::with_cookie(None)
    }

    /// 创建客户端并附带 Cookie（用于需登录的 API）。
    pub fn with_cookie(cookie: Option<String>) -> Result<Self> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_STR));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/json,*/*;q=0.9",
            ),
        );
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("zh-CN,zh;q=0.9,en;q=0.8"),
        );

        let inner = reqwest::Client::builder()
            .default_headers(headers)
            .cookie_store(true)
            .gzip(true)
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .context("创建 HTTP 客户端失败")?;

        Ok(Self { inner, cookie })
    }

    /// 返回当前绑定的 Cookie 字符串。
    pub fn cookie(&self) -> Option<&str> {
        self.cookie.as_deref()
    }

    /// 构造 POST JSON 请求所需的鉴权头：Cookie、csrfToken、Origin、Referer。
    fn auth_headers(&self, referer: &str) -> Result<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_STR));
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            REFERER,
            HeaderValue::from_str(referer).context("无效 Referer")?,
        );
        let origin = if referer.contains("my.hupu.com") {
            "https://my.hupu.com"
        } else {
            "https://bbs.hupu.com"
        };
        headers.insert(ORIGIN, HeaderValue::from_static(origin));
        if let Some(cookie) = &self.cookie {
            headers.insert(
                reqwest::header::COOKIE,
                HeaderValue::from_str(cookie).context("无效 Cookie")?,
            );
            if let Some(csrf) = extract_cookie_value(cookie, "csrfToken") {
                headers.insert(
                    "csrfToken",
                    HeaderValue::from_str(&csrf).context("无效 csrfToken")?,
                );
            }
        }
        Ok(headers)
    }

    /// GET 请求并返回 HTML/纯文本响应体。
    pub async fn get_text(&self, url: &str) -> Result<String> {
        let mut req = self.inner.get(url);
        if let Some(cookie) = &self.cookie {
            req = req.header(reqwest::header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .with_context(|| format!("请求失败: {url}"))?
            .error_for_status()
            .with_context(|| format!("HTTP 错误: {url}"))?;

        resp.text()
            .await
            .with_context(|| format!("读取响应失败: {url}"))
    }

    /// GET 请求并解析 JSON 响应；自动附带 Cookie 与 CSRF。
    pub async fn get_json<T: DeserializeOwned>(&self, url: &str, referer: &str) -> Result<T> {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_STR));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("zh-CN,zh;q=0.9,en;q=0.8"),
        );
        let origin = if referer.contains("my.hupu.com") {
            "https://my.hupu.com"
        } else {
            "https://bbs.hupu.com"
        };
        headers.insert(ORIGIN, HeaderValue::from_static(origin));
        headers.insert(
            REFERER,
            HeaderValue::from_str(referer).context("无效 Referer")?,
        );
        if let Some(cookie) = &self.cookie {
            headers.insert(
                reqwest::header::COOKIE,
                HeaderValue::from_str(cookie).context("无效 Cookie")?,
            );
            if let Some(csrf) = extract_cookie_value(cookie, "csrfToken") {
                headers.insert(
                    "csrfToken",
                    HeaderValue::from_str(&csrf).context("无效 csrfToken")?,
                );
            }
        }

        let resp = self
            .inner
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("GET 请求发送失败 ({url}): {}", format_error_chain(&e)))?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| anyhow::anyhow!("GET 响应读取失败 ({url}, HTTP {status}): {}", format_error_chain(&e)))?;
        if !status.is_success() {
            anyhow::bail!(
                "GET HTTP {status} ({url}): {}",
                truncate_for_log(&text, 800)
            );
        }
        serde_json::from_str(&text).map_err(|e| {
            anyhow::anyhow!(
                "GET JSON 解析失败 ({url}): {e}; body={}",
                truncate_for_log(&text, 800)
            )
        })
    }

    /// POST JSON 请求体并解析响应。
    pub async fn post_json<T: DeserializeOwned>(
        &self,
        url: &str,
        referer: &str,
        body: &impl serde::Serialize,
    ) -> Result<T> {
        let headers = self.auth_headers(referer)?;
        let resp = self
            .inner
            .post(url)
            .headers(headers)
            .json(body)
            .send()
            .await
            .map_err(|e| anyhow::anyhow!("POST 请求发送失败 ({url}): {}", format_error_chain(&e)))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| anyhow::anyhow!("POST 响应读取失败 ({url}, HTTP {status}): {}", format_error_chain(&e)))?;
        if !status.is_success() {
            anyhow::bail!(
                "POST HTTP {status} ({url}): {}",
                truncate_for_log(&text, 800)
            );
        }
        serde_json::from_str(&text).map_err(|e| {
            anyhow::anyhow!(
                "POST JSON 解析失败 ({url}): {e}; body={}",
                truncate_for_log(&text, 800)
            )
        })
    }
}

/// 将错误链格式化为可读字符串（用于日志）。
fn format_error_chain(err: &(dyn std::error::Error + 'static)) -> String {
    let mut parts = vec![err.to_string()];
    let mut src = err.source();
    while let Some(e) = src {
        parts.push(e.to_string());
        src = e.source();
    }
    parts.join(" → ")
}

/// 截断过长文本，避免日志刷屏。
fn truncate_for_log(text: &str, max_len: usize) -> String {
    if text.chars().count() <= max_len {
        return text.to_string();
    }
    let truncated: String = text.chars().take(max_len).collect();
    format!("{truncated}…({} 字符)", text.chars().count())
}
/// 从 Cookie 字符串中提取指定键的值（如 `csrfToken`、`deviceId`）。
pub fn extract_cookie_value(cookie: &str, name: &str) -> Option<String> {
    cookie.split(';').find_map(|part| {
        let part = part.trim();
        part.strip_prefix(name)
            .and_then(|v| v.strip_prefix('='))
            .map(|v| v.to_string())
    })
}

/// 校验 Cookie 非空且包含虎扑登录标识（`u=` 或 `_HUPUSSOID=`）。
pub fn validate_hupu_cookie(cookie: &str) -> Result<()> {
    let cookie = cookie.trim();
    if cookie.is_empty() {
        anyhow::bail!("Cookie 不能为空");
    }
    if !cookie.contains("u=") && !cookie.contains("_HUPUSSOID=") {
        anyhow::bail!("Cookie 中缺少登录字段，请确认已在浏览器登录虎扑");
    }
    Ok(())
}

/// 生成 Cookie 摘要（字段数量 + 是否已登录），用于 UI 展示。
pub fn cookie_summary(cookie: &str) -> String {
    let count = cookie.split(';').filter(|p| p.contains('=')).count();
    let logged_in = cookie.contains("u=") || cookie.contains("_HUPUSSOID=");
    format!(
        "{} 个字段，登录状态: {}",
        count,
        if logged_in { "已登录" } else { "未登录" }
    )
}
