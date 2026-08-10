use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::Result;
use tokio::sync::mpsc;

use crate::crawler::{client::HupuClient, parser};
use crate::models::{CrawlConfig, CrawlEvent, page_url};

pub struct CrawlEngine {
    cancel: Arc<AtomicBool>,
}

impl CrawlEngine {
    pub fn new(cancel: Arc<AtomicBool>) -> Self {
        Self { cancel }
    }

    pub async fn run(
        &self,
        config: CrawlConfig,
        tx: mpsc::UnboundedSender<CrawlEvent>,
    ) -> Result<()> {
        let _ = tx.send(CrawlEvent::Started);
        let client = HupuClient::new()?;

        let mut all_threads = Vec::new();

        for page in 1..=config.max_pages {
            if self.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(CrawlEvent::Stopped);
                return Ok(());
            }

            let url = page_url(&config.base_url, page);
            let _ = tx.send(CrawlEvent::Progress {
                page,
                max_pages: config.max_pages,
                message: format!("正在抓取列表第 {page} 页: {url}"),
            });

            match client.get_text(&url).await {
                Ok(html) => match parser::parse_thread_list(&html, page) {
                    Ok(items) => {
                        let count = items.len();
                        let _ = tx.send(CrawlEvent::Log {
                            message: format!("第 {page} 页解析到 {count} 条帖子"),
                        });
                        for item in items {
                            let _ = tx.send(CrawlEvent::Thread(item.clone()));
                            all_threads.push(item);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(CrawlEvent::Error {
                            message: format!("第 {page} 页解析失败: {e}"),
                        });
                    }
                },
                Err(e) => {
                    let _ = tx.send(CrawlEvent::Error {
                        message: format!("第 {page} 页请求失败: {e}"),
                    });
                }
            }

            if page < config.max_pages {
                tokio::time::sleep(tokio::time::Duration::from_millis(config.delay_ms)).await;
            }
        }

        let mut detail_count = 0usize;
        if config.fetch_details && !self.cancel.load(Ordering::Relaxed) {
            let limit = config.max_details.min(all_threads.len() as u32) as usize;
            for (i, thread) in all_threads.iter().take(limit).enumerate() {
                if self.cancel.load(Ordering::Relaxed) {
                    let _ = tx.send(CrawlEvent::Stopped);
                    return Ok(());
                }

                let _ = tx.send(CrawlEvent::Progress {
                    page: i as u32 + 1,
                    max_pages: limit as u32,
                    message: format!("正在抓取详情 ({}/{}) {}", i + 1, limit, thread.title),
                });

                match client.get_text(&thread.url).await {
                    Ok(html) => match parser::parse_thread_detail(&html, &thread.url) {
                        Ok(detail) => {
                            detail_count += 1;
                            let _ = tx.send(CrawlEvent::Detail(detail));
                        }
                        Err(e) => {
                            let _ = tx.send(CrawlEvent::Log {
                                message: format!("详情解析失败 [{}]: {e}", thread.tid),
                            });
                        }
                    },
                    Err(e) => {
                        let _ = tx.send(CrawlEvent::Log {
                            message: format!("详情请求失败 [{}]: {e}", thread.tid),
                        });
                    }
                }

                tokio::time::sleep(tokio::time::Duration::from_millis(config.delay_ms)).await;
            }
        }

        if self.cancel.load(Ordering::Relaxed) {
            let _ = tx.send(CrawlEvent::Stopped);
        } else {
            let _ = tx.send(CrawlEvent::Finished {
                thread_count: all_threads.len(),
                detail_count,
            });
        }

        Ok(())
    }
}
