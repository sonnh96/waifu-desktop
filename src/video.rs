//! Nhân vật video: phát các clip động tác (mỗi khung một WebP có alpha) theo trạng thái của nhân vật.
//!
//! Mọi clip bắt đầu và kết thúc ở cùng một tư thế (ảnh hub), nên clip nào cũng nối được với clip khác.
//! Clip lặp (đứng thở, suy nghĩ, vừa nói vừa múa tay) có thể bị ngắt bất cứ lúc nào (mờ chuyển ngắn);
//! clip một lần (vẫy tay, cúi chào…) luôn chạy hết rồi mới sang clip sau.
//!
//! Tiết kiệm bộ nhớ: không giữ clip đã giải mã trong RAM. Một thread nền giải mã trước vài khung,
//! luồng chính chỉ đẩy khung tới vào MỘT texture GPU (thêm một texture nữa khi đang mờ chuyển).

use crate::character::Region;
use eframe::egui::{
    self, Color32, ColorImage, Mesh, Painter, Shape, TextureHandle, TextureId, TextureOptions,
};
use serde::Deserialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;

/// Mục `[video]` trong character.toml: clip nào phát khi nào (tên clip = id trong clips.json).
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct VideoDef {
    pub idle: String,
    pub idle_extra: Vec<String>,
    pub idle_extra_every: [f32; 2],
    pub sleepy: String,
    pub sleepy_after: f32,
    pub thinking: String,
    pub talk: String,
    pub greet: String,
    pub goodbye: String,
    pub poke_head: Vec<String>,
    pub poke_body: Vec<String>,
    pub poke_spam: Vec<String>,
    /// chọc vào ngực: diễn một trong các clip này sau khi nảy xong
    pub poke_chest: Vec<String>,
    pub emotion_cooldown: f32,
    pub crossfade: f32,
    /// cảm xúc -> các clip (chọn ngẫu nhiên)
    pub emotions: HashMap<String, Vec<String>>,
    /// thẻ hành động LLM được dùng -> clip
    pub actions: HashMap<String, String>,
}

