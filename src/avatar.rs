//! Avatar: giữ texture các lớp, trạng thái hoạt ảnh (thở, chớp mắt, cảm xúc, nhép miệng,
//! bị chọc) và vẽ bằng mesh của egui (GPU qua wgpu/Metal).

use crate::character::{self, CharacterSource, HitMask, Region};
use crate::video::VideoPlayer;
use eframe::egui::emath::Rot2;
use eframe::egui::epaint::Vertex;
use eframe::egui::{
    self, Color32, ColorImage, Mesh, Painter, Pos2, Rect, Shape, TextureHandle, TextureId,
    TextureOptions, Vec2, pos2, vec2,
};
use std::collections::HashMap;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emotion {
    Neutral,
    Happy,
    Sad,
    Surprised,
    Angry,
    Shy,
}

impl Emotion {
    pub const ALL: [Emotion; 6] = [
        Emotion::Neutral,
        Emotion::Happy,
        Emotion::Sad,
        Emotion::Surprised,
        Emotion::Angry,
        Emotion::Shy,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Emotion::Neutral => "neutral",
            Emotion::Happy => "happy",
            Emotion::Sad => "sad",
            Emotion::Surprised => "surprised",
            Emotion::Angry => "angry",
            Emotion::Shy => "shy",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|e| e.key() == s)
    }
}

struct LayerTex {
    tex: TextureHandle,
    /// vị trí trên canvas
    rect: Rect,
}

/// Ngực nảy tưng tưng khi bị chọc: dao động tắt dần trong vùng ngực.
/// Mép trên của vùng (chân ngực, dưới xương quai xanh) đứng yên, nên cổ và vai không bị kéo theo;
/// biên độ lớn nhất ở giữa bầu ngực rồi nhỏ dần ra hai bên và về phía dưới.
#[derive(Clone, Copy)]
struct Jiggle {
    /// vùng ngực x, y, rộng, cao (đơn vị canvas)
    region: Rect,
    start: f64,
}

impl Jiggle {
    const SECS: f64 = 1.4;
    /// biên độ dọc, tính theo chiều cao vùng ngực
    const AMP: f32 = 0.07;
    const HZ: f32 = 3.6;
    /// phần dưới vùng ngực còn được kéo nhẹ (tính theo chiều cao vùng) để mép dưới chuyển mượt
    const BELOW: f32 = 0.15;

    fn from_region([x, y, w, h]: [f32; 4], start: f64) -> Self {
        Self {
            region: Rect::from_min_size(pos2(x, y), vec2(w, h)),
            start,
        }
    }

    fn active(&self, now: f64) -> bool {
        (0.0..Self::SECS).contains(&(now - self.start))
    }

    fn reach(&self) -> Rect {
        let r = self.region;
        Rect::from_min_max(r.min, pos2(r.max.x, r.max.y + r.height() * Self::BELOW))
    }

    fn touches(&self, r: Rect) -> bool {
        r.intersects(self.reach())
    }

    /// Trọng số 0..1 của điểm p: 0 ở mép trên và ngoài vùng, 1 ở giữa bầu ngực.
    fn weight(&self, p: Pos2) -> f32 {
        let r = self.region;
        let nx = (p.x - r.center().x) / (r.width() * 0.5);
        let v = (p.y - r.top()) / r.height();
        if nx.abs() >= 1.0 || v <= 0.0 || v >= 1.0 + Self::BELOW {
            return 0.0;
        }
        let wx = (1.0 - nx * nx) * (1.0 - nx * nx);
        // lên dần từ mép trên (đứng yên) tới giữa ngực, rồi tắt dần qua mép dưới
        let wy = smoothstep(0.0, 0.55, v) * (1.0 - smoothstep(0.75, 1.0 + Self::BELOW, v));
        wx * wy
    }

