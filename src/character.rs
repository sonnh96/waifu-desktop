//! Nạp nhân vật: định nghĩa (character.toml) + các lớp ảnh SVG/PNG.
//!
//! Mỗi lớp được raster hoá MỘT lần ở đúng độ phân giải hiển thị (tính cả Retina),
//! rồi cắt sát vùng có hình để tiết kiệm bộ nhớ GPU. Khi chạy chỉ còn việc vẽ texture.

use crate::config;
use crate::i18n::{Lang, fill};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct CharacterDef {
    pub name: String,
    /// Kích thước canvas gốc mà mọi lớp dùng chung
    pub canvas: [f32; 2],
    /// Điểm cổ: đầu xoay quanh điểm này
    pub head_pivot: [f32; 2],
    /// Lớp đi theo đầu nhưng vẽ SAU thân (tóc sau…)
    pub back_layers: Vec<String>,
    /// Lớp thân
    pub body_layers: Vec<String>,
    /// Lớp đầu (vẽ trên thân). Mắt/mày/miệng/má hồng tự thêm sau các lớp này.
    pub head_layers: Vec<String>,
    /// Nhân với góc xoay đầu (1 = như Miu; 0 = đầu không xoay, dùng cho nhân vật một bức tranh liền)
    pub head_rot_scale: f32,
    /// Vùng "đầu" khi không có lớp đầu riêng: x, y, rộng, cao theo đơn vị canvas.
    /// Chỗ nào của thân nằm trong hình chữ nhật này thì tính là đầu (chọc đầu, neo bong bóng).
    pub head_region: Option<[f32; 4]>,
    /// Vùng ngực (x, y, rộng, cao): chọc vào thì nảy tưng tưng
    pub chest_region: Option<[f32; 4]>,
    /// Có mục [video] = nhân vật video (clip động tác trong clips/, xem src/video.rs)
    pub video: Option<crate::video::VideoDef>,
    pub persona: Persona,
}

impl Default for CharacterDef {
    fn default() -> Self {
        Self {
            name: "Companion".into(),
            canvas: [512.0, 768.0],
            head_pivot: [256.0, 384.0],
            back_layers: vec!["hair_back".into()],
            body_layers: vec!["body".into()],
            head_layers: vec!["head".into()],
            head_rot_scale: 1.0,
            head_region: None,
            chest_region: None,
            video: None,
            persona: Persona::default(),
        }
    }
}

/// Tính cách và câu thoại có sẵn. Các câu ở mục `[persona]` viết bằng `language` (mặc định tiếng Việt);
/// bảng `[persona.en]`, `[persona.ja]`, `[persona.vi]` (tuỳ chọn) thay từng câu cho ngôn ngữ đó.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Persona {
    #[serde(flatten)]
    pub lines: PersonaLines,
    /// ngôn ngữ của các câu ở mục [persona]
    pub language: Lang,
    pub vi: Option<PersonaLines>,
    pub en: Option<PersonaLines>,
    pub ja: Option<PersonaLines>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct PersonaLines {
    pub system_prompt: String,
    pub greeting: String,
    pub poke_head: Vec<String>,
    pub poke_body: Vec<String>,
    pub poke_chest: Vec<String>,
    pub poke_spam: Vec<String>,
}