impl Default for VideoDef {
    fn default() -> Self {
        Self {
            idle: "idle_breathe".into(),
            idle_extra: Vec::new(),
            idle_extra_every: [25.0, 60.0],
            sleepy: String::new(),
            sleepy_after: 300.0,
            thinking: "thinking".into(),
            talk: "talk_gesture".into(),
            greet: "wave_hello".into(),
            goodbye: "goodbye_wave".into(),
            poke_head: Vec::new(),
            poke_body: Vec::new(),
            poke_spam: Vec::new(),
            poke_chest: Vec::new(),
            emotion_cooldown: 20.0,
            crossfade: 0.25,
            emotions: HashMap::new(),
            actions: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClipInfo {
    pub id: String,
    /// mô tả tiếng Việt ("Vẫy tay chào"), dùng để dạy LLM thẻ hành động
    #[serde(default)]
    pub name: String,
    /// "loop" hoặc "once"
    pub kind: String,
    pub frames: usize,
    /// khoảng cách từng khung tới tư thế hub (khung 0); 0 = trùng. Rỗng nếu clips.json cũ.
    #[serde(default)]
    pub hub_dist: Vec<f32>,
}

/// clips.json của một nhân vật video.
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub fps: f32,
    pub canvas: [f32; 2],
    pub clips: Vec<ClipInfo>,
}

impl Manifest {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(dir.join("clips.json"))
            .map_err(|e| format!("không đọc được clips.json: {e}"))?;
        let mut m: Manifest =
            serde_json::from_str(&text).map_err(|e| format!("clips.json lỗi: {e}"))?;
        // clip không có khung nào làm thread giải mã chia cho 0: bỏ qua
        m.clips.retain(|c| {
            if c.frames == 0 {
                log::warn!("clip {} không có khung nào, bỏ qua", c.id);
            }
            c.frames > 0
        });
        if m.clips.is_empty() || m.fps <= 0.0 {
            return Err("clips.json không có clip nào".into());
        }
        Ok(m)
    }
}

pub struct VideoLib {
    pub dir: PathBuf,
    pub fps: f32,
    pub canvas: [f32; 2],
    pub clips: Vec<ClipInfo>,
    index: HashMap<String, usize>,
}

impl VideoLib {
    pub fn new(dir: PathBuf, m: Manifest) -> Self {
        let index = m
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.clone(), i))
            .collect();
        Self {
            dir,
            fps: m.fps,
            canvas: m.canvas,
            clips: m.clips,
            index,
        }
    }

    pub fn find(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    fn frame_path(&self, clip: usize, frame: usize) -> PathBuf {
        self.dir
            .join("clips")
            .join(&self.clips[clip].id)
            .join(format!("{frame:04}.webp"))
    }

    /// Đọc file WebP của một khung.
    fn read(&self, clip: usize, frame: usize) -> Result<Vec<u8>, String> {
        let path = self.frame_path(clip, frame);
        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Giải mã một khung: RGBA đã premultiply + kích thước.
    pub fn decode(&self, clip: usize, frame: usize) -> Result<([usize; 2], Vec<u8>), String> {
        let (size, px) = decode_webp(&self.read(clip, frame)?)
            .map_err(|e| format!("{}: {e}", self.frame_path(clip, frame).display()))?;
        Ok((size, px.iter().flat_map(|c| c.to_array()).collect()))
    }
}

/// Giải mã WebP ra RGBA đã premultiply bằng libwebp (C, có SIMD): nhanh gấp mấy lần bản Rust thuần, và libwebp tự
/// nhân alpha (`MODE_rgbA`) nên không phải duyệt lại từng điểm ảnh.
/// Ghi thẳng vào `Vec<Color32>` (cùng bố cục byte rgbA) để dựng `ColorImage` không phải chép lại.
pub fn decode_webp(bytes: &[u8]) -> Result<([usize; 2], Vec<Color32>), String> {
    use libwebp_sys::{
        VP8StatusCode, WEBP_CSP_MODE, WebPDecode, WebPDecoderConfig, WebPFreeDecBuffer,
        WebPGetFeatures,
    };
    let mut config =
        WebPDecoderConfig::new().map_err(|_| "libwebp: sai phiên bản ABI".to_string())?;
    // SAFETY: `bytes` sống suốt lời gọi; `config.input` là vùng nhớ hợp lệ.
    let status = unsafe { WebPGetFeatures(bytes.as_ptr(), bytes.len(), &mut config.input) };
    if status != VP8StatusCode::VP8_STATUS_OK {
        return Err(format!("WebP hỏng ({status:?})"));
    }
    let (w, h) = (config.input.width as usize, config.input.height as usize);
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err("ảnh quá lớn".into());
    }
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    config.output.colorspace = WEBP_CSP_MODE::MODE_rgbA;
    config.output.is_external_memory = 1;
    // Color32 là #[repr(C)] [u8; 4] theo thứ tự r, g, b, a đã premultiply: đúng định dạng MODE_rgbA
    config.output.u.RGBA.rgba = pixels.as_mut_ptr().cast::<u8>();
    config.output.u.RGBA.stride = (w * 4) as i32;
    config.output.u.RGBA.size = w * h * 4;
    // SAFETY: libwebp ghi vào `pixels` (đúng w*h*4 byte, stride w*4) và không giữ con trỏ sau khi trả về.
    let status = unsafe { WebPDecode(bytes.as_ptr(), bytes.len(), &mut config) };
    unsafe { WebPFreeDecBuffer(&mut config.output) };
    if status != VP8StatusCode::VP8_STATUS_OK {
        return Err(format!("không giải mã được WebP ({status:?})"));
    }
    Ok(([w, h], pixels))
}

// ---------------------------------------------------------------------------
// Vùng bấm theo từng khung (nhân vật cử động nên mặt nạ đổi theo khung)

const MASK_CELL: usize = 4;

#[derive(Default)]
struct FrameMask {
    w: usize,
    h: usize,
    cells: Vec<bool>,
}

impl FrameMask {
    /// Lấy mẫu 1 trong 4 điểm ảnh (cột lẻ, hàng lẻ): đủ cho vùng bấm, nhanh gấp 4 lần đọc hết.
    fn build(size: [usize; 2], px: &[Color32]) -> Self {
        let [fw, fh] = size;
        let (w, h) = (fw.div_ceil(MASK_CELL), fh.div_ceil(MASK_CELL));
        let mut cells = vec![false; w * h];
        for y in (1..fh).step_by(2) {
            let row = &px[y * fw..(y + 1) * fw];
            let cy = (y / MASK_CELL) * w;
            for x in (1..fw).step_by(2) {
                if row[x].a() > 40 {
                    cells[cy + x / MASK_CELL] = true;
                }
            }
        }
        // Nới rộng 1 ô để mép hình dễ bấm hơn
        let mut out = cells.clone();
        for y in 0..h {
            for x in 0..w {
                if cells[y * w + x] {
                    continue;
                }
                out[y * w + x] = (x > 0 && cells[y * w + x - 1])
                    || (x + 1 < w && cells[y * w + x + 1])
                    || (y > 0 && cells[(y - 1) * w + x])
                    || (y + 1 < h && cells[(y + 1) * w + x]);
            }
        }
        Self { w, h, cells: out }
    }