    /// Độ dời (đơn vị canvas) của điểm p: chỉ theo chiều dọc.
    fn offset(&self, p: Pos2, now: f64) -> Vec2 {
        let w = self.weight(p);
        if w == 0.0 {
            return Vec2::ZERO;
        }
        let t = (now - self.start) as f32;
        let env = (-3.2 * t).exp();
        // hai bên lệch pha một chút cho tự nhiên
        let nx = (p.x - self.region.center().x) / (self.region.width() * 0.5);
        let phase = TAU * Self::HZ * t + nx * 0.4;
        vec2(
            0.0,
            Self::AMP * self.region.height() * env * phase.sin() * w,
        )
    }
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Lưới texture phủ `rect` (đơn vị canvas). Không có hiệu ứng nảy thì chỉ là một hình chữ nhật.
fn layer_mesh(
    tex: TextureId,
    rect: Rect,
    tint: Color32,
    map: &dyn Fn(Pos2) -> Pos2,
    jiggle: Option<Jiggle>,
    now: f64,
) -> Mesh {
    let mut mesh = Mesh::with_texture(tex);
    let Some(j) = jiggle.filter(|j| j.active(now) && j.touches(rect)) else {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        mesh.add_rect_with_uv(Rect::from_min_max(map(rect.min), map(rect.max)), uv, tint);
        return mesh;
    };
    // ô lưới ~10 đơn vị canvas: đủ mịn cho vùng ngực
    let cols = ((rect.width() / 10.0).ceil() as usize).clamp(1, 72);
    let rows = ((rect.height() / 10.0).ceil() as usize).clamp(1, 120);
    for r in 0..=rows {
        for c in 0..=cols {
            let (u, v) = (c as f32 / cols as f32, r as f32 / rows as f32);
            let p = rect.min + vec2(u * rect.width(), v * rect.height());
            mesh.vertices.push(Vertex {
                pos: map(p + j.offset(p, now)),
                uv: pos2(u, v),
                color: tint,
            });
        }
    }
    let stride = (cols + 1) as u32;
    for r in 0..rows as u32 {
        for c in 0..cols as u32 {
            let i = r * stride + c;
            mesh.add_triangle(i, i + 1, i + stride);
            mesh.add_triangle(i + 1, i + stride + 1, i + stride);
        }
    }
    mesh
}

/// Biến đổi 2D đơn giản: nén dọc quanh một trục ngang + dời + xoay quanh pivot.
#[derive(Clone, Copy)]
struct Xf {
    origin: Pos2,
    scale: f32,
    anchor_y: f32,
    sy: f32,
    offset: Vec2,
    rot: f32,
    pivot: Pos2,
}

impl Xf {
    fn map(&self, p: Pos2) -> Pos2 {
        let y = self.anchor_y + (p.y - self.anchor_y) * self.sy;
        let q = pos2(p.x, y) + self.offset;
        self.origin + q.to_vec2() * self.scale
    }
}

pub struct Avatar {
    pub src: CharacterSource,
    textures: HashMap<String, LayerTex>,
    raster_density: f32,
    mask: HitMask,

    emotion: Emotion,
    emotion_until: f64,
    blink_start: f64,
    next_blink: f64,
    double_blink: bool,
    speaking: bool,
    mouth_open: bool,
    mouth_hold_until: f64,
    poke_start: f64,
    poke_region: Region,
    /// lần chọc ngực gần nhất
    chest_start: f64,
    /// Nhân vật video: phát clip thay cho ghép lớp
    video: Option<VideoPlayer>,
}

impl Avatar {
    pub fn new(mut src: CharacterSource) -> Self {
        let video = match (src.video.take(), src.def.video.clone()) {
            (Some(lib), Some(def)) => Some(VideoPlayer::new(
                lib,
                def,
                src.def.head_region,
                src.def.chest_region,
            )),
            _ => None,
        };
        let mask = HitMask::build(&src);
        Self {
            video,
            src,
            textures: HashMap::new(),
            raster_density: 0.0,
            mask,
            emotion: Emotion::Neutral,
            emotion_until: 0.0,
            blink_start: -10.0,
            next_blink: 2.0,
            double_blink: false,
            speaking: false,
            mouth_open: false,
            mouth_hold_until: 0.0,
            poke_start: -10.0,
            poke_region: Region::Body,
            chest_start: -10.0,
        }
    }

    pub fn name(&self) -> &str {
        &self.src.def.name
    }

    /// Nhân vật video: giây tới lúc cần vẽ khung kế tiếp.
    pub fn next_repaint_in(&self, now: f64) -> Option<f64> {
        self.video.as_ref().map(|v| v.next_repaint_in(now))
    }