impl Persona {
    /// Câu thoại cho ngôn ngữ `lang`: bảng riêng của ngôn ngữ đó, rồi tới mục [persona] nếu cùng ngôn ngữ, rồi câu
    /// chung của app. System prompt luôn có (mô tả tính cách dùng được cho mọi ngôn ngữ; `Texts::reply_rule`
    /// quyết định ngôn ngữ trả lời).
    pub fn for_lang(&self, lang: Lang, name: &str) -> PersonaLines {
        let t = lang.t();
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut out = if lang == self.language {
            self.lines.clone()
        } else {
            PersonaLines {
                system_prompt: self.lines.system_prompt.clone(),
                greeting: if self.lines.greeting.is_empty() {
                    String::new()
                } else {
                    fill(t.greeting, &[name])
                },
                poke_head: own(t.poke_head),
                poke_body: own(t.poke_body),
                poke_chest: if self.lines.poke_chest.is_empty() {
                    Vec::new()
                } else {
                    own(t.poke_chest)
                },
                poke_spam: own(t.poke_spam),
            }
        };
        let table = match lang {
            Lang::Vi => &self.vi,
            Lang::En => &self.en,
            Lang::Ja => &self.ja,
        };
        if let Some(tr) = table {
            let pick = |dst: &mut String, src: &String| {
                if !src.trim().is_empty() {
                    *dst = src.clone();
                }
            };
            pick(&mut out.system_prompt, &tr.system_prompt);
            pick(&mut out.greeting, &tr.greeting);
            for (dst, src) in [
                (&mut out.poke_head, &tr.poke_head),
                (&mut out.poke_body, &tr.poke_body),
                (&mut out.poke_chest, &tr.poke_chest),
                (&mut out.poke_spam, &tr.poke_spam),
            ] {
                if !src.is_empty() {
                    *dst = src.clone();
                }
            }
        }
        out
    }
}

pub enum LayerSource {
    Svg(Vec<u8>),
    Png(Vec<u8>),
}

pub struct CharacterSource {
    pub def: CharacterDef,
    pub layers: HashMap<String, LayerSource>,
    /// Nạp từ đâu (để báo cho người dùng)
    pub origin: String,
    /// Nhân vật video: các clip đã nạp danh sách (khung hình đọc dần từ đĩa khi phát)
    pub video: Option<crate::video::VideoLib>,
}

/// Một lớp đã raster hoá + cắt sát.
pub struct RasterLayer {
    pub size: [usize; 2],
    /// RGBA đã premultiply (đúng định dạng egui cần)
    pub rgba: Vec<u8>,
    /// Vị trí vùng cắt, tính theo đơn vị canvas: x, y, w, h
    pub canvas_rect: [f32; 4],
}

// ---------------------------------------------------------------------------
// Nhân vật mặc định nhúng sẵn trong binary (chạy được ngay, không cần thư mục assets)