    fn at(&self, x: f32, y: f32) -> bool {
        if x < 0.0 || y < 0.0 {
            return false;
        }
        let (cx, cy) = (x as usize / MASK_CELL, y as usize / MASK_CELL);
        cx < self.w && cy < self.h && self.cells[cy * self.w + cx]
    }
}

// ---------------------------------------------------------------------------
// Thread giải mã

/// Giữ sẵn byte nén của các khung vừa phát (clip đứng thở lặp suốt), khỏi mở và đọc file 24 lần mỗi giây.
#[derive(Default)]
struct FrameCache {
    files: HashMap<(usize, usize), Arc<[u8]>>,
    bytes: usize,
}

impl FrameCache {
    const BUDGET: usize = 32 << 20;

    fn get(&mut self, lib: &VideoLib, clip: usize, frame: usize) -> Result<Arc<[u8]>, String> {
        if let Some(b) = self.files.get(&(clip, frame)) {
            return Ok(b.clone());
        }
        let b: Arc<[u8]> = lib.read(clip, frame)?.into();
        if self.bytes + b.len() > Self::BUDGET {
            // đầy: bỏ các clip khác, giữ clip đang phát
            self.files.retain(|k, _| k.0 == clip);
            self.bytes = self.files.values().map(|v| v.len()).sum();
        }
        if self.bytes + b.len() <= Self::BUDGET {
            self.bytes += b.len();
            self.files.insert((clip, frame), b.clone());
        }
        Ok(b)
    }
}

struct Decoded {
    epoch: u64,
    seq: u64,
    /// số thứ tự khung trong clip
    frame: usize,
    /// None = khung lỗi (bỏ qua, giữ khung trước)
    image: Option<ColorImage>,
    mask: FrameMask,
}

enum Cmd {
    /// `order`: phát các khung này theo thứ tự (đường quay về hub), thay vì 0, 1, 2…
    Play {
        epoch: u64,
        clip: usize,
        looping: bool,
        order: Option<Arc<Vec<usize>>>,
    },
}

struct DecodeState {
    epoch: u64,
    clip: usize,
    looping: bool,
    order: Option<Arc<Vec<usize>>>,
    seq: u64,
}

/// Giải mã trước tối đa chừng này khung so với khung đang cần.
const AHEAD: u64 = 3;

