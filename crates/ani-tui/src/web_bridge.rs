use ani_core::models::{AnimeItem, AppSettings, WatchProgress};
use ani_core::AniCore;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};

#[derive(Deserialize)]
struct SearchArgs {
    query: String,
    #[serde(default = "default_page")]
    page: u32,
}
fn default_page() -> u32 {
    1
}

#[derive(Deserialize)]
struct DetailArgs {
    #[serde(alias = "animeId")]
    anime_id: String,
}

#[derive(Deserialize)]
struct StreamArgs {
    #[serde(alias = "epId")]
    ep_id: String,
    #[serde(default, alias = "serverId")]
    server_id: Option<String>,
}

#[derive(Deserialize)]
struct ProgressArgs {
    progress: WatchProgress,
}

#[derive(Deserialize)]
struct HistoryArgs {
    #[serde(default = "default_limit")]
    limit: u32,
}
fn default_limit() -> u32 {
    30
}

#[derive(Deserialize)]
struct BookmarkArgs {
    item: AnimeItem,
}

#[derive(Deserialize)]
struct SettingsArgs {
    settings: AppSettings,
}

#[derive(Deserialize)]
struct TestDomainArgs {
    url: String,
}

#[derive(Deserialize)]
struct ExternalPlayerArgs {
    #[serde(alias = "proxyUrl")]
    proxy_url: String,
    title: String,
    #[serde(default, alias = "positionSec")]
    position_sec: u64,
}

/// Khởi chạy Local HTTP Bridge cho phép giao diện React (`apps/ani-app`) gọi trực tiếp 12 lệnh
/// của `ani-core` khi chạy trên trình duyệt / Termux mà không cần biên dịch Desktop GTK.
pub async fn run_web_bridge(core: AniCore, port: u16) -> anyhow::Result<()> {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers(Any);

    let app = Router::new()
        .route("/api/health", get(|| async { Json(json!({ "ok": true })) }))
        .route("/api/invoke/{cmd}", post(handle_invoke))
        .layer(cors)
        .with_state(core);

    let addr = format!("127.0.0.1:{port}");
    let listener = TcpListener::bind(&addr).await?;
    println!("🚀 ani-rs Web Bridge đang chạy tại http://{addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

async fn handle_invoke(
    State(core): State<AniCore>,
    Path(cmd): Path<String>,
    Json(payload): Json<Value>,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    let err_resp = |msg: String| (StatusCode::BAD_REQUEST, Json(json!({ "error": msg })));

    let result: Value = match cmd.as_str() {
        "get_home" => {
            serde_json::to_value(core.get_home().await.map_err(|e| err_resp(e.to_string()))?)
                .map_err(|e| err_resp(e.to_string()))?
        }
        "search_anime" => {
            let args: SearchArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            serde_json::to_value(
                core.search_anime(&args.query, args.page)
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "get_anime_detail" => {
            let args: DetailArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            serde_json::to_value(
                core.get_anime_detail(&args.anime_id)
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "get_stream_url" => {
            let args: StreamArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            serde_json::to_value(
                core.get_stream_url(&args.ep_id, args.server_id.as_deref())
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "save_watch_progress" => {
            let args: ProgressArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            core.save_watch_progress(args.progress)
                .await
                .map_err(|e| err_resp(e.to_string()))?;
            Value::Null
        }
        "get_watch_history" => {
            let args: HistoryArgs =
                serde_json::from_value(payload).unwrap_or(HistoryArgs { limit: 30 });
            serde_json::to_value(
                core.get_watch_history(args.limit)
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "toggle_bookmark" => {
            let args: BookmarkArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            serde_json::to_value(
                core.toggle_bookmark(args.item)
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "get_bookmarks" => serde_json::to_value(
            core.get_bookmarks()
                .await
                .map_err(|e| err_resp(e.to_string()))?,
        )
        .map_err(|e| err_resp(e.to_string()))?,
        "get_settings" => serde_json::to_value(
            core.get_settings()
                .await
                .map_err(|e| err_resp(e.to_string()))?,
        )
        .map_err(|e| err_resp(e.to_string()))?,
        "update_settings" => {
            let args: SettingsArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            core.update_settings(args.settings)
                .await
                .map_err(|e| err_resp(e.to_string()))?;
            Value::Null
        }
        "test_domain_connection" => {
            let args: TestDomainArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            serde_json::to_value(
                core.test_domain_connection(&args.url)
                    .await
                    .map_err(|e| err_resp(e.to_string()))?,
            )
            .map_err(|e| err_resp(e.to_string()))?
        }
        "ensure_proxy_alive" => serde_json::to_value(
            core.ensure_proxy_alive()
                .await
                .map_err(|e| err_resp(e.to_string()))?,
        )
        .map_err(|e| err_resp(e.to_string()))?,
        "open_external_player" => {
            let args: ExternalPlayerArgs =
                serde_json::from_value(payload).map_err(|e| err_resp(e.to_string()))?;
            core.launch_external_player(&args.proxy_url, &args.title, args.position_sec)
                .await
                .map_err(|e| err_resp(e.to_string()))?;
            Value::Null
        }
        other => return Err(err_resp(format!("Command không tồn tại: {other}"))),
    };

    Ok(Json(result))
}
