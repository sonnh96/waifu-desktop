//! macOS: lấy NSWindow từ eframe để
//!  - đọc vị trí chuột khi cửa sổ đang click-through (mouseLocationOutsideOfEventStream),
//!  - tắt bóng đổ, cho hiện trên mọi Space và trên app toàn màn hình,
//!  - (tuỳ chọn) ẩn icon ở Dock,
//!  - tự kéo và đổi cỡ cửa sổ: `performWindowDrag` (lệnh StartDrag của egui) không cho mép trên cửa sổ lên quá
//!    thanh menu, nên vùng trống cho bong bóng thoại phía trên đầu chặn nhân vật ở nửa dưới màn hình. Cửa sổ không
//!    viền thì `setFrameOrigin` không bị chặn, nên ở đây tự dời cửa sổ theo chuột và tự giới hạn bằng `Keep`.
#![allow(unused_unsafe)]

use super::Keep;
use crate::config::AppConfig;
use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub struct Platform {
    window: Option<Retained<NSWindow>>,
    /// đang kéo: (chuột, gốc cửa sổ) lúc bắt đầu, toạ độ màn hình macOS (gốc dưới-trái, trục y hướng lên)
    drag: Option<(NSPoint, NSPoint)>,
}

impl Platform {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: &AppConfig) -> Self {
        if cfg.hide_dock_icon
            && let Some(mtm) = MainThreadMarker::new()
        {
            let app = NSApplication::sharedApplication(mtm);
            unsafe { app.setActivationPolicy(NSApplicationActivationPolicy::Accessory) };
        }

        let window = cc.window_handle().ok().and_then(|h| match h.as_raw() {
            RawWindowHandle::AppKit(h) => {
                // SAFETY: winit đưa ra NSView hợp lệ, sống cùng cửa sổ.
                let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
                view.window()
            }
            _ => None,
        });

