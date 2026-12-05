//! Waifu Desktop — bạn đồng hành anime AI chạy thẳng trên desktop.
//! Rust thuần: eframe/egui vẽ bằng wgpu (Metal trên macOS), không WebView.
//!
//! Chạy:
//!   cargo run --release
//!   cargo run --release -- --config đường/dẫn/config.toml
//!   cargo run --release -- --preview out.png [cảm_xúc] [talk|blink|-] [tỉ_lệ]   (xuất ảnh nhân vật để kiểm tra)
//!   cargo run --release -- --preview out.png [clip] [khung] [tỉ_lệ]              (nhân vật video)

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod avatar;
mod character;
mod config;
mod fonts;
mod i18n;
mod llm;
mod platform;
mod video;

use config::AppConfig;
use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg_path = config::default_config_path();
    let mut preview: Option<Vec<String>> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--config" if i + 1 < args.len() => {
                cfg_path = PathBuf::from(&args[i + 1]);
                i += 1;
            }
            "--preview" => {
                preview = Some(args[i + 1..].to_vec());
                break;
            }
            "-h" | "--help" => {
                println!(
                    "waifu-desktop [--config PATH] [--preview OUT.png [emotion] [talk|blink|-] [scale]]\nconfig mặc định: {}",
                    cfg_path.display()
                );
                return Ok(());
            }
            _ => {}
        }
        i += 1;
    }

    let (mut cfg, cfg_note) = AppConfig::load_or_create(&cfg_path);
    let (source, char_note) = character::load(&cfg.character, cfg.language);
    // Nhân vật trong config không còn (đã xoá thư mục): chuyển hẳn config về Uma để chỉ báo một lần.
    if !character::available()
        .iter()
        .any(|(f, _)| *f == cfg.character)
    {
        cfg.character = "uma".into();
        if let Err(e) = config::save_top_level(&cfg_path, "character", "\"uma\"") {
            log::warn!("không ghi được config.toml: {e}");
        }
    }
    log::info!(
        "config: {} · nhân vật: {} {}",
        cfg_path.display(),
        source.def.name,
        source.origin
    );
    let notes: Vec<String> = cfg_note.into_iter().chain(char_note).collect();
    for n in &notes {
        log::warn!("{n}");
    }

    if let Some(p) = preview {
        preview::run(&source, &p);
        return Ok(());
    }

    let canvas = egui::vec2(source.def.canvas[0], source.def.canvas[1]);
    let size = app::window_size(canvas, cfg.scale);

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(source.def.name.clone())
        .with_app_id(config::APP_ID)
        .with_inner_size(size)
        .with_min_inner_size(size)
        .with_max_inner_size(size)
        .with_resizable(false)
        .with_transparent(true)
        .with_decorations(false)
        .with_has_shadow(false)
        .with_taskbar(!cfg.hide_dock_icon);
    if cfg.always_on_top {
        viewport = viewport.with_always_on_top();
    }

    // Ưu tiên GPU tiết kiệm điện (máy có 2 GPU sẽ dùng GPU tích hợp)
    let mut wgpu_options = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut wgpu_options.wgpu_setup {
        setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
        // Windows: swapchain DX12 tạo thẳng từ HWND (mặc định) và Vulkan chỉ có nền đặc, cửa sổ sẽ có nền đen.
        // DXGI qua DirectComposition (DxgiFromVisual) mới cho nền trong suốt.
        #[cfg(target_os = "windows")]
        {
            setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
            setup
                .instance_descriptor
                .backend_options
                .dx12
                .presentation_system = eframe::wgpu::Dx12SwapchainKind::DxgiFromVisual;
        }
    }

    let options = eframe::NativeOptions {
        viewport,
        persist_window: true,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        config::APP_ID,
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::CompanionApp::new(
                cc, cfg, cfg_path, source, notes,
            )))
        }),
    )
}

/// Xuất ảnh nhân vật ra PNG (không mở cửa sổ) — để kiểm tra lớp ảnh khi tự vẽ nhân vật.
mod preview {
    use crate::avatar::Emotion;
    use crate::character::{self, CharacterSource};
    use resvg::tiny_skia::{Pixmap, PixmapPaint, Transform};