macro_rules! embed_character {
    ($dir:literal; $($file:literal),* $(,)?) => {
        &[$(($file, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/characters/", $dir, "/", $file)) as &[u8])),*]
    };
}

/// Nhân vật mặc định: Uma. Miu (SVG) vẫn nằm trong assets/characters/miu, chọn bằng `character = "miu"`.
const EMBEDDED: &[(&str, &[u8])] = embed_character!("uma";
    "character.toml",
    "body.png",
    "eyes_open.png",
    "eyes_closed.png",
    "eyes_happy.png",
    "eyes_sad.png",
    "eyes_angry.png",
    "eyes_surprised.png",
    "eyes_shy.png",
    "mouth_neutral.png",
    "mouth_happy.png",
    "mouth_talk.png",
    "mouth_surprised.png",
    "mouth_sad.png",
    "mouth_angry.png",
    "mouth_shy.png",
);

/// Các thư mục chứa nhân vật, ưu tiên từ trên xuống.
fn search_roots() -> Vec<PathBuf> {
    let mut roots = vec![config::config_dir().join("characters")];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("assets/characters"));
        // Bên trong gói .app trên macOS: Contents/MacOS/../Resources
        roots.push(dir.join("../Resources/characters"));
    }
    roots.push(PathBuf::from("assets/characters"));
    roots.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/characters"));
    roots
}

fn search_dirs(name: &str) -> Vec<PathBuf> {
    search_roots().into_iter().map(|r| r.join(name)).collect()
}

/// Mọi nhân vật tìm thấy: (tên thư mục, tên hiển thị). Luôn có "uma" (nhúng sẵn).
pub fn available() -> Vec<(String, String)> {
    #[derive(Deserialize, Default)]
    #[serde(default)]
    struct NameOnly {
        name: String,
    }
    let mut found: Vec<(String, String)> = vec![("uma".into(), "Uma".into())];
    for root in search_roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let toml_path = entry.path().join("character.toml");
            let Some(folder) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !toml_path.is_file() || found.iter().any(|(f, _)| *f == folder) {
                continue;
            }
            let name = std::fs::read_to_string(&toml_path)
                .ok()
                .and_then(|t| toml::from_str::<NameOnly>(&t).ok())
                .map(|n| n.name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| folder.clone());
            found.push((folder, name));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

/// Tìm và nạp nhân vật. Không thấy thì dùng Uma nhúng sẵn (kèm cảnh báo).
pub fn load(name: &str, lang: Lang) -> (CharacterSource, Option<String>) {
    let t = lang.t();
    for dir in search_dirs(name) {
        if dir.join("character.toml").is_file() {
            match load_dir(&dir) {
                Ok(src) => return (src, None),
                Err(err) => {
                    return (
                        load_embedded(),
                        Some(fill(
                            t.char_load_failed,
                            &[&dir.display().to_string(), &err],
                        )),
                    );
                }
            }
        }
    }
    let warn = (name != "uma").then(|| fill(t.char_not_found, &[name]));
    (load_embedded(), warn)
}

pub fn load_embedded() -> CharacterSource {
    let mut layers = HashMap::new();
    let mut def = CharacterDef::default();
    for (file, bytes) in EMBEDDED {
        if *file == "character.toml" {
            let text = std::str::from_utf8(bytes).unwrap_or_default();
            def = toml::from_str(text).unwrap_or_default();
        } else if let Some(stem) = file.strip_suffix(".svg") {
            layers.insert(stem.to_owned(), LayerSource::Svg(bytes.to_vec()));
        } else if let Some(stem) = file.strip_suffix(".png") {
            layers.insert(stem.to_owned(), LayerSource::Png(bytes.to_vec()));
        }
    }
    CharacterSource {
        def,
        layers,
        origin: "(nhúng sẵn)".into(),
        video: None,
    }
}

fn load_dir(dir: &Path) -> Result<CharacterSource, String> {
    let text = std::fs::read_to_string(dir.join("character.toml")).map_err(|e| e.to_string())?;
    let mut def: CharacterDef = toml::from_str(&text).map_err(|e| e.to_string())?;
    if def.video.is_some() {
        let manifest = crate::video::Manifest::load(dir)?;
        let lib = crate::video::VideoLib::new(dir.to_path_buf(), manifest);
        def.canvas = lib.canvas;
        return Ok(CharacterSource {
            def,
            layers: HashMap::new(),
            origin: dir.display().to_string(),
            video: Some(lib),
        });
    }
    let mut layers = HashMap::new();
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let (Some(stem), Some(ext)) = (
            path.file_stem().and_then(|s| s.to_str()),
            path.extension().and_then(|s| s.to_str()),
        ) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        match ext.to_ascii_lowercase().as_str() {
            "svg" => {
                layers.insert(stem.to_owned(), LayerSource::Svg(bytes));
            }
            "png" => {
                layers.insert(stem.to_owned(), LayerSource::Png(bytes));
            }
            _ => {}
        }
    }
    if layers.is_empty() {
        return Err("thư mục không có lớp ảnh .svg/.png nào".into());
    }
    Ok(CharacterSource {
        def,
        layers,
        origin: dir.display().to_string(),
        video: None,
    })
}

// ---------------------------------------------------------------------------
// Raster hoá

/// Vẽ một lớp ra pixmap kích thước canvas × scale (chưa cắt).
pub fn render_full(
    src: &LayerSource,
    canvas: [f32; 2],
    scale: f32,
) -> Option<resvg::tiny_skia::Pixmap> {
    use resvg::tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};
    let w = (canvas[0] * scale).ceil().max(1.0) as u32;
    let h = (canvas[1] * scale).ceil().max(1.0) as u32;
    let mut pixmap = Pixmap::new(w, h)?;
    match src {
        LayerSource::Svg(data) => {
            let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default()).ok()?;
            let size = tree.size();
            let sx = canvas[0] * scale / size.width();
            let sy = canvas[1] * scale / size.height();
            resvg::render(&tree, Transform::from_scale(sx, sy), &mut pixmap.as_mut());
        }
        LayerSource::Png(data) => {
            let img = Pixmap::decode_png(data).ok()?;
            let sx = canvas[0] * scale / img.width() as f32;
            let sy = canvas[1] * scale / img.height() as f32;
            let paint = PixmapPaint {
                quality: FilterQuality::Bicubic,
                ..Default::default()
            };
            pixmap.draw_pixmap(
                0,
                0,
                img.as_ref(),
                &paint,
                Transform::from_scale(sx, sy),
                None,
            );
        }
    }
    Some(pixmap)
}

