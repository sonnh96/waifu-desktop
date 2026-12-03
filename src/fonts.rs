//! Font hệ thống: một font có đủ dấu tiếng Việt (font mặc định của egui thiếu một số ký tự) và một font tiếng Nhật
//! làm dự phòng cho chữ kana/kanji. Đọc từ máy thay vì nhúng vào binary để giữ file chạy nhỏ.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

const CANDIDATES: &[&str] = &[
    // macOS
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    // Linux
    "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    // Windows
    "C:\\Windows\\Fonts\\segoeui.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];

/// Font tiếng Nhật (mặt chữ đầu tiên trong file .ttc).
const JAPANESE: &[&str] = &[
    // macOS
    "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    // Linux
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    // Windows
    "C:\\Windows\\Fonts\\YuGothR.ttc",
    "C:\\Windows\\Fonts\\meiryo.ttc",
    "C:\\Windows\\Fonts\\msgothic.ttc",
];

fn read_first(paths: &[&'static str]) -> Option<(&'static str, Vec<u8>)> {
    paths
        .iter()
        .find_map(|p| std::fs::read(p).ok().map(|b| (*p, b)))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut changed = false;
    if let Some((path, bytes)) = read_first(CANDIDATES) {
        fonts
            .font_data
            .insert("ui".into(), Arc::new(FontData::from_owned(bytes)));
        // Đặt lên đầu; các font mặc định (có emoji) vẫn làm dự phòng
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("ui".into());
        log::info!("font giao diện: {path}");
        changed = true;
    } else {
        log::warn!("không tìm thấy font hệ thống có dấu tiếng Việt, dùng font mặc định");
    }
    if let Some((path, bytes)) = read_first(JAPANESE) {
        // dự phòng cuối: chỉ dùng cho ký tự mà các font trên không có (kana, kanji)
        fonts
            .font_data
            .insert("ja".into(), Arc::new(FontData::from_owned(bytes)));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push("ja".into());
        }
        log::info!("font tiếng Nhật: {path}");
        changed = true;
    } else {
        log::warn!("không tìm thấy font tiếng Nhật, chữ kana/kanji sẽ hiện thành ô vuông");
    }
    if changed {
        ctx.set_fonts(fonts);
    }
}
