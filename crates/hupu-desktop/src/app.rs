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

use hupu_core::crawler::client::{cookie_summary, validate_hupu_cookie, HupuClient};
use hupu_core::crawler::engine::CrawlEngine;
use hupu_core::crawler::inbox_auto_reply_scheduler::InboxAutoReplyScheduler;
use hupu_core::crawler::pm_auto_reply_scheduler::PmAutoReplyScheduler;
use hupu_core::crawler::private_message::{resolve_private_message_target, send_private_message, PrivateMessageSendError};
use hupu_core::crawler::private_message_scheduler::PrivateMessageScheduler;
use hupu_core::crawler::reply_scheduler::ReplyScheduler;
use hupu_core::crawler::user::{fetch_user_profile, fetch_user_replies, parse_euid};
use hupu_core::models::{
    board_presets, now_str, parse_message_lines, parse_puid_lines, AccountConfig, AutoReplyConfig,
    AutoReplyEvent, AutoReplyState, CrawlConfig, CrawlEvent, CrawlState, InboxAutoReplyConfig,
    InboxAutoReplyEvent, InboxAutoReplyState, PrivateMessageConfig, PrivateMessageEvent,
    PrivateMessageState, PmAutoReplyConfig, PmAutoReplyEvent, PmAutoReplyState, ThreadDetail,
    ThreadItem, UserProfile, UserQueryEvent, UserQueryState, UserReplyRecord,
};
use hupu_core::persistence::{self, AppPersistConfig};

use crate::ui::{
    self, action_button_row, bottom_nav_frame, bottom_nav_item, centered_column, flat_section,
    is_wide_layout, log_panel, multiline_field, outlined_button, outlined_button_sized,
    primary_button, primary_button_sized, primary_top_frame, singleline_field, top_bar_button,
    ON_PRIMARY, STATUS_ERROR, STATUS_OK, TEXT_MUTED,
};

/// 功能开关：抓取与用户回帖查询（UI 层屏蔽，底层逻辑保留）。
const FEATURE_CRAWL: bool = false;
const FEATURE_USER_QUERY: bool = false;

/// 左侧配置面板当前选中的功能标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SideTab {
    /// 帖子列表/详情抓取
    Crawl,
    /// 楼中楼定时自动回复
    AutoReply,
    /// 用户资料与回帖查询
    UserQuery,
    /// 私信定时/单次发送
    PrivateMessage,
    /// 监听指定 PUID 私信并立即自动回复
    PmAutoReply,
    /// 主页消息楼中楼自动回复
    InboxAutoReply,
}

/// 根据功能开关返回默认侧栏标签。
fn default_side_tab() -> SideTab {
    if FEATURE_CRAWL {
        SideTab::Crawl
    } else {
        SideTab::AutoReply
    }
}

/// 侧栏标签 → 持久化 JSON 中的字符串键。
fn side_tab_to_str(tab: SideTab) -> &'static str {
    match tab {
        SideTab::Crawl => "crawl",
        SideTab::AutoReply => "auto_reply",
        SideTab::UserQuery => "user_query",
        SideTab::PrivateMessage => "private_message",
        SideTab::PmAutoReply => "pm_auto_reply",
        SideTab::InboxAutoReply => "inbox_auto_reply",
    }
}

/// 从持久化配置恢复侧栏标签；未知值回退到自动回复。
fn parse_side_tab(s: &str) -> SideTab {
    match s {
        "crawl" => SideTab::Crawl,
        "user_query" => SideTab::UserQuery,
        "private_message" => SideTab::PrivateMessage,
        "pm_auto_reply" => SideTab::PmAutoReply,
        "inbox_auto_reply" => SideTab::InboxAutoReply,
        _ => SideTab::AutoReply,
    }
}

/// 应用全局状态：各功能区的配置、运行状态、事件通道与 UI 缓冲。
pub struct HupuCrawlerApp {
    // --- 导航 ---
    side_tab: SideTab,

    // --- 抓取（FEATURE_CRAWL）---
    config: CrawlConfig,
    preset_index: usize,
    crawl_state: CrawlState,
    threads: Vec<ThreadItem>,
    details: Vec<ThreadDetail>,
    /// 全局日志（Cookie、配置、启动提示等）。
    global_logs: Vec<String>,
    /// 各功能板块独立运行日志。
    reply_logs: Vec<String>,
    pm_logs: Vec<String>,
    pm_ar_logs: Vec<String>,
    inbox_logs: Vec<String>,
    progress_message: String,
    progress_current: u32,
    progress_total: u32,
    selected_thread: Option<usize>,
    crawl_cancel: Arc<AtomicBool>,
    crawl_event_rx: Option<mpsc::UnboundedReceiver<CrawlEvent>>,

    // --- 楼中楼自动回复 ---
    reply_config: AutoReplyConfig,
    /// 侧栏多行文本框内容与 reply_config.messages 同步。
    reply_messages_text: String,
    reply_state: AutoReplyState,
    reply_sent: u32,
    reply_wait_secs: u64,
    reply_cancel: Arc<AtomicBool>,
    reply_event_rx: Option<mpsc::UnboundedReceiver<AutoReplyEvent>>,

    // --- Cookie 门禁 / 账号 ---
    account: AccountConfig,
    account_target_puids_text: String,
    cookie_input: String,
    cookie_ready: bool,
    cookie_error: String,
    show_cookie: bool,

    // --- 用户回帖查询（FEATURE_USER_QUERY）---
    user_query_input: String,
    user_query_limit: u32,
    user_query_state: UserQueryState,
    user_profile: Option<UserProfile>,
    user_replies: Vec<UserReplyRecord>,
    user_query_error: String,
    user_event_rx: Option<mpsc::UnboundedReceiver<UserQueryEvent>>,

    // --- 私信 ---
    pm_config: PrivateMessageConfig,
    pm_messages_text: String,
    pm_state: PrivateMessageState,
    pm_sent: u32,
    pm_wait_secs: u64,
    pm_target_puid: String,
    pm_target_nickname: String,
    pm_cancel: Arc<AtomicBool>,
    pm_event_rx: Option<mpsc::UnboundedReceiver<PrivateMessageEvent>>,

    // --- 私信监听自动回复 ---
    pm_ar_config: PmAutoReplyConfig,
    pm_ar_messages_text: String,
    pm_ar_state: PmAutoReplyState,
    pm_ar_sent: u32,
    pm_ar_wait_secs: u64,
    pm_ar_cancel: Arc<AtomicBool>,
    pm_ar_event_rx: Option<mpsc::UnboundedReceiver<PmAutoReplyEvent>>,