/// Raster hoá + cắt sát vùng có điểm ảnh (giảm mạnh bộ nhớ texture cho mắt/miệng…).
pub fn rasterize(src: &LayerSource, canvas: [f32; 2], scale: f32) -> Option<RasterLayer> {
    let pixmap = render_full(src, canvas, scale)?;
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let data = pixmap.data();

    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        let row = &data[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            if row[x * 4 + 3] != 0 {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    if x0 > x1 || y0 > y1 {
        return None; // lớp trống
    }
    // Chừa 1px viền trong suốt để lọc tuyến tính không bị răng cưa ở mép
    let x0 = x0.saturating_sub(1);
    let y0 = y0.saturating_sub(1);
    let x1 = (x1 + 1).min(w - 1);
    let y1 = (y1 + 1).min(h - 1);
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);

    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for y in y0..=y1 {
        let start = (y * w + x0) * 4;
        rgba.extend_from_slice(&data[start..start + cw * 4]);
    }
    Some(RasterLayer {
        size: [cw, ch],
        rgba,
        canvas_rect: [
            x0 as f32 / scale,
            y0 as f32 / scale,
            cw as f32 / scale,
            ch as f32 / scale,
        ],
    })
}

// ---------------------------------------------------------------------------
// Vùng bấm (hit mask) — để click xuyên qua phần trong suốt

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Body,
    Head,
    Chest,
}

pub struct HitMask {
    w: usize,
    h: usize,
    /// ô mask trên mỗi đơn vị canvas
    scale: f32,
    /// 0 = trống, 1 = thân, 2 = đầu, 3 = ngực
    cells: Vec<u8>,
}

impl HitMask {
    const SCALE: f32 = 0.25;

