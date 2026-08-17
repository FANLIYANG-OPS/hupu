//! 主页消息自动回复调度器：轮询 newList，对指定 PUID 的新消息楼中楼回帖。

use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::Result;
use tokio::sync::mpsc;

use crate::crawler::client::HupuClient;
use crate::crawler::inbox::{
    fetch_inbox_messages, is_actionable_message, matches_target_puid, self_puid_from_cookie,
};
use crate::crawler::reply::{create_reply, ThreadMeta};
use crate::models::{InboxAutoReplyConfig, InboxAutoReplyEvent};

/// 消息自动回复后台任务。
pub struct InboxAutoReplyScheduler {
    cancel: Arc<AtomicBool>,
}

impl InboxAutoReplyScheduler {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self { cancel }
    }

    /// 轮询循环：拉取新消息 → 过滤目标 PUID → createReply 回帖 → 等待 poll_interval_secs。
    ///
    /// 若 `skip_existing_on_start` 为 true，首次轮询仅记录已有 newList 不回复。
    pub async fn run(
        &self,
        config: InboxAutoReplyConfig,
        tx: mpsc::UnboundedSender<InboxAutoReplyEvent>,
    ) -> Result<()> {
        let _ = tx.send(InboxAutoReplyEvent::Started);

        let client = HupuClient::with_cookie(Some(config.cookie.clone()))?;
        let self_puid = self_puid_from_cookie(&config.cookie)?;
        let _ = tx.send(InboxAutoReplyEvent::SelfResolved {
            puid: self_puid.clone(),
            nickname: None,
        });

        if config.messages.is_empty() {
            let _ = tx.send(InboxAutoReplyEvent::Error {
                message: "回复内容列表为空".to_string(),
            });
            return Ok(());
        }
        if config.target_puids.is_empty() {
            let _ = tx.send(InboxAutoReplyEvent::Error {
                message: "请填写至少一个目标 PUID".to_string(),
            });
            return Ok(());
        }

        let mut seen_ids = HashSet::new();
        let mut sent = 0u32;
        let mut msg_index = 0usize;
        let mut seeded = false;

        loop {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(InboxAutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            match fetch_inbox_messages(&client, config.tab_key, "").await {
                Ok(snapshot) => {
                    let mut new_count = 0u32;
                    let mut reply_candidates = 0u32;

                    for msg in snapshot.messages {
                        if !is_actionable_message(&msg) {
                            continue;
                        }
                        if seen_ids.contains(&msg.msg_id) {
                            continue;
                        }

                        new_count += 1;
                        seen_ids.insert(msg.msg_id.clone());

                        // 启动后首次轮询：只记录当前 newList，不回复
                        if config.skip_existing_on_start && !seeded {
                            continue;
                        }

                        if !matches_target_puid(&msg.from_puid, &config.target_puids) {
                            let _ = tx.send(InboxAutoReplyEvent::SkippedFiltered {
                                from_puid: msg.from_puid.clone(),
                                from_nickname: msg.from_nickname.clone(),
                            });
                            continue;
                        }

                        reply_candidates += 1;

                        let _ = tx.send(InboxAutoReplyEvent::NewMessage {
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

                        let meta = ThreadMeta {
                            tid: msg.tid.clone(),
                            fid: msg.fid,
                            topic_id: msg.topic_id,
                            title: msg.thread_title.clone(),
                        };

                        match create_reply(&client, &meta, &msg.pid, &reply_base).await {
                            Ok(result) => {
                                sent += 1;
                                let _ = tx.send(InboxAutoReplyEvent::ReplySent {
                                    to_puid: msg.from_puid.clone(),
                                    content: reply_base,
                                    new_pid: result.pid,
                                    total: sent,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(InboxAutoReplyEvent::Error {
                                    message: format!(
                                        "回帖 {}@{} 失败: {e}",
                                        msg.from_nickname, msg.from_puid
                                    ),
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
                            let _ = tx.send(InboxAutoReplyEvent::SkippedExisting { count: new_count });
                        }
                    }

                    let _ = tx.send(InboxAutoReplyEvent::PollOk {
                        sessions: 0,
                        candidates: reply_candidates,
                    });
                }
                Err(e) => {
                    let _ = tx.send(InboxAutoReplyEvent::Error {
                        message: e.to_string(),
                    });
                    if config.stop_on_error {
                        return Ok(());
                    }
                }
            }

            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(InboxAutoReplyEvent::Stopped { sent });
                return Ok(());
            }

            let wait_secs = config.poll_interval_secs.max(5);
            let _ = tx.send(InboxAutoReplyEvent::Waiting { secs: wait_secs });
            for _ in 0..wait_secs {
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(InboxAutoReplyEvent::Stopped { sent });
                    return Ok(());
                }
                tokio::time::sleep(tokio::time::Duration::from_secs(1)).await;
            }
        }
    }
}
