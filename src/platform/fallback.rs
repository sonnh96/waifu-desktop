//! Bản cho Windows và Linux.
//!
//! Windows: click xuyên qua vùng trong suốt như trên macOS. Khi cửa sổ đang cho click xuyên qua, nó không nhận sự kiện
//! chuột nữa, nên vị trí chuột lấy từ `GetCursorPos` (toạ độ màn hình) trừ vị trí cửa sổ.
//! Linux: chưa có click-through (Wayland không cho ứng dụng biết vị trí chuột ngoài cửa sổ); vùng trong suốt của cửa
//! sổ vẫn chặn chuột. Kéo thả và đổi cỡ dùng lệnh viewport của egui.

use crate::config::AppConfig;
use eframe::egui::{self, Pos2};

pub struct Platform;

impl Platform {
    pub fn new(_cc: &eframe::CreationContext<'_>, _cfg: &AppConfig) -> Self {
        Self
    }

    /// Có hỗ trợ bật/tắt click-through theo vị trí con trỏ không.
    pub fn supports_passthrough(&self) -> bool {
        cfg!(target_os = "windows")
    }

    /// Vị trí con trỏ trong cửa sổ (điểm, gốc trên-trái), kể cả khi cửa sổ không nhận sự kiện chuột.
    #[cfg(target_os = "windows")]
    pub fn cursor_in_window(&self, ctx: &egui::Context) -> Option<Pos2> {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: GetCursorPos chỉ ghi vào `p`.
        if unsafe { GetCursorPos(&mut p) } == 0 {
            return None;
        }
        // winit bật DPI theo từng màn hình: GetCursorPos trả điểm ảnh vật lý, egui tính theo điểm (vật lý / ppp)
        let (inner, ppp) = ctx.input(|i| {
            (
                i.viewport().inner_rect,
                i.viewport().native_pixels_per_point,
            )
        });
        let ppp = ppp.unwrap_or(1.0).max(0.1);
        let inner = inner?;
        Some(egui::pos2(p.x as f32 / ppp, p.y as f32 / ppp) - inner.min.to_vec2())
    }

    #[cfg(not(target_os = "windows"))]
    pub fn cursor_in_window(&self, _ctx: &egui::Context) -> Option<Pos2> {
        None
    }

    pub fn open_folder(path: &std::path::Path) {
        #[cfg(target_os = "windows")]
        let cmd = "explorer";
        #[cfg(not(target_os = "windows"))]
        let cmd = "xdg-open";
        let _ = std::process::Command::new(cmd).arg(path).spawn();
    }
}

/// Không tự kéo / đổi cỡ được: dùng lệnh viewport của egui.
impl Platform {
    pub fn begin_drag(&mut self) -> bool {
        false
    }

    pub fn dragging(&self) -> bool {
        false
    }

    pub fn drag(&self, _keep: super::Keep) {}

    pub fn end_drag(&mut self) {}

    pub fn resize(&self, _size: egui::Vec2, _keep: super::Keep) -> bool {
        false
    }

    pub fn keep_on_screen(&self, _keep: super::Keep) {}

    pub fn visible_rect(&self) -> Option<egui::Rect> {
        None
    }
}
