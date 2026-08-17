//! 后台任务运行时：在独立 Tokio 线程中运行调度器，事件写入队列供 JNI 轮询。

use std::collections::VecDeque;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use hupu_core::crawler::inbox_auto_reply_scheduler::InboxAutoReplyScheduler;
use hupu_core::crawler::pm_auto_reply_scheduler::PmAutoReplyScheduler;
use hupu_core::crawler::reply_scheduler::ReplyScheduler;
use hupu_core::models::{
    AutoReplyConfig, AutoReplyEvent, InboxAutoReplyConfig, InboxAutoReplyEvent,
    PmAutoReplyConfig, PmAutoReplyEvent,
};
use serde::Serialize;
use tokio::sync::mpsc;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FfiEvent {
    Log {
        panel: String,
        message: String,
    },
    TaskStopped {
        panel: String,
        sent: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    AutoReply,
    PmAutoReply,
    InboxAutoReply,
}

impl TaskKind {
    fn panel(self) -> &'static str {
        match self {
            Self::AutoReply => "auto_reply",
            Self::PmAutoReply => "pm_ar",
            Self::InboxAutoReply => "inbox",
        }
    }
}

#[derive(Default)]
struct TaskSlot {
    running: Arc<AtomicBool>,
    cancel: Option<Arc<AtomicBool>>,
}

impl TaskSlot {
    fn new_running() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            cancel: None,
        }
    }
}

pub struct FfiRuntime {
    tokio: tokio::runtime::Runtime,
    events: Arc<Mutex<VecDeque<FfiEvent>>>,
    auto_reply: TaskSlot,
    pm_auto_reply: TaskSlot,
    inbox_auto_reply: TaskSlot,
}

impl FfiRuntime {
    pub fn new() -> Self {
        Self {
            tokio: tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("tokio runtime"),
            events: Arc::new(Mutex::new(VecDeque::new())),
            auto_reply: TaskSlot::new_running(),
            pm_auto_reply: TaskSlot::new_running(),
            inbox_auto_reply: TaskSlot::new_running(),
        }
    }

    fn push_event(&self, event: FfiEvent) {
        if let Ok(mut q) = self.events.lock() {
            q.push_back(event);
            while q.len() > 500 {
                q.pop_front();
            }
        }
    }

    fn push_log(&self, panel: &str, message: impl Into<String>) {
        self.push_event(FfiEvent::Log {
            panel: panel.to_string(),
            message: message.into(),
        });
    }

    pub fn poll_events_json(&self) -> Result<String, String> {
        let mut batch = Vec::new();
        if let Ok(mut q) = self.events.lock() {
            while let Some(ev) = q.pop_front() {
                batch.push(ev);
            }
        }
        serde_json::to_string(&batch).map_err(|e| e.to_string())
    }

    pub fn task_status_json(&self) -> Result<String, String> {
        let status = serde_json::json!({
            "auto_reply": if self.auto_reply.running.load(Ordering::Relaxed) { "running" } else { "idle" },
            "pm_auto_reply": if self.pm_auto_reply.running.load(Ordering::Relaxed) { "running" } else { "idle" },
            "inbox_auto_reply": if self.inbox_auto_reply.running.load(Ordering::Relaxed) { "running" } else { "idle" },
        });
        serde_json::to_string(&status).map_err(|e| e.to_string())
    }

    pub fn stop_all(&mut self) {
        self.stop_auto_reply();
        self.stop_pm_auto_reply();
        self.stop_inbox_auto_reply();
    }

    fn stop_slot(&mut self, kind: TaskKind, slot: &mut TaskSlot) {
        if let Some(cancel) = &slot.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        slot.running.store(false, Ordering::Relaxed);
        slot.cancel = None;
        let panel = kind.panel();
        self.push_log(panel, "已请求停止");
    }

    pub fn stop_auto_reply(&mut self) {
        let panel = TaskKind::AutoReply.panel();
        if let Some(cancel) = self.auto_reply.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.auto_reply.running.store(false, Ordering::Relaxed);
        self.push_log(panel, "已请求停止");
    }

    pub fn stop_pm_auto_reply(&mut self) {
        let panel = TaskKind::PmAutoReply.panel();
        if let Some(cancel) = self.pm_auto_reply.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.pm_auto_reply.running.store(false, Ordering::Relaxed);
        self.push_log(panel, "已请求停止");
    }

    pub fn stop_inbox_auto_reply(&mut self) {
        let panel = TaskKind::InboxAutoReply.panel();
        if let Some(cancel) = self.inbox_auto_reply.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.inbox_auto_reply.running.store(false, Ordering::Relaxed);
        self.push_log(panel, "已请求停止");
    }