    pub fn build(src: &CharacterSource) -> Self {
        let def = &src.def;
        let scale = Self::SCALE;
        let w = (def.canvas[0] * scale).ceil() as usize;
        let h = (def.canvas[1] * scale).ceil() as usize;
        let mut cells = vec![0u8; w * h];

        let mut paint = |names: &[String], value: u8| {
            for name in names {
                let Some(layer) = src.layers.get(name) else {
                    continue;
                };
                let Some(pm) = render_full(layer, def.canvas, scale) else {
                    continue;
                };
                let pw = pm.width() as usize;
                for (i, px) in pm.data().chunks_exact(4).enumerate() {
                    let (x, y) = (i % pw, i / pw);
                    if x < w && y < h && px[3] > 40 {
                        let c = &mut cells[y * w + x];
                        *c = (*c).max(value);
                    }
                }
            }
        };
        paint(&def.body_layers, 1);
        paint(&def.back_layers, 2);
        paint(&def.head_layers, 2);
        // Nhân vật một bức tranh liền: phần thân nằm trong head_region được tính là đầu
        for (region, value) in [(def.head_region, 2u8), (def.chest_region, 3u8)] {
            let Some([rx, ry, rw, rh]) = region else {
                continue;
            };
            let (x0, y0) = ((rx * scale) as usize, (ry * scale) as usize);
            let (x1, y1) = (
                ((rx + rw) * scale).ceil() as usize,
                ((ry + rh) * scale).ceil() as usize,
            );
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    let c = &mut cells[y * w + x];
                    if *c != 0 {
                        *c = value;
                    }
                }
            }
        }

        // Nới rộng 1 ô (~4 đơn vị canvas) để mép hình dễ bấm hơn
        let mut dilated = cells.clone();
        for y in 0..h {
            for x in 0..w {
                if cells[y * w + x] != 0 {
                    continue;
                }
                let mut best = 0u8;
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        best = best.max(cells[ny as usize * w + nx as usize]);
                    }
                }
                dilated[y * w + x] = best;
            }
        }
        Self {
            w,
            h,
            scale,
            cells: dilated,
        }
    }

    /// Tra vùng tại toạ độ canvas.
    pub fn at(&self, x: f32, y: f32) -> Option<Region> {
        if x < 0.0 || y < 0.0 {
            return None;
        }
        let (cx, cy) = ((x * self.scale) as usize, (y * self.scale) as usize);
        if cx >= self.w || cy >= self.h {
            return None;
        }
        match self.cells[cy * self.w + cx] {
            1 => Some(Region::Body),
            2 => Some(Region::Head),
            3 => Some(Region::Chest),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persona_lines_follow_language() {
        let def: CharacterDef = toml::from_str(
            r#"
name = "Nami"
[persona]
system_prompt = "Bạn là Nami."
greeting = "Chào anh!"
poke_head = ["[happy] Đầu"]
poke_body = ["[happy] Thân"]

[persona.en]
greeting = "Hi there!"
"#,
        )
        .unwrap();
        let p = &def.persona;
        // ngôn ngữ gốc: câu của [persona]
        let vi = p.for_lang(Lang::Vi, "Nami");
        assert_eq!(
            (vi.greeting.as_str(), vi.poke_head[0].as_str()),
            ("Chào anh!", "[happy] Đầu")
        );
        // bảng [persona.en] thay câu chào; câu khi bị chọc lấy câu chung tiếng Anh; tính cách giữ nguyên
        let en = p.for_lang(Lang::En, "Nami");
        assert_eq!(en.greeting, "Hi there!");
        assert!(en.poke_head[0].contains("poke"));
        assert_eq!(en.system_prompt, "Bạn là Nami.");
        // không có bảng [persona.ja]: câu chung tiếng Nhật có tên nhân vật; không có vùng ngực thì không có câu ngực
        let ja = p.for_lang(Lang::Ja, "Nami");
        assert!(ja.greeting.contains("Nami") && ja.greeting.contains("こんにちは"));
        assert!(ja.poke_chest.is_empty());
    }

    #[test]
    fn embedded_character_loads_and_rasterizes() {
        let src = load_embedded();
        assert_eq!(src.def.name, "Uma");
        for name in [
            "body",
            "eyes_open",
            "eyes_closed",
            "eyes_shy",
            "mouth_neutral",
            "mouth_talk",
        ] {
            let layer = src.layers.get(name).expect(name);
            let r = rasterize(layer, src.def.canvas, 0.5).expect(name);
            assert!(r.size[0] > 0 && r.size[1] > 0);
        }
        let mask = HitMask::build(&src);
        assert_eq!(mask.at(292.0, 150.0), Some(Region::Head));
        assert_eq!(mask.at(292.0, 650.0), Some(Region::Body));
        assert_eq!(mask.at(272.0, 400.0), Some(Region::Chest));
        assert_eq!(mask.at(10.0, 10.0), None);
    }

    #[test]
    fn video_character_loads_if_built() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/characters/nami_video");
        if !dir.join("clips.json").is_file() {
            return;
        }
        let src = load_dir(&dir).expect("nami_video");
        let def = src.def.video.as_ref().expect("[video]");
        let lib = src.video.as_ref().expect("clips");
        assert_eq!(src.def.canvas, lib.canvas);
        for id in [&def.idle, &def.talk, &def.thinking, &def.greet] {
            assert!(lib.find(id).is_some(), "{id}");
        }
        for clip in def.actions.values() {
            assert!(lib.find(clip).is_some(), "{clip}");
        }
    }

    #[test]
    fn available_lists_embedded_and_folders() {
        let list = available();
        assert!(list.iter().any(|(f, n)| f == "uma" && n == "Uma"));
        assert!(list.iter().any(|(f, _)| f == "miu"));
    }
}
