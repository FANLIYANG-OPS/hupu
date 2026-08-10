//! 私信监听调度器：轮询指定 PUID 的会话，收到新私信后立即 sendPm 回复。

use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::Result;
use tokio::sync::mpsc;

use crate::crawler::client::HupuClient;
use crate::crawler::pm_inbox::fetch_incoming_pm_messages;
use crate::crawler::private_message::{
    send_private_message, PrivateMessageSendError, PrivateMessageTarget,
};
use crate::models::{PmAutoReplyConfig, PmAutoReplyEvent};

/// 私信监听 + 自动回复后台任务。
pub struct PmAutoReplyScheduler {
    cancel: Arc<AtomicBool>,
}

impl PmAutoReplyScheduler {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self { cancel }
    }

    /// 轮询各目标 PUID 的私信记录，发现新消息立即回复。
    pub async fn run(
        &self,
        config: PmAutoReplyConfig,
        tx: mpsc::UnboundedSender<PmAutoReplyEvent>,
    ) -> Result<()> {
        let _ = tx.send(PmAutoReplyEvent::Started);

        let client = HupuClient::with_cookie(Some(config.cookie.clone()))?;

        if config.messages.is_empty() {
            let _ = tx.send(PmAutoReplyEvent::Error {
                message: "回复内容列表为空".to_string(),
            });
            return Ok(());
        }
        if config.target_puids.is_empty() {
            let _ = tx.send(PmAutoReplyEvent::Error {
                message: "请填写至少一个监听 PUID".to_string(),
            });
            return Ok(());
        }

        let mut seen_ids = HashSet::new();
        let mut sent = 0u32;
        let mut msg_index = 0usize;
        let mut seeded = false;

        loop {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(PmAutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            let mut new_count = 0u32;
            let mut replied = 0u32;

            for target_puid in &config.target_puids {
                if self.cancel.load(Ordering::Relaxed) {
                    break;
                }

                match fetch_incoming_pm_messages(&client, target_puid).await {
                    Ok(messages) => {
                        for msg in messages {
                            if seen_ids.contains(&msg.msg_id) {
                                continue;
                            }

                            new_count += 1;
                            seen_ids.insert(msg.msg_id.clone());

                            if config.skip_existing_on_start && !seeded {
                                continue;
                            }

                            let _ = tx.send(PmAutoReplyEvent::NewPm {
                                from_puid: msg.from_puid.clone(),
                                from_nickname: msg.from_nickname.clone(),
                                content: msg.content.clone(),
                                msg_id: msg.msg_id.clone(),
                            });

                            let reply_base = if config.rotate_messages {
                                let c = config.messages[msg_index % config.messages.len()].clone();
                                msg_index += 1;
                                c
                            } else {
                                config.messages[0].clone()
                            };

                            let target = PrivateMessageTarget {
                                puid: target_puid.clone(),
                                euid: None,
                                nickname: if msg.from_nickname.is_empty() {
                                    None
                                } else {
                                    Some(msg.from_nickname.clone())
                                },
                            };

                            match send_private_message(
                                &client,
                                &target,
                                &reply_base,
                                &config.device_id,
                            )
                            .await
                            {
                                Ok(result) => {
                                    sent += 1;
                                    replied += 1;
                                    let _ = tx.send(PmAutoReplyEvent::ReplySent {
                                        to_puid: target_puid.clone(),
                                        content: reply_base,
                                        pm_msg_id: result.msg_id,
                                        total: sent,
                                    });
                                }
                                Err(PrivateMessageSendError::Duplicate) => {
                                    let _ = tx.send(PmAutoReplyEvent::DuplicateSkipped {
                                        content: reply_base,
                                    });
                                }
                                Err(PrivateMessageSendError::Other(message)) => {
                                    let _ = tx.send(PmAutoReplyEvent::Error {
                                        message: format!(
                                            "回复 {target_puid} 失败: {message}"
                                        ),
                                    });
                                    if config.stop_on_error {
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(PmAutoReplyEvent::Error {
                            message: format!("拉取 {target_puid} 私信: {e}"),
                        });
                        if config.stop_on_error {
                            return Ok(());
                        }
                    }
                }
            }

            if config.skip_existing_on_start && !seeded {
                seeded = true;
                if new_count > 0 {
                    let _ = tx.send(PmAutoReplyEvent::SkippedExisting { count: new_count });
                }
            }

            let _ = tx.send(PmAutoReplyEvent::PollOk { new_messages: new_count, replied });

            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(PmAutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            // 尽量快速轮询以实现「立马回复」
            let wait_secs = config.poll_interval_secs.max(3);
            let _ = tx.send(PmAutoReplyEvent::Waiting { secs: wait_secs });
            for _ in 0..wait_secs {
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(PmAutoReplyEvent::Stopped { sent });
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            }
        }
    }
}
