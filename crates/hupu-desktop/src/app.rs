//! egui 主界面：Cookie 门禁、侧栏配置、后台任务调度与日志展示。
//!
//! ## 架构
//! - GUI 线程运行 egui `update` 循环
//! - 网络/定时任务在共享 [`tokio::runtime::Runtime`] 中异步执行
//! - 任务通过 `mpsc::UnboundedSender` 发送事件，GUI 在 `poll_*_events` 中消费
//! - Cookie 在三类需登录功能间共用（`reply_config.cookie` 为主副本）

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use eframe::egui;
use tokio::sync::mpsc;

use hupu_core::crawler::client::{cookie_summary, validate_hupu_cookie};
use hupu_core::crawler::pm_auto_reply_scheduler::PmAutoReplyScheduler;
use hupu_core::crawler::private_message_scheduler::PrivateMessageScheduler;
use hupu_core::crawler::reply_scheduler::ReplyScheduler;
use hupu_core::models::{
    now_str, parse_message_lines, parse_puid_lines, AccountConfig, AutoReplyConfig,
    AutoReplyEvent, AutoReplyState, InboxAutoReplyConfig, PrivateMessageConfig,
    PrivateMessageEvent, PrivateMessageState, PmAutoReplyConfig, PmAutoReplyEvent,
    PmAutoReplyState,
};
use hupu_core::persistence::{self, AppPersistConfig};

use crate::ui::{
    self, action_button_row, bottom_nav_frame, bottom_nav_item, centered_column, config_json_dialog,
    flat_section, is_wide_layout, log_panel, multiline_field, outlined_button, outlined_button_sized,
    primary_button, primary_button_sized, primary_top_frame, singleline_field, top_bar_button,
    ON_PRIMARY, STATUS_ERROR, STATUS_OK, TEXT_MUTED,
};

/// 当前选中的功能标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideTab {
    AutoReply,
    PrivateMessage,
    PmAutoReply,
}

fn default_side_tab() -> SideTab {
    SideTab::AutoReply
}

fn side_tab_to_str(tab: SideTab) -> &'static str {
    match tab {
        SideTab::AutoReply => "auto_reply",
        SideTab::PrivateMessage => "private_message",
        SideTab::PmAutoReply => "pm_auto_reply",
    }
}

fn parse_side_tab(s: &str) -> SideTab {
    match s {
        "private_message" => SideTab::PrivateMessage,
        "pm_auto_reply" | "inbox_auto_reply" => SideTab::PmAutoReply,
        _ => SideTab::AutoReply,
    }
}

/// 应用全局状态：各功能区的配置、运行状态、事件通道与 UI 缓冲。
pub struct HupuCrawlerApp {
    side_tab: SideTab,

    global_logs: Vec<String>,
    reply_logs: Vec<String>,
    pm_logs: Vec<String>,
    pm_ar_logs: Vec<String>,

    reply_config: AutoReplyConfig,
    reply_messages_text: String,
    reply_state: AutoReplyState,
    reply_sent: u32,
    reply_wait_secs: u64,
    reply_cancel: Arc<AtomicBool>,
    reply_event_rx: Option<mpsc::UnboundedReceiver<AutoReplyEvent>>,

    account: AccountConfig,
    account_target_puids_text: String,
    cookie_input: String,
    cookie_ready: bool,
    cookie_error: String,
    show_cookie: bool,

    pm_config: PrivateMessageConfig,
    pm_messages_text: String,
    pm_state: PrivateMessageState,
    pm_sent: u32,
    pm_wait_secs: u64,
    pm_target_puid: String,
    pm_target_nickname: String,
    pm_cancel: Arc<AtomicBool>,
    pm_event_rx: Option<mpsc::UnboundedReceiver<PrivateMessageEvent>>,

    pm_ar_config: PmAutoReplyConfig,
    pm_ar_messages_text: String,
    pm_ar_state: PmAutoReplyState,
    pm_ar_sent: u32,
    pm_ar_wait_secs: u64,
    pm_ar_cancel: Arc<AtomicBool>,
    pm_ar_event_rx: Option<mpsc::UnboundedReceiver<PmAutoReplyEvent>>,

    inbox_config: InboxAutoReplyConfig,
    inbox_messages_text: String,

    runtime: Option<tokio::runtime::Runtime>,

    status_message: String,
    show_config_json_dialog: bool,
    config_json_text: String,
    config_json_import_mode: bool,
}

