pub mod config;
pub mod db;
pub mod error;
pub mod models;
pub mod network;
pub mod player;
pub mod providers;
pub mod proxy;
pub mod resolver;

use crate::config::{normalize_domain_input, CoreConfig, DEFAULT_PROVIDER_ID};
use crate::db::Database;
use crate::error::CoreResult;
use crate::models::{
    AnimeDetail, AnimeItem, AppSettings, DomainStatus, HomeData, PlayableStream, StreamFormat,
    WatchProgress,
};
use crate::network::{NetworkClient, NetworkRuntimeOpts};
use crate::providers::avs::AvsProvider;
use crate::providers::Provider;
use crate::proxy::ProxyManager;
use crate::resolver::DomainResolver;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

struct AniCoreInner {
    config: CoreConfig,
    db: Database,
    net: NetworkClient,
    resolver: DomainResolver,
    proxy: ProxyManager,
    provider: Arc<dyn Provider>,
    cli_domain_override: RwLock<Option<String>>,
}

/// Facade trung tâm của `ani-core` dùng chung cho cả `ani-tui` (Terminal) và `ani-app` (Android/Desktop).
#[derive(Clone)]
pub struct AniCore {
    inner: Arc<AniCoreInner>,
}

impl AniCore {
    pub async fn new(data_dir: PathBuf) -> CoreResult<Self> {
        let config = CoreConfig::new(data_dir);
        config.ensure_dirs()?;

        let db = Database::new(config.db_path.clone());
        db.init().await?;

        let settings = db
            .get_app_settings(config.remote_domains_url.clone())
            .await?;
        let net = NetworkClient::new(NetworkRuntimeOpts::from(&settings))?;
        let resolver =
            DomainResolver::new(db.clone(), net.clone(), config.remote_domains_url.clone());
        let proxy = ProxyManager::new(net.clone());
        let provider: Arc<dyn Provider> = Arc::new(AvsProvider::new(net.clone()));

        // Khởi chạy sẵn Local HLS Proxy ngay khi tạo Core
        let _ = proxy.ensure_alive().await?;

        Ok(Self {
            inner: Arc::new(AniCoreInner {
                config,
                db,
                net,
                resolver,
                proxy,
                provider,
                cli_domain_override: RwLock::new(None),
            }),
        })
    }

    pub async fn set_cli_domain_override(&self, url: Option<String>) -> CoreResult<()> {
        let normalized = match url {
            Some(ref raw) if !raw.trim().is_empty() => Some(normalize_domain_input(raw)?),
            _ => None,
        };
        let mut guard = self.inner.cli_domain_override.write().await;
        *guard = normalized;
        Ok(())
    }

    async fn current_cli_override(&self) -> Option<String> {
        self.inner.cli_domain_override.read().await.clone()
    }

    pub async fn active_domain(&self) -> CoreResult<String> {
        let cli_ov = self.current_cli_override().await;
        self.inner
            .resolver
            .resolve_active_domain(cli_ov.as_deref())
            .await
    }

    pub async fn best_known_domain_hint(&self) -> String {
        let cli_ov = self.current_cli_override().await;
        self.inner
            .resolver
            .best_known_domain_hint(cli_ov.as_deref())
            .await
    }

    /// Lấy dữ liệu trang chủ (Banner, Mới cập nhật, Thịnh hành + Lịch sử xem dở từ SQLite).
    /// Ngay cả khi tên miền nguồn tạm thời bị chặn/offline, vẫn trả về `continue_watching` và `domain_warning`
    /// để người dùng dán link mới ngay trên màn hình chính mà không bị trắng trang!
    pub async fn get_home(&self) -> CoreResult<HomeData> {
        let continue_watching = self.get_watch_history(16).await.unwrap_or_default();

        match self.active_domain().await {
            Ok(domain) => match self.inner.provider.fetch_home(&domain).await {
                Ok(home) => Ok(HomeData {
                    banner: home.banner,
                    recent: home.recent,
                    trending: home.trending,
                    continue_watching,
                    active_domain: domain,
                    domain_warning: None,
                }),
                Err(err) => {
                    let _ = self.inner.resolver.invalidate_cached_domain().await;
                    Ok(HomeData {
                        banner: Vec::new(),
                        recent: Vec::new(),
                        trending: Vec::new(),
                        continue_watching,
                        active_domain: domain,
                        domain_warning: Some(err.to_string()),
                    })
                }
            },
            Err(err) => Ok(HomeData {
                banner: Vec::new(),
                recent: Vec::new(),
                trending: Vec::new(),
                continue_watching,
                active_domain: self.best_known_domain_hint().await,
                domain_warning: Some(err.to_string()),
            }),
        }
    }

    pub async fn search_anime(&self, query: &str, page: u32) -> CoreResult<Vec<AnimeItem>> {
        let domain = self.active_domain().await?;
        match self.inner.provider.search(&domain, query, page).await {
            Ok(res) => Ok(res),
            Err(first_err) => {
                let _ = self.inner.resolver.invalidate_cached_domain().await;
                if let Ok(new_domain) = self.active_domain().await {
                    if new_domain != domain {
                        return self.inner.provider.search(&new_domain, query, page).await;
                    }
                }
                Err(first_err)
            }
        }
    }

