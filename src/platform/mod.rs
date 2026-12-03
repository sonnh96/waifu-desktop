//! Phần phụ thuộc hệ điều hành: vị trí con trỏ khi cửa sổ đang cho click xuyên qua,
//! ẩn Dock, hiện trên mọi Space…

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::Platform;

#[cfg(not(target_os = "macos"))]
mod fallback;
#[cfg(not(target_os = "macos"))]
pub use fallback::Platform;

use eframe::egui::Rect;

/// Phần cửa sổ phải còn nằm trong màn hình khi kéo hoặc đổi cỡ (toạ độ trong cửa sổ, gốc trên-trái).
/// Vùng trống phía trên đầu (chỗ bong bóng thoại) được phép ra ngoài màn hình, để kéo nhân vật lên sát mép trên.
#[derive(Clone, Copy, Debug)]
pub struct Keep {
    /// khung nhân vật
    pub avatar: Rect,
    /// đỉnh đầu: không được cao hơn mép trên vùng làm việc (dưới thanh menu)
    pub head_y: f32,
}

impl Keep {
    /// Phần thân tối thiểu còn thấy được khi kéo nhân vật ra mép dưới / mép bên.
    pub const MIN_VISIBLE: f32 = 80.0;
}