    // --- 消息自动回复 ---
    inbox_config: InboxAutoReplyConfig,
    inbox_messages_text: String,
    inbox_state: InboxAutoReplyState,
    inbox_sent: u32,
    inbox_wait_secs: u64,
    inbox_self_puid: String,
    inbox_cancel: Arc<AtomicBool>,
    inbox_event_rx: Option<mpsc::UnboundedReceiver<InboxAutoReplyEvent>>,

    /// 懒加载的 Tokio 运行时，供所有后台任务共用。
    runtime: Option<tokio::runtime::Runtime>,

    /// 底部状态提示（与 Android 一致）。
    status_message: String,
    /// 配置 JSON 导入/导出弹窗。
    show_config_json_dialog: bool,
    config_json_text: String,
    config_json_import_mode: bool,
}

impl Default for HupuCrawlerApp {
    fn default() -> Self {
        let reply_config = AutoReplyConfig::default();
        let reply_messages_text = reply_config.messages.join("\n");
        let pm_config = PrivateMessageConfig::default();
        let pm_messages_text = pm_config.messages.join("\n");
        let pm_ar_config = PmAutoReplyConfig::default();
        let pm_ar_messages_text = pm_ar_config.messages.join("\n");
        let inbox_config = InboxAutoReplyConfig::default();
        let inbox_messages_text = inbox_config.messages.join("\n");
        let account = AccountConfig::default();
        let account_target_puids_text = account.target_puids.join("\n");
        Self {
            side_tab: default_side_tab(),
            config: CrawlConfig::default(),
            preset_index: 0,
            crawl_state: CrawlState::Idle,
            threads: Vec::new(),
            details: Vec::new(),
            global_logs: Vec::new(),
            reply_logs: Vec::new(),
            pm_logs: Vec::new(),
            pm_ar_logs: Vec::new(),
            inbox_logs: Vec::new(),
            progress_message: String::new(),
            progress_current: 0,
            progress_total: 0,
            selected_thread: None,
            crawl_cancel: Arc::new(AtomicBool::new(false)),
            crawl_event_rx: None,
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
            user_query_input: "https://my.hupu.com/25900223922805?tabKey=2".to_string(),
            user_query_limit: 5,
            user_query_state: UserQueryState::Idle,
            user_profile: None,
            user_replies: Vec::new(),
            user_query_error: String::new(),
            user_event_rx: None,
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
            inbox_state: InboxAutoReplyState::Idle,
            inbox_sent: 0,
            inbox_wait_secs: 0,
            inbox_self_puid: String::new(),
            inbox_cancel: Arc::new(AtomicBool::new(false)),
            inbox_event_rx: None,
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
        self.stop_crawl();
        self.stop_auto_reply();
        self.stop_private_message();
        self.stop_pm_auto_reply();
        self.stop_inbox_auto_reply();
    }

    fn start_current_task(&mut self) {
        match self.side_tab {
            SideTab::AutoReply => self.start_auto_reply(),
            SideTab::PrivateMessage => self.start_private_message(),
            SideTab::PmAutoReply => self.start_pm_auto_reply(),
            _ => {}
        }
    }

    fn stop_current_task(&mut self) {
        match self.side_tab {
            SideTab::AutoReply => self.stop_auto_reply(),
            SideTab::PrivateMessage => self.stop_private_message(),
            SideTab::PmAutoReply => self.stop_pm_auto_reply(),
            _ => {}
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
        self.normalize_side_tab();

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

    fn save_config_dialog(&mut self) {
        let default_path = persistence::default_config_path();
        if let Some(path) = rfd::FileDialog::new()
            .set_title("保存配置")
            .set_file_name(
                default_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("hupu-config.json"),
            )
            .set_directory(
                default_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new(".")),
            )
            .save_file()
        {
            self.save_config_to_path(&path);
        }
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
            egui::Window::new("配置 JSON")
                .collapsible(false)
                .resizable(true)
                .default_size([480.0, 360.0])
                .show(ctx, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.config_json_text)
                            .desired_width(f32::INFINITY)
                            .desired_rows(16)
                            .font(egui::TextStyle::Monospace),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if self.config_json_import_mode {
                            if ui.button("导入").clicked() {
                                self.import_config_json();
                            }
                        }
                        if ui.button("关闭").clicked() {
                            self.show_config_json_dialog = false;
                        }
                    });
                });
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

    fn log_inbox(&mut self, msg: &str) {
        Self::push_log(&mut self.inbox_logs, msg);
    }

    fn current_log_panel_mut(&mut self) -> (&'static str, &mut Vec<String>) {
        match self.side_tab {
            SideTab::AutoReply => ("自动回复", &mut self.reply_logs),
            SideTab::PrivateMessage => ("私信", &mut self.pm_logs),
            SideTab::PmAutoReply => ("私信监听", &mut self.pm_ar_logs),
            SideTab::InboxAutoReply => ("消息回复", &mut self.inbox_logs),
            _ => ("全局", &mut self.global_logs),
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

    fn poll_crawl_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.crawl_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                CrawlEvent::Started => {
                    self.crawl_state = CrawlState::Running;
                    self.log_global("[抓取] 开始…");
                }
                CrawlEvent::Progress {
                    page,
                    max_pages,
                    message,
                } => {
                    self.progress_current = page;
                    self.progress_total = max_pages;
                    self.progress_message = message;
                }
                CrawlEvent::Thread(item) => self.threads.push(item),
                CrawlEvent::Detail(detail) => self.details.push(detail),
                CrawlEvent::Log { message } => self.log_global(&format!("[抓取] {message}")),
                CrawlEvent::Finished {
                    thread_count,
                    detail_count,
                } => {
                    self.crawl_state = CrawlState::Done;
                    self.log_global(&format!(
                        "[抓取] 完成：列表 {thread_count} 条，详情 {detail_count} 条"
                    ));
                }
                CrawlEvent::Error { message } => {
                    self.log_global(&format!("[抓取] 错误: {message}"));
                    self.crawl_state = CrawlState::Error;
                }
                CrawlEvent::Stopped => {
                    self.crawl_state = CrawlState::Done;
                    self.log_global("[抓取] 已停止");
                }
            }
        }
        if self.crawl_state == CrawlState::Running {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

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

    fn poll_user_query_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.user_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                UserQueryEvent::Loading => {
                    self.user_query_state = UserQueryState::Loading;
                    self.user_profile = None;
                    self.user_replies.clear();
                    self.user_query_error.clear();
                    self.log_global("[用户] 查询中…");
                }
                UserQueryEvent::Done { profile, replies } => {
                    self.user_query_state = UserQueryState::Done;
                    self.user_profile = Some(profile.clone());
                    self.user_replies = replies.clone();
                    self.user_query_error.clear();
                    self.log_global(&format!(
                        "[用户] {} 回帖 {} 条（展示 {} 条）",
                        profile.nickname,
                        profile.bbs_post_count,
                        replies.len()
                    ));
                }
                UserQueryEvent::Error { message } => {
                    self.user_query_state = UserQueryState::Error;
                    self.user_query_error = message.clone();
                    self.log_global(&format!("[用户] 错误: {message}"));
                }
            }
        }
        if self.user_query_state == UserQueryState::Loading {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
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

    fn poll_inbox_events(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.inbox_event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                InboxAutoReplyEvent::Started => {
                    self.inbox_state = InboxAutoReplyState::Running;
                    self.inbox_sent = 0;
                    self.inbox_self_puid.clear();
                    self.log_inbox("[消息] 自动回复监控已启动");
                }
                InboxAutoReplyEvent::SelfResolved { puid, nickname } => {
                    self.inbox_self_puid = puid.clone();
                    let nick = nickname.unwrap_or_else(|| "?".to_string());
                    self.log_inbox(&format!("[消息] 当前账号 puid={puid} ({nick})"));
                }
                InboxAutoReplyEvent::PollOk { candidates, .. } => {
                    self.log_inbox(&format!(
                        "[消息] 轮询完成：newList 待回帖 {candidates} 条"
                    ));
                }
                InboxAutoReplyEvent::NewMessage {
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
                    self.log_inbox(&format!(
                        "[消息] 新消息 #{msg_id} 来自 {nick}: 「{content}」"
                    ));
                }
                InboxAutoReplyEvent::ReplySent {
                    to_puid,
                    content,
                    new_pid,
                    total,
                } => {
                    self.inbox_sent = total;
                    self.log_inbox(&format!(
                        "[消息] 已自动回帖 #{total} → {to_puid} pid={new_pid} 「{content}」"
                    ));
                }
                InboxAutoReplyEvent::SkippedExisting { count } => {
                    self.log_inbox(&format!(
                        "[消息] 启动时已忽略 {count} 条当前 newList（仅监控后续新消息）"
                    ));
                }
                InboxAutoReplyEvent::SkippedFiltered {
                    from_puid,
                    from_nickname,
                } => {
                    let nick = if from_nickname.is_empty() {
                        from_puid.clone()
                    } else {
                        from_nickname
                    };
                    self.log_inbox(&format!("[消息] 跳过非目标用户 {nick} (puid={from_puid})"));
                }
                InboxAutoReplyEvent::Waiting { secs } => {
                    self.inbox_wait_secs = secs;
                }
                InboxAutoReplyEvent::Error { message } => {
                    self.log_inbox(&format!("[消息] 错误: {message}"));
                    self.inbox_state = InboxAutoReplyState::Error;
                }
                InboxAutoReplyEvent::Stopped { sent } => {
                    self.inbox_state = InboxAutoReplyState::Done;
                    self.inbox_sent = sent;
                    self.log_inbox(&format!("[消息] 已停止，共自动回复 {sent} 条"));
                }
            }
        }
        if self.inbox_state == InboxAutoReplyState::Running {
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

    fn start_user_query(&mut self) {
        if self.user_query_state == UserQueryState::Loading {
            return;
        }
        let euid = match parse_euid(&self.user_query_input) {
            Ok(v) => v,
            Err(e) => {
                self.log_global(&format!("[用户] {e}"));
                self.user_query_state = UserQueryState::Error;
                self.user_query_error = e.to_string();
                return;
            }
        };
        let cookie = self.reply_config.cookie.trim().to_string();
        if cookie.is_empty() {
            self.log_global("[用户] Cookie 未设置");
            self.user_query_state = UserQueryState::Error;
            self.user_query_error = "Cookie 未设置".to_string();
            return;
        }
        self.ensure_runtime();
        let limit = self.user_query_limit;
        let (tx, rx) = mpsc::unbounded_channel();
        self.user_event_rx = Some(rx);
        self.user_query_state = UserQueryState::Loading;
        let _ = tx.send(UserQueryEvent::Loading);
        self.runtime.as_ref().unwrap().spawn(async move {
            match HupuClient::with_cookie(Some(cookie)) {
                Ok(client) => {
                    let profile = match fetch_user_profile(&client, &euid).await {
                        Ok(p) => p,
                        Err(e) => {
                            let _ = tx.send(UserQueryEvent::Error {
                                message: format!("获取用户信息失败: {e}"),
                            });
                            return;
                        }
                    };
                    match fetch_user_replies(&client, &euid, limit).await {
                        Ok(replies) => {
                            let _ = tx.send(UserQueryEvent::Done { profile, replies });
                        }
                        Err(e) => {
                            let _ = tx.send(UserQueryEvent::Error {
                                message: e.to_string(),
                            });
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(UserQueryEvent::Error {
                        message: format!("客户端错误: {e}"),
                    });
                }
            }
        });
    }

    fn export_user_replies_json(&self) {
        if self.user_replies.is_empty() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导出用户回帖 JSON")
            .set_file_name("hupu_user_replies.json")
            .save_file()
        {
            let payload = serde_json::json!({
                "profile": self.user_profile,
                "replies": self.user_replies,
            });
            if let Ok(json) = serde_json::to_string_pretty(&payload) {
                let _ = std::fs::write(path, json);
            }
        }
    }

    // -------------------------------------------------------------------------
    // 任务启停
    // -------------------------------------------------------------------------

    fn start_crawl(&mut self) {
        if self.crawl_state == CrawlState::Running {
            return;
        }
        self.ensure_runtime();
        self.threads.clear();
        self.details.clear();
        self.crawl_cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.crawl_event_rx = Some(rx);
        let config = self.config.clone();
        let cancel = Arc::clone(&self.crawl_cancel);
        self.runtime.as_ref().unwrap().spawn(async move {
            let engine = CrawlEngine::new(cancel);
            if let Err(e) = engine.run(config, tx.clone()).await {
                let _ = tx.send(CrawlEvent::Error {
                    message: format!("爬虫异常: {e}"),
                });
            }
        });
        self.crawl_state = CrawlState::Running;
        self.progress_total = self.config.max_pages;
    }

    fn stop_crawl(&mut self) {
        if self.crawl_state == CrawlState::Running {
            self.crawl_cancel.store(true, Ordering::Relaxed);
            self.crawl_state = CrawlState::Stopping;
        }
    }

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

    fn save_cookie_to_file(&mut self) {
        let cookie = self.reply_config.cookie.trim();
        if cookie.is_empty() {
            self.log_reply("[回复] Cookie 为空，未保存");
            return;
        }
        std::fs::create_dir_all("config").ok();
        match std::fs::write("config/cookie.txt", cookie) {
            Ok(()) => self.log_reply("[回复] Cookie 已保存到 config/cookie.txt"),
            Err(e) => self.log_reply(&format!("[回复] 保存失败: {e}")),
        }
    }

    fn send_once(&mut self) {
        self.reply_config.messages = parse_message_lines(&self.reply_messages_text);
        if self.reply_config.cookie.trim().is_empty() || self.reply_config.messages.is_empty() {
            self.log_reply("[回复] Cookie 或内容为空");
            return;
        }
        if self.reply_state == AutoReplyState::Running {
            self.log_reply("[回复] 定时任务运行中，请先停止");
            return;
        }
        self.ensure_runtime();
        let config = self.reply_config.clone();
        let content = config.messages[0].clone();
        let (tx, rx) = mpsc::unbounded_channel();
        self.reply_event_rx = Some(rx);
        self.runtime.as_ref().unwrap().spawn(async move {
            use hupu_core::crawler::client::HupuClient;
            use hupu_core::crawler::reply::{create_reply, fetch_thread_meta};
            let _ = tx.send(AutoReplyEvent::Progress {
                content: content.clone(),
                message: "单次发送中…".to_string(),
            });
            match HupuClient::with_cookie(Some(config.cookie)) {
                Ok(client) => match fetch_thread_meta(&client, &config.thread_url).await {
                    Ok(meta) => match create_reply(&client, &meta, &config.target_pid, &content).await
                    {
                        Ok(r) => {
                            let _ = tx.send(AutoReplyEvent::Sent {
                                content,
                                new_pid: r.pid,
                                message: r.message,
                                total: 1,
                            });
                        }
                        Err(e) => {
                            let _ = tx.send(AutoReplyEvent::Error {
                                message: format!("发送失败: {e}"),
                            });
                        }
                    },
                    Err(e) => {
                        let _ = tx.send(AutoReplyEvent::Error {
                            message: format!("获取帖子信息失败: {e}"),
                        });
                    }
                },
                Err(e) => {
                    let _ = tx.send(AutoReplyEvent::Error {
                        message: format!("客户端错误: {e}"),
                    });
                }
            }
        });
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

    fn send_pm_once(&mut self) {
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);
        self.sync_runtime_from_account();
        self.pm_config.messages = parse_message_lines(&self.pm_messages_text);
        if self.pm_config.cookie.trim().is_empty() || self.pm_config.messages.is_empty() {
            self.log_pm("[私信] Cookie 或内容为空");
            return;
        }
        if self.pm_config.target_user.trim().is_empty() {
            self.log_pm("[私信] 请先在账号配置填写目标 PUID");
            return;
        }
        if self.pm_state == PrivateMessageState::Running {
            self.log_pm("[私信] 定时任务运行中，请先停止");
            return;
        }
        self.ensure_runtime();
        let config = self.pm_config.clone();
        let content = config.messages[0].clone();
        let (tx, rx) = mpsc::unbounded_channel();
        self.pm_event_rx = Some(rx);
        self.runtime.as_ref().unwrap().spawn(async move {
            let _ = tx.send(PrivateMessageEvent::Started);
            match HupuClient::with_cookie(Some(config.cookie)) {
                Ok(client) => match resolve_private_message_target(&client, &config.target_user).await
                {
                    Ok(target) => {
                        let _ = tx.send(PrivateMessageEvent::TargetResolved {
                            puid: target.puid.clone(),
                            nickname: target.nickname.clone(),
                        });
                        let _ = tx.send(PrivateMessageEvent::Progress {
                            content: content.clone(),
                            message: "单次发送中…".to_string(),
                        });
                        match send_private_message(&client, &target, &content, &config.device_id).await
                        {
                            Ok(r) => {
                                let _ = tx.send(PrivateMessageEvent::Sent {
                                    content,
                                    msg_id: r.msg_id,
                                    message: r.message,
                                    total: 1,
                                });
                                let _ = tx.send(PrivateMessageEvent::Finished { sent: 1 });
                            }
                            Err(PrivateMessageSendError::Duplicate) => {
                                let _ = tx.send(PrivateMessageEvent::DuplicateSkipped { content });
                                let _ = tx.send(PrivateMessageEvent::Finished { sent: 0 });
                            }
                            Err(e) => {
                                let _ = tx.send(PrivateMessageEvent::Error {
                                    message: format!("发送失败: {e}"),
                                });
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(PrivateMessageEvent::Error {
                            message: format!("解析目标用户失败: {e}"),
                        });
                    }
                },
                Err(e) => {
                    let _ = tx.send(PrivateMessageEvent::Error {
                        message: format!("客户端错误: {e}"),
                    });
                }
            }
        });
    }

    fn start_inbox_auto_reply(&mut self) {
        if self.inbox_state == InboxAutoReplyState::Running {
            return;
        }
        self.account.target_puids = parse_puid_lines(&self.account_target_puids_text);
        self.sync_runtime_from_account();
        self.inbox_config.messages = parse_message_lines(&self.inbox_messages_text);
        if self.inbox_config.cookie.trim().is_empty() {
            self.log_inbox("[消息] 请先在账号配置填写 Cookie");
            return;
        }
        if self.inbox_config.target_puids.is_empty() {
            self.log_inbox("[消息] 请先在账号配置填写目标 PUID");
            return;
        }
        if self.inbox_config.messages.is_empty() {
            self.log_inbox("[消息] 请填写至少一条自动回复内容");
            return;
        }
        self.ensure_runtime();
        self.inbox_cancel.store(false, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.inbox_event_rx = Some(rx);
        let config = self.inbox_config.clone();
        let cancel = Arc::clone(&self.inbox_cancel);
        self.runtime.as_ref().unwrap().spawn(async move {
            let scheduler = InboxAutoReplyScheduler::new(cancel);
            if let Err(e) = scheduler.run(config, tx.clone()).await {
                let _ = tx.send(InboxAutoReplyEvent::Error {
                    message: format!("调度异常: {e}"),
                });
            }
        });
        self.inbox_state = InboxAutoReplyState::Running;
        self.log_inbox(&format!(
            "[消息] 监控 {} (tabKey={})，目标 PUID: {}，间隔 {}s",
            match self.inbox_config.tab_key {
                2 => "评论",
                3 => "亮了/推荐",
                _ => "提到我的",
            },
            self.inbox_config.tab_key,
            self.inbox_config.target_puids.join(", "),
            self.inbox_config.poll_interval_secs
        ));
    }

    fn stop_inbox_auto_reply(&mut self) {
        if self.inbox_state == InboxAutoReplyState::Running {
            self.inbox_cancel.store(true, Ordering::Relaxed);
            self.inbox_state = InboxAutoReplyState::Stopping;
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

    fn export_threads_csv(&self) {
        if self.threads.is_empty() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导出帖子列表 CSV")
            .set_file_name("hupu_threads.csv")
            .save_file()
        {
            let _ = write_threads_csv(&path, &self.threads);
        }
    }

    fn export_details_json(&self) {
        if self.details.is_empty() {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导出详情 JSON")
            .set_file_name("hupu_details.json")
            .save_file()
        {
            let _ = write_details_json(&path, &self.details);
        }
    }

    // -------------------------------------------------------------------------
    // 侧栏与中央面板渲染
    // -------------------------------------------------------------------------

    /// 若当前标签对应功能已屏蔽，则回退到默认标签。
    fn normalize_side_tab(&mut self) {
        match self.side_tab {
            SideTab::Crawl if !FEATURE_CRAWL => self.side_tab = SideTab::AutoReply,
            SideTab::UserQuery if !FEATURE_USER_QUERY => self.side_tab = SideTab::AutoReply,
            SideTab::InboxAutoReply => self.side_tab = SideTab::PmAutoReply,
            _ => {}
        }
    }

    fn side_tab_title(tab: SideTab) -> &'static str {
        match tab {
            SideTab::AutoReply => "自动回复",
            SideTab::PrivateMessage => "私信",
            SideTab::PmAutoReply => "私信监听",
            _ => "功能",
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
                                _ => {}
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
                                _ => {}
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

    fn render_side_panel(&mut self, ui: &mut egui::Ui) {
        self.normalize_side_tab();
        ui.horizontal(|ui| {
            if FEATURE_CRAWL {
                ui.selectable_value(&mut self.side_tab, SideTab::Crawl, "抓取");
            }
            ui.selectable_value(&mut self.side_tab, SideTab::AutoReply, "自动回复");
            if FEATURE_USER_QUERY {
                ui.selectable_value(&mut self.side_tab, SideTab::UserQuery, "用户回帖");
            }
            ui.selectable_value(&mut self.side_tab, SideTab::PrivateMessage, "私信");
            ui.selectable_value(&mut self.side_tab, SideTab::PmAutoReply, "私信监听");
            ui.selectable_value(&mut self.side_tab, SideTab::InboxAutoReply, "消息回复");
        });
        ui.separator();
        match self.side_tab {
            SideTab::Crawl if FEATURE_CRAWL => self.render_crawl_panel(ui),
            SideTab::AutoReply => self.render_reply_panel(ui),
            SideTab::UserQuery if FEATURE_USER_QUERY => self.render_user_query_panel(ui),
            SideTab::PrivateMessage => self.render_pm_panel(ui),
            SideTab::PmAutoReply => self.render_pm_ar_panel(ui),
            SideTab::InboxAutoReply => self.render_inbox_panel(ui),
            _ => self.render_reply_panel(ui),
        }
    }

    fn render_crawl_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("抓取配置");
        ui.horizontal(|ui| {
            ui.label("预设板块:");
            egui::ComboBox::from_id_salt("preset")
                .selected_text(board_presets()[self.preset_index].0)
                .show_ui(ui, |ui| {
                    for (i, (name, url)) in board_presets().iter().enumerate() {
                        if ui.selectable_value(&mut self.preset_index, i, *name).clicked() {
                            self.config.base_url = (*url).to_string();
                        }
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label("目标 URL:");
            ui.add(
                egui::TextEdit::singleline(&mut self.config.base_url)
                    .desired_width(ui.available_width() - 70.0),
            );
        });
        ui.horizontal(|ui| {
            ui.label("最大页数:");
            ui.add(egui::Slider::new(&mut self.config.max_pages, 1..=20));
        });
        ui.horizontal(|ui| {
            ui.label("请求间隔(ms):");
            ui.add(egui::Slider::new(&mut self.config.delay_ms, 300..=5000));
        });
        ui.checkbox(&mut self.config.fetch_details, "抓取帖子详情与回复");
        if self.config.fetch_details {
            ui.horizontal(|ui| {
                ui.label("最多详情数:");
                ui.add(egui::Slider::new(&mut self.config.max_details, 1..=50));
            });
        }
        ui.add_space(8.0);
        let running = self.crawl_state == CrawlState::Running;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("▶ 开始抓取").clicked() {
                    self.start_crawl();
                }
            });
            ui.add_enabled_ui(running, |ui| {
                if ui.button("■ 停止").clicked() {
                    self.stop_crawl();
                }
            });
            ui.add_enabled_ui(!self.threads.is_empty(), |ui| {
                if ui.button("导出 CSV").clicked() {
                    self.export_threads_csv();
                }
            });
            ui.add_enabled_ui(!self.details.is_empty(), |ui| {
                if ui.button("导出 JSON").clicked() {
                    self.export_details_json();
                }
            });
        });
        ui.separator();
        ui.label(format!("状态: {:?}", self.crawl_state));
        if self.progress_total > 0 {
            let frac = self.progress_current as f32 / self.progress_total.max(1) as f32;
            ui.add(egui::ProgressBar::new(frac).text(format!(
                "{}/{} - {}",
                self.progress_current, self.progress_total, self.progress_message
            )));
        }
        ui.label(format!("已采集: {} 帖 / {} 详情", self.threads.len(), self.details.len()));
    }

    fn render_reply_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("自动回复");
        ui.label(
            egui::RichText::new(cookie_summary(&self.reply_config.cookie))
                .weak()
                .size(11.0),
        );
        if ui.button("更换 Cookie").clicked() {
            self.reset_cookie();
        }

        ui.horizontal(|ui| {
            ui.label("帖子 URL:");
            ui.add(
                egui::TextEdit::singleline(&mut self.reply_config.thread_url)
                    .desired_width(ui.available_width() - 60.0),
            );
        });
        ui.horizontal(|ui| {
            ui.label("目标 pid:");
            ui.add(egui::TextEdit::singleline(&mut self.reply_config.target_pid));
            ui.label(
                egui::RichText::new("楼中楼楼层 ID")
                    .weak()
                    .size(11.0),
            );
        });

        ui.label("回复内容（每行一条，可轮换）:");
        ui.add(
            egui::TextEdit::multiline(&mut self.reply_messages_text)
                .desired_width(f32::INFINITY)
                .desired_rows(4)
                .hint_text("急了\n又急了\n急了急了"),
        );

        ui.horizontal(|ui| {
            ui.label("间隔(秒):");
            ui.add(egui::Slider::new(&mut self.reply_config.interval_secs, 30..=3600));
            ui.label(format!("≈ {} 分钟", self.reply_config.interval_secs / 60));
        });
        ui.horizontal(|ui| {
            ui.label("最多发送:");
            ui.add(egui::Slider::new(&mut self.reply_config.max_count, 0..=100));
            if self.reply_config.max_count == 0 {
                ui.label("无限");
            }
        });
        ui.checkbox(&mut self.reply_config.rotate_messages, "轮换多条内容");
        ui.checkbox(&mut self.reply_config.stop_on_error, "出错时停止");

        ui.add_space(8.0);
        let running = self.reply_state == AutoReplyState::Running;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("▶ 开始定时回复").clicked() {
                    self.start_auto_reply();
                }
            });
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("发送一次").clicked() {
                    self.send_once();
                }
            });
            ui.add_enabled_ui(running, |ui| {
                if ui.button("■ 停止").clicked() {
                    self.stop_auto_reply();
                }
            });
        });

        ui.separator();
        ui.label(format!("状态: {:?}", self.reply_state));
        ui.label(format!("已发送: {} 条", self.reply_sent));
        if self.reply_wait_secs > 0 && running {
            ui.label(format!("下次发送倒计时: ~{}s", self.reply_wait_secs));
        }

        ui.add_space(4.0);
        ui.collapsing("示例配置", |ui| {
            ui.label("帖子: https://bbs.hupu.com/641054493-6.html");
            ui.label("目标 pid: 162332（「就这么惧怕本男神吗」）");
            ui.label("内容: 急了");
            ui.label("间隔: 300 秒 = 5 分钟");
        });
    }

    fn render_user_query_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("用户回帖查询");
        ui.label(
            egui::RichText::new("查询虎扑用户资料与最近回帖（需登录 Cookie）")
                .weak()
                .size(11.0),
        );
        ui.horizontal(|ui| {
            ui.label("用户 URL / euid:");
            ui.add(
                egui::TextEdit::singleline(&mut self.user_query_input)
                    .desired_width(ui.available_width() - 80.0)
                    .hint_text("https://my.hupu.com/25900223922805"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("回帖条数:");
            ui.add(egui::Slider::new(&mut self.user_query_limit, 1..=30));
        });
        ui.add_space(8.0);
        let loading = self.user_query_state == UserQueryState::Loading;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!loading, |ui| {
                if ui.button("▶ 查询").clicked() {
                    self.start_user_query();
                }
            });
            ui.add_enabled_ui(!self.user_replies.is_empty(), |ui| {
                if ui.button("导出 JSON").clicked() {
                    self.export_user_replies_json();
                }
            });
        });
        ui.separator();
        ui.label(format!("状态: {:?}", self.user_query_state));
        if let Some(p) = &self.user_profile {
            ui.label(format!("用户: {}", p.nickname));
            ui.label(format!("回帖总数: {}", p.bbs_post_count));
        }
        if !self.user_query_error.is_empty() {
            ui.label(
                egui::RichText::new(&self.user_query_error)
                    .color(egui::Color32::from_rgb(220, 80, 80))
                    .size(11.0),
            );
        }
    }

    fn render_pm_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("发送私信");
        ui.label(
            egui::RichText::new("向指定用户发送私信（需登录 Cookie）")
                .weak()
                .size(11.0),
        );
        ui.label(
            egui::RichText::new(cookie_summary(&self.account.cookie))
                .weak()
                .size(11.0),
        );

        ui.label("私信内容（每行一条，发送时行尾自动加序号防重复）:");
        ui.add(
            egui::TextEdit::multiline(&mut self.pm_messages_text)
                .desired_width(f32::INFINITY)
                .desired_rows(4)
                .hint_text("你好\n在吗"),
        );

        ui.horizontal(|ui| {
            ui.label("间隔(秒):");
            ui.add(egui::Slider::new(&mut self.pm_config.interval_secs, 30..=3600));
            ui.label(format!("≈ {} 分钟", self.pm_config.interval_secs / 60));
        });
        ui.horizontal(|ui| {
            ui.label("最多发送:");
            ui.add(egui::Slider::new(&mut self.pm_config.max_count, 0..=100));
            if self.pm_config.max_count == 0 {
                ui.label("无限");
            }
        });
        ui.checkbox(&mut self.pm_config.rotate_messages, "轮换多条内容（避免重复发送）");
        ui.checkbox(&mut self.pm_config.stop_on_error, "出错时停止（重复发送不算错误）");

        ui.add_space(8.0);
        let running = self.pm_state == PrivateMessageState::Running;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("▶ 开始定时发送").clicked() {
                    self.start_private_message();
                }
            });
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("发送一次").clicked() {
                    self.send_pm_once();
                }
            });
            ui.add_enabled_ui(running, |ui| {
                if ui.button("■ 停止").clicked() {
                    self.stop_private_message();
                }
            });
        });

        ui.separator();
        ui.label(format!("状态: {:?}", self.pm_state));
        ui.label(format!("已发送: {} 条", self.pm_sent));
        if !self.pm_target_puid.is_empty() {
            let nick = if self.pm_target_nickname.is_empty() {
                "?".to_string()
            } else {
                self.pm_target_nickname.clone()
            };
            ui.label(format!("目标: {nick} (puid={})", self.pm_target_puid));
        }
        if self.pm_wait_secs > 0 && running {
            ui.label(format!("下次发送倒计时: ~{}s", self.pm_wait_secs));
        }

        ui.add_space(4.0);
        ui.collapsing("示例配置", |ui| {
            ui.label("目标 puid: 118882239");
            ui.label("轮换 6 条文案，每次发送自动在行尾追加数字");
            ui.label("间隔: 300 秒 = 5 分钟");
        });
    }

    fn render_pm_central(&mut self, ui: &mut egui::Ui) {
        ui.heading("私信说明");
        ui.label("在左侧填写目标用户与私信内容，点击「发送一次」或「开始定时发送」。");
        ui.add_space(8.0);
        ui.label("目标用户 ID 两种格式：");
        ui.label("· puid：纯数字，如 118882239（可在用户资料页查看）");
        ui.label("· euid / 主页 URL：如 https://my.hupu.com/25900223922805");
        ui.add_space(8.0);
        ui.label("deviceId：在浏览器登录虎扑，F12 → Network，手动发一条私信，找到 sendPm 请求，复制 Payload 中的 deviceId。");
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("注意：对方可能关闭私信或需互相关注；相同内容会触发「重复发送 PC060001」。")
                .color(egui::Color32::from_rgb(200, 120, 0)),
        );
        if !self.pm_target_puid.is_empty() {
            ui.separator();
            ui.heading("当前目标");
            if !self.pm_target_nickname.is_empty() {
                ui.label(format!("昵称: {}", self.pm_target_nickname));
            }
            ui.label(format!("puid: {}", self.pm_target_puid));
        }
        if self.pm_state == PrivateMessageState::Running {
            ui.separator();
            ui.spinner();
            ui.label("私信任务运行中…");
        }
    }

    fn render_pm_ar_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("私信监听回复");
        ui.label(
            egui::RichText::new("监听指定 PUID 发来的私信，收到后立即 sendPm 回复")
                .weak()
                .size(11.0),
        );

        ui.label(
            egui::RichText::new("目标 PUID / deviceId 在账号配置页填写")
                .weak()
                .size(11.0),
        );

        ui.label("自动回复内容（每行一条，行尾自动加序号）:");
        ui.add(
            egui::TextEdit::multiline(&mut self.pm_ar_messages_text)
                .desired_width(f32::INFINITY)
                .desired_rows(6),
        );

        ui.horizontal(|ui| {
            ui.label("轮询间隔(秒):");
            ui.add(egui::Slider::new(&mut self.pm_ar_config.poll_interval_secs, 3..=60));
        });
        ui.checkbox(&mut self.pm_ar_config.rotate_messages, "轮换多条回复");
        ui.checkbox(
            &mut self.pm_ar_config.skip_existing_on_start,
            "启动时忽略已有私信（仅回复之后的新消息）",
        );
        ui.checkbox(
            &mut self.pm_ar_config.stop_on_error,
            "出错时停止",
        );

        ui.add_space(8.0);
        let running = self.pm_ar_state == PmAutoReplyState::Running;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("▶ 开始监听").clicked() {
                    self.start_pm_auto_reply();
                }
            });
            ui.add_enabled_ui(running, |ui| {
                if ui.button("■ 停止").clicked() {
                    self.stop_pm_auto_reply();
                }
            });
        });

        ui.separator();
        ui.label(format!("状态: {:?}", self.pm_ar_state));
        ui.label(format!("已自动回复: {} 条", self.pm_ar_sent));
        if self.pm_ar_wait_secs > 0 && running {
            ui.label(format!("下次轮询: ~{}s", self.pm_ar_wait_secs));
        }
    }

    fn render_pm_ar_central(&mut self, ui: &mut egui::Ui) {
        ui.heading("私信监听说明");
        ui.label("监听 my.hupu.com 私信会话，当指定 PUID（如 118882239）发来新私信时，立即用 sendPm 回复。");
        ui.add_space(8.0);
        ui.label("接口：GET personalMessage + POST pm/getPmDetail / sendPm（需登录 Cookie + deviceId）");
        ui.label("默认轮询 5 秒，可在左侧调短以实现更快响应。");
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("与「消息回复」不同：本功能回复的是私信，不是楼中楼。")
                .color(egui::Color32::from_rgb(80, 160, 80)),
        );
        if self.pm_ar_state == PmAutoReplyState::Running {
            ui.separator();
            ui.spinner();
            ui.label("私信监听运行中…");
        }
    }

    fn render_inbox_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading("消息自动回复");
        ui.label(
            egui::RichText::new("监控 my.hupu.com/message，有新消息时自动楼中楼回帖")
                .weak()
                .size(11.0),
        );

        ui.horizontal(|ui| {
            ui.label("消息类型:");
            ui.selectable_value(&mut self.inbox_config.tab_key, 1, "提到我的(1)");
            ui.selectable_value(&mut self.inbox_config.tab_key, 2, "评论(2)");
            ui.selectable_value(&mut self.inbox_config.tab_key, 3, "亮了(3)");
        });

        ui.label("自动回复内容（每行一条）:");
        ui.add(
            egui::TextEdit::multiline(&mut self.inbox_messages_text)
                .desired_width(f32::INFINITY)
                .desired_rows(6),
        );

        ui.horizontal(|ui| {
            ui.label("轮询间隔(秒):");
            ui.add(egui::Slider::new(&mut self.inbox_config.poll_interval_secs, 10..=300));
        });
        ui.checkbox(&mut self.inbox_config.rotate_messages, "轮换多条回复");
        ui.checkbox(
            &mut self.inbox_config.skip_existing_on_start,
            "启动时忽略当前 newList（仅回复之后出现的新消息）",
        );
        ui.checkbox(
            &mut self.inbox_config.stop_on_error,
            "出错时停止（接口失败时）",
        );

        ui.add_space(8.0);
        let running = self.inbox_state == InboxAutoReplyState::Running;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running, |ui| {
                if ui.button("▶ 开始监控").clicked() {
                    self.start_inbox_auto_reply();
                }
            });
            ui.add_enabled_ui(running, |ui| {
                if ui.button("■ 停止").clicked() {
                    self.stop_inbox_auto_reply();
                }
            });
        });

        ui.separator();
        ui.label(format!("状态: {:?}", self.inbox_state));
        ui.label(format!("已自动回复: {} 条", self.inbox_sent));
        if !self.inbox_self_puid.is_empty() {
            ui.label(format!("我的 puid: {}", self.inbox_self_puid));
        }
        if self.inbox_wait_secs > 0 && running {
            ui.label(format!("下次轮询: ~{}s", self.inbox_wait_secs));
        }
    }

    fn render_inbox_central(&mut self, ui: &mut egui::Ui) {
        ui.heading("消息自动回复说明");
        ui.label("对应页面：https://my.hupu.com/message?tabKey=1");
        ui.label("后台轮询消息接口，newList 出现新消息时，对原帖楼层自动楼中楼回帖。");
        ui.add_space(8.0);
        ui.label("消息类型与 tabKey：");
        ui.label("· 1 提到我的 → getMentionedRemindList");
        ui.label("· 2 评论 → getReplyRemindList");
        ui.label("· 3 亮了/推荐 → getLightRemindList");
        ui.label("· 仅处理 newList，不扫历史 hisList");
        ui.label("· 填写目标 PUID，只对指定用户的新消息自动回帖");
        ui.add_space(8.0);
        ui.label("建议勾选「启动时忽略当前 newList」，避免启动瞬间批量回帖。");
        if self.inbox_state == InboxAutoReplyState::Running {
            ui.separator();
            ui.spinner();
            ui.label("正在监控新消息…");
        }
    }

    fn render_user_query_central(&mut self, ui: &mut egui::Ui) {
        if let Some(p) = &self.user_profile {
            ui.heading(format!("{} 的用户资料", p.nickname));
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(format!("昵称: {}", p.nickname));
                    ui.label(format!("euid: {}", p.euid));
                    ui.label(format!("puid: {}", p.puid));
                    ui.label(format!("等级: Lv.{}", p.level));
                    ui.label(format!("地区: {}", p.location));
                    ui.label(format!("回帖: {} · 主帖: {}", p.bbs_post_count, p.bbs_msg_count));
                    ui.label(format!(
                        "被点亮: {} · 关注/粉丝: {}/{}",
                        p.be_light_count, p.follow_count, p.be_follow_count
                    ));
                    if !p.home_url.is_empty() {
                        ui.hyperlink_to("打开个人主页", &p.home_url);
                    }
                });
            });
            ui.separator();
        } else if self.user_query_state == UserQueryState::Loading {
            ui.spinner();
            ui.label("正在查询用户资料与回帖…");
            return;
        } else {
            ui.heading("用户回帖");
            ui.label("在左侧输入用户主页 URL 或 euid，点击「查询」。");
            ui.label(
                egui::RichText::new("示例: https://my.hupu.com/25900223922805?tabKey=2")
                    .weak(),
            );
            return;
        }

        ui.heading(format!("最近回帖 ({})", self.user_replies.len()));
        if self.user_replies.is_empty() {
            ui.label(
                egui::RichText::new("未获取到回帖。请确认 Cookie 已登录且该用户未隐藏回帖。")
                    .color(egui::Color32::from_rgb(200, 120, 0)),
            );
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("user_reply_grid")
                .num_columns(5)
                .striped(true)
                .spacing([8.0, 4.0])
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("内容").strong());
                    ui.label("原帖");
                    ui.label("时间");
                    ui.label("亮");
                    ui.label("链接");
                    ui.end_row();
                    for r in &self.user_replies {
                        ui.label(truncate(&r.content, 40));
                        ui.label(truncate(&r.thread_title, 30));
                        ui.label(&r.time);
                        ui.label(r.lights.to_string());
                        if !r.reply_url.is_empty() {
                            ui.hyperlink_to(format!("#{}", r.pid), &r.reply_url);
                        } else {
                            ui.label("-");
                        }
                        ui.end_row();
                    }
                });
        });
    }

    fn render_thread_list(&mut self, ui: &mut egui::Ui) {
        ui.heading(format!("帖子列表 ({})", self.threads.len()));
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("thread_grid")
                .num_columns(5)
                .striped(true)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("标题").strong());
                    ui.label("板块");
                    ui.label("亮");
                    ui.label("回复");
                    ui.label("页");
                    ui.end_row();
                    for (i, t) in self.threads.iter().enumerate() {
                        let selected = self.selected_thread == Some(i);
                        if ui
                            .selectable_label(selected, truncate(&t.title, 60))
                            .clicked()
                        {
                            self.selected_thread = Some(i);
                        }
                        ui.label(&t.board);
                        ui.label(t.lights.to_string());
                        ui.label(t.replies.to_string());
                        ui.label(t.page.to_string());
                        ui.end_row();
                    }
                });
        });
    }

    fn render_detail_panel(&mut self, ui: &mut egui::Ui) {
        ui.heading(format!("帖子详情 ({})", self.details.len()));
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, d) in self.details.iter().enumerate() {
                let header = format!("{} · {}亮", truncate(&d.title, 40), d.lights);
                ui.collapsing(header, |ui| {
                    ui.label(truncate(&d.content, 500));
                    for r in &d.reply_items {
                        ui.label(format!("{}: {}", r.author, truncate(&r.content, 100)));
                    }
                });
                let _ = i;
            }
        });
    }

    fn render_log_panel(&mut self, ui: &mut egui::Ui, use_global: bool) {
        let (title, logs) = if use_global {
            ("全局", &mut self.global_logs)
        } else {
            let (title, logs) = self.current_log_panel_mut();
            (title, logs)
        };
        ui.horizontal(|ui| {
            ui.heading(format!("运行日志 · {title}"));
            if ui.button("清空").clicked() {
                logs.clear();
            }
        });
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for line in logs.iter() {
                    ui.label(egui::RichText::new(line).monospace().size(12.0));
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

        if FEATURE_CRAWL {
            self.poll_crawl_events(ctx);
        }
        self.poll_reply_events(ctx);
        if FEATURE_USER_QUERY {
            self.poll_user_query_events(ctx);
        }
        self.poll_pm_events(ctx);
        self.poll_pm_ar_events(ctx);
        self.poll_inbox_events(ctx);

        self.normalize_side_tab();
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

/// 按字符数截断字符串（支持中文）。
fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max_chars).collect::<String>())
    }
}

/// 导出帖子列表为 CSV 文件。
fn write_threads_csv(path: &std::path::Path, threads: &[ThreadItem]) -> anyhow::Result<()> {
    let mut w = csv::Writer::from_path(path)?;
    w.write_record(["tid", "title", "url", "lights", "replies", "board", "page"])?;
    for t in threads {
        w.write_record([
            &t.tid,
            &t.title,
            &t.url,
            &t.lights.to_string(),
            &t.replies.to_string(),
            &t.board,
            &t.page.to_string(),
        ])?;
    }
    w.flush()?;
    Ok(())
}

/// 导出帖子详情为 JSON 文件。
fn write_details_json(path: &std::path::Path, details: &[ThreadDetail]) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(details)?;
    std::fs::write(path, json)?;
    Ok(())
}
