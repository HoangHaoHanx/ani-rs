use crate::config::default_app_settings;
use crate::error::{CoreError, CoreResult};
use crate::models::{AnimeItem, AppSettings, PlayerMode, WatchProgress};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS watch_history (
    anime_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    title TEXT NOT NULL,
    poster_url TEXT NOT NULL,
    ep_id TEXT NOT NULL,
    ep_name TEXT NOT NULL,
    position_sec INTEGER NOT NULL DEFAULT 0,
    duration_sec INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (anime_id, provider)
);
CREATE INDEX IF NOT EXISTS idx_history_updated ON watch_history(updated_at DESC);

CREATE TABLE IF NOT EXISTS bookmarks (
    anime_id TEXT NOT NULL,
    provider TEXT NOT NULL,
    title TEXT NOT NULL,
    poster_url TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (anime_id, provider)
);

CREATE TABLE IF NOT EXISTS kv_cache (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

#[derive(Debug, Clone)]
pub struct Database {
    db_path: PathBuf,
}

impl Database {
    pub fn new(db_path: PathBuf) -> Self {
        Self { db_path }
    }

    fn open_conn(path: &PathBuf) -> CoreResult<Connection> {
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)
            .map_err(|e| CoreError::Database(format!("Không mở được SQLite: {e}")))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;",
        )
        .map_err(|e| CoreError::Database(format!("Lỗi cấu hình PRAGMA SQLite: {e}")))?;
        Ok(conn)
    }

    async fn run_blocking<F, T>(&self, f: F) -> CoreResult<T>
    where
        F: FnOnce(Connection) -> CoreResult<T> + Send + 'static,
        T: Send + 'static,
    {
        let path = self.db_path.clone();
        tokio::task::spawn_blocking(move || {
            let conn = Self::open_conn(&path)?;
            f(conn)
        })
        .await
        .map_err(|e| CoreError::Database(format!("Lỗi luồng spawn_blocking SQLite: {e}")))?
    }

    pub async fn init(&self) -> CoreResult<()> {
        self.run_blocking(|conn| {
            conn.execute_batch(SCHEMA_SQL)
                .map_err(|e| CoreError::Database(format!("Lỗi khởi tạo schema SQLite: {e}")))?;
            Ok(())
        })
        .await
    }

    pub async fn save_watch_progress(&self, mut progress: WatchProgress) -> CoreResult<()> {
        if progress.updated_at <= 0 {
            progress.updated_at = unix_now();
        }
        self.run_blocking(move |conn| {
            conn.execute(
                r#"
                INSERT INTO watch_history (
                    anime_id, provider, title, poster_url, ep_id, ep_name,
                    position_sec, duration_sec, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(anime_id, provider) DO UPDATE SET
                    title = excluded.title,
                    poster_url = excluded.poster_url,
                    ep_id = excluded.ep_id,
                    ep_name = excluded.ep_name,
                    position_sec = excluded.position_sec,
                    duration_sec = excluded.duration_sec,
                    updated_at = excluded.updated_at
                "#,
                params![
                    progress.anime_id,
                    progress.provider,
                    progress.title,
                    progress.poster_url,
                    progress.ep_id,
                    progress.ep_name,
                    progress.position_sec as i64,
                    progress.duration_sec as i64,
                    progress.updated_at,
                ],
            )
            .map_err(|e| CoreError::Database(format!("Lỗi lưu tiến độ xem: {e}")))?;
            Ok(())
        })
        .await
    }

    pub async fn get_watch_history(&self, limit: u32) -> CoreResult<Vec<WatchProgress>> {
        let safe_limit = limit.clamp(1, 200);
        self.run_blocking(move |conn| {
            let mut stmt = conn
                .prepare(
                    r#"
                    SELECT anime_id, provider, title, poster_url, ep_id, ep_name,
                           position_sec, duration_sec, updated_at
                    FROM watch_history
                    ORDER BY updated_at DESC
                    LIMIT ?1
                    "#,
                )
                .map_err(|e| CoreError::Database(format!("Lỗi truy vấn lịch sử: {e}")))?;

            let rows = stmt
                .query_map(params![safe_limit], |row| {
                    let pos: i64 = row.get(6)?;
                    let dur: i64 = row.get(7)?;
                    Ok(WatchProgress {
                        anime_id: row.get(0)?,
                        provider: row.get(1)?,
                        title: row.get(2)?,
                        poster_url: row.get(3)?,
                        ep_id: row.get(4)?,
                        ep_name: row.get(5)?,
                        position_sec: pos.max(0) as u64,
                        duration_sec: dur.max(0) as u64,
                        updated_at: row.get(8)?,
                    })
                })
                .map_err(|e| CoreError::Database(format!("Lỗi đọc dòng lịch sử: {e}")))?;

            let mut list = Vec::new();
            for item in rows {
                list.push(
                    item.map_err(|e| CoreError::Database(format!("Lỗi parse dòng lịch sử: {e}")))?,
                );
            }
            Ok(list)
        })
        .await
    }

    pub async fn toggle_bookmark(&self, item: AnimeItem, provider: String) -> CoreResult<bool> {
        self.run_blocking(move |conn| {
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT added_at FROM bookmarks WHERE anime_id = ?1 AND provider = ?2",
                    params![item.id, provider],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| CoreError::Database(format!("Lỗi kiểm tra bookmark: {e}")))?;

            if exists.is_some() {
                conn.execute(
                    "DELETE FROM bookmarks WHERE anime_id = ?1 AND provider = ?2",
                    params![item.id, provider],
                )
                .map_err(|e| CoreError::Database(format!("Lỗi xóa bookmark: {e}")))?;
                Ok(false)
            } else {
                conn.execute(
                    "INSERT INTO bookmarks (anime_id, provider, title, poster_url, added_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![item.id, provider, item.title, item.poster_url, unix_now()],
                )
                .map_err(|e| CoreError::Database(format!("Lỗi thêm bookmark: {e}")))?;
                Ok(true)
            }
        })
        .await
    }

    pub async fn get_bookmarks(&self, provider: String) -> CoreResult<Vec<AnimeItem>> {
        self.run_blocking(move |conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT anime_id, title, poster_url
                     FROM bookmarks
                     WHERE provider = ?1
                     ORDER BY added_at DESC",
                )
                .map_err(|e| CoreError::Database(format!("Lỗi chuẩn bị truy vấn bookmark: {e}")))?;

            let rows = stmt
                .query_map(params![provider], |row| {
                    Ok(AnimeItem {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        alt_title: None,
                        poster_url: row.get(2)?,
                        latest_ep: None,
                        rating: None,
                        year: None,
                    })
                })
                .map_err(|e| CoreError::Database(format!("Lỗi đọc bookmark: {e}")))?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(|e| CoreError::Database(format!("Lỗi dòng bookmark: {e}")))?);
            }
            Ok(out)
        })
        .await
    }

    pub async fn get_cache(&self, key: String) -> CoreResult<Option<String>> {
        let now = unix_now();
        self.run_blocking(move |conn| {
            let found: Option<(String, i64)> = conn
                .query_row(
                    "SELECT value_json, expires_at FROM kv_cache WHERE key = ?1",
                    params![key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| CoreError::Database(format!("Lỗi đọc kv_cache: {e}")))?;

            match found {
                Some((val, exp)) if exp > now => Ok(Some(val)),
                Some(_) => {
                    let _ = conn.execute("DELETE FROM kv_cache WHERE key = ?1", params![key]);
                    Ok(None)
                }
                None => Ok(None),
            }
        })
        .await
    }

    pub async fn set_cache(
        &self,
        key: String,
        value_json: String,
        ttl_secs: i64,
    ) -> CoreResult<()> {
        let expires_at = unix_now() + ttl_secs.max(1);
        self.run_blocking(move |conn| {
            conn.execute(
                "INSERT INTO kv_cache (key, value_json, expires_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET
                     value_json = excluded.value_json,
                     expires_at = excluded.expires_at",
                params![key, value_json, expires_at],
            )
            .map_err(|e| CoreError::Database(format!("Lỗi ghi kv_cache: {e}")))?;
            Ok(())
        })
        .await
    }

    pub async fn delete_cache(&self, key: String) -> CoreResult<()> {
        self.run_blocking(move |conn| {
            conn.execute("DELETE FROM kv_cache WHERE key = ?1", params![key])
                .map_err(|e| CoreError::Database(format!("Lỗi xóa kv_cache: {e}")))?;
            Ok(())
        })
        .await
    }

    pub async fn get_app_settings(&self, default_domains_url: String) -> CoreResult<AppSettings> {
        self.run_blocking(move |conn| {
            let mut settings = default_app_settings(&default_domains_url);
            let mut stmt = conn
                .prepare("SELECT key, value FROM settings")
                .map_err(|e| CoreError::Database(format!("Lỗi đọc bảng settings: {e}")))?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| CoreError::Database(format!("Lỗi duyệt settings: {e}")))?;

            for row in rows {
                let (k, v) =
                    row.map_err(|e| CoreError::Database(format!("Lỗi dòng settings: {e}")))?;
                match k.as_str() {
                    "custom_domain" => settings.custom_domain = v,
                    "remote_domains_url" if !v.trim().is_empty() => settings.remote_domains_url = v,
                    "enable_doh" => settings.enable_doh = v != "false" && v != "0",
                    "doh_provider" if !v.trim().is_empty() => settings.doh_provider = v,
                    "player_mode" => {
                        settings.player_mode = if v == "external" {
                            PlayerMode::External
                        } else {
                            PlayerMode::InApp
                        };
                    }
                    "external_player_pkg" if !v.trim().is_empty() => {
                        settings.external_player_pkg = v
                    }
                    "custom_cookie" => settings.custom_cookie = v,
                    "custom_user_agent" => settings.custom_user_agent = v,
                    _ => {}
                }
            }
            Ok(settings)
        })
        .await
    }

    pub async fn save_app_settings(&self, settings: AppSettings) -> CoreResult<()> {
        self.run_blocking(move |conn| {
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| CoreError::Database(format!("Lỗi mở transaction settings: {e}")))?;

            let player_mode_str = match settings.player_mode {
                PlayerMode::InApp => "in_app",
                PlayerMode::External => "external",
            };
            let pairs = [
                ("custom_domain", settings.custom_domain.as_str()),
                ("remote_domains_url", settings.remote_domains_url.as_str()),
                (
                    "enable_doh",
                    if settings.enable_doh { "true" } else { "false" },
                ),
                ("doh_provider", settings.doh_provider.as_str()),
                ("player_mode", player_mode_str),
                ("external_player_pkg", settings.external_player_pkg.as_str()),
                ("custom_cookie", settings.custom_cookie.as_str()),
                ("custom_user_agent", settings.custom_user_agent.as_str()),
            ];

            for (k, v) in pairs {
                tx.execute(
                    "INSERT INTO settings (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, v],
                )
                .map_err(|e| CoreError::Database(format!("Lỗi lưu setting {k}: {e}")))?;
            }

            tx.commit()
                .map_err(|e| CoreError::Database(format!("Lỗi commit settings: {e}")))?;
            Ok(())
        })
        .await
    }
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_sqlite_crud_and_cache() {
        let tmp = std::env::temp_dir().join(format!("ani_rs_test_{}.db", unix_now()));
        let db = Database::new(tmp.clone());
        db.init().await.unwrap();

        // Cache set/get
        db.set_cache("active_domain".into(), "\"https://example.com\"".into(), 60)
            .await
            .unwrap();
        let cached = db.get_cache("active_domain".into()).await.unwrap();
        assert_eq!(cached.as_deref(), Some("\"https://example.com\""));

        // Bookmark toggle
        let item = AnimeItem {
            id: "dao-hai-tac-a1".into(),
            title: "Đảo Hải Tặc".into(),
            alt_title: Some("One Piece".into()),
            poster_url: "https://img.example.com/op.jpg".into(),
            latest_ep: Some("1120".into()),
            rating: Some(9.5),
            year: Some(1999),
        };
        let added = db
            .toggle_bookmark(item.clone(), "avs".into())
            .await
            .unwrap();
        assert!(added);
        assert_eq!(db.get_bookmarks("avs".into()).await.unwrap().len(), 1);
        let added_again = db.toggle_bookmark(item, "avs".into()).await.unwrap();
        assert!(!added_again);
        assert_eq!(db.get_bookmarks("avs".into()).await.unwrap().len(), 0);

        // Watch progress
        db.save_watch_progress(WatchProgress {
            anime_id: "dao-hai-tac-a1".into(),
            provider: "avs".into(),
            title: "Đảo Hải Tặc".into(),
            poster_url: "https://img.example.com/op.jpg".into(),
            ep_id: "ep-1".into(),
            ep_name: "Tập 1".into(),
            position_sec: 145,
            duration_sec: 1440,
            updated_at: 1000,
        })
        .await
        .unwrap();
        let hist = db.get_watch_history(10).await.unwrap();
        assert_eq!(hist.len(), 1);
        assert_eq!(hist[0].position_sec, 145);

        let _ = std::fs::remove_file(&tmp);
    }
}
