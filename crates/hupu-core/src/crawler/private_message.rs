//! 私信（sendPm）API 与目标用户解析。
//!
//! 虎扑私信需要 `deviceId`；重复发送相同内容会返回 internalCode `PC060001`。

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::crawler::client::{extract_cookie_value, HupuClient};
use crate::crawler::user::{fetch_user_profile, parse_euid};

/// 私信发送接口 URL。
const SEND_PM_URL: &str = "https://my.hupu.com/pcmapi/pc/space/v1/sendPm";

/// 全局递增序号，用于 [`finalize_pm_content`] 避免内容完全相同。
static PM_SERIAL: AtomicU64 = AtomicU64::new(1);

/// 在行尾追加递增数字，避免虎扑 PC060001 重复发送拦截。
pub fn finalize_pm_content(base: &str) -> String {
    let base = base.trim();
    if base.is_empty() {
        return String::new();
    }
    let n = PM_SERIAL.fetch_add(1, Ordering::Relaxed);
    format!("{base}{n}")
}

/// 私信目标：解析后的 puid，及可选的 euid/昵称。
#[derive(Debug, Clone)]
pub struct PrivateMessageTarget {
    pub puid: String,
    pub euid: Option<String>,
    pub nickname: Option<String>,
}

/// 私信发送成功后的接口返回摘要。
#[derive(Debug, Clone)]
pub struct PrivateMessageResult {
    pub message: String,
    pub msg_id: String,
}

/// 私信发送错误：重复发送或通用错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivateMessageSendError {
    Duplicate,
    Other(String),
}

impl std::fmt::Display for PrivateMessageSendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Duplicate => write!(
                f,
                "重复发送：与近期已发内容相同。接口与 Cookie 正常，请更换文案或稍后再试"
            ),
            Self::Other(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for PrivateMessageSendError {}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SendPmBody {
    content: String,
    puid: u64,
    device_id: String,
    allow_link: String,
}

#[derive(Debug, Deserialize)]
struct ApiEnvelope {
    code: i32,
    #[serde(default, rename = "internalCode")]
    internal_code: Option<String>,
    #[serde(default)]
    msg: Option<String>,
    data: Option<Value>,
}

/// 用户输入类型：纯数字 puid 或主页 URL/euid。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UserTargetKind {
    Puid,
    Euid,
}

/// 解析用户输入为 puid 或 euid 类型。
pub(crate) fn parse_user_target(input: &str) -> anyhow::Result<(UserTargetKind, String)> {
    let input = input.trim();
    if input.is_empty() {
        anyhow::bail!("用户 ID 不能为空");
    }
    if let Ok(euid) = parse_euid(input) {
        if input.contains("my.hupu.com") || euid.len() >= 12 {
            return Ok((UserTargetKind::Euid, euid));
        }
    }
    if input.chars().all(|c| c.is_ascii_digit()) {
        return Ok((UserTargetKind::Puid, input.to_string()));
    }
    anyhow::bail!("无法解析用户 ID，请填写 puid 或个人主页 URL/euid")
}

/// 将用户输入（puid 或 URL）解析为私信目标；euid 需额外请求用户资料换取 puid。
pub async fn resolve_private_message_target(
    client: &HupuClient,
    input: &str,
) -> anyhow::Result<PrivateMessageTarget> {
    let (kind, id) = parse_user_target(input)?;
    match kind {
        UserTargetKind::Puid => Ok(PrivateMessageTarget {
            puid: id,
            euid: None,
            nickname: None,
        }),
        UserTargetKind::Euid => {
            let profile = fetch_user_profile(client, &id).await?;
            if profile.puid.is_empty() {
                anyhow::bail!("用户资料中缺少 puid");
            }
            Ok(PrivateMessageTarget {
                puid: profile.puid.clone(),
                euid: Some(profile.euid.clone()),
                nickname: Some(profile.nickname.clone()),
            })
        }
    }
}

/// 解析 deviceId：优先使用配置值，否则从 Cookie 的 deviceId/smid 等字段读取。
pub fn resolve_device_id(configured: &str, cookie: Option<&str>) -> String {
    let configured = configured.trim();
    if !configured.is_empty() {
        return configured.to_string();
    }
    if let Some(cookie) = cookie {
        for key in ["deviceId", "deviceid", "smid", "shumeiId"] {
            if let Some(v) = extract_cookie_value(cookie, key) {
                if !v.is_empty() {
                    return v;
                }
            }
        }
    }
    String::new()
}

/// 从 Cookie 的 `u=euid|puid|...` 格式中提取当前登录用户的 puid。
pub fn parse_login_puid(cookie: &str) -> Option<String> {
    extract_cookie_value(cookie, "u").and_then(|u| {
        let part = u.split('|').nth(1)?;
        if part.is_empty() {
            None
        } else {
            Some(part.to_string())
        }
    })
}

/// 发送前/失败时的请求诊断摘要（不含完整 Cookie/deviceId）。
pub fn format_send_pm_diagnostics(
    client: &HupuClient,
    target: &PrivateMessageTarget,
    content: &str,
    device_id: &str,
    referer: &str,
) -> String {
    let cookie = client.cookie().unwrap_or("");
    let has_csrf = extract_cookie_value(cookie, "csrfToken")
        .filter(|v| !v.is_empty())
        .is_some();
    let login_puid = parse_login_puid(cookie).unwrap_or_else(|| "?".to_string());
    format!(
        "诊断: target_puid={}, login_puid={}, deviceId={} ({} 字符), csrfToken={}, referer={}, content_len={}",
        target.puid,
        login_puid,
        mask_secret(device_id),
        device_id.len(),
        if has_csrf { "有" } else { "无" },
        referer,
        content.chars().count(),
    )
}