impl Default for HupuCrawlerApp {
    fn default() -> Self {
        let reply_config = AutoReplyConfig::default();
        let reply_messages_text = reply_config.messages.join("
");
        let pm_config = PrivateMessageConfig::default();
        let pm_messages_text = pm_config.messages.join("
");
        let pm_ar_config = PmAutoReplyConfig::default();
        let pm_ar_messages_text = pm_ar_config.messages.join("
");
        let inbox_config = InboxAutoReplyConfig::default();
        let inbox_messages_text = inbox_config.messages.join("
");
        let account = AccountConfig::default();
        let account_target_puids_text = account.target_puids.join("
");
        Self {
            side_tab: default_side_tab(),
            global_logs: Vec::new(),
            reply_logs: Vec::new(),
            pm_logs: Vec::new(),
            pm_ar_logs: Vec::new(),
            reply_config,
            reply_messages_text,
            reply_state: AutoReplyState::Idle,
            reply_sent: 0,
            reply_wait_secs: 0,
            reply_cancel: Arc::new(AtomicBool::new(false)),
            reply_event_rx: None,
            account,
            account_target_puids_text,
            cookie_input: String::new(),
            cookie_ready: false,
            cookie_error: String::new(),
            show_cookie: false,
            pm_config,
            pm_messages_text,
            pm_state: PrivateMessageState::Idle,
            pm_sent: 0,
            pm_wait_secs: 0,
            pm_target_puid: String::new(),
            pm_target_nickname: String::new(),
            pm_cancel: Arc::new(AtomicBool::new(false)),
            pm_event_rx: None,
            pm_ar_config,
            pm_ar_messages_text,
            pm_ar_state: PmAutoReplyState::Idle,
            pm_ar_sent: 0,
            pm_ar_wait_secs: 0,
            pm_ar_cancel: Arc::new(AtomicBool::new(false)),
            pm_ar_event_rx: None,
            inbox_config,
            inbox_messages_text,
            runtime: None,
            status_message: String::new(),
            show_config_json_dialog: false,
            config_json_text: String::new(),
            config_json_import_mode: true,
        }
    }
}

impl HupuCrawlerApp {
    /// 初始化字体与默认状态；若存在默认配置文件则在日志中提示。
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        setup_fonts(&cc.egui_ctx);
        ui::setup_theme(&cc.egui_ctx);
        let mut app = Self::default();
        app.log_global("虎扑爬虫已启动，请先输入 Cookie。");
        if persistence::default_config_exists() {
            app.log_global(&format!(
                "[配置] 检测到默认配置文件: {}，可点击「加载默认配置」恢复",
                persistence::default_config_path().display()
            ));
        }
        app
    }

    /// 将 account 中的 Cookie/deviceId/PUID 注入各功能运行时配置。
    fn sync_runtime_from_account(&mut self) {
        let cookie = self.account.cookie.trim().to_string();
        self.reply_config.cookie = cookie.clone();
        self.pm_config.cookie = cookie.clone();
        self.pm_ar_config.cookie = cookie.clone();
        self.inbox_config.cookie = cookie.clone();
        self.pm_config.device_id = self.account.device_id.clone();
        self.pm_ar_config.device_id = self.account.device_id.clone();
        let target = self
            .account
            .target_puids
            .first()
            .cloned()
            .unwrap_or_default();
        self.pm_config.target_user = target;
        self.pm_ar_config.target_puids = self.account.target_puids.clone();
        self.inbox_config.target_puids = self.account.target_puids.clone();
    }

    /// 校验并应用 Cookie，同步到各功能配置。
    fn confirm_cookie(&mut self) {
        self.cookie_error.clear();
        self.account.cookie = self.cookie_input.trim().to_string();
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);
        match validate_hupu_cookie(&self.account.cookie) {
            Ok(()) => {
                self.sync_runtime_from_account();
                self.cookie_ready = true;
                self.log_global(&format!(
                    "[Cookie] 已设置 ({})",
                    cookie_summary(&self.account.cookie)
                ));
                self.status_message = "账号配置有效，已进入应用".to_string();
            }
            Err(e) => self.cookie_error = e.to_string(),
        }
    }

    /// 停止所有后台任务并返回 Cookie 输入界面。
    fn reset_cookie(&mut self) {
        self.stop_all();
        self.cookie_ready = false;
        self.cookie_input = self.account.cookie.clone();
        self.cookie_error.clear();
        self.status_message.clear();
        self.log_global("[账号] 返回账号配置");
    }

    fn stop_all(&mut self) {
        self.stop_auto_reply();
        self.stop_private_message();
        self.stop_pm_auto_reply();
    }

    fn start_current_task(&mut self) {
        match self.side_tab {
            SideTab::AutoReply => self.start_auto_reply(),
            SideTab::PrivateMessage => self.start_private_message(),
            SideTab::PmAutoReply => self.start_pm_auto_reply(),
        }
    }

    fn stop_current_task(&mut self) {
        match self.side_tab {
            SideTab::AutoReply => self.stop_auto_reply(),
            SideTab::PrivateMessage => self.stop_private_message(),
            SideTab::PmAutoReply => self.stop_pm_auto_reply(),
        }
        self.status_message = "已请求停止".to_string();
    }

    fn save_config_quiet(&mut self) {
        let path = persistence::default_config_path();
        self.save_config_to_path(&path);
        self.status_message = "配置已保存".to_string();
    }

    fn export_config_json(&mut self) {
        let config = self.snapshot_persist_config();
        match serde_json::to_string_pretty(&config) {
            Ok(json) => {
                self.config_json_text = json;
                self.config_json_import_mode = false;
                self.show_config_json_dialog = true;
            }
            Err(e) => self.status_message = format!("导出失败: {e}"),
        }
    }

    fn import_config_json(&mut self) {
        match serde_json::from_str::<AppPersistConfig>(&self.config_json_text) {
            Ok(config) => {
                self.apply_persist_config(config);
                self.status_message = if self.cookie_ready {
                    "配置导入成功".to_string()
                } else {
                    "配置已导入（Cookie 无效或未填写）".to_string()
                };
                self.show_config_json_dialog = false;
            }
            Err(e) => self.status_message = format!("导入失败: {e}"),
        }
    }

    fn enter_with_default_config(&mut self) {
        self.load_default_config();
        if self.cookie_ready {
            self.status_message = "已加载默认配置".to_string();
        }
    }

    // -------------------------------------------------------------------------
    // 配置持久化
    // -------------------------------------------------------------------------

    /// 将当前 UI 状态快照为可序列化的 [`AppPersistConfig`]。
    fn snapshot_persist_config(&mut self) -> AppPersistConfig {
        self.reply_config.messages = parse_message_lines(&self.reply_messages_text);
        self.pm_config.messages = parse_message_lines(&self.pm_messages_text);
        self.inbox_config.messages = parse_message_lines(&self.inbox_messages_text);
        self.pm_ar_config.messages = parse_message_lines(&self.pm_ar_messages_text);

        self.account.cookie = if self.cookie_ready {
            self.account.cookie.trim().to_string()
        } else {
            self.cookie_input.trim().to_string()
        };
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);

        AppPersistConfig {
            account: self.account.clone(),
            auto_reply: self.reply_config.clone(),
            private_message: self.pm_config.clone(),
            inbox_auto_reply: self.inbox_config.clone(),
            pm_auto_reply: self.pm_ar_config.clone(),
            side_tab: Some(side_tab_to_str(self.side_tab).to_string()),
        }
    }

    /// 从持久化配置恢复各字段；Cookie 有效则直接进入主界面。
    fn apply_persist_config(&mut self, config: AppPersistConfig) {
        self.account = config.account;
        self.account_target_puids_text = self.account.target_puids.join("\n");
        self.cookie_input = self.account.cookie.clone();

        self.reply_config = config.auto_reply;
        self.reply_messages_text = self.reply_config.messages.join("\n");

        self.pm_config = config.private_message;
        self.pm_messages_text = self.pm_config.messages.join("\n");

        self.inbox_config = config.inbox_auto_reply;
        self.inbox_messages_text = self.inbox_config.messages.join("\n");

        self.pm_ar_config = config.pm_auto_reply;
        self.pm_ar_messages_text = self.pm_ar_config.messages.join("\n");

        self.sync_runtime_from_account();

        if let Some(tab) = config.side_tab {
            self.side_tab = parse_side_tab(&tab);
        }

        if self.account.cookie.is_empty() {
            self.cookie_ready = false;
            self.cookie_error.clear();
            return;
        }

        match validate_hupu_cookie(&self.account.cookie) {
            Ok(()) => {
                self.cookie_ready = true;
                self.cookie_error.clear();
                self.log_global(&format!(
                    "[配置] Cookie 有效 ({})",
                    cookie_summary(&self.account.cookie)
                ));
            }
            Err(e) => {
                self.cookie_ready = false;
                self.cookie_error = e.to_string();
                self.log_global("[配置] 已加载，Cookie 无效，请修正后确认");
            }
        }
    }

    fn save_config_to_path(&mut self, path: &std::path::Path) {
        let config = self.snapshot_persist_config();
        match persistence::save_config(path, &config) {
            Ok(()) => self.log_global(&format!("[配置] 已保存到 {}", path.display())),
            Err(e) => self.log_global(&format!("[配置] 保存失败: {e}")),
        }
    }

    fn load_config_from_path(&mut self, path: &std::path::Path) {
        match persistence::load_config(path) {
            Ok(config) => {
                self.apply_persist_config(config);
                self.log_global(&format!("[配置] 已从 {} 加载", path.display()));
            }
            Err(e) => self.log_global(&format!("[配置] 加载失败: {e}")),
        }
    }

    fn load_default_config(&mut self) {
        let path = persistence::default_config_path();
        if path.is_file() {
            self.load_config_from_path(&path);
        } else {
            self.log_global(&format!(
                "[配置] 默认配置文件不存在: {}",
                path.display()
            ));
        }
    }

    fn save_default_config(&mut self) {
        let path = persistence::default_config_path();
        self.save_config_to_path(&path);
    }


    fn load_config_dialog(&mut self) {
        let default_path = persistence::default_config_path();
        if let Some(path) = rfd::FileDialog::new()
            .set_title("加载配置")
            .add_filter("JSON 配置", &["json"])
            .set_directory(
                default_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(".")),
            )
            .pick_file()
        {
            self.load_config_from_path(&path);
        }
    }

    fn render_config_json_section(&mut self, ui: &mut egui::Ui) {
        flat_section(ui, "配置 JSON", |ui| {
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 8.0) / 2.0;
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("导入").color(ON_PRIMARY))
                            .fill(ui::PRIMARY)
                            .min_size(egui::vec2(w, 36.0)),
                    )
                    .clicked()
                {
                    self.config_json_text.clear();
                    self.config_json_import_mode = true;
                    self.show_config_json_dialog = true;
                }
                if ui
                    .add(
                        egui::Button::new(egui::RichText::new("导出").color(ui::PRIMARY))
                            .fill(egui::Color32::WHITE)
                            .stroke(egui::Stroke::new(1.0_f32, ui::PRIMARY))
                            .min_size(egui::vec2(w, 36.0)),
                    )
                    .clicked()
                {
                    self.export_config_json();
                }
            });
            ui.horizontal(|ui| {
                if ui.button("选择配置文件…").clicked() {
                    self.load_config_dialog();
                }
                if ui.button("保存到默认路径").clicked() {
                    self.save_default_config();
                    self.status_message = "已保存到默认路径".to_string();
                }
            });
        });
    }

    /// 账号配置页（对应 Android AccountScreen）。
    fn render_account_screen(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("account_bar")
            .frame(primary_top_frame())
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("账号配置")
                        .color(ON_PRIMARY)
                        .size(18.0)
                        .strong(),
                );
            });

        egui::TopBottomPanel::bottom("account_actions")
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(16.0, 12.0)))
            .show(ctx, |ui| {
                let wide = is_wide_layout(ui.available_width());
                let gap = 8.0;
                if wide {
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - gap) / 2.0;
                        if primary_button_sized(
                            ui,
                            "使用默认配置进入",
                            persistence::default_config_exists(),
                            w,
                        )
                        .clicked()
                        {
                            self.enter_with_default_config();
                        }
                        if outlined_button_sized(ui, "进入应用", w).clicked()
                            && !self.cookie_input.trim().is_empty()
                        {
                            self.confirm_cookie();
                        }
                    });
                } else {
                    ui.vertical(|ui| {
                        if primary_button(ui, "使用默认配置进入", persistence::default_config_exists())
                            .clicked()
                        {
                            self.enter_with_default_config();
                        }
                        ui.add_space(gap);
                        if outlined_button(ui, "进入应用").clicked()
                            && !self.cookie_input.trim().is_empty()
                        {
                            self.confirm_cookie();
                        }
                    });
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            let panel_h = ui.available_height();
            centered_column(ui, |ui, _width| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false; 2])
                    .show(ui, |ui| {
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(
                                "Cookie、deviceId、目标 PUID 在此统一配置，各功能页不再重复填写。",
                            )
                            .color(TEXT_MUTED)
                            .size(13.0),
                        );
                        ui.add_space(8.0);

                        let wide = is_wide_layout(ui.available_width());
                        if wide {
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_width(ui.available_width() * 0.5 - 6.0);
                                    flat_section(ui, "Cookie", |ui| {
                                        ui.horizontal(|ui| {
                                            ui.checkbox(&mut self.show_cookie, "显示 Cookie");
                                        });
                                        multiline_field(ui, "Cookie", &mut self.cookie_input, 6);
                                    });
                                    flat_section(ui, "deviceId", |ui| {
                                        multiline_field(ui, "deviceId", &mut self.account.device_id, 3);
                                    });
                                });
                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    flat_section(ui, "目标 PUID", |ui| {
                                        multiline_field(
                                            ui,
                                            "每行一个，私信/监听共用",
                                            &mut self.account_target_puids_text,
                                            3,
                                        );
                                    });
                                    self.render_config_json_section(ui);
                                });
                            });
                        } else {
                            flat_section(ui, "Cookie", |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut self.show_cookie, "显示 Cookie");
                                });
                                multiline_field(ui, "Cookie", &mut self.cookie_input, 4);
                            });
                            flat_section(ui, "deviceId", |ui| {
                                multiline_field(ui, "deviceId", &mut self.account.device_id, 2);
                            });
                            flat_section(ui, "目标 PUID", |ui| {
                                multiline_field(
                                    ui,
                                    "每行一个，私信/监听共用",
                                    &mut self.account_target_puids_text,
                                    2,
                                );
                            });
                            self.render_config_json_section(ui);
                        }

                        if !self.cookie_error.is_empty() {
                            ui.label(egui::RichText::new(&self.cookie_error).color(STATUS_ERROR));
                        } else if !self.status_message.is_empty() {
                            let color = if self.cookie_ready { STATUS_OK } else { TEXT_MUTED };
                            ui.label(egui::RichText::new(&self.status_message).color(color));
                        }
                        ui.add_space(panel_h * 0.05);
                    });
            });
        });

        if self.show_config_json_dialog {
            let import_mode = self.config_json_import_mode;
            let mut import_clicked = false;
            config_json_dialog(
                ctx,
                &mut self.show_config_json_dialog,
                &mut self.config_json_text,
                import_mode,
                || import_clicked = true,
            );
            if import_clicked {
                self.import_config_json();
            }
        }
    }

    /// 追加带时间戳的日志行，最多保留 500 条。
    fn push_log(logs: &mut Vec<String>, msg: &str) {
        logs.push(format!("[{}] {msg}", now_str()));
        if logs.len() > 500 {
            logs.drain(0..100);
        }
    }

    fn log_global(&mut self, msg: &str) {
        Self::push_log(&mut self.global_logs, msg);
    }

    fn log_reply(&mut self, msg: &str) {
        Self::push_log(&mut self.reply_logs, msg);
    }

    fn log_pm(&mut self, msg: &str) {
        Self::push_log(&mut self.pm_logs, msg);
    }

    fn log_pm_ar(&mut self, msg: &str) {
        Self::push_log(&mut self.pm_ar_logs, msg);
    }

    fn current_log_panel_mut(&mut self) -> (&'static str, &mut Vec<String>) {
        match self.side_tab {
            SideTab::AutoReply => ("自动回复", &mut self.reply_logs),
            SideTab::PrivateMessage => ("私信", &mut self.pm_logs),
            SideTab::PmAutoReply => ("私信监听", &mut self.pm_ar_logs),
        }
    }

    /// 首次启动后台任务时创建多线程 Tokio 运行时。
    fn ensure_runtime(&mut self) {
        if self.runtime.is_none() {
            self.runtime = Some(
                tokio::runtime::Builder::new_multi_thread()
                    .enable_all()
                    .build()
                    .expect("创建 tokio runtime 失败"),
            );
        }
    }

    // -------------------------------------------------------------------------
    // 后台事件轮询（GUI 线程消费 mpsc 事件并更新状态）
    // -------------------------------------------------------------------------


    fn poll_reply_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.reply_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                AutoReplyEvent::Started => {
                    self.reply_state = AutoReplyState::Running;
                    self.reply_sent = 0;
                    self.log_reply("[回复] 定时任务启动");
                }
                AutoReplyEvent::Progress { content, message } => {
                    self.log_reply(&format!("[回复] {message} → 「{content}」"));
                }
                AutoReplyEvent::Sent {
                    content,
                    new_pid,
                    total,
                    message,
                } => {
                    self.reply_sent = total;
                    self.log_reply(&format!(
                        "[回复] 成功 #{total} pid={new_pid} 「{content}」 ({message})"
                    ));
                }
                AutoReplyEvent::Waiting { secs, next_content } => {
                    self.reply_wait_secs = secs;
                    self.log_reply(&format!(
                        "[回复] 等待 {secs}s，下次内容: 「{next_content}」"
                    ));
                }
                AutoReplyEvent::Log { message } => self.log_reply(&format!("[回复] {message}")),
                AutoReplyEvent::Finished { sent } => {
                    self.reply_state = AutoReplyState::Done;
                    self.reply_sent = sent;
                    self.log_reply(&format!("[回复] 已完成，共发送 {sent} 条"));
                }
                AutoReplyEvent::Error { message } => {
                    self.log_reply(&format!("[回复] 错误: {message}"));
                    self.reply_state = AutoReplyState::Error;
                }
                AutoReplyEvent::Stopped { sent } => {
                    self.reply_state = AutoReplyState::Done;
                    self.reply_sent = sent;
                    self.log_reply(&format!("[回复] 已停止，已发送 {sent} 条"));
                }
            }
        }
        if self.reply_state == AutoReplyState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }


    fn poll_pm_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.pm_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                PrivateMessageEvent::Started => {
                    self.pm_state = PrivateMessageState::Running;
                    self.pm_sent = 0;
                    self.pm_target_puid.clear();
                    self.pm_target_nickname.clear();
                    self.log_pm("[私信] 任务启动");
                }
                PrivateMessageEvent::TargetResolved { puid, nickname } => {
                    self.pm_target_puid = puid.clone();
                    self.pm_target_nickname = nickname.clone().unwrap_or_default();
                    let nick = nickname.unwrap_or_else(|| "?".to_string());
                    self.log_pm(&format!("[私信] 目标用户: {nick} (puid={puid})"));
                }
                PrivateMessageEvent::Progress { content, message } => {
                    self.log_pm(&format!("[私信] {message} → 「{content}」"));
                }
                PrivateMessageEvent::Sent {
                    content,
                    msg_id,
                    total,
                    message,
                } => {
                    self.pm_sent = total;
                    self.log_pm(&format!(
                        "[私信] 成功 #{total} msgId={msg_id} 「{content}」 ({message})"
                    ));
                }
                PrivateMessageEvent::Waiting { secs, next_content } => {
                    self.pm_wait_secs = secs;
                    self.log_pm(&format!(
                        "[私信] 等待 {secs}s，下次内容: 「{next_content}」"
                    ));
                }
                PrivateMessageEvent::Finished { sent } => {
                    self.pm_state = PrivateMessageState::Done;
                    self.pm_sent = sent;
                    self.log_pm(&format!("[私信] 已完成，共发送 {sent} 条"));
                }
                PrivateMessageEvent::Error { message } => {
                    self.log_pm(&format!("[私信] 错误: {message}"));
                    self.pm_state = PrivateMessageState::Error;
                }
                PrivateMessageEvent::DuplicateSkipped { content } => {
                    self.log_pm(&format!(
                        "[私信] 跳过重复内容: 「{content}」（接口正常，请换文案或稍后再发）"
                    ));
                }
                PrivateMessageEvent::Stopped { sent } => {
                    self.pm_state = PrivateMessageState::Done;
                    self.pm_sent = sent;
                    self.log_pm(&format!("[私信] 已停止，已发送 {sent} 条"));
                }
            }
        }
        if self.pm_state == PrivateMessageState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }


    fn poll_pm_ar_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.pm_ar_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                PmAutoReplyEvent::Started => {
                    self.pm_ar_state = PmAutoReplyState::Running;
                    self.pm_ar_sent = 0;
                    self.log_pm_ar("[私信监听] 已启动");
                }
                PmAutoReplyEvent::PollOk {
                    new_messages,
                    replied,
                } => {
                    if new_messages > 0 || replied > 0 {
                        self.log_pm_ar(&format!(
                            "[私信监听] 轮询：新消息 {new_messages} 条，已回复 {replied} 条"
                        ));
                    }
                }
                PmAutoReplyEvent::NewPm {
                    from_puid,
                    from_nickname,
                    content,
                    msg_id,
                } => {
                    let nick = if from_nickname.is_empty() {
                        from_puid.clone()
                    } else {
                        from_nickname
                    };
                    self.log_pm_ar(&format!(
                        "[私信监听] 收到 #{msg_id} 来自 {nick}(puid={from_puid}): 「{content}」"
                    ));
                }
                PmAutoReplyEvent::ReplySent {
                    to_puid,
                    content,
                    pm_msg_id,
                    total,
                } => {
                    self.pm_ar_sent = total;
                    self.log_pm_ar(&format!(
                        "[私信监听] 已回复 #{total} → {to_puid} msgId={pm_msg_id} 「{content}」"
                    ));
                }
                PmAutoReplyEvent::SkippedExisting { count } => {
                    self.log_pm_ar(&format!(
                        "[私信监听] 启动时已忽略 {count} 条现有私信（仅回复之后的新消息）"
                    ));
                }
                PmAutoReplyEvent::DuplicateSkipped { content } => {
                    self.log_pm_ar(&format!(
                        "[私信监听] 跳过重复内容: 「{content}」"
                    ));
                }
                PmAutoReplyEvent::Waiting { secs } => {
                    self.pm_ar_wait_secs = secs;
                }
                PmAutoReplyEvent::Error { message } => {
                    self.log_pm_ar(&format!("[私信监听] 错误: {message}"));
                    self.pm_ar_state = PmAutoReplyState::Error;
                }
                PmAutoReplyEvent::Stopped { sent } => {
                    self.pm_ar_state = PmAutoReplyState::Done;
                    self.pm_ar_sent = sent;
                    self.log_pm_ar(&format!("[私信监听] 已停止，共回复 {sent} 条"));
                }
            }
        }
        if self.pm_ar_state == PmAutoReplyState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
    }



    // -------------------------------------------------------------------------
    // 任务启停
    // -------------------------------------------------------------------------



    fn start_auto_reply(&mut self) {
        if self.reply_state == AutoReplyState::Running {
            return;
        }
        self.reply_config.messages = parse_message_lines(&self.reply_messages_text);
        if self.reply_config.cookie.trim().is_empty() {
            self.log_reply("[回复] 请先填写 Cookie");
            return;
        }
        if self.reply_config.messages.is_empty() {
            self.log_reply("[回复] 请填写至少一条回复内容");
            return;
        }
        self.ensure_runtime();
        self.reply_cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.reply_event_rx = Some(rx);
        let config = self.reply_config.clone();
        let cancel = Arc::clone(&self.reply_cancel);
        self.runtime.as_ref().unwrap().spawn(async move {
            let scheduler = ReplyScheduler::new(cancel);
            if let Err(e) = scheduler.run(config, tx.clone()).await {
                let _ = tx.send(AutoReplyEvent::Error {
                    message: format!("调度异常: {e}"),
                });
            }
        });
        self.reply_state = AutoReplyState::Running;
        self.log_reply(&format!(
            "[回复] 目标 pid={} 间隔 {}s",
            self.reply_config.target_pid, self.reply_config.interval_secs
        ));
    }

    fn stop_auto_reply(&mut self) {
        if self.reply_state == AutoReplyState::Running {
            self.reply_cancel.store(true, Ordering::Relaxed);
            self.reply_state = AutoReplyState::Stopping;
        }
    }



    fn start_private_message(&mut self) {
        if self.pm_state == PrivateMessageState::Running {
            return;
        }
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);
        self.sync_runtime_from_account();
        self.pm_config.messages = parse_message_lines(&self.pm_messages_text);
        if self.pm_config.cookie.trim().is_empty() {
            self.log_pm("[私信] 请先在账号配置填写 Cookie");
            return;
        }
        if self.pm_config.target_user.trim().is_empty() {
            self.log_pm("[私信] 请先在账号配置填写目标 PUID");
            return;
        }
        if self.pm_config.device_id.trim().is_empty() {
            self.log_pm("[私信] 请先在账号配置填写 deviceId");
            return;
        }
        if self.pm_config.messages.is_empty() {
            self.log_pm("[私信] 请填写至少一条私信内容");
            return;
        }
        self.ensure_runtime();
        self.pm_cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.pm_event_rx = Some(rx);
        let config = self.pm_config.clone();
        let cancel = Arc::clone(&self.pm_cancel);
        self.runtime.as_ref().unwrap().spawn(async move {
            let scheduler = PrivateMessageScheduler::new(cancel);
            if let Err(e) = scheduler.run(config, tx.clone()).await {
                let _ = tx.send(PrivateMessageEvent::Error {
                    message: format!("调度异常: {e}"),
                });
            }
        });
        self.pm_state = PrivateMessageState::Running;
        self.log_pm(&format!(
            "[私信] 目标 {} 间隔 {}s",
            self.pm_config.target_user, self.pm_config.interval_secs
        ));
    }

    fn stop_private_message(&mut self) {
        if self.pm_state == PrivateMessageState::Running {
            self.pm_cancel.store(true, Ordering::Relaxed);
            self.pm_state = PrivateMessageState::Stopping;
        }
    }




    fn start_pm_auto_reply(&mut self) {
        if self.pm_ar_state == PmAutoReplyState::Running {
            return;
        }
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);
        self.sync_runtime_from_account();
        self.pm_ar_config.messages = parse_message_lines(&self.pm_ar_messages_text);
        if self.pm_ar_config.cookie.trim().is_empty() {
            self.log_pm_ar("[私信监听] 请先在账号配置填写 Cookie");
            return;
        }
        if self.pm_ar_config.target_puids.is_empty() {
            self.log_pm_ar("[私信监听] 请先在账号配置填写目标 PUID");
            return;
        }
        if self.pm_ar_config.messages.is_empty() {
            self.log_pm_ar("[私信监听] 请填写至少一条自动回复内容");
            return;
        }
        if self.pm_ar_config.device_id.trim().is_empty() {
            self.log_pm_ar("[私信监听] 请先在账号配置填写 deviceId");
            return;
        }
        self.ensure_runtime();
        self.pm_ar_cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.pm_ar_event_rx = Some(rx);
        let config = self.pm_ar_config.clone();
        let cancel = Arc::clone(&self.pm_ar_cancel);
        self.runtime.as_ref().unwrap().spawn(async move {
            let scheduler = PmAutoReplyScheduler::new(cancel);
            if let Err(e) = scheduler.run(config, tx.clone()).await {
                let _ = tx.send(PmAutoReplyEvent::Error {
                    message: format!("调度异常: {e}"),
                });
            }
        });
        self.pm_ar_state = PmAutoReplyState::Running;
        self.log_pm_ar(&format!(
            "[私信监听] 监听 PUID: {}，间隔 {}s",
            self.pm_ar_config.target_puids.join(", "),
            self.pm_ar_config.poll_interval_secs
        ));
    }

    fn stop_pm_auto_reply(&mut self) {
        if self.pm_ar_state == PmAutoReplyState::Running {
            self.pm_ar_cancel.store(true, Ordering::Relaxed);
            self.pm_ar_state = PmAutoReplyState::Stopping;
        }
    }



    // -------------------------------------------------------------------------
    // 侧栏与中央面板渲染
    // -------------------------------------------------------------------------

    /// 若当前标签对应功能已屏蔽，则回退到默认标签。
    fn side_tab_title(tab: SideTab) -> &'static str {
        match tab {
            SideTab::AutoReply => "自动回复",
            SideTab::PrivateMessage => "私信",
            SideTab::PmAutoReply => "私信监听",
        }
    }

    fn interval_field(ui: &mut egui::Ui, label: &str, value: &mut u64) {
        let mut text = value.to_string();
        singleline_field(ui, label, &mut text);
        if let Ok(v) = text.parse::<u64>() {
            *value = v.max(1);
        }
    }

    fn render_auto_reply_form(&mut self, ui: &mut egui::Ui) {
        singleline_field(ui, "帖子 URL", &mut self.reply_config.thread_url);
        singleline_field(ui, "目标 pid", &mut self.reply_config.target_pid);
        multiline_field(ui, "回复内容（每行一条）", &mut self.reply_messages_text, 4);
        Self::interval_field(ui, "间隔（秒）", &mut self.reply_config.interval_secs);
    }

    fn render_pm_form(&mut self, ui: &mut egui::Ui) {
        multiline_field(ui, "私信内容（每行一条）", &mut self.pm_messages_text, 4);
        Self::interval_field(ui, "间隔（秒）", &mut self.pm_config.interval_secs);
    }

    fn render_pm_ar_form(&mut self, ui: &mut egui::Ui) {
        multiline_field(ui, "自动回复内容", &mut self.pm_ar_messages_text, 4);
        Self::interval_field(ui, "轮询间隔（秒）", &mut self.pm_ar_config.poll_interval_secs);
    }

    /// 主界面（对应 Android MainScreen）。
    fn render_main_screen(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("app_bar")
            .frame(primary_top_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("虎扑工具")
                            .color(ON_PRIMARY)
                            .size(18.0)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if top_bar_button(ui, "账号").clicked() {
                            self.reset_cookie();
                        }
                        if top_bar_button(ui, "全停").clicked() {
                            self.stop_all();
                            self.status_message = "已全部停止".to_string();
                        }
                        if top_bar_button(ui, "保存").clicked() {
                            self.save_config_quiet();
                        }
                    });
                });
            });

        egui::TopBottomPanel::bottom("bottom_nav")
            .frame(bottom_nav_frame())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let tabs = [
                        (SideTab::AutoReply, "自动回复"),
                        (SideTab::PrivateMessage, "私信"),
                        (SideTab::PmAutoReply, "私信监听"),
                    ];
                    let n = tabs.len() as f32;
                    let gap = 4.0;
                    let w = (ui.available_width() - gap * (n - 1.0)) / n;
                    for (tab, label) in tabs {
                        if bottom_nav_item(ui, label, self.side_tab == tab, w).clicked() {
                            self.side_tab = tab;
                        }
                    }
                });
            });

        let tab = self.side_tab;
        let title = Self::side_tab_title(tab);
        egui::CentralPanel::default().show(ctx, |ui| {
            let panel_size = ui.available_size();
            let wide = is_wide_layout(panel_size.x);

            if wide {
                let left_w = (panel_size.x * 0.52).max(280.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, panel_size.y),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(title).size(16.0).strong());
                            ui.add_space(8.0);
                            match tab {
                                SideTab::AutoReply => self.render_auto_reply_form(ui),
                                SideTab::PrivateMessage => self.render_pm_form(ui),
                                SideTab::PmAutoReply => self.render_pm_ar_form(ui),
                            }
                            ui.add_space(12.0);
                            let (start, stop) = action_button_row(ui, "启动", "停止");
                            if start {
                                self.start_current_task();
                                self.status_message = format!("{title} 已启动");
                                self.save_config_quiet();
                            }
                            if stop {
                                self.stop_current_task();
                            }
                            if !self.status_message.is_empty() {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(&self.status_message)
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            }
                        },
                    );
                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(12.0);
                    let (log_title, logs) = self.current_log_panel_mut();
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), panel_size.y),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            log_panel(ui, log_title, logs, panel_size.y - 24.0);
                        },
                    );
                });
            } else {
                centered_column(ui, |ui, _| {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(title).size(16.0).strong());
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false; 2])
                        .show(ui, |ui| {
                            match tab {
                                SideTab::AutoReply => self.render_auto_reply_form(ui),
                                SideTab::PrivateMessage => self.render_pm_form(ui),
                                SideTab::PmAutoReply => self.render_pm_ar_form(ui),
                            }
                            ui.add_space(12.0);
                            let (start, stop) = action_button_row(ui, "启动", "停止");
                            if start {
                                self.start_current_task();
                                self.status_message = format!("{title} 已启动");
                                self.save_config_quiet();
                            }
                            if stop {
                                self.stop_current_task();
                            }
                            if !self.status_message.is_empty() {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(&self.status_message)
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            }
                            let (log_title, logs) = self.current_log_panel_mut();
                            log_panel(ui, log_title, logs, panel_size.y * 0.35);
                        });
                });
            }
        });
    }














}

impl eframe::App for HupuCrawlerApp {
    /// 每帧调用：轮询事件 → 绘制面板 → 请求重绘。
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.cookie_ready {
            self.render_account_screen(ctx);
            return;
        }

        self.poll_reply_events(ctx);
        self.poll_pm_events(ctx);
        self.poll_pm_ar_events(ctx);
        self.render_main_screen(ctx);
    }
}

/// 加载中文字体，避免 Windows 无 CJK 字体时乱码。
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // 优先单字体文件；避免 .ttc 合集在部分 Win10 上解析失败
    let font_paths: &[&str] = &[
        #[cfg(windows)]
        "C:\\Windows\\Fonts\\simhei.ttf",
        #[cfg(windows)]
        "C:\\Windows\\Fonts\\msyh.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    const MAX_FONT_BYTES: usize = 12 * 1024 * 1024;
    for path in font_paths {
        let Ok(data) = std::fs::read(path) else {
            continue;
        };
        if data.len() > MAX_FONT_BYTES {
            continue;
        }
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(data));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "cjk".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("cjk".to_owned());
        break;
    }
    ctx.set_fonts(fonts);
}