        if let Some(w) = &window {
            allow_above_menu_bar(w);
            unsafe {
                w.setHasShadow(false);
                if cfg.all_spaces {
                    w.setCollectionBehavior(
                        NSWindowCollectionBehavior::CanJoinAllSpaces
                            | NSWindowCollectionBehavior::FullScreenAuxiliary
                            | NSWindowCollectionBehavior::Stationary,
                    );
                }
            }
        } else {
            log::warn!("không lấy được NSWindow — click-through sẽ bị tắt");
        }
        Self { window, drag: None }
    }

    pub fn supports_passthrough(&self) -> bool {
        self.window.is_some()
    }

    pub fn cursor_in_window(&self, _ctx: &eframe::egui::Context) -> Option<Pos2> {
        let w = self.window.as_ref()?;
        let p = unsafe { w.mouseLocationOutsideOfEventStream() };
        let view = w.contentView()?;
        let h = view.frame().size.height;
        Some(pos2(p.x as f32, (h - p.y) as f32))
    }

    pub fn open_folder(path: &std::path::Path) {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }

    // ----- kéo + đổi cỡ ----------------------------------------------------

    /// Bắt đầu kéo cửa sổ theo chuột. `false`: không tự kéo được, dùng lệnh StartDrag của egui.
    pub fn begin_drag(&mut self) -> bool {
        let Some(w) = &self.window else { return false };
        let mouse = unsafe { NSEvent::mouseLocation() };
        self.drag = Some((mouse, w.frame().origin));
        true
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Dời cửa sổ theo chuột (gọi mỗi khung khi đang kéo). Đo bằng vị trí chuột trên màn hình nên không bị
    /// rung khi cửa sổ dời dưới con trỏ.
    pub fn drag(&self, keep: Keep) {
        let (Some(w), Some((m0, o0))) = (&self.window, self.drag) else {
            return;
        };
        let m = unsafe { NSEvent::mouseLocation() };
        let frame = w.frame();
        let mut o = NSPoint::new(o0.x + m.x - m0.x, o0.y + m.y - m0.y);
        // màn hình dưới con trỏ: kéo được sang màn hình khác
        if let Some(vis) = screen_at(m).or_else(|| self.visible_frame()) {
            o = clamp_origin(o, frame.size, keep, vis);
        }
        if o != frame.origin {
            unsafe { w.setFrameOrigin(o) };
        }
    }

    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Đổi cỡ cửa sổ ngay, giữ chỗ chân nhân vật (giữa-đáy cửa sổ) rồi kéo vào màn hình nếu lọt ra ngoài.
    /// `false`: không làm được, để egui đổi cỡ.
    pub fn resize(&self, size: Vec2, keep: Keep) -> bool {
        let Some(w) = &self.window else { return false };
        let f = w.frame();
        let sz = NSSize::new(size.x as f64, size.y as f64);
        let mut o = NSPoint::new(f.origin.x + (f.size.width - sz.width) * 0.5, f.origin.y);
        if let Some(vis) = self.visible_frame() {
            o = clamp_origin(o, sz, keep, vis);
        }
        unsafe { w.setFrame_display(NSRect::new(o, sz), true) };
        true
    }

    /// Kéo cửa sổ vào lại màn hình nếu nhân vật lọt ra ngoài (sau khi mở app, đổi màn hình…).
    pub fn keep_on_screen(&self, keep: Keep) {
        let (Some(w), Some(vis)) = (&self.window, self.visible_frame()) else {
            return;
        };
        let f = w.frame();
        let o = clamp_origin(f.origin, f.size, keep, vis);
        if o != f.origin {
            unsafe { w.setFrameOrigin(o) };
        }
    }

    /// Vùng làm việc của màn hình chứa cửa sổ (trừ thanh menu và Dock), theo toạ độ trong cửa sổ.
    pub fn visible_rect(&self) -> Option<Rect> {
        let w = self.window.as_ref()?;
        let f = w.frame();
        let vis = self.visible_frame()?;
        let top = (f.origin.y + f.size.height) - (vis.origin.y + vis.size.height);
        Some(Rect::from_min_size(
            pos2((vis.origin.x - f.origin.x) as f32, top as f32),
            vec2(vis.size.width as f32, vis.size.height as f32),
        ))
    }

    fn visible_frame(&self) -> Option<NSRect> {
        let w = self.window.as_ref()?;
        let screen = w
            .screen()
            .or_else(|| MainThreadMarker::new().and_then(NSScreen::mainScreen))?;
        Some(screen.visibleFrame())
    }
}

/// AppKit dời mọi cửa sổ (kể cả không viền) xuống dưới thanh menu mỗi lần đặt vị trí hay đổi cỡ, nên vùng
/// bong bóng trống phía trên đầu chặn nhân vật ở nửa dưới màn hình. Thêm `constrainFrameRect:toScreen:` trả lại
/// nguyên khung vào lớp cửa sổ của winit; việc giữ nhân vật trong màn hình do `clamp_origin` lo.
fn allow_above_menu_bar(w: &NSWindow) {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{Encode, sel};

    extern "C-unwind" fn keep_frame(
        _this: &AnyObject,
        _cmd: Sel,
        frame: NSRect,
        _screen: *mut AnyObject,
    ) -> NSRect {
        frame
    }

    // lớp thật là WinitWindow, có thể được bọc trong lớp con KVO (NSKVONotifying_WinitWindow)
    let mut cls: &AnyClass = w.class();
    while cls.name().to_bytes() != b"WinitWindow" {
        match cls.superclass() {
            Some(s) => cls = s,
            None => {
                log::warn!("không thấy lớp WinitWindow — cửa sổ sẽ không lên được quá thanh menu");
                return;
            }
        }
    }
    let types = format!("{}@:{}@\0", NSRect::ENCODING, NSRect::ENCODING);
    let f: extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut AnyObject) -> NSRect = keep_frame;
    // SAFETY: chữ ký hàm khớp chuỗi kiểu `types` của phương thức Objective-C (NSRect, self, _cmd, NSRect, id).
    let added = unsafe {
        let imp: Imp = std::mem::transmute(f);
        let cls = cls as *const AnyClass as *mut AnyClass;
        objc2::ffi::class_addMethod(
            cls,
            sel!(constrainFrameRect:toScreen:),
            imp,
            types.as_ptr().cast(),
        )
    };
    if !added.as_bool() {
        log::debug!("constrainFrameRect:toScreen: đã có trên WinitWindow");
    }
}