    pub async fn get_anime_detail(&self, anime_id: &str) -> CoreResult<AnimeDetail> {
        let domain = self.active_domain().await?;
        match self.inner.provider.fetch_detail(&domain, anime_id).await {
            Ok(res) => Ok(res),
            Err(first_err) => {
                let _ = self.inner.resolver.invalidate_cached_domain().await;
                if let Ok(new_domain) = self.active_domain().await {
                    if new_domain != domain {
                        return self
                            .inner
                            .provider
                            .fetch_detail(&new_domain, anime_id)
                            .await;
                    }
                }
                Err(first_err)
            }
        }
    }

    pub async fn get_stream_url(
        &self,
        ep_id: &str,
        server_id: Option<&str>,
    ) -> CoreResult<PlayableStream> {
        let domain = self.active_domain().await?;
        let source = self
            .inner
            .provider
            .fetch_stream(&domain, ep_id, server_id)
            .await?;

        let referer = source
            .headers
            .get("Referer")
            .cloned()
            .unwrap_or_else(|| format!("{domain}/"));

        let proxy_url = if let Some(raw_m3u8) = source.raw_m3u8 {
            self.inner
                .proxy
                .register_virtual_playlist(raw_m3u8, source.url.clone(), Some(referer))
                .await?
        } else {
            match source.format {
                StreamFormat::Hls => {
                    self.inner
                        .proxy
                        .wrap_playlist_url(&source.url, Some(&referer))
                        .await?
                }
                StreamFormat::Mp4 => {
                    self.inner
                        .proxy
                        .wrap_direct_media_url(&source.url, Some(&referer))
                        .await?
                }
                StreamFormat::Iframe => source.url.clone(),
            }
        };

        let active_server = source
            .servers
            .iter()
            .find(|s| s.is_active)
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "auto".to_string());

        Ok(PlayableStream {
            proxy_url,
            original_url: source.url,
            format: source.format,
            servers: source.servers,
            active_server,
        })
    }

    pub async fn save_watch_progress(&self, mut progress: WatchProgress) -> CoreResult<()> {
        if progress.provider.trim().is_empty() {
            progress.provider = DEFAULT_PROVIDER_ID.to_string();
        }
        self.inner.db.save_watch_progress(progress).await
    }

    pub async fn get_watch_history(&self, limit: u32) -> CoreResult<Vec<WatchProgress>> {
        self.inner.db.get_watch_history(limit).await
    }

    pub async fn toggle_bookmark(&self, item: AnimeItem) -> CoreResult<bool> {
        self.inner
            .db
            .toggle_bookmark(item, self.inner.provider.id().to_string())
            .await
    }

    pub async fn get_bookmarks(&self) -> CoreResult<Vec<AnimeItem>> {
        self.inner
            .db
            .get_bookmarks(self.inner.provider.id().to_string())
            .await
    }

    pub async fn get_settings(&self) -> CoreResult<AppSettings> {
        self.inner
            .db
            .get_app_settings(self.inner.config.remote_domains_url.clone())
            .await
    }

    pub async fn update_settings(&self, mut settings: AppSettings) -> CoreResult<()> {
        // Nếu người dùng dán link bất kỳ (kể cả link trang xem phim), tự cắt lấy origin chuẩn!
        if !settings.custom_domain.trim().is_empty() {
            settings.custom_domain = normalize_domain_input(&settings.custom_domain)?;
        }
        self.inner
            .net
            .update_opts(NetworkRuntimeOpts::from(&settings))
            .await;
        self.inner.db.save_app_settings(settings.clone()).await?;

        if !settings.custom_domain.is_empty() {
            let _ = self
                .inner
                .resolver
                .cache_working_domain(&settings.custom_domain)
                .await;
        } else {
            let _ = self.inner.resolver.invalidate_cached_domain().await;
        }
        Ok(())
    }

    /// Tiện ích nhanh cho cả TUI và App: dán bất kỳ link mới nào tìm được -> chuẩn hóa + lưu + kiểm tra kết nối ngay.
    pub async fn apply_pasted_domain(&self, raw_link: &str) -> CoreResult<DomainStatus> {
        let normalized = normalize_domain_input(raw_link)?;
        let mut settings = self.get_settings().await?;
        settings.custom_domain = normalized.clone();
        self.update_settings(settings).await?;
        self.test_domain_connection(&normalized).await
    }

    pub async fn test_domain_connection(&self, url: &str) -> CoreResult<DomainStatus> {
        self.inner.resolver.test_domain_connection(url).await
    }

    pub async fn ensure_proxy_alive(&self) -> CoreResult<u16> {
        self.inner.proxy.ensure_alive().await
    }

    pub async fn launch_external_player(
        &self,
        proxy_url: &str,
        title: &str,
        position_sec: u64,
    ) -> CoreResult<()> {
        let settings = self.get_settings().await?;
        player::launch_external_player(
            proxy_url,
            title,
            position_sec,
            &settings.external_player_pkg,
        )
    }
}