fn mask_secret(s: &str) -> String {
    if s.is_empty() {
        return "缺失".to_string();
    }
    if s.len() <= 12 {
        return "***".to_string();
    }
    format!("{}…{}", &s[..6], &s[s.len() - 4..])
}

/// 发送一条私信；内容经 [`finalize_pm_content`] 处理后提交。
pub async fn send_private_message(
    client: &HupuClient,
    target: &PrivateMessageTarget,
    content: &str,
    device_id: &str,
) -> Result<PrivateMessageResult, PrivateMessageSendError> {
    if client.cookie().is_none() {
        return Err(PrivateMessageSendError::Other(
            "未配置 Cookie，无法发送私信".to_string(),
        ));
    }
    let content = finalize_pm_content(content);
    if content.is_empty() {
        return Err(PrivateMessageSendError::Other("私信内容不能为空".to_string()));
    }
    if content.chars().count() > 500 {
        return Err(PrivateMessageSendError::Other("私信内容过长".to_string()));
    }

    let puid: u64 = target.puid.parse().map_err(|_| {
        PrivateMessageSendError::Other(format!("无效的目标 puid: {}", target.puid))
    })?;

    let device_id = resolve_device_id(device_id, client.cookie());
    if device_id.is_empty() {
        return Err(PrivateMessageSendError::Other(
            "缺少 deviceId。请在私信配置中填写，或从浏览器 F12 → Network → sendPm 请求的 Payload 中复制 deviceId 字段"
                .to_string(),
        ));
    }

    let referer = target
        .euid
        .as_deref()
        .map(|e| format!("https://my.hupu.com/{e}"))
        .unwrap_or_else(|| "https://my.hupu.com/personalMessage".to_string());

    let body = SendPmBody {
        content: content.clone(),
        puid,
        device_id: device_id.clone(),
        allow_link: "1".to_string(),
    };

    let diagnostics =
        format_send_pm_diagnostics(client, target, &content, &device_id, &referer);

    let env: ApiEnvelope = client
        .post_json(SEND_PM_URL, &referer, &body)
        .await
        .map_err(|e| PrivateMessageSendError::Other(format!("{e}; {diagnostics}")))?;

    if env.code != 1 && env.code != 200 {
        let internal = env.internal_code.unwrap_or_default();
        let msg = env.msg.unwrap_or_else(|| format!("code={}", env.code));
        if is_duplicate_response(&internal, &msg) {
            return Err(PrivateMessageSendError::Duplicate);
        }
        return Err(PrivateMessageSendError::Other(format!(
            "发送私信失败: {msg} (internalCode={internal}); {diagnostics}"
        )));
    }

    Ok(parse_send_result(env))
}

/// 判断是否为虎扑「重复发送」错误（PC060001）。
fn is_duplicate_response(internal_code: &str, msg: &str) -> bool {
    internal_code == "PC060001" || msg.contains("重复发送")
}

fn parse_send_result(env: ApiEnvelope) -> PrivateMessageResult {
    let msg_id = env
        .data
        .as_ref()
        .and_then(|d| {
            json_str(d, "msgId")
                .or_else(|| json_str(d, "insert_id"))
                .or_else(|| json_str(d, "messageId"))
                .or_else(|| json_str(d, "id"))
        })
        .unwrap_or_else(|| "?".to_string());

    PrivateMessageResult {
        message: env
            .msg
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| "私信发送成功".to_string()),
        msg_id,
    }
}

fn json_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(|val| match val {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_puid_and_euid() {
        assert_eq!(
            parse_user_target("118882239").unwrap(),
            (UserTargetKind::Puid, "118882239".to_string())
        );
        assert_eq!(
            parse_user_target("https://my.hupu.com/25900223922805")
                .unwrap()
                .0,
            UserTargetKind::Euid
        );
    }

    #[test]
    fn resolve_device_id_prefers_config() {
        let cookie = "deviceId=from-cookie; u=1|2|0";
        assert_eq!(
            resolve_device_id("from-config", Some(cookie)),
            "from-config"
        );
    }

    #[test]
    fn resolve_device_id_from_cookie() {
        let cookie = "deviceId=abc123; u=1|2|0";
        assert_eq!(resolve_device_id("", Some(cookie)), "abc123");
    }

    #[test]
    fn parse_login_puid_from_cookie() {
        let cookie = "u=25900223922805|118882239|0; csrfToken=abc";
        assert_eq!(parse_login_puid(cookie).as_deref(), Some("118882239"));
    }

    #[test]
    fn finalize_pm_content_appends_serial() {
        let a = finalize_pm_content("你好");
        let b = finalize_pm_content("你好");
        assert!(a.starts_with("你好"));
        assert!(b.starts_with("你好"));
        assert_ne!(a, b);
    }

    #[test]
    fn duplicate_response_detection() {
        assert!(is_duplicate_response("PC060001", "重复发送"));
        assert!(!is_duplicate_response("PC000001", "其他错误"));
    }
}