    pub fn start_pm_auto_reply(&mut self, json: &str) -> Result<String, String> {
        if self.pm_auto_reply.running.load(Ordering::Relaxed) {
            return Err("私信监听已在运行".to_string());
        }
        let config: PmAutoReplyConfig =
            serde_json::from_str(json).map_err(|e| format!("配置 JSON 无效: {e}"))?;
        self.spawn_pm_auto_reply(config);
        Ok(String::new())
    }

    pub fn start_inbox_auto_reply(&mut self, json: &str) -> Result<String, String> {
        if self.inbox_auto_reply.running.load(Ordering::Relaxed) {
            return Err("消息回复已在运行".to_string());
        }
        let config: InboxAutoReplyConfig =
            serde_json::from_str(json).map_err(|e| format!("配置 JSON 无效: {e}"))?;
        self.spawn_inbox_auto_reply(config);
        Ok(String::new())
    }

    pub fn start_auto_reply(&mut self, json: &str) -> Result<String, String> {
        if self.auto_reply.running.load(Ordering::Relaxed) {
            return Err("自动回复已在运行".to_string());
        }
        let config: AutoReplyConfig =
            serde_json::from_str(json).map_err(|e| format!("配置 JSON 无效: {e}"))?;
        self.spawn_auto_reply(config);
        Ok(String::new())
    }

    fn spawn_pm_auto_reply(&mut self, config: PmAutoReplyConfig) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.pm_auto_reply.running.store(true, Ordering::Relaxed);
        self.pm_auto_reply.cancel = Some(cancel.clone());
        let events = self.events.clone();
        let panel = TaskKind::PmAutoReply.panel().to_string();
        let running = self.pm_auto_reply.running.clone();

        let (tx, mut rx) = mpsc::unbounded_channel();
        self.tokio.spawn(async move {
            let scheduler = PmAutoReplyScheduler::new(cancel);
            let _ = scheduler.run(config, tx).await;
        });

