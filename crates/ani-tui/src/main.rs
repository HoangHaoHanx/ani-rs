mod app;
mod events;
mod ui;
mod web_bridge;

use crate::app::{App, AsyncEvent};
use ani_core::AniCore;
use anyhow::Context;
use clap::Parser;
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use directories::ProjectDirs;
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Parser, Debug)]
#[command(
    name = "ani-tui",
    version,
    about = "Trình xem Anime đa nền tảng trên Terminal (PC & Termux) dùng lõi ani-core"
)]
struct CliArgs {
    /// Ghi đè link/tên miền nguồn (có thể dán bất kỳ link mới nào của AnimeVietSub)
    #[arg(short, long)]
    url: Option<String>,

    /// Lưu cố định link `--url` vào cơ sở dữ liệu cấu hình
    #[arg(long, default_value_t = false)]
    save_url: bool,

    /// Thư mục lưu dữ liệu SQLite & cấu hình tùy chỉnh
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Chạy ở chế độ Local HTTP Bridge (vd: --serve-web 8787) cho giao diện Web/React
    #[arg(long)]
    serve_web: Option<u16>,
}

fn resolve_data_dir(custom: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = custom {
        return dir;
    }
    if let Some(proj) = ProjectDirs::from("io", "hoanghaohanx", "ani-rs") {
        return proj.data_dir().to_path_buf();
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("ani-rs");
    }
    PathBuf::from(".ani-rs-data")
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = CliArgs::parse();

    // Chỉ bật log ra stderr khi chạy --serve-web (tránh làm vỡ khung hình TUI)
    if args.serve_web.is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
            )
            .init();
    }

    let data_dir = resolve_data_dir(args.data_dir);
    let core = AniCore::new(data_dir)
        .await
        .context("Không thể khởi tạo ani-core")?;

    if let Some(ref custom_url) = args.url {
        if args.save_url {
            let status = core
                .apply_pasted_domain(custom_url)
                .await
                .context("Không thể lưu link tên miền mới")?;
            if args.serve_web.is_some() {
                println!(
                    "Đã cập nhật tên miền: {} ({})",
                    status.normalized_origin, status.message
                );
            }
        } else {
            core.set_cli_domain_override(Some(custom_url.clone()))
                .await
                .context("Link --url không hợp lệ")?;
        }
    }

    if let Some(web_port) = args.serve_web {
        let proxy_port = core.ensure_proxy_alive().await?;
        println!("🎬 Local HLS Proxy đang lắng nghe tại http://127.0.0.1:{proxy_port}");
        return web_bridge::run_web_bridge(core, web_port).await;
    }

    run_tui(core).await
}

async fn run_tui(core: AniCore) -> anyhow::Result<()> {
    let proxy_port = core.ensure_proxy_alive().await?;
    let is_termux = ani_core::player::is_termux_env();
    let initial_domain = core.best_known_domain_hint().await;

    enable_raw_mode().context("Không thể bật chế độ raw mode trên terminal")?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).context("Không thể mở màn hình TUI")?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(proxy_port, is_termux, initial_domain);
    let (tx, mut rx) = mpsc::unbounded_channel::<AsyncEvent>();

    // Tự động tải Trang chủ & Lịch sử khi vừa mở app
    {
        let c = core.clone();
        let t = tx.clone();
        tokio::spawn(async move {
            let home_res = c.get_home().await.map_err(|e| e.to_string());
            let _ = t.send(AsyncEvent::HomeLoaded(home_res));
            if let Ok(hist) = c.get_watch_history(50).await {
                // Cập nhật ngầm cache resume_sec mà không cướp focus khỏi Home
                let _ = hist;
            }
        });
    }

    let loop_res = tui_event_loop(&mut terminal, &mut app, &core, &tx, &mut rx).await;

    // Luôn trả lại terminal sạch sẽ kể cả khi có lỗi
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    loop_res
}

async fn tui_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
    core: &AniCore,
    tx: &mpsc::UnboundedSender<AsyncEvent>,
    rx: &mut mpsc::UnboundedReceiver<AsyncEvent>,
) -> anyhow::Result<()> {
    while !app.should_quit {
        terminal.draw(|frame| ui::draw_ui(frame, app))?;

        while let Ok(ev) = rx.try_recv() {
            events::handle_async_event(app, ev, core);
        }

        if let Some(key) = events::poll_key_event(Duration::from_millis(50))? {
            events::handle_key_event(app, key, core, tx);
        }
    }
    Ok(())
}