    /// Thẻ hành động [wave] [bow]… mà nhân vật này diễn được, kèm mô tả.
    pub fn action_catalog(&self) -> Vec<(String, String)> {
        self.video
            .as_ref()
            .map(|v| v.action_catalog())
            .unwrap_or_default()
    }

    pub fn action_tags(&self) -> Vec<String> {
        self.action_catalog().into_iter().map(|(t, _)| t).collect()
    }

    pub fn action(&mut self, tag: &str, now: f64) {
        if let Some(v) = &mut self.video {
            v.on_action(tag, now);
        }
    }

    /// Chào lúc mở app (nhân vật video vẫy tay). Trả về true nếu đã có động tác.
    pub fn greet(&mut self, now: f64) -> bool {
        self.video.as_mut().is_some_and(|v| v.greet(now))
    }

    /// Động tác tạm biệt trước khi thoát: số giây cần chờ (None = thoát ngay).
    pub fn goodbye(&mut self, now: f64) -> Option<f64> {
        self.video.as_mut().and_then(|v| v.goodbye(now))
    }

    /// Đang chờ LLM trả lời.
    pub fn set_thinking(&mut self, thinking: bool, now: f64) {
        if let Some(v) = &mut self.video {
            v.set_thinking(thinking, now);
        }
    }

    pub fn canvas(&self) -> Vec2 {
        vec2(self.src.def.canvas[0], self.src.def.canvas[1])
    }

    /// Raster hoá lại khi đổi độ phân giải (lần đầu, hoặc kéo sang màn hình Retina khác).
    pub fn ensure_textures(&mut self, ctx: &egui::Context, scale: f32) {
        if self.video.is_some() {
            return; // khung video được đẩy lên GPU trong paint()
        }
        let density = scale * ctx.pixels_per_point();
        if (density - self.raster_density).abs() < 0.01 && !self.textures.is_empty() {
            return;
        }
        self.textures.clear();
        let canvas = self.src.def.canvas;
        for (name, layer) in &self.src.layers {
            let Some(r) = character::rasterize(layer, canvas, density) else {
                continue;
            };
            let image = ColorImage::from_rgba_premultiplied(r.size, &r.rgba);
            let tex = ctx.load_texture(format!("layer:{name}"), image, TextureOptions::LINEAR);
            let [x, y, w, h] = r.canvas_rect;
            self.textures.insert(
                name.clone(),
                LayerTex {
                    tex,
                    rect: Rect::from_min_size(pos2(x, y), vec2(w, h)),
                },
            );
        }
        self.raster_density = density;
        log::info!(
            "raster {} lớp ở mật độ {:.2} px/đơn vị",
            self.textures.len(),
            density
        );
    }

    // ----- điều khiển ------------------------------------------------------

    pub fn set_emotion(&mut self, e: Emotion, now: f64, hold_secs: f64) {
        self.emotion = e;
        self.emotion_until = now + hold_secs;
        if let Some(v) = &mut self.video
            && e != Emotion::Neutral
        {
            v.on_emotion(e.key(), now);
        }
    }

    /// Gọi mỗi khung hình: ký tự đang được "nói" (None = im lặng).
    pub fn set_speaking(&mut self, ch: Option<char>, now: f64) {
        self.speaking = ch.is_some();
        if let Some(v) = &mut self.video {
            v.set_speaking(self.speaking, now);
        }
        let Some(ch) = ch else {
            self.mouth_open = false;
            return;
        };
        if now < self.mouth_hold_until {
            return;
        }
        // Viseme thô: nguyên âm mở miệng, phụ âm/khoảng trắng khép lại.
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        let open = lower.is_alphabetic() && !"bcdfghjklmnpqrstvwxzđ".contains(lower);
        if open != self.mouth_open {
            self.mouth_open = open;
            self.mouth_hold_until = now + 0.075;
        }
    }

    /// `spam`: bị chọc liên tục (nhân vật video sẽ dỗi).
    pub fn poke(&mut self, region: Region, spam: bool, now: f64) {
        self.poke_start = now;
        self.poke_region = region;
        if region == Region::Chest {
            self.chest_start = now;
        }
        if let Some(v) = &mut self.video {
            v.on_poke(region, spam, now);
        }
    }