        self.tokio.spawn(async move {
            while let Some(ev) = rx.recv().await {
                let msg = pm_event_to_log(&ev);
                let stopped = matches!(ev, PmAutoReplyEvent::Stopped { .. });
                let sent = if let PmAutoReplyEvent::Stopped { sent } = &ev {
                    *sent
                } else {
                    0
                };
                if let Ok(mut q) = events.lock() {
                    q.push_back(FfiEvent::Log {
                        panel: panel.clone(),
                        message: msg,
                    });
                    if stopped {
                        running.store(false, Ordering::Relaxed);
                        q.push_back(FfiEvent::TaskStopped {
                            panel: panel.clone(),
                            sent,
                        });
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
        });

        self.push_log(TaskKind::PmAutoReply.panel(), "私信监听任务已启动");
    }

    fn spawn_inbox_auto_reply(&mut self, config: InboxAutoReplyConfig) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.inbox_auto_reply.running.store(true, Ordering::Relaxed);
        self.inbox_auto_reply.cancel = Some(cancel.clone());
        let events = self.events.clone();
        let panel = TaskKind::InboxAutoReply.panel().to_string();
        let running = self.inbox_auto_reply.running.clone();

        let (tx, mut rx) = mpsc::unbounded_channel();
        self.tokio.spawn(async move {
            let scheduler = InboxAutoReplyScheduler::new(cancel);
            let _ = scheduler.run(config, tx).await;
        });

        self.tokio.spawn(async move {
            while let Some(ev) = rx.recv().await {
                let msg = inbox_event_to_log(&ev);
                let stopped = matches!(ev, InboxAutoReplyEvent::Stopped { .. });
                let sent = if let InboxAutoReplyEvent::Stopped { sent } = &ev {
                    *sent
                } else {
                    0
                };
                if let Ok(mut q) = events.lock() {
                    q.push_back(FfiEvent::Log {
                        panel: panel.clone(),
                        message: msg,
                    });
                    if stopped {
                        running.store(false, Ordering::Relaxed);
                        q.push_back(FfiEvent::TaskStopped {
                            panel: panel.clone(),
                            sent,
                        });
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
        });

        self.push_log(TaskKind::InboxAutoReply.panel(), "消息回复任务已启动");
    }

    fn spawn_auto_reply(&mut self, config: AutoReplyConfig) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.auto_reply.running.store(true, Ordering::Relaxed);
        self.auto_reply.cancel = Some(cancel.clone());
        let events = self.events.clone();
        let panel = TaskKind::AutoReply.panel().to_string();
        let running = self.auto_reply.running.clone();

        let (tx, mut rx) = mpsc::unbounded_channel();
        self.tokio.spawn(async move {
            let scheduler = ReplyScheduler::new(cancel);
            let _ = scheduler.run(config, tx).await;
        });

        self.tokio.spawn(async move {
            while let Some(ev) = rx.recv().await {
                let msg = auto_reply_event_to_log(&ev);
                let stopped = matches!(ev, AutoReplyEvent::Stopped { .. } | AutoReplyEvent::Finished { .. });
                let sent = match &ev {
                    AutoReplyEvent::Stopped { sent } | AutoReplyEvent::Finished { sent } => *sent,
                    _ => 0,
                };
                if let Ok(mut q) = events.lock() {
                    q.push_back(FfiEvent::Log {
                        panel: panel.clone(),
                        message: msg,
                    });
                    if stopped {
                        running.store(false, Ordering::Relaxed);
                        q.push_back(FfiEvent::TaskStopped {
                            panel: panel.clone(),
                            sent,
                        });
                    }
                }
            }
            running.store(false, Ordering::Relaxed);
        });

        self.push_log(TaskKind::AutoReply.panel(), "自动回复任务已启动");
    }
}

fn pm_event_to_log(ev: &PmAutoReplyEvent) -> String {
    match ev {
        PmAutoReplyEvent::Started => "已启动".into(),
        PmAutoReplyEvent::NewPm {
            from_puid,
            from_nickname,
            content,
            msg_id,
        } => format!(
            "新私信 #{msg_id} 来自 {from_nickname}(puid={from_puid}): 「{content}」"
        ),
        PmAutoReplyEvent::ReplySent {
            to_puid,
            content,
            pm_msg_id,
            total,
        } => format!(
            "已回复 #{total} → {to_puid} msgId={pm_msg_id} 「{content}」"
        ),
        PmAutoReplyEvent::DuplicateSkipped { content } => {
            format!("跳过重复内容: 「{content}」")
        }
        PmAutoReplyEvent::SkippedExisting { count } => {
            format!("启动时已忽略 {count} 条现有私信")
        }
        PmAutoReplyEvent::PollOk {
            new_messages,
            replied,
        } => format!("轮询：新消息 {new_messages} 条，已回复 {replied} 条"),
        PmAutoReplyEvent::Waiting { secs } => format!("等待 {secs}s 后再次轮询"),
        PmAutoReplyEvent::Error { message } => format!("错误: {message}"),
        PmAutoReplyEvent::Stopped { sent } => format!("已停止，共回复 {sent} 条"),
    }
}

fn inbox_event_to_log(ev: &InboxAutoReplyEvent) -> String {
    match ev {
        InboxAutoReplyEvent::Started => "已启动".into(),
        InboxAutoReplyEvent::SelfResolved { puid, nickname } => {
            format!(
                "当前账号 puid={puid} ({})",
                nickname.as_deref().unwrap_or("-")
            )
        }
        InboxAutoReplyEvent::PollOk {
            candidates,
            sessions: _,
        } => format!("轮询完成：待回帖 {candidates} 条"),
        InboxAutoReplyEvent::NewMessage {
            msg_id,
            from_puid,
            from_nickname,
            content,
        } => format!("新消息 #{msg_id} 来自 {from_nickname}(puid={from_puid}): 「{content}」"),
        InboxAutoReplyEvent::ReplySent {
            total,
            to_puid,
            new_pid,
            content,
        } => format!("已回帖 #{total} → {to_puid} pid={new_pid} 「{content}」"),
        InboxAutoReplyEvent::SkippedExisting { count } => {
            format!("启动时已忽略 {count} 条当前 newList")
        }
        InboxAutoReplyEvent::SkippedFiltered {
            from_puid,
            from_nickname,
        } => format!("跳过非目标用户 {from_nickname} (puid={from_puid})"),
        InboxAutoReplyEvent::Waiting { secs } => format!("等待 {secs}s"),
        InboxAutoReplyEvent::Error { message } => format!("错误: {message}"),
        InboxAutoReplyEvent::Stopped { sent } => format!("已停止，共自动回复 {sent} 条"),
    }
}

fn auto_reply_event_to_log(ev: &AutoReplyEvent) -> String {
    match ev {
        AutoReplyEvent::Started => "定时任务启动".into(),
        AutoReplyEvent::Progress { content, message } => format!("{message} → 「{content}」"),
        AutoReplyEvent::Sent {
            total,
            new_pid,
            content,
            message,
        } => format!("成功 #{total} pid={new_pid} 「{content}」 ({message})"),
        AutoReplyEvent::Waiting {
            secs,
            next_content,
        } => format!("等待 {secs}s，下次: 「{next_content}」"),
        AutoReplyEvent::Log { message } => message.clone(),
        AutoReplyEvent::Finished { sent } => format!("已完成，共发送 {sent} 条"),
        AutoReplyEvent::Error { message } => format!("错误: {message}"),
        AutoReplyEvent::Stopped { sent } => format!("已停止，已发送 {sent} 条"),
    }
}
