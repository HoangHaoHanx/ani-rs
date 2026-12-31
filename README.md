# ani-rs 🎬🦀

Hệ sinh thái xem anime mã nguồn mở đa nền tảng sử dụng **duy nhất một lõi Rust (`ani-core`)** cho cả 3 môi trường:

1. **Terminal UI (`crates/ani-tui`)** — Chạy trực tiếp trên PC (Linux/macOS/Windows) và **Termux (Android)** với giao diện 3 cột Ratatui.
2. **Android App (`apps/ani-app`)** — Đóng gói `.apk` qua **Tauri v2 + React 19 + hls.js**, tích hợp sẵn Local HLS Proxy, `network_security_config.xml` (cleartext localhost), xoay ngang Fullscreen và cử chỉ chạm đúp tua `+/-10s`.
3. **Desktop App (`apps/ani-app`)** — Build chung từ Tauri v2 cho Linux, Windows và macOS.

---

## ✨ Tính năng kỹ thuật cốt lõi

- **100% Pure Rust TLS (`rustls`) + Bundled SQLite (`rusqlite/bundled`)**: Không phụ thuộc `openssl-sys` hay `libsqlite3` hệ thống, đảm bảo biên dịch chéo mượt mà trên Android NDK & Termux.
- **DNS-over-HTTPS (`1.1.1.1` / `8.8.8.8`)**: Tự vượt chặn DNS nhà mạng Việt Nam không cần VPN, tự động fallback về DNS hệ thống khi cần.
- **Cơ chế tự dò & cập nhật tên miền 4 lớp (`resolver.rs`)**:
  1. **Dán link mới bất kỳ**: Khi nguồn đổi tên miền, chỉ cần lên trình duyệt tìm và copy bất kỳ link nào (trang chủ hoặc link tập phim) rồi dán vào ứng dụng (hoặc truyền `--url`), hệ thống tự động tách origin chuẩn, xác thực dấu vân tay HTML và lưu lại.
  2. **Cache SQLite (`kv_cache`)**: Ghi nhớ tên miền sống trong 12 giờ.
  3. **Tự cập nhật từ Remote `domains.json` & Upstream Feed**: Tự lấy domain mới nhất qua GitHub Raw và shortlink redirect.
  4. **Theo dõi HTTP 301/302 Redirect & HTML Fingerprint**: Chống nhận nhầm trang chặn `HTTP 200` của nhà mạng.
- **Local HLS Proxy (`proxy.rs` - Axum `127.0.0.1:0`)**:
  - Bật đầy đủ CORS cho WebView Android (`hls.js`).
  - Rewrite đệ quy cả **Master Playlist**, **Media Playlist**, và khóa mã hóa AES-128 `#EXT-X-KEY`.
  - **Zero-Copy Streaming (`bytes_stream`)** giữ mức tiêu thụ RAM cực thấp + chuyển tiếp header `Range`.
  - Tự động phát hiện và cắt bỏ **header ảnh giả (Fake PNG `IEND` / GIF)** trước sync byte `0x47` của luồng MPEG-TS.

---

## 🚀 Cách chạy nhanh

### 1. Bản Terminal (PC & Termux)
```bash
# Chạy giao diện TUI trên Terminal / Termux (giới hạn 2 luồng build cho điện thoại)
cargo run -j 2 -p ani-tui

# Hoặc truyền/lưu trực tiếp link tên miền mới tìm được:
cargo run -j 2 -p ani-tui -- --url "https://animevietsub.zone" --save-url
```
**Phím tắt trong TUI**:
- `/` : Tìm kiếm anime
- `u` : Dán nhanh link tên miền AnimeVietSub mới
- `j` / `k` hoặc `↑` / `↓` : Di chuyển
- `Tab` : Chuyển giữa cột Danh sách và cột Tập phim
- `Enter` : Mở chi tiết phim / Phát tập đang chọn (tự mở `mpv` trên PC hoặc `mpv-android` / `VLC` qua Intent trên Termux)
- `s` : Đổi Server phát
- `b` / `Shift+B` : Lưu Bookmark / Mở Tủ phim
- `h` : Xem Lịch sử
- `g` : Tải lại Trang chủ
- `q` : Thoát

### 2. Chạy thử Giao diện Web/App ngay trên Điện thoại (Termux) hoặc PC
```bash
# Terminal 1: Bật Local Rust Core Bridge (cổng 8787) + HLS Proxy
cargo run -j 2 -p ani-tui -- --serve-web 8787

# Terminal 2: Chạy giao diện React (apps/ani-app)
cd apps/ani-app
pnpm install
pnpm dev
```

### 3. Build Android APK & Desktop App (Tauri v2 / GitHub Actions)
- Đẩy repo lên GitHub và bấm **Run workflow** tại tab **Actions → Release (TUI, Desktop & Android APK)** (hoặc tạo tag `v0.1.0`) để GitHub Actions tự động biên dịch và ký file `.apk` cho Android (`arm64` + `armv7`) cùng bản Desktop.
