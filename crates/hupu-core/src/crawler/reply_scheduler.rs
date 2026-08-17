//! 楼中楼自动回复调度器：按间隔循环发送，支持轮播文案与次数上限。

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::Result;
use tokio::sync::mpsc;

use crate::crawler::client::HupuClient;
use crate::crawler::reply::{create_reply, fetch_thread_meta};
use crate::models::{AutoReplyConfig, AutoReplyEvent};

/// 定时自动回复任务，可通过 [`AtomicBool`] 取消。
pub struct ReplyScheduler {
    cancel: Arc<AtomicBool>,
}

impl ReplyScheduler {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self { cancel }
    }

    /// 主循环：发送回复 → 等待 interval_secs → 重复，直至达到 max_count 或被取消。
    pub async fn run(
        &self,
        config: AutoReplyConfig,
        tx: mpsc::UnboundedSender<AutoReplyEvent>,
    ) -> Result<()> {
        let _ = tx.send(AutoReplyEvent::Started);

        let client = HupuClient::with_cookie(Some(config.cookie.clone()))?;
        let meta = fetch_thread_meta(&client, &config.thread_url).await?;
        let _ = tx.send(AutoReplyEvent::Log {
            message: format!(
                "帖子: {} | tid={} fid={} topicId={}",
                meta.title, meta.tid, meta.fid, meta.topic_id
            ),
        });

        if config.messages.is_empty() {
            let _ = tx.send(AutoReplyEvent::Error {
                message: "回复内容列表为空".to_string(),
            });
            return Ok(());
        }

        let mut sent = 0u32;
        let mut msg_index = 0usize;

        loop {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(AutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            if config.max_count > 0 && sent >= config.max_count {
                let _ = tx.send(AutoReplyEvent::Finished { sent });
                return Ok(());
            }

            let content = if config.rotate_messages {
                let c = config.messages[msg_index % config.messages.len()].clone();
                msg_index += 1;
                c
            } else {
                config.messages[0].clone()
            };

            let _ = tx.send(AutoReplyEvent::Progress {
                content: content.clone(),
                message: format!("正在发送第 {} 条回复…", sent + 1),
            });

            match create_reply(&client, &meta, &config.target_pid, &content).await {
                Ok(result) => {
                    sent += 1;
                    let _ = tx.send(AutoReplyEvent::Sent {
                        content,
                        new_pid: result.pid,
                        message: result.message,
                        total: sent,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AutoReplyEvent::Error {
                        message: format!("发送失败: {e}"),
                    });
                    if config.stop_on_error {
                        return Ok(());
                    }
                }
            }

            if config.max_count > 0 && sent >= config.max_count {
                let _ = tx.send(AutoReplyEvent::Finished { sent });
                return Ok(());
            }

            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(AutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            let wait_secs = config.interval_secs;
            let _ = tx.send(AutoReplyEvent::Waiting {
                secs: wait_secs,
                next_content: if config.rotate_messages {
                    config.messages[msg_index % config.messages.len()].clone()
                } else {
                    config.messages[0].clone()
                },
            });

            for _ in 0..wait_secs {
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(AutoReplyEvent::Stopped { sent });
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            }
        }
    }
}
