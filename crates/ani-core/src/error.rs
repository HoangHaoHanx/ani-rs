use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("Lỗi kết nối mạng: {0}")]
    Network(String),

    #[error("HTTP {status} tại {url}: {message}")]
    HttpStatus {
        status: u16,
        url: String,
        message: String,
    },

    #[error("Tên miền {url} đang bật tường lửa chống bot (Cloudflare): {detail}. Bạn có thể dán link tên miền phụ (mirror) mới hoặc nhập Cookie trình duyệt trong Cài đặt.")]
    AntiBotBlocked { url: String, detail: String },

    #[error("Không tìm thấy tên miền nguồn hoạt động: {0}. Hãy tìm link AnimeVietSub mới trên trình duyệt rồi copy & dán vào mục Cập nhật tên miền.")]
    DomainResolution(String),

    #[error("Lỗi cơ sở dữ liệu SQLite: {0}")]
    Database(String),

    #[error("Lỗi phân tích dữ liệu HTML/JSON: {0}")]
    Parse(String),

    #[error("Không lấy được luồng phát video: {0}")]
    StreamExtraction(String),

    #[error("Lỗi giải mã playlist/luồng HLS: {0}")]
    Decryption(String),

    #[error("Lỗi Local HLS Proxy: {0}")]
    Proxy(String),

    #[error("Lỗi khởi chạy trình phát video ngoài: {0}")]
    Player(String),

    #[error("Dữ liệu đầu vào không hợp lệ: {0}")]
    InvalidInput(String),

    #[error("Lỗi I/O hệ thống: {0}")]
    Io(#[from] std::io::Error),
}

pub type CoreResult<T> = Result<T, CoreError>;
