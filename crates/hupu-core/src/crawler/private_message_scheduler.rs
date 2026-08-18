//! 私信定时发送调度器：解析目标用户后按间隔循环发送。

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::Result;
use tokio::sync::mpsc;

use crate::crawler::client::HupuClient;
use crate::crawler::private_message::{
    format_send_pm_diagnostics, resolve_device_id, resolve_private_message_target,
    send_private_message, PrivateMessageSendError,
};
use crate::models::{PrivateMessageConfig, PrivateMessageEvent};

/// 定时私信任务执行器。
pub struct PrivateMessageScheduler {
    cancel: Arc<AtomicBool>,
}

impl PrivateMessageScheduler {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self { cancel }
    }

    /// 主循环：解析目标 → 发送私信 → 等待；重复发送错误时跳过并继续。
    pub async fn run(
        &self,
        config: PrivateMessageConfig,
        tx: mpsc::UnboundedSender<PrivateMessageEvent>,
    ) -> Result<()> {
        let _ = tx.send(PrivateMessageEvent::Started);

        let client = HupuClient::with_cookie(Some(config.cookie.clone()))?;
        let target = resolve_private_message_target(&client, &config.target_user).await?;
        let _ = tx.send(PrivateMessageEvent::TargetResolved {
            puid: target.puid.clone(),
            nickname: target.nickname.clone(),
        });

        if config.messages.is_empty() {
            let _ = tx.send(PrivateMessageEvent::Error {
                message: "私信内容列表为空".to_string(),
            });
            return Ok(());
        }

        let mut sent = 0u32;
        let mut msg_index = 0usize;

        loop {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(PrivateMessageEvent::Stopped { sent });
                return Ok(());
            }

            if config.max_count > 0 && sent >= config.max_count {
                let _ = tx.send(PrivateMessageEvent::Finished { sent });
                return Ok(());
            }

            let content = if config.rotate_messages {
                let c = config.messages[msg_index % config.messages.len()].clone();
                msg_index += 1;
                c
            } else {
                config.messages[0].clone()
            };

            let _ = tx.send(PrivateMessageEvent::Progress {
                content: content.clone(),
                message: format!("正在发送第 {} 条私信…", sent + 1),
            });

            let referer = target
                .euid
                .as_deref()
                .map(|e| format!("https://my.hupu.com/{e}"))
                .unwrap_or_else(|| "https://my.hupu.com/personalMessage".to_string());
            let device_id = resolve_device_id(&config.device_id, client.cookie());
            let preview_content = if content.chars().count() > 40 {
                format!("{}…", content.chars().take(40).collect::<String>())
            } else {
                content.clone()
            };
            let _ = tx.send(PrivateMessageEvent::Progress {
                content: preview_content,
                message: format!(
                    "请求 sendPm: {}",
                    format_send_pm_diagnostics(&client, &target, &content, &device_id, &referer)
                ),
            });

            match send_private_message(&client, &target, &content, &config.device_id).await {
                Ok(result) => {
                    sent += 1;
                    let _ = tx.send(PrivateMessageEvent::Sent {
                        content,
                        msg_id: result.msg_id,
                        message: result.message,
                        total: sent,
                    });
                }
                Err(PrivateMessageSendError::Duplicate) => {
                    let _ = tx.send(PrivateMessageEvent::DuplicateSkipped { content });
                }
                Err(PrivateMessageSendError::Other(message)) => {
                    let _ = tx.send(PrivateMessageEvent::Error {
                        message: format!("发送失败: {message}"),
                    });
                    if config.stop_on_error {
                        return Ok(());
                    }
                }
            }

            if config.max_count > 0 && sent >= config.max_count {
                let _ = tx.send(PrivateMessageEvent::Finished { sent });
                return Ok(());
            }

            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(PrivateMessageEvent::Stopped { sent });
                return Ok(());
            }

            let wait_secs = config.interval_secs;
            let _ = tx.send(PrivateMessageEvent::Waiting {
                secs: wait_secs,
                next_content: if config.rotate_messages {
                    config.messages[msg_index % config.messages.len()].clone()
                } else {
                    config.messages[0].clone()
                },
            });

            for _ in 0..wait_secs {
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(PrivateMessageEvent::Stopped { sent });
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            }
        }
    }
}
