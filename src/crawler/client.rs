use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, ORIGIN, REFERER, USER_AGENT};
use serde::de::DeserializeOwned;

const USER_AGENT_STR: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

pub struct HupuClient {
    inner: reqwest::Client,
    cookie: Option<String>,
}

impl HupuClient {
    pub fn new() -> Result<Self> {
        Self::with_cookie(None)
    }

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

    pub fn cookie(&self) -> Option<&str> {
        self.cookie.as_deref()
    }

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
            .with_context(|| format!("GET 失败: {url}"))?;
        let status = resp.status();
        let text = resp.text().await.context("读取响应失败")?;
        if !status.is_success() {
            anyhow::bail!("HTTP {status}: {text}");
        }
        serde_json::from_str(&text).with_context(|| format!("解析 JSON 失败: {text}"))
    }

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
            .with_context(|| format!("POST 失败: {url}"))?;

        let status = resp.status();
        let text = resp.text().await.context("读取响应失败")?;
        if !status.is_success() {
            anyhow::bail!("HTTP {status}: {text}");
        }
        serde_json::from_str(&text).with_context(|| format!("解析 JSON 失败: {text}"))
    }
}

pub fn extract_cookie_value(cookie: &str, name: &str) -> Option<String> {
    cookie.split(';').find_map(|part| {
        let part = part.trim();
        part.strip_prefix(name)
            .and_then(|v| v.strip_prefix('='))
            .map(|v| v.to_string())
    })
}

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

pub fn cookie_summary(cookie: &str) -> String {
    let count = cookie.split(';').filter(|p| p.contains('=')).count();
    let logged_in = cookie.contains("u=") || cookie.contains("_HUPUSSOID=");
    format!(
        "{} 个字段，登录状态: {}",
        count,
        if logged_in { "已登录" } else { "未登录" }
    )
}