    /// Đang có chuyển động nhanh (cần fps cao)?
    pub fn is_busy(&self, now: f64) -> bool {
        self.speaking
            || now - self.poke_start < 0.8
            || now - self.chest_start < Jiggle::SECS
            || now - self.blink_start < 0.3
    }

    // ----- hit test --------------------------------------------------------

    /// Toạ độ màn hình -> vùng trên nhân vật (bỏ qua chuyển động nhỏ khi thở).
    pub fn hit(&self, screen: Pos2, origin: Pos2, scale: f32) -> Option<Region> {
        let c = (screen - origin) / scale;
        match &self.video {
            Some(v) => v.hit(c.x, c.y),
            None => self.mask.at(c.x, c.y),
        }
    }

    /// Đỉnh đầu trên màn hình — điểm neo bong bóng chat.
    pub fn head_top(&self, origin: Pos2, scale: f32) -> Pos2 {
        let top = self
            .textures
            .get("head")
            .map(|l| l.rect.top())
            .or_else(|| self.src.def.head_region.map(|r| r[1]))
            .unwrap_or(self.src.def.canvas[1] * 0.08);
        origin + vec2(self.src.def.canvas[0] * 0.5, top) * scale
    }

    // ----- vẽ --------------------------------------------------------------

    fn update_timers(&mut self, now: f64) {
        if now > self.emotion_until && self.emotion != Emotion::Neutral {
            self.emotion = Emotion::Neutral;
        }
        if now >= self.next_blink {
            self.blink_start = now;
            self.double_blink = fastrand::f32() < 0.2;
            self.next_blink = now + 2.5 + fastrand::f64() * 3.5;
        }
    }

    fn blinking(&self, now: f64) -> bool {
        let e = now - self.blink_start;
        e < 0.12 || (self.double_blink && (0.22..0.32).contains(&e))
    }

    fn layer_name(&self, prefix: &str, fallback: &str) -> String {
        let name = format!("{prefix}_{}", self.emotion.key());
        if self.textures.contains_key(&name) {
            name
        } else {
            fallback.to_owned()
        }
    }

    pub fn paint(&mut self, painter: &Painter, origin: Pos2, scale: f32, now: f64) {
        self.update_timers(now);
        if self.video.is_some() {
            self.paint_video(painter, origin, scale, now);
            return;
        }
        let def = &self.src.def;
        let t = now as f32;
        let canvas_h = def.canvas[1];
        let pivot = pos2(def.head_pivot[0], def.head_pivot[1]);
        let feet = canvas_h * 0.975;

        // Thở: thân phồng nhẹ theo chiều dọc, đầu nhấp nhô theo
        let breath = (t * TAU / 3.4).sin();
        let body_sy = 1.0 + 0.012 * breath;
        let neck_dy = -((feet - pivot.y) * (1.0 - body_sy));

        // Đầu lắc nhẹ; khi nói thì gật gù
        let mut head_rot = 0.025 * (t * TAU / 5.3).sin();
        if self.speaking {
            head_rot += 0.02 * (t * 9.0).sin();
        }

        // Bị chọc: dao động tắt dần + nảy lên + nén
        let mut poke_sy = 1.0;
        let mut hop = 0.0;
        let pe = (now - self.poke_start) as f32;
        if (0.0..0.8).contains(&pe) {
            let amp = (-pe * 6.0).exp();
            match self.poke_region {
                Region::Head => {
                    head_rot += 0.16 * amp * (pe * 28.0).sin();
                    hop = -10.0 * amp * (pe * 14.0).sin().abs();
                }
                Region::Body => {
                    poke_sy = 1.0 - 0.05 * amp * (pe * 24.0).cos();
                    hop = -16.0 * amp * (pe * 12.0).sin().abs();
                }
                Region::Chest => {
                    hop = -5.0 * amp * (pe * 12.0).sin().abs();
                }
            }
        }

        head_rot *= def.head_rot_scale;

        let body_xf = Xf {
            origin,
            scale,
            anchor_y: feet,
            sy: body_sy * poke_sy,
            offset: vec2(0.0, hop),
            rot: 0.0,
            pivot,
        };
        let head_xf = Xf {
            sy: poke_sy,
            offset: vec2(0.0, hop - neck_dy * poke_sy),
            rot: head_rot,
            ..body_xf
        };

        // Chọn lớp mặt theo cảm xúc
        let blinking = self.blinking(now);
        let eyes = if blinking && self.emotion != Emotion::Happy {
            "eyes_closed".to_owned()
        } else {
            self.layer_name("eyes", "eyes_open")
        };
        let brows = self.layer_name("brows", "brows_neutral");
        let mouth = if self.speaking && self.mouth_open {
            "mouth_talk".to_owned()
        } else {
            self.layer_name("mouth", "mouth_neutral")
        };
        let poked_head = self.poke_region == Region::Head && pe < 1.2;
        let blush = matches!(self.emotion, Emotion::Shy | Emotion::Happy) || poked_head;

        let mut plan: Vec<(&str, Xf)> = Vec::with_capacity(12);
        for l in &def.back_layers {
            plan.push((l, head_xf));
        }
        for l in &def.body_layers {
            plan.push((l, body_xf));
        }
        for l in &def.head_layers {
            plan.push((l, head_xf));
        }
        if blush {
            plan.push(("blush", head_xf));
        }
        plan.push((&eyes, head_xf));
        plan.push((&brows, head_xf));
        plan.push((&mouth, head_xf));

        let jiggle = self.jiggle();
        for (name, xf) in plan {
            let Some(layer) = self.textures.get(name) else {
                continue;
            };
            let map = |p: Pos2| xf.map(p);
            let mut mesh = layer_mesh(
                layer.tex.id(),
                layer.rect,
                Color32::WHITE,
                &map,
                jiggle,
                now,
            );
            if xf.rot != 0.0 {
                mesh.rotate(Rot2::from_angle(xf.rot), xf.map(xf.pivot));
            }
            painter.add(Shape::mesh(mesh));
        }
    }