    pub fn run(src: &CharacterSource, args: &[String]) {
        if src.video.is_some() {
            return run_video(src, args);
        }
        let out = args
            .first()
            .cloned()
            .unwrap_or_else(|| "preview.png".into());
        let emotion = args
            .get(1)
            .and_then(|s| Emotion::parse(s))
            .unwrap_or(Emotion::Neutral);
        let mode = args.get(2).map(String::as_str).unwrap_or("");
        let scale: f32 = args
            .get(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1.0f32)
            .clamp(0.1, 8.0);
        let def = &src.def;
        let mut canvas = Pixmap::new(
            (def.canvas[0] * scale).ceil() as u32,
            (def.canvas[1] * scale).ceil() as u32,
        )
        .unwrap();

        let pick = |prefix: &str, fallback: &str| -> String {
            let n = format!("{prefix}_{}", emotion.key());
            if src.layers.contains_key(&n) {
                n
            } else {
                fallback.to_owned()
            }
        };
        let mut order: Vec<String> = Vec::new();
        order.extend(def.back_layers.iter().cloned());
        order.extend(def.body_layers.iter().cloned());
        order.extend(def.head_layers.iter().cloned());
        if matches!(emotion, Emotion::Happy | Emotion::Shy) {
            order.push("blush".into());
        }
        order.push(if mode == "blink" {
            "eyes_closed".into()
        } else {
            pick("eyes", "eyes_open")
        });
        order.push(pick("brows", "brows_neutral"));
        order.push(if mode == "talk" {
            "mouth_talk".into()
        } else {
            pick("mouth", "mouth_neutral")
        });

        for name in &order {
            let Some(layer) = src.layers.get(name) else {
                eprintln!("thiếu lớp: {name}");
                continue;
            };
            if let Some(pm) = character::render_full(layer, def.canvas, scale) {
                canvas.draw_pixmap(
                    0,
                    0,
                    pm.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
        canvas.save_png(&out).expect("ghi PNG");
        println!(
            "đã xuất {out} ({}, lớp: {})",
            emotion.key(),
            order.join(", ")
        );
    }

    /// Nhân vật video: xuất một khung của một clip (mặc định khung đầu của clip đứng yên).
    fn run_video(src: &CharacterSource, args: &[String]) {
        let lib = src.video.as_ref().unwrap();
        let out = args
            .first()
            .cloned()
            .unwrap_or_else(|| "preview.png".into());
        let idle = src
            .def
            .video
            .as_ref()
            .map(|v| v.idle.clone())
            .unwrap_or_default();
        let id = args.get(1).filter(|s| *s != "-").cloned().unwrap_or(idle);
        let Some(clip) = lib.find(&id) else {
            let ids: Vec<&str> = lib.clips.iter().map(|c| c.id.as_str()).collect();
            eprintln!("không có clip \"{id}\"; các clip: {}", ids.join(", "));
            return;
        };
        let frame: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
        let frame = frame.min(lib.clips[clip].frames - 1);
        let scale: f32 = args
            .get(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1.0f32)
            .clamp(0.1, 8.0);
        let (size, rgba) = match lib.decode(clip, frame) {
            Ok(v) => v,
            Err(err) => return eprintln!("{err}"),
        };
        let size_px = resvg::tiny_skia::IntSize::from_wh(size[0] as u32, size[1] as u32).unwrap();
        let img = Pixmap::from_vec(rgba, size_px).expect("khung");
        let mut canvas = Pixmap::new(
            (size[0] as f32 * scale).ceil() as u32,
            (size[1] as f32 * scale).ceil() as u32,
        )
        .unwrap();
        let paint = PixmapPaint {
            quality: resvg::tiny_skia::FilterQuality::Bicubic,
            ..Default::default()
        };
        canvas.draw_pixmap(
            0,
            0,
            img.as_ref(),
            &paint,
            Transform::from_scale(scale, scale),
            None,
        );
        canvas.save_png(&out).expect("ghi PNG");
        println!(
            "đã xuất {out} (clip {id}, khung {frame}/{})",
            lib.clips[clip].frames
        );
    }
}