/// Vùng làm việc của màn hình có chứa điểm `p`.
fn screen_at(p: NSPoint) -> Option<NSRect> {
    let mtm = MainThreadMarker::new()?;
    NSScreen::screens(mtm).iter().find_map(|s| {
        let f = s.frame();
        let inside = p.x >= f.origin.x
            && p.x <= f.origin.x + f.size.width
            && p.y >= f.origin.y
            && p.y <= f.origin.y + f.size.height;
        inside.then(|| s.visibleFrame())
    })
}

/// Gốc cửa sổ (dưới-trái) gần `o` nhất mà đỉnh đầu không cao hơn mép trên vùng làm việc và còn thấy ít nhất
/// `Keep::MIN_VISIBLE` điểm nhân vật ở mép dưới và hai bên.
fn clamp_origin(o: NSPoint, size: NSSize, keep: Keep, vis: NSRect) -> NSPoint {
    let (h, head) = (size.height, keep.head_y as f64);
    let (a_left, a_right) = (keep.avatar.left() as f64, keep.avatar.right() as f64);
    let min_v = (Keep::MIN_VISIBLE as f64).min(keep.avatar.height() as f64);
    let min_h = (Keep::MIN_VISIBLE as f64).min(keep.avatar.width() as f64 * 0.5);
    // đỉnh đầu trên màn hình: o.y + h - head
    let max_y = vis.origin.y + vis.size.height - h + head;
    let min_y = vis.origin.y + min_v - h + head;
    let min_x = vis.origin.x + min_h - a_right;
    let max_x = vis.origin.x + vis.size.width - min_h - a_left;
    NSPoint::new(o.x.max(min_x).min(max_x), o.y.max(min_y).min(max_y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Rect;

    fn keep() -> Keep {
        // cửa sổ 400x900: 150 điểm trống cho bong bóng, nhân vật 300x750 ở giữa, đầu cách mép nhân vật 20
        Keep {
            avatar: Rect::from_min_size(pos2(50.0, 150.0), vec2(300.0, 750.0)),
            head_y: 170.0,
        }
    }

    #[test]
    fn head_reaches_top_edge_and_bubble_zone_leaves_screen() {
        let vis = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 870.0));
        let size = NSSize::new(400.0, 900.0);
        let o = clamp_origin(NSPoint::new(100.0, 5000.0), size, keep(), vis);
        // đỉnh đầu đúng mép trên, mép trên cửa sổ ra ngoài màn hình 170 điểm
        assert_eq!(o.y + size.height - 170.0, 870.0);
        assert!(o.y + size.height > 870.0);
        // kéo xuống quá: còn thấy 80 điểm từ đỉnh đầu
        let o = clamp_origin(NSPoint::new(100.0, -5000.0), size, keep(), vis);
        assert_eq!(o.y + size.height - 170.0, 80.0);
        // hai bên: còn 80 điểm nhân vật
        let o = clamp_origin(NSPoint::new(-5000.0, 0.0), size, keep(), vis);
        assert_eq!(o.x + 350.0, 80.0);
        let o = clamp_origin(NSPoint::new(5000.0, 0.0), size, keep(), vis);
        assert_eq!(o.x + 50.0, 1440.0 - 80.0);
        // ở giữa thì để nguyên
        let o = clamp_origin(NSPoint::new(300.0, 0.0), size, keep(), vis);
        assert_eq!((o.x, o.y), (300.0, 0.0));
    }
}