    /// Nhân vật video: clip tự lo thở/cử động; chỉ thêm cú nảy nhẹ khi bị chọc.
    fn paint_video(&mut self, painter: &Painter, origin: Pos2, scale: f32, now: f64) {
        let pe = (now - self.poke_start) as f32;
        let (mut hop, mut sy) = (0.0, 1.0);
        if (0.0..0.6).contains(&pe) && self.poke_region != Region::Chest {
            let amp = (-pe * 7.0).exp();
            hop = -8.0 * amp * (pe * 14.0).sin().abs();
            sy = 1.0 - 0.025 * amp * (pe * 24.0).cos();
        }
        let [cw, ch] = self.src.def.canvas;
        let xf = Xf {
            origin,
            scale,
            anchor_y: ch,
            sy,
            offset: vec2(0.0, hop),
            rot: 0.0,
            pivot: Pos2::ZERO,
        };
        let jiggle = self.jiggle();
        let ctx = painter.ctx().clone();
        let v = self.video.as_mut().unwrap();
        v.update(&ctx, now);
        let canvas_rect = Rect::from_min_size(Pos2::ZERO, vec2(cw, ch));
        let map = |p: Pos2| xf.map(p);
        v.paint(painter, now, &|tex, tint| {
            layer_mesh(tex, canvas_rect, tint, &map, jiggle, now)
        });
    }

    fn jiggle(&self) -> Option<Jiggle> {
        self.src
            .def
            .chest_region
            .map(|r| Jiggle::from_region(r, self.chest_start))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jiggle_keeps_top_edge_and_outside_still() {
        let j = Jiggle::from_region([100.0, 400.0, 200.0, 180.0], 0.0);
        let now = 0.07; // gần đỉnh dao động đầu tiên
        // cổ / xương quai xanh (trên vùng) và mép trên: đứng yên
        assert_eq!(j.offset(pos2(200.0, 380.0), now), Vec2::ZERO);
        assert!(j.offset(pos2(200.0, 401.0), now).y.abs() < 0.01);
        // ngoài hai bên: đứng yên
        assert_eq!(j.offset(pos2(90.0, 500.0), now), Vec2::ZERO);
        // giữa bầu ngực: nảy rõ (vài đơn vị canvas)
        assert!(j.offset(pos2(200.0, 505.0), now).y.abs() > 5.0);
        // hết thời gian: đứng yên
        assert!(!j.active(2.0));
    }
}