fn decoder_thread(
    lib: Arc<VideoLib>,
    rx: Receiver<Cmd>,
    tx: Sender<Decoded>,
    target: Arc<AtomicU64>,
    ctx: egui::Context,
) {
    let mut cur: Option<DecodeState> = None;
    let mut warned = false;
    let mut cache = FrameCache::default();
    // WAIFU_STATS=1: mỗi 10 giây ghi số khung đã giải mã và thời gian trung bình
    let stats = std::env::var_os("WAIFU_STATS").is_some();
    let (mut n_dec, mut t_dec, mut since) = (0u32, 0.0f64, std::time::Instant::now());
    loop {
        let cmd = if cur.is_none() {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        if let Some(Cmd::Play {
            epoch,
            clip,
            looping,
            order,
        }) = cmd
        {
            cur = Some(DecodeState {
                epoch,
                clip,
                looping,
                order,
                seq: 0,
            });
            continue; // còn lệnh mới hơn thì lấy luôn
        }
        let Some(st) = cur.as_mut() else {
            continue;
        };
        let frames = lib.clips[st.clip].frames as u64;
        let len = st.order.as_ref().map_or(frames, |o| o.len() as u64);
        if !st.looping && st.seq >= len {
            cur = None;
            continue;
        }
        let want = target.load(Ordering::Relaxed);
        if st.seq + 1 < want {
            // bị chậm: nhảy tới khung đang cần
            st.seq = if st.looping {
                want - 1
            } else {
                (want - 1).min(len - 1)
            };
        }
        if st.seq > want + AHEAD {
            // đủ khung đi trước: ngủ một khung (khung cần tới tăng mỗi 1/fps giây), dậy sớm nếu có lệnh mới
            match rx.recv_timeout(Duration::from_secs_f64(1.0 / lib.fps.max(1.0) as f64)) {
                Ok(Cmd::Play {
                    epoch,
                    clip,
                    looping,
                    order,
                }) => {
                    cur = Some(DecodeState {
                        epoch,
                        clip,
                        looping,
                        order,
                        seq: 0,
                    });
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        let frame = match &st.order {
            Some(o) => o[st.seq as usize],
            None => (st.seq % frames) as usize,
        };
        let t0 = std::time::Instant::now();
        let decoded = cache.get(&lib, st.clip, frame).and_then(|bytes| {
            decode_webp(&bytes)
                .map_err(|e| format!("{}: {e}", lib.frame_path(st.clip, frame).display()))
        });
        let (image, mask) = match decoded {
            // dựng mặt nạ và ColorImage ngay trên thread này, luồng chính chỉ việc đẩy lên GPU
            Ok((size, px)) => {
                let mask = FrameMask::build(size, &px);
                if stats {
                    n_dec += 1;
                    t_dec += t0.elapsed().as_secs_f64();
                    if since.elapsed().as_secs_f64() >= 10.0 {
                        let secs = since.elapsed().as_secs_f64();
                        log::warn!(
                            "stats video: {:.1} khung/s giải mã, {:.2} ms/khung, bộ đệm {:.1} MB",
                            n_dec as f64 / secs,
                            t_dec * 1000.0 / n_dec.max(1) as f64,
                            cache.bytes as f64 / 1e6
                        );
                        (n_dec, t_dec, since) = (0, 0.0, std::time::Instant::now());
                    }
                }
                (Some(ColorImage::new(size, px)), mask)
            }
            Err(err) => {
                if !warned {
                    log::warn!("khung video lỗi: {err}");
                    warned = true;
                }
                (None, FrameMask::default())
            }
        };
        if tx
            .send(Decoded {
                epoch: st.epoch,
                seq: st.seq,
                frame,
                image,
                mask,
            })
            .is_err()
        {
            return;
        }
        // Luồng chính tự vẽ lại đúng lúc mỗi khung tới hạn (`VideoPlayer::next_repaint_in`); chỉ gọi nó dậy khi khung
        // này đã tới hạn rồi (giải mã trễ, hoặc khung đầu của clip mới).
        if st.seq <= target.load(Ordering::Relaxed) {
            ctx.request_repaint();
        }
        st.seq += 1;
    }
}

// ---------------------------------------------------------------------------
// Trình phát

struct Playing {
    clip: usize,
    looping: bool,
    start: f64,
    /// clip cảm xúc: một động tác được yêu cầu ngay sau đó (ví dụ "[happy] [wave]") sẽ thay chỗ nó
    soft: bool,
    /// đang tua nhanh về tư thế hub theo các khung này (rời một clip lặp)
    order: Option<Arc<Vec<usize>>>,
    /// tua về hub xong thì phát clip này (None = clip lặp hợp trạng thái lúc đó)
    then: Option<usize>,
}

impl Playing {
    fn len(&self, lib: &VideoLib) -> usize {
        self.order
            .as_ref()
            .map_or(lib.clips[self.clip].frames, |o| o.len())
    }

    fn returning(&self) -> bool {
        self.order.is_some()
    }
}

/// Khung có khoảng cách tới hub nhỏ hơn mức này coi như đang ở tư thế hub: cắt clip ở đây không lộ bóng mờ.
const NEAR_HUB: f32 = 6.0;
/// Thời gian tua nhanh về tư thế hub khi phải rời một clip lặp đang ở xa hub.
const RETURN_SECS: f64 = 0.45;

/// Một động tác được yêu cầu ngay sau clip cảm xúc trong khoảng này thì thay luôn clip cảm xúc.
const SOFT_REPLACE_SECS: f64 = 0.8;

pub struct VideoPlayer {
    pub lib: Arc<VideoLib>,
    pub def: VideoDef,
    head_region: Option<[f32; 4]>,
    chest_region: Option<[f32; 4]>,

    tx: Option<Sender<Cmd>>,
    rx: Option<Receiver<Decoded>>,
    target: Arc<AtomicU64>,

    epoch: u64,
    playing: Option<Playing>,
    queued: Option<usize>,
    /// clip sẽ phát vào lúc này (chọc ngực: nảy xong mới diễn)
    delayed: Option<(f64, usize)>,
    /// bỏ qua thẻ cảm xúc tới lúc này (để clip phản ứng không chen vào lúc đang nảy)
    hold_emotions_until: f64,
    buffer: VecDeque<Decoded>,
    /// đã hiện khung nào của epoch hiện tại chưa
    shown_epoch: u64,
    /// khung đang hiện (số thứ tự trong clip)
    shown_frame: usize,

    tex: Option<TextureHandle>,
    prev_tex: Option<TextureHandle>,
    fade_start: f64,
    mask: FrameMask,

    speaking: bool,
    thinking: bool,
    last_activity: f64,
    next_extra: f64,
    emotion_played: HashMap<String, f64>,
}

impl VideoPlayer {
    pub fn new(
        lib: VideoLib,
        def: VideoDef,
        head_region: Option<[f32; 4]>,
        chest_region: Option<[f32; 4]>,
    ) -> Self {
        let mut p = Self {
            lib: Arc::new(lib),
            def,
            head_region,
            chest_region,
            tx: None,
            rx: None,
            target: Arc::new(AtomicU64::new(0)),
            epoch: 0,
            playing: None,
            queued: None,
            delayed: None,
            hold_emotions_until: 0.0,
            buffer: VecDeque::new(),
            shown_epoch: 0,
            shown_frame: 0,
            tex: None,
            prev_tex: None,
            fade_start: -10.0,
            mask: FrameMask::default(),
            speaking: false,
            thinking: false,
            last_activity: 0.0,
            next_extra: 0.0,
            emotion_played: HashMap::new(),
        };
        p.schedule_extra(0.0);
        p
    }

    /// Các thẻ hành động diễn được: (thẻ, mô tả tiếng Việt của clip).
    pub fn action_catalog(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = self
            .def
            .actions
            .iter()
            .filter_map(|(tag, clip)| {
                let i = self.lib.find(clip)?;
                Some((tag.clone(), self.lib.clips[i].name.clone()))
            })
            .collect();
        v.sort();
        v
    }

    fn start_thread(&mut self, ctx: &egui::Context) {
        if self.tx.is_some() {
            return;
        }
        let (cmd_tx, cmd_rx) = channel();
        let (frame_tx, frame_rx) = channel();
        let lib = self.lib.clone();
        let target = self.target.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("video-decode".into())
            .spawn(move || decoder_thread(lib, cmd_rx, frame_tx, target, ctx))
            .expect("spawn video thread");
        self.tx = Some(cmd_tx);
        self.rx = Some(frame_rx);
    }

    fn schedule_extra(&mut self, now: f64) {
        let [a, b] = self.def.idle_extra_every;
        let (a, b) = (a.max(3.0) as f64, b.max(a) as f64);
        self.next_extra = now + a + fastrand::f64() * (b - a);
    }

    fn pick(&self, ids: &[String]) -> Option<usize> {
        let ok: Vec<usize> = ids.iter().filter_map(|id| self.lib.find(id)).collect();
        (!ok.is_empty()).then(|| ok[fastrand::usize(..ok.len())])
    }

    /// Clip lặp hợp với trạng thái hiện tại.
    fn base_loop(&self) -> usize {
        let want = if self.thinking {
            &self.def.thinking
        } else if self.speaking {
            &self.def.talk
        } else {
            &self.def.idle
        };
        self.lib
            .find(want)
            .or_else(|| self.lib.find(&self.def.idle))
            .or_else(|| self.lib.clips.iter().position(|c| c.kind == "loop"))
            .unwrap_or(0)
    }

    fn switch(&mut self, clip: usize, now: f64) {
        self.switch_with(clip, now, false);
    }

    fn switch_with(&mut self, clip: usize, now: f64, soft: bool) {
        let looping = self.lib.clips[clip].kind == "loop";
        self.start(Playing {
            clip,
            looping,
            start: now,
            soft,
            order: None,
            then: None,
        });
    }

    fn start(&mut self, playing: Playing) {
        self.epoch += 1;
        self.target.store(0, Ordering::Relaxed);
        self.buffer.clear();
        if let Some(tx) = &self.tx {
            let _ = tx.send(Cmd::Play {
                epoch: self.epoch,
                clip: playing.clip,
                looping: playing.looping,
                order: playing.order.clone(),
            });
        }
        self.playing = Some(playing);
    }

    /// Rời clip lặp đang phát để sang `next` (None = clip lặp hợp trạng thái).
    /// Đang ở gần tư thế hub thì chuyển ngay; còn không thì tua nhanh về hub theo đường ngắn hơn
    /// (lùi về đầu clip hoặc tiến tới cuối), để clip sau bắt đầu mà không lộ bóng mờ của tư thế cũ.
    fn leave_loop(&mut self, next: Option<usize>, now: f64) {
        let target = next.unwrap_or_else(|| self.base_loop());
        let Some(p) = self.playing.as_ref().filter(|p| p.looping) else {
            return self.switch(target, now);
        };
        let clip = p.clip;
        let dist = &self.lib.clips[clip].hub_dist;
        let k = self.shown_frame;
        if self.shown_epoch != self.epoch || dist.len() <= k || dist[k] <= NEAR_HUB {
            return self.switch(target, now);
        }
        let path = return_path(dist, k, (RETURN_SECS * self.lib.fps as f64).ceil() as usize);
        self.start(Playing {
            clip,
            looping: false,
            start: now,
            soft: false,
            order: Some(Arc::new(path)),
            then: next,
        });
    }

    fn current_is_once(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| !p.looping)
    }

    /// Đang tua về hub: đổi clip sẽ phát sau đó (việc mới nhất thắng).
    fn retarget_return(&mut self, clip: usize) -> bool {
        match self.playing.as_mut().filter(|p| p.returning()) {
            Some(p) => {
                p.then = Some(clip);
                true
            }
            None => false,
        }
    }

    /// Phát một clip một lần: ngay nếu đang lặp, không thì xếp hàng sau clip đang chạy.
    pub fn request(&mut self, id: &str, now: f64) -> bool {
        let Some(clip) = self.lib.find(id) else {
            return false;
        };
        self.last_activity = now;
        let replace_soft = self
            .playing
            .as_ref()
            .is_some_and(|p| p.soft && now - p.start < SOFT_REPLACE_SECS);
        if self.retarget_return(clip) {
            return true;
        }
        if replace_soft {
            self.switch(clip, now);
        } else if self.current_is_once() {
            self.queued = Some(clip);
        } else {
            self.leave_loop(Some(clip), now);
        }
        true
    }

    /// Cảm xúc từ thẻ của LLM. Không xếp hàng: đang có động tác khác thì bỏ qua.
    pub fn on_emotion(&mut self, emotion: &str, now: f64) {
        if self.current_is_once() || self.queued.is_some() || now < self.hold_emotions_until {
            return;
        }
        if let Some(&t) = self.emotion_played.get(emotion)
            && now - t < self.def.emotion_cooldown as f64
        {
            return;
        }
        let Some(ids) = self.def.emotions.get(emotion) else {
            return;
        };
        let Some(clip) = self.pick(ids) else { return };
        self.emotion_played.insert(emotion.to_owned(), now);
        self.last_activity = now;
        self.leave_loop(Some(clip), now);
        if let Some(p) = self.playing.as_mut().filter(|p| p.clip == clip) {
            p.soft = true;
        }
    }

    pub fn on_action(&mut self, tag: &str, now: f64) {
        if let Some(id) = self.def.actions.get(tag).cloned() {
            self.request(&id, now);
        }
    }

    /// Thời gian nảy ngực trước khi diễn clip phản ứng.
    pub const CHEST_BOUNCE_SECS: f64 = 1.1;

    pub fn on_poke(&mut self, region: Region, spam: bool, now: f64) {
        if region == Region::Chest && !spam {
            // ngực nảy ngay trên khung đang hiện; clip phản ứng diễn sau khi nảy xong
            self.last_activity = now;
            self.hold_emotions_until = now + Self::CHEST_BOUNCE_SECS + 0.3;
            if let Some(clip) = self.pick(&self.def.poke_chest) {
                self.delayed = Some((now + Self::CHEST_BOUNCE_SECS, clip));
            }
            return;
        }
        let ids = if spam && !self.def.poke_spam.is_empty() {
            &self.def.poke_spam
        } else if region == Region::Head {
            &self.def.poke_head
        } else {
            &self.def.poke_body
        };
        let Some(clip) = self.pick(ids) else { return };
        self.last_activity = now;
        if self.retarget_return(clip) {
            return;
        }
        if self.current_is_once() {
            // đang dỗi/vẫy tay… thì chỉ nhớ phản ứng mới nhất
            self.queued = Some(clip);
        } else {
            self.leave_loop(Some(clip), now);
        }
    }

    pub fn greet(&mut self, now: f64) -> bool {
        let id = self.def.greet.clone();
        self.request(&id, now)
    }

    /// Phát clip tạm biệt (ngắt mọi thứ); trả về số giây đến khi xong.
    pub fn goodbye(&mut self, now: f64) -> Option<f64> {
        let clip = self.lib.find(&self.def.goodbye)?;
        self.queued = None;
        self.switch(clip, now);
        Some(self.lib.clips[clip].frames as f64 / self.lib.fps as f64)
    }

    pub fn set_speaking(&mut self, speaking: bool, now: f64) {
        if speaking {
            self.last_activity = now;
        }
        self.speaking = speaking;
    }

    pub fn set_thinking(&mut self, thinking: bool, now: f64) {
        if thinking {
            self.last_activity = now;
        }
        self.thinking = thinking;
    }

    // ----- mỗi khung hình ----------------------------------------------------

    pub fn update(&mut self, ctx: &egui::Context, now: f64) {
        self.start_thread(ctx);
        if self.playing.is_none() {
            let base = self.base_loop();
            self.last_activity = now;
            self.switch(base, now);
        }

        if let Some((at, clip)) = self.delayed
            && now >= at
        {
            self.delayed = None;
            let id = self.lib.clips[clip].id.clone();
            self.request(&id, now);
        }

        // Chọn clip tiếp theo khi clip một lần chạy xong / khi clip lặp không còn hợp trạng thái
        let fps = self.lib.fps as f64;
        let (clip, looping, start, len, then) = {
            let p = self.playing.as_ref().unwrap();
            (p.clip, p.looping, p.start, p.len(&self.lib) as u64, p.then)
        };
        let elapsed_frames = ((now - start) * fps).max(0.0) as u64;
        if !looping && elapsed_frames >= len {
            let next = then
                .or_else(|| self.queued.take())
                .unwrap_or_else(|| self.base_loop());
            self.switch(next, now);
        } else if looping {
            if let Some(q) = self.queued.take() {
                self.leave_loop(Some(q), now);
            } else {
                let base = self.base_loop();
                let idle = self.lib.find(&self.def.idle);
                if base != clip {
                    self.leave_loop(None, now);
                } else if Some(clip) == idle && !self.speaking && !self.thinking {
                    let sleepy = self.lib.find(&self.def.sleepy);
                    if let Some(sleepy) =
                        sleepy.filter(|_| now - self.last_activity > self.def.sleepy_after as f64)
                    {
                        // gà gật, rồi lại thử sau 40 giây nữa
                        self.last_activity = now - self.def.sleepy_after as f64 + 40.0;
                        self.switch(sleepy, now);
                    } else if now >= self.next_extra {
                        self.schedule_extra(now);
                        if let Some(extra) = self.pick(&self.def.idle_extra.clone()) {
                            self.switch(extra, now);
                        }
                    }
                }
            }
        }

        // Nhận khung đã giải mã
        if let Some(rx) = &self.rx {
            while let Ok(d) = rx.try_recv() {
                if d.epoch == self.epoch {
                    self.buffer.push_back(d);
                }
            }
        }
        let p = self.playing.as_ref().unwrap();
        let mut want = ((now - p.start) * fps).max(0.0) as u64;
        if !p.looping {
            want = want.min(p.len(&self.lib) as u64 - 1);
        }
        self.target.store(want, Ordering::Relaxed);

        let mut show: Option<Decoded> = None;
        while self.buffer.front().is_some_and(|d| d.seq <= want) {
            show = self.buffer.pop_front();
        }
        if let Some(d) = show {
            if let Some(image) = d.image {
                if self.shown_epoch != self.epoch && self.tex.is_some() && self.def.crossfade > 0.0
                {
                    // khung đầu của clip mới: khung cũ chuyển sang texture mờ dần
                    std::mem::swap(&mut self.tex, &mut self.prev_tex);
                    self.fade_start = now;
                }
                match &mut self.tex {
                    Some(t) => t.set(image, TextureOptions::LINEAR),
                    None => {
                        self.tex =
                            Some(ctx.load_texture("video-frame", image, TextureOptions::LINEAR))
                    }
                }
                self.mask = d.mask;
            }
            self.shown_epoch = self.epoch;
            self.shown_frame = d.frame;
        }
    }

    /// Giây tới lần vẽ lại cần thiết: lúc khung video kế tiếp tới hạn, hoặc ngay khi đang mờ chuyển giữa hai clip.
    pub fn next_repaint_in(&self, now: f64) -> f64 {
        let fps = self.lib.fps.max(1.0) as f64;
        if self.def.crossfade > 0.0 && now - self.fade_start < self.def.crossfade as f64 {
            return 1.0 / 60.0;
        }
        let Some(p) = &self.playing else {
            return 1.0 / fps;
        };
        let t = (now - p.start).max(0.0) * fps;
        // +1 ms để chắc chắn đã sang khung mới khi thức dậy
        ((t.floor() + 1.0 - t) / fps + 0.001).clamp(0.002, 1.0 / fps + 0.001)
    }

    /// Vẽ khung hiện tại. `mesh` dựng lưới phủ cả canvas cho một texture với màu tint
    /// (avatar lo phần biến dạng: nảy khi bị chọc, ngực rung).
    pub fn paint(&self, painter: &Painter, now: f64, mesh: &dyn Fn(TextureId, Color32) -> Mesh) {
        let fade = if self.def.crossfade > 0.0 {
            ((now - self.fade_start) as f32 / self.def.crossfade).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let draw = |tex: &TextureHandle, alpha: f32| {
            let a = (alpha * 255.0).round() as u8;
            painter.add(Shape::mesh(mesh(
                tex.id(),
                Color32::from_rgba_premultiplied(a, a, a, a),
            )));
        };
        // khung mới vẽ đậm bên dưới, khung cũ mờ dần phía trên: không có lúc nào nhân vật bị trong suốt
        if let Some(tex) = &self.tex {
            draw(tex, 1.0);
        }
        if fade < 1.0
            && let Some(prev) = &self.prev_tex
        {
            draw(prev, 1.0 - fade);
        }
    }

    /// Toạ độ canvas -> vùng trên nhân vật theo khung đang hiện.
    pub fn hit(&self, x: f32, y: f32) -> Option<Region> {
        if !self.mask.at(x, y) {
            return None;
        }
        let inside = |r: Option<[f32; 4]>| {
            r.is_some_and(|[rx, ry, rw, rh]| x >= rx && x < rx + rw && y >= ry && y < ry + rh)
        };
        if inside(self.chest_region) {
            Some(Region::Chest)
        } else if inside(self.head_region) {
            Some(Region::Head)
        } else {
            Some(Region::Body)
        }
    }
}

/// Các khung để tua nhanh từ khung `k` về tư thế hub trong khoảng `steps` khung:
/// đi tới khung gần hub gần nhất (lùi hoặc tiến, đường nào ngắn hơn), bỏ bớt khung cho đủ nhanh.
fn return_path(dist: &[f32], k: usize, steps: usize) -> Vec<usize> {
    let n = dist.len();
    let back = (0..k).rev().find(|&j| dist[j] <= NEAR_HUB).unwrap_or(0);
    let fwd = (k + 1..n).find(|&j| dist[j] <= NEAR_HUB).unwrap_or(n - 1);
    let (to, span) = if k - back <= fwd - k {
        (back, k - back)
    } else {
        (fwd, fwd - k)
    };
    let steps = steps.clamp(2, span.max(2));
    (1..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            (k as f32 + (to as f32 - k as f32) * t).round() as usize
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_path_takes_the_shorter_way_to_the_hub() {
        // 0..=9 gần hub, 10..=89 xa, 90..=99 gần hub
        let dist: Vec<f32> = (0..100)
            .map(|i| if (10..90).contains(&i) { 12.0 } else { 1.0 })
            .collect();
        let p = return_path(&dist, 30, 11);
        assert_eq!(p.len(), 11);
        assert_eq!(*p.last().unwrap(), 9);
        assert!(p.windows(2).all(|w| w[0] >= w[1]));
        let p = return_path(&dist, 80, 11);
        assert_eq!(*p.last().unwrap(), 90);
        assert!(p.windows(2).all(|w| w[0] <= w[1]));
        // gần đích: không tua quá số khung còn lại
        assert_eq!(return_path(&dist, 12, 11), vec![11, 10, 9]);
    }

    #[test]
    fn mask_marks_opaque_cells_and_neighbours() {
        let (w, h) = (16usize, 16usize);
        let mut px = vec![Color32::TRANSPARENT; w * h];
        // một điểm đục ở (9, 9) -> ô (2, 2) (mặt nạ lấy mẫu cột lẻ, hàng lẻ)
        px[9 * w + 9] = Color32::WHITE;
        let m = FrameMask::build([w, h], &px);
        assert!(m.at(9.0, 9.0));
        assert!(m.at(13.0, 9.0)); // ô bên cạnh (nới rộng)
        assert!(!m.at(1.0, 1.0));
    }

    #[test]
    fn built_character_decodes_if_present() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/characters/nami_video");
        let Ok(m) = Manifest::load(&dir) else { return };
        let lib = VideoLib::new(dir, m);
        let idle = lib.find("idle_breathe").expect("idle_breathe");
        let (size, rgba) = lib.decode(idle, 0).expect("decode");
        assert_eq!([size[0] as f32, size[1] as f32], lib.canvas);
        assert_eq!(rgba.len(), size[0] * size[1] * 4);
        assert!(
            rgba.chunks_exact(4)
                .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
        );
        assert!(
            rgba.chunks_exact(4).any(|p| p[3] == 0) && rgba.chunks_exact(4).any(|p| p[3] == 255)
        );
    }

    /// cargo test --release -- --ignored --nocapture decode_speed
    #[test]
    #[ignore]
    fn decode_speed() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/characters/nami_video");
        let lib = VideoLib::new(dir.clone(), Manifest::load(&dir).expect("nami_video"));
        let clip = lib.find("dance_short").unwrap();
        let n = lib.clips[clip].frames;
        let (mut dec, mut mask) = (0.0, 0.0);
        for i in 0..n {
            let t = std::time::Instant::now();
            let (size, px) = decode_webp(&lib.read(clip, i).unwrap()).unwrap();
            dec += t.elapsed().as_secs_f64();
            let t = std::time::Instant::now();
            let _ = FrameMask::build(size, &px);
            mask += t.elapsed().as_secs_f64();
        }
        let (dec, mask) = (dec * 1000.0 / n as f64, mask * 1000.0 / n as f64);
        println!(
            "giải mã {dec:.2} ms + mặt nạ {mask:.2} ms mỗi khung = {:.0}% một nhân ở {} fps",
            (dec + mask) * lib.fps as f64 / 10.0,
            lib.fps
        );
    }
}
