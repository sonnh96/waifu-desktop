//! Ứng dụng chính: cửa sổ trong suốt chứa avatar, bong bóng thoại, ô chat.

use crate::avatar::{Avatar, Emotion};
use crate::character::{self, CharacterSource, PersonaLines, Region};
use crate::config::{self, AppConfig, LlmConfig, Provider};
use crate::i18n::{Lang, Texts, fill};
use crate::llm::{self, ChatJob, ChatMessage, LlmEvent, Piece, Role, TagParser};
use crate::platform::{Keep, Platform};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Id, Key, Margin, Order, Pos2, Rect, RichText,
    Sense, Stroke, Vec2, pos2, vec2,
};
use std::path::PathBuf;
use std::time::Duration;

/// Vùng trống phía trên nhân vật cho bong bóng thoại (được phép nằm ngoài màn hình khi kéo nhân vật lên cao).
pub const BUBBLE_ZONE: f32 = 150.0;
/// Chiều cao ô chat; ô chat nằm đè lên chân nhân vật, không chiếm thêm chỗ.
pub const INPUT_ZONE: f32 = 52.0;
pub const MIN_WIDTH: f32 = 320.0;

/// Kích thước cửa sổ cần cho một nhân vật ở tỉ lệ cho trước: đáy cửa sổ là chân nhân vật.
pub fn window_size(canvas: Vec2, scale: f32) -> Vec2 {
    let avatar = canvas * scale;
    vec2((avatar.x + 60.0).max(MIN_WIDTH), BUBBLE_ZONE + avatar.y)
}

#[derive(Default)]
struct Bubble {
    text: String,
    /// số ký tự đã hiện (hiệu ứng chữ chạy)
    revealed: f32,
    /// đã nhận đủ chữ chưa
    complete: bool,
    done_at: Option<f64>,
    visible: bool,
    thinking: bool,
    error: bool,
    /// (vị trí ký tự, cảm xúc/động tác): đổi biểu cảm đúng lúc chữ chạy tới
    marks: Vec<(usize, Cue)>,
}

#[derive(Clone)]
enum Cue {
    Emotion(Emotion),
    Action(String),
}

impl Bubble {
    fn total(&self) -> usize {
        self.text.chars().count()
    }

    fn reset(&mut self, thinking: bool) {
        *self = Bubble {
            visible: true,
            thinking,
            ..Default::default()
        };
    }
}

pub struct CompanionApp {
    cfg: AppConfig,
    cfg_path: PathBuf,
    avatar: Avatar,
    platform: Platform,

    history: Vec<ChatMessage>,
    job: Option<ChatJob>,
    parser: TagParser,
    /// câu trả lời đang nhận (giữ cả thẻ cảm xúc để đưa lại vào lịch sử)
    reply_raw: String,

    bubble: Bubble,
    input: String,
    chat_open: bool,
    focus_input: bool,

    passthrough: Option<bool>,
    last_hover_avatar: f64,
    recent_pokes: Vec<f64>,
    always_on_top: bool,
    greeted: bool,
    startup_notes: Vec<String>,
    /// Đang diễn động tác tạm biệt: đóng cửa sổ lúc này
    quit_at: Option<f64>,
    /// Người dùng nhờ làm động tác này; diễn khi câu trả lời bắt đầu nếu mô hình không tự chèn thẻ
    intent: Option<String>,
    /// Ghi scale vào config.toml lúc này (gom nhiều lần lăn chuột thành một lần ghi)
    save_scale_at: Option<f64>,
    /// Danh sách nhân vật (đọc lại mỗi lần mở menu)
    characters: Vec<(String, String)>,
    /// lúc đổi cỡ cửa sổ gần nhất (đợi cửa sổ đổi xong mới kiểm tra lại cỡ)
    last_resize: f64,
    ime: ImeOrder,
    /// chiều cao bong bóng ở khung trước (để đẩy bong bóng xuống khi mép trên cửa sổ ra ngoài màn hình)
    bubble_h: f32,
    /// đã kéo cửa sổ vào màn hình sau khi mở app (vị trí nhớ từ lần trước có thể đã ở ngoài)
    placed: bool,
    /// WAIFU_STATS=1: (lúc bắt đầu đếm, số khung đã vẽ, tổng thời gian ui())
    stats: Option<(f64, u32, f64)>,
    /// Bảng cài đặt AI đang mở: bản nháp, chỉ áp dụng khi bấm Lưu
    settings: Option<LlmConfig>,
    show_key: bool,
}

/// Sửa sự kiện bộ gõ (IME) cho tiếng Việt trên macOS.
///
/// Bộ gõ Telex/VNI của macOS giữ chữ đang gõ ở dạng "đang soạn" (gạch chân); nhấn dấu cách thì nó chốt chữ
/// (`Commit("xin")`) nhưng chính phím cách bị bộ gõ nuốt mất: app chỉ nhận được sự kiện NHẢ phím, không có sự kiện
/// nhấn và không có chữ " " (xem `WAIFU_LOG_IME`). Kết quả là "xin" + cách + "chào" thành "xinchào".
/// Ở đây: phím được nhả ngay sau khi chốt chữ mà app chưa thấy lúc nhấn thì coi là bị nuốt, và được trả lại sau chữ
/// đã chốt: dấu cách/dấu câu thành chữ, Enter thành phím Enter (một lần Enter vừa chốt chữ vừa gửi, như app khác).
/// Thêm vào đó, chữ thường và Enter tới trong lúc đang soạn được giữ lại tới khi chốt xong, để không chen vào giữa.
#[derive(Default)]
pub struct ImeOrder {
    composing: bool,
    held: Vec<egui::Event>,
    held_since: f64,
    /// vừa chốt chữ, chưa có phím nào được nhấn sau đó
    just_committed: bool,
    /// các phím app đã thấy sự kiện nhấn (chưa nhả)
    down: Vec<Key>,
    log: bool,
}

impl ImeOrder {
    /// Giữ quá lâu mà bộ gõ không chốt thì trả lại sự kiện, để không mất phím nào.
    const MAX_HOLD_SECS: f64 = 0.4;

    pub fn new() -> Self {
        Self {
            log: std::env::var_os("WAIFU_LOG_IME").is_some(),
            ..Default::default()
        }
    }

    fn holds(ev: &egui::Event) -> bool {
        matches!(
            ev,
            egui::Event::Text(_)
                | egui::Event::Key {
                    key: Key::Enter,
                    ..
                }
        )
    }

    /// Chữ mà phím bị bộ gõ nuốt lẽ ra đã gõ ra.
    fn swallowed_text(key: Key) -> Option<String> {
        if key == Key::Space {
            return Some(" ".into());
        }
        let sym = key.symbol_or_name();
        let mut chars = sym.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_alphanumeric() => Some(c.to_string()),
            _ => None,
        }
    }

    pub fn fix(&mut self, events: Vec<egui::Event>, now: f64) -> Vec<egui::Event> {
        let mut out = Vec::with_capacity(events.len() + self.held.len());
        for ev in events {
            if self.log
                && matches!(
                    ev,
                    egui::Event::Ime(_) | egui::Event::Text(_) | egui::Event::Key { .. }
                )
            {
                log::warn!("ime-log composing={} {:?}", self.composing, ev);
            }
            match &ev {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    self.composing = !text.is_empty();
                    if self.composing {
                        self.just_committed = false;
                    }
                    out.push(ev);
                    if !self.composing {
                        out.append(&mut self.held);
                    }
                }
                egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    self.composing = false;
                    // Bộ gõ tiếng Nhật dùng Enter để chốt chữ đã đổi sang kana/kanji; Enter đó không được gửi tin nhắn.
                    // Chỉ bộ gõ tiếng Việt mới nuốt phím cách/dấu câu/Enter cần trả lại.
                    self.just_committed = !text.chars().any(is_cjk);
                    out.push(ev);
                    out.append(&mut self.held);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    self.just_committed = false;
                    if !self.down.contains(key) {
                        self.down.push(*key);
                    }
                    let _ = modifiers;
                    if self.composing && Self::holds(&ev) {
                        if self.held.is_empty() {
                            self.held_since = now;
                        }
                        self.held.push(ev);
                    } else {
                        out.push(ev);
                    }
                }
                egui::Event::Key {
                    key,
                    pressed: false,
                    modifiers,
                    physical_key,
                    ..
                } => {
                    let seen = self
                        .down
                        .iter()
                        .position(|k| k == key)
                        .map(|i| self.down.swap_remove(i));
                    // chữ cái cuối của từ (cũng bị bộ gõ nuốt) có thể được nhả sau khi chốt: không tính
                    let restorable = *key == Key::Enter || Self::swallowed_text(*key).is_some();
                    if seen.is_none()
                        && restorable
                        && self.just_committed
                        && !modifiers.command
                        && !modifiers.ctrl
                    {
                        // phím này đã bị bộ gõ dùng để chốt chữ: trả nó lại
                        self.just_committed = false;
                        if *key == Key::Enter {
                            out.push(egui::Event::Key {
                                key: Key::Enter,
                                physical_key: *physical_key,
                                pressed: true,
                                repeat: false,
                                modifiers: *modifiers,
                            });
                        } else if let Some(t) = Self::swallowed_text(*key) {
                            out.push(egui::Event::Text(t));
                        }
                    }
                    out.push(ev);
                }
                _ if self.composing && Self::holds(&ev) => {
                    if self.held.is_empty() {
                        self.held_since = now;
                    }
                    self.held.push(ev);
                }
                _ => out.push(ev),
            }
        }
        if !self.held.is_empty() && now - self.held_since > Self::MAX_HOLD_SECS {
            self.composing = false;
            out.append(&mut self.held);
        }
        out
    }

    pub fn composing(&self) -> bool {
        self.composing
    }
}

/// `limit` tin gần nhất gửi cho mô hình, bắt đầu bằng một tin của người dùng (API Anthropic từ chối lịch sử mở đầu
/// bằng tin của trợ lý: cắt đúng 20 tin từ một hội thoại 21 tin sẽ rơi vào trường hợp đó).
fn context_window(history: &[ChatMessage], limit: usize) -> &[ChatMessage] {
    let mut start = history.len().saturating_sub(limit);
    while history.get(start).is_some_and(|m| m.role != Role::User) {
        start += 1;
    }
    &history[start.min(history.len())..]
}

/// Kana, kanji và dấu câu tiếng Nhật.
fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x30FF   // dấu câu CJK, hiragana, katakana
        | 0x3400..=0x4DBF // kanji mở rộng A
        | 0x4E00..=0x9FFF // kanji
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFFEF // chữ toàn khổ, katakana nửa khổ
    )
}

pub const MIN_SCALE: f32 = 0.2;
pub const MAX_SCALE: f32 = 2.0;

impl CompanionApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: AppConfig,
        cfg_path: PathBuf,
        source: CharacterSource,
        startup_notes: Vec<String>,
    ) -> Self {
        crate::fonts::install(&cc.egui_ctx);
        // Cmd/Ctrl + / - dùng để phóng to nhân vật, không phóng cả giao diện egui
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_visuals(egui::Visuals::light());
        let platform = Platform::new(cc, &cfg);
        let always_on_top = cfg.always_on_top;
        Self {
            avatar: Avatar::new(source),
            platform,
            cfg,
            cfg_path,
            history: Vec::new(),
            job: None,
            parser: TagParser::default(),
            reply_raw: String::new(),
            bubble: Bubble::default(),
            input: String::new(),
            chat_open: false,
            focus_input: false,
            passthrough: None,
            last_hover_avatar: -10.0,
            recent_pokes: Vec::new(),
            always_on_top,
            greeted: false,
            startup_notes,
            quit_at: None,
            intent: None,
            save_scale_at: None,
            characters: Vec::new(),
            last_resize: -10.0,
            ime: ImeOrder::new(),
            bubble_h: 40.0,
            placed: false,
            stats: std::env::var_os("WAIFU_STATS").map(|_| (0.0, 0, 0.0)),
            settings: None,
            show_key: false,
        }
    }

    // ----- lời thoại -------------------------------------------------------

    fn t(&self) -> &'static Texts {
        self.cfg.language.t()
    }

    /// Câu thoại có sẵn của nhân vật bằng ngôn ngữ đang chọn.
    fn persona(&self) -> PersonaLines {
        let def = &self.avatar.src.def;
        def.persona.for_lang(self.cfg.language, &def.name)
    }

    fn set_language(&mut self, lang: Lang, now: f64) {
        if lang == self.cfg.language {
            return;
        }
        self.cfg.language = lang;
        if let Err(e) =
            config::save_top_level(&self.cfg_path, "language", &format!("\"{}\"", lang.code()))
        {
            log::warn!("không ghi được config.toml: {e}");
        }
        // chào lại bằng ngôn ngữ mới (câu trả lời đang chạy dở bằng ngôn ngữ cũ thì bỏ)
        if let Some(job) = self.job.take() {
            job.cancel();
            self.finish_reply();
        }
        let greeting = self.persona().greeting;
        if !greeting.is_empty() {
            self.say_local(&format!("[happy] {greeting}"), now, false);
        }
    }

    /// Hiện một câu thoại có sẵn (có thể chứa thẻ cảm xúc), không gọi LLM.
    fn say_local(&mut self, line: &str, now: f64, error: bool) {
        self.bubble.reset(false);
        self.bubble.error = error;
        let mut parser = TagParser::with_actions(self.avatar.action_tags());
        let mut out = Vec::new();
        parser.push(line, &mut out);
        parser.finish(&mut out);
        self.apply_pieces(out, now);
        self.bubble.complete = true;
    }

    fn apply_pieces(&mut self, pieces: Vec<Piece>, now: f64) {
        for p in pieces {
            match p {
                Piece::Text(t) => {
                    if !t.trim().is_empty() {
                        // mô hình không chèn thẻ hành động cho động tác được nhờ: tự diễn
                        if let Some(a) = self.intent.take() {
                            self.cue(Cue::Action(a), now);
                        }
                    }
                    self.bubble.text.push_str(&t);
                    self.bubble.thinking = false;
                }
                Piece::Emotion(e) => self.cue(Cue::Emotion(e), now),
                Piece::Action(a) => {
                    self.intent = None;
                    self.cue(Cue::Action(a), now);
                }
            }
        }
    }

    /// Cảm xúc/động tác: làm ngay nếu chưa có chữ nào, không thì đợi chữ chạy tới.
    fn cue(&mut self, cue: Cue, now: f64) {
        let at = self.bubble.total();
        if at == 0 {
            self.run_cue(cue, now);
        } else {
            self.bubble.marks.push((at, cue));
        }
    }

    fn run_cue(&mut self, cue: Cue, now: f64) {
        match cue {
            Cue::Emotion(e) => self.avatar.set_emotion(e, now, 8.0),
            Cue::Action(a) => self.avatar.action(&a, now),
        }
    }

    fn send_message(&mut self, ctx: &egui::Context, now: f64) {
        let text = self.input.trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.input.clear();
        if let Some(job) = self.job.take() {
            job.cancel();
            self.finish_reply();
        }
        self.history.push(ChatMessage {
            role: Role::User,
            content: text,
        });
        let messages = context_window(&self.history, self.cfg.llm.history_limit).to_vec();
        let catalog = self.avatar.action_catalog();
        let actions: Vec<String> = catalog.iter().map(|(t, _)| t.clone()).collect();
        self.intent = self
            .history
            .last()
            .and_then(|m| llm::detect_action(&m.content, &actions));
        let system = format!(
            "{}{}{}{}",
            self.persona().system_prompt.trim(),
            llm::EMOTION_INSTRUCTIONS,
            llm::action_instructions(&catalog),
            self.t().reply_rule,
        );
        self.parser = TagParser::with_actions(actions);
        self.reply_raw.clear();
        self.bubble.reset(true);
        self.avatar.set_emotion(Emotion::Neutral, now, 0.0);
        self.job = Some(llm::start_chat(
            self.cfg.llm.clone(),
            system,
            messages,
            self.cfg.language,
            ctx.clone(),
        ));
    }

    fn finish_reply(&mut self) {
        let reply = self.reply_raw.trim();
        if !reply.is_empty() {
            self.history.push(ChatMessage {
                role: Role::Assistant,
                content: reply.to_owned(),
            });
        }
        self.reply_raw.clear();
    }

    fn poll_llm(&mut self, now: f64) {
        let Some(job) = &self.job else { return };
        let mut events = Vec::new();
        while let Ok(ev) = job.rx.try_recv() {
            events.push(ev);
        }
        for ev in events {
            match ev {
                LlmEvent::Delta(t) => {
                    self.reply_raw.push_str(&t);
                    let mut out = Vec::new();
                    self.parser.push(&t, &mut out);
                    self.apply_pieces(out, now);
                }
                LlmEvent::Done => {
                    let mut out = Vec::new();
                    self.parser.finish(&mut out);
                    self.apply_pieces(out, now);
                    self.bubble.complete = true;
                    self.bubble.thinking = false;
                    if let Some(a) = self.intent.take() {
                        self.cue(Cue::Action(a), now);
                    }
                    self.finish_reply();
                    self.job = None;
                }
                LlmEvent::Error(err) => {
                    self.job = None;
                    self.reply_raw.clear();
                    // bỏ câu hỏi chưa được trả lời để lần sau gửi lại không bị lệch lượt
                    if matches!(self.history.last(), Some(m) if m.role == Role::User) {
                        self.history.pop();
                    }
                    self.say_local(&format!("[sad] {err}"), now, true);
                    // không gọi được mô hình vẫn làm động tác được nhờ
                    if let Some(a) = self.intent.take() {
                        self.avatar.action(&a, now);
                    }
                }
            }
        }
    }

    fn poke(&mut self, region: Region, now: f64) {
        self.recent_pokes.retain(|t| now - t < 3.0);
        self.recent_pokes.push(now);
        let spam = self.recent_pokes.len() >= 5;
        self.avatar.poke(region, spam, now);
        let persona = self.persona();
        let pool = if spam && !persona.poke_spam.is_empty() {
            &persona.poke_spam
        } else if region == Region::Chest && !persona.poke_chest.is_empty() {
            &persona.poke_chest
        } else if region == Region::Head {
            &persona.poke_head
        } else {
            &persona.poke_body
        };
        if pool.is_empty() || self.job.is_some() {
            return;
        }
        let line = pool[fastrand::usize(..pool.len())].clone();
        self.say_local(&line, now, false);
    }

    // ----- cập nhật bong bóng + nhép miệng ----------------------------------

    fn update_speech(&mut self, now: f64, dt: f32) {
        let total = self.bubble.total();
        if self.bubble.visible && (self.bubble.revealed as usize) < total {
            self.bubble.revealed =
                (self.bubble.revealed + dt * self.cfg.speak_cps).min(total as f32);
            let idx = self.bubble.revealed as usize;
            while self.bubble.marks.first().is_some_and(|(at, _)| *at <= idx) {
                let (_, cue) = self.bubble.marks.remove(0);
                self.run_cue(cue, now);
            }
            let ch = self
                .bubble
                .text
                .chars()
                .nth(idx.min(total.saturating_sub(1)));
            self.avatar.set_speaking(ch, now);
        } else {
            self.avatar.set_speaking(None, now);
        }

        let all_shown = self.bubble.revealed as usize >= total;
        if all_shown {
            for (_, cue) in std::mem::take(&mut self.bubble.marks) {
                self.run_cue(cue, now);
            }
        }
        if self.bubble.visible && self.bubble.complete && all_shown && self.bubble.done_at.is_none()
        {
            self.bubble.done_at = Some(now);
        }
        if let Some(done) = self.bubble.done_at {
            let keep = self.cfg.bubble_seconds as f64 + total as f64 * 0.03;
            if now - done > keep {
                self.bubble.visible = false;
            }
        }
    }

    // ----- giao diện -------------------------------------------------------

    fn draw_bubble(
        &mut self,
        ctx: &egui::Context,
        anchor: Pos2,
        max_w: f32,
        now: f64,
    ) -> Option<Rect> {
        if !self.bubble.visible {
            return None;
        }
        let shown: String = if self.bubble.thinking {
            let dots = ((now * 3.0) as usize % 3) + 1;
            "•".repeat(dots)
        } else {
            self.bubble
                .text
                .chars()
                .take(self.bubble.revealed as usize)
                .collect()
        };
        if shown.is_empty() {
            return None;
        }
        let (fill, stroke) = if self.bubble.error {
            (
                Color32::from_rgb(255, 240, 240),
                Color32::from_rgb(220, 120, 120),
            )
        } else {
            (
                Color32::from_rgba_unmultiplied(255, 255, 255, 245),
                Color32::from_rgb(196, 180, 200),
            )
        };
        let resp = egui::Area::new(Id::unique("bubble"))
            .order(Order::Foreground)
            .fixed_pos(anchor)
            .pivot(Align2::CENTER_BOTTOM)
            .interactable(true)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.5, stroke))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(max_w);
                        egui::ScrollArea::vertical()
                            .max_height(BUBBLE_ZONE - 30.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(shown)
                                        .size(15.0)
                                        .color(Color32::from_rgb(60, 44, 60)),
                                );
                            });
                    });
            });
        Some(resp.response.rect)
    }

    fn draw_input(&mut self, ctx: &egui::Context, area: Rect, now: f64) -> Option<Rect> {
        if !self.chat_open {
            return None;
        }
        let resp = egui::Area::new(Id::unique("chat_input"))
            .order(Order::Foreground)
            .fixed_pos(area.min)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 240))
                    .stroke(Stroke::new(1.5, Color32::from_rgb(160, 210, 190)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(area.width() - 16.0);
                        let hint = fill(self.t().input_hint, &[self.avatar.name()]);
                        let edit = egui::TextEdit::singleline(&mut self.input)
                            .hint_text(hint)
                            .desired_width(f32::INFINITY)
                            .frame(Frame::NONE)
                            .font(egui::TextStyle::Body);
                        let r = ui.add(edit);
                        if self.focus_input {
                            r.request_focus();
                            self.focus_input = false;
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            self.send_message(ui.ctx(), now);
                            r.request_focus();
                        }
                    });
            });
        Some(resp.response.rect)
    }

    /// Bảng cài đặt AI: nhà cung cấp, mô hình, địa chỉ API và API key. Ghi vào mục [llm] của config.toml.
    fn draw_settings(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        width: f32,
        now: f64,
    ) -> Option<Rect> {
        let mut draft = self.settings.take()?;
        let t = self.t();
        let (mut save, mut cancel) = (false, false);
        let resp = egui::Area::new(Id::unique("ai_settings"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(255, 255, 255, 248))
                    .stroke(Stroke::new(1.5, Color32::from_rgb(160, 210, 190)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(width - 20.0);
                        ui.label(RichText::new(t.settings).strong());
                        ui.add_space(4.0);
                        egui::Grid::new("ai_settings_grid")
                            .num_columns(2)
                            .spacing([8.0, 6.0])
                            .show(ui, |ui| {
                                ui.label(t.provider);
                                let before = draft.provider;
                                egui::ComboBox::from_id_salt("provider")
                                    .selected_text(draft.provider.label())
                                    .show_ui(ui, |ui| {
                                        for p in Provider::ALL {
                                            ui.selectable_value(&mut draft.provider, p, p.label());
                                        }
                                    });
                                if draft.provider != before {
                                    // key của nhà cung cấp cũ không gửi sang nhà cung cấp mới
                                    let (url, model, env) = draft.provider.defaults();
                                    draft.base_url = url.into();
                                    draft.model = model.into();
                                    draft.api_key_env = env.into();
                                    draft.api_key.clear();
                                }
                                ui.end_row();

                                ui.label(t.model);
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.model)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.end_row();

                                ui.label(t.base_url);
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.base_url)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.end_row();

                                ui.label(t.api_key);
                                let hint = if draft.api_key_env.is_empty() {
                                    String::new()
                                } else {
                                    fill(t.api_key_hint, &[&draft.api_key_env])
                                };
                                ui.add(
                                    egui::TextEdit::singleline(&mut draft.api_key)
                                        .password(!self.show_key)
                                        .hint_text(hint)
                                        .desired_width(f32::INFINITY),
                                );
                                ui.end_row();
                            });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.show_key, t.show_key);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    save = ui.button(t.save).clicked();
                                    cancel = ui.button(t.cancel).clicked();
                                },
                            );
                        });
                    });
            });
        if save {
            draft.api_key = draft.api_key.trim().to_owned();
            draft.model = draft.model.trim().to_owned();
            draft.base_url = draft.base_url.trim().to_owned();
            self.cfg.llm = draft;
            match config::save_llm(&self.cfg_path, &self.cfg.llm) {
                Ok(()) => self.say_local(t.saved, now, false),
                Err(e) => {
                    self.say_local(&format!("[sad] {}", fill(t.save_failed, &[&e])), now, true)
                }
            }
        } else if !cancel && !ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.settings = Some(draft);
        }
        Some(resp.response.rect)
    }

    fn context_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if ui
            .button(if self.chat_open {
                self.t().chat_close
            } else {
                self.t().chat_open
            })
            .clicked()
        {
            self.toggle_chat(&ctx);
            ui.close();
        }
        if ui.button(self.t().clear_chat).clicked() {
            self.history.clear();
            if let Some(job) = self.job.take() {
                job.cancel();
            }
            self.bubble.visible = false;
            ui.close();
        }
        ui.menu_button(self.t().switch_character, |ui| {
            let list = std::mem::take(&mut self.characters);
            for (folder, name) in &list {
                let label = if name.eq_ignore_ascii_case(folder) {
                    name.clone()
                } else {
                    format!("{name}  ({folder})")
                };
                if ui.radio(self.cfg.character == *folder, label).clicked() {
                    let folder = folder.clone();
                    self.switch_character(&ctx, &folder);
                    ui.close();
                }
            }
            self.characters = list;
        });
        ui.menu_button(self.t().language, |ui| {
            for lang in Lang::ALL {
                if ui
                    .radio(self.cfg.language == lang, lang.native_name())
                    .clicked()
                {
                    let now = ctx.input(|i| i.time);
                    self.set_language(lang, now);
                    ui.close();
                }
            }
        });
        let mut scale = self.cfg.scale;
        ui.horizontal(|ui| {
            if ui.button("➖").on_hover_text(self.t().zoom_out).clicked() {
                scale /= 1.1;
            }
            ui.add(
                egui::Slider::new(&mut scale, MIN_SCALE..=MAX_SCALE)
                    .logarithmic(true)
                    .show_value(false),
            )
            .on_hover_text(self.t().size);
            if ui.button("➕").on_hover_text(self.t().zoom_in).clicked() {
                scale *= 1.1;
            }
        });
        if scale != self.cfg.scale {
            let now = ctx.input(|i| i.time);
            self.set_scale(&ctx, scale, now);
        }
        let always_on_top = self.t().always_on_top;
        if ui
            .checkbox(&mut self.always_on_top, always_on_top)
            .changed()
        {
            let level = if self.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
        }
        if ui.button(self.t().settings).clicked() {
            self.settings = Some(self.cfg.llm.clone());
            self.show_key = false;
            ui.close();
        }
        if ui.button(self.t().open_config).clicked() {
            let dir = self
                .cfg_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(config::config_dir);
            Platform::open_folder(&dir);
            ui.close();
        }
        ui.separator();
        ui.label(
            RichText::new(format!(
                "{} · {} · {}",
                self.avatar.name(),
                self.cfg.llm.provider.code(),
                self.cfg.llm.model
            ))
            .small()
            .weak(),
        );
        if ui.button(self.t().quit).clicked() {
            let now = ctx.input(|i| i.time);
            match self.avatar.goodbye(now) {
                // nhân vật video vẫy tay tạm biệt rồi mới đóng
                Some(secs) if self.quit_at.is_none() => {
                    self.quit_at = Some(now + secs.min(6.0));
                    if let Some(job) = self.job.take() {
                        job.cancel();
                    }
                    self.chat_open = false;
                    self.say_local(self.t().goodbye, now, false);
                }
                _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
            ui.close();
        }
    }

    // ----- kích thước + đổi nhân vật ---------------------------------------

    /// Đổi cỡ cửa sổ cho vừa nhân vật, giữ nguyên chỗ chân nhân vật đứng trên màn hình.
    fn resize_window(&mut self, ctx: &egui::Context, old_size: Vec2) {
        let size = window_size(self.avatar.canvas(), self.cfg.scale);
        if size == old_size {
            return;
        }
        self.last_resize = ctx.input(|i| i.time);
        // macOS: đổi cỡ và dời ngay một lần (không bị chặn ở thanh menu); lệnh egui bên dưới chỉ cập nhật giới hạn cỡ
        let moved = self.platform.resize(size, self.keep());
        let cmds = [
            egui::ViewportCommand::MinInnerSize(size.min(old_size)),
            egui::ViewportCommand::MaxInnerSize(size.max(old_size)),
            egui::ViewportCommand::InnerSize(size),
            egui::ViewportCommand::MinInnerSize(size),
            egui::ViewportCommand::MaxInnerSize(size),
        ];
        for c in cmds {
            ctx.send_viewport_cmd(c);
        }
        if moved {
            return;
        }
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            let d = old_size - size;
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                outer.min + vec2(d.x * 0.5, d.y),
            ));
        }
    }

    /// Phần cửa sổ phải còn trong màn hình, theo cỡ cửa sổ ứng với `self.cfg.scale`.
    fn keep(&self) -> Keep {
        let scale = self.cfg.scale;
        let size = window_size(self.avatar.canvas(), scale);
        let avatar = Rect::from_min_size(
            pos2((size.x - self.avatar.canvas().x * scale) * 0.5, BUBBLE_ZONE),
            self.avatar.canvas() * scale,
        );
        Keep {
            avatar,
            head_y: self.avatar.head_top(avatar.min, scale).y,
        }
    }

    /// Tỉ lệ lớn nhất mà nhân vật (từ đỉnh đầu tới chân) còn nằm gọn trong vùng làm việc của màn hình.
    /// Vùng bong bóng phía trên được phép ra ngoài màn hình (macOS tự kéo cửa sổ, xem `Platform::drag`);
    /// trên hệ khác cửa sổ phải nằm gọn cả.
    fn max_scale(&self, ctx: &egui::Context) -> f32 {
        let canvas = self.avatar.canvas();
        let head = self
            .avatar
            .head_top(Pos2::ZERO, 1.0)
            .y
            .clamp(0.0, canvas.y * 0.5);
        let fit = |w: f32, h: f32| {
            (h / (canvas.y - head))
                .min(w / canvas.x)
                .clamp(MIN_SCALE, MAX_SCALE)
        };
        if let Some(vis) = self.platform.visible_rect() {
            return fit(vis.width() - 20.0, vis.height() - 4.0);
        }
        match ctx.input(|i| i.viewport().monitor_size) {
            Some(m) if m.y > 0.0 => ((m.y - 50.0 - BUBBLE_ZONE) / canvas.y)
                .min((m.x - 80.0) / canvas.x)
                .clamp(MIN_SCALE, MAX_SCALE),
            _ => MAX_SCALE,
        }
    }

    /// Giữ cửa sổ đúng cỡ nhân vật: bỏ trạng thái phóng to hết cỡ (có thể được nhớ từ lần trước)
    /// và đặt lại cỡ nếu bị đổi. Không dời vị trí.
    fn enforce_window(&mut self, ctx: &egui::Context) {
        let max = self.max_scale(ctx);
        if self.cfg.scale > max {
            self.cfg.scale = (max * 100.0).floor() / 100.0;
        }
        let want = window_size(self.avatar.canvas(), self.cfg.scale);
        let (maximized, fullscreen, inner, now) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.maximized,
                v.fullscreen,
                v.inner_rect.map(|r| r.size()),
                i.time,
            )
        });
        // trạng thái phóng to chỉ có thể là nhớ từ lần trước: chỉ sửa lúc mới mở. Sau đó cửa sổ cao hơn màn hình
        // (vùng bong bóng ở ngoài mép trên) có thể bị macOS báo là "phóng to" dù không phải.
        let maximized = maximized.filter(|_| now < 3.0);
        if maximized == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
        }
        if fullscreen == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        let wrong = inner.is_some_and(|s| (s - want).abs().max_elem() > 2.0);
        if wrong || maximized == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(want));
            ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(want));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(want));
        }
    }

    fn set_scale(&mut self, ctx: &egui::Context, scale: f32, now: f64) {
        // làm tròn 0.01 nhưng không vượt tỉ lệ lớn nhất (nếu không enforce_window lại thu nhỏ một nấc)
        let max = (self.max_scale(ctx) * 100.0).floor() / 100.0;
        let scale = ((scale * 100.0).round() / 100.0).clamp(MIN_SCALE, max.max(MIN_SCALE));
        if scale == self.cfg.scale {
            return;
        }
        let old = window_size(self.avatar.canvas(), self.cfg.scale);
        self.cfg.scale = scale;
        self.resize_window(ctx, old);
        self.save_scale_at = Some(now + 0.8);
    }

    fn switch_character(&mut self, ctx: &egui::Context, folder: &str) {
        if folder == self.cfg.character {
            return;
        }
        let now = ctx.input(|i| i.time);
        let (src, warn) = character::load(folder, self.cfg.language);
        if let Some(w) = warn {
            self.say_local(&format!("[sad] {w}"), now, true);
            return;
        }
        let old = window_size(self.avatar.canvas(), self.cfg.scale);
        if let Some(job) = self.job.take() {
            job.cancel();
        }
        self.history.clear();
        self.reply_raw.clear();
        self.intent = None;
        self.bubble = Bubble::default();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(src.def.name.clone()));
        self.avatar = Avatar::new(src);
        self.cfg.character = folder.to_owned();
        self.resize_window(ctx, old);
        self.greeted = false; // nhân vật mới chào lại
        let value = format!("\"{}\"", folder.replace('\\', "\\\\").replace('"', "\\\""));
        if let Err(e) = config::save_top_level(&self.cfg_path, "character", &value) {
            log::warn!("không ghi được config.toml: {e}");
        }
    }

    fn toggle_chat(&mut self, ctx: &egui::Context) {
        self.chat_open = !self.chat_open;
        if self.chat_open {
            self.focus_input = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }
}

impl eframe::App for CompanionApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0] // nền trong suốt hoàn toàn
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let t0 = std::time::Instant::now();
        self.frame(ui);
        if let Some((since, n, t)) = &mut self.stats {
            *n += 1;
            *t += t0.elapsed().as_secs_f64();
            let now = ui.ctx().input(|i| i.time);
            if now - *since >= 10.0 {
                log::warn!(
                    "stats ui: {:.1} khung/s vẽ, ui() {:.2} ms/khung",
                    *n as f64 / (now - *since),
                    *t * 1000.0 / (*n).max(1) as f64
                );
                *self.stats.as_mut().unwrap() = (now, 0, 0.0);
            }
        }
    }
}

impl CompanionApp {
    /// Một khung hình: cập nhật trạng thái, vẽ nhân vật, bong bóng, ô chat; hẹn lần vẽ sau.
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (now, dt) = ctx.input(|i| (i.time, i.stable_dt.min(0.1)));
        // trước mọi widget: sắp lại sự kiện bộ gõ tiếng Việt
        ctx.input_mut(|i| {
            let events = std::mem::take(&mut i.events);
            i.events = self.ime.fix(events, now);
        });
        if self.ime.composing() {
            ctx.request_repaint_after(Duration::from_secs_f64(ImeOrder::MAX_HOLD_SECS));
        }
        // chỉ kiểm tra khi không có lệnh đổi cỡ nào đang chờ (vài khung sau lần đổi cỡ gần nhất)
        if now - self.last_resize > 0.5 {
            self.enforce_window(&ctx);
        }
        let scale = self.cfg.scale;
        self.avatar.ensure_textures(&ctx, scale);

        if !self.greeted && now > 0.4 {
            self.greeted = true;
            let notes = std::mem::take(&mut self.startup_notes);
            if let Some(note) = notes.first() {
                self.say_local(&format!("[sad] {note}"), now, true);
            } else {
                self.avatar.greet(now);
                let greeting = self.persona().greeting;
                if !greeting.is_empty() {
                    self.say_local(&format!("[happy] {greeting}"), now, false);
                }
            }
        }

        if self.quit_at.is_some_and(|t| now >= t) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        self.poll_llm(now);
        self.update_speech(now, dt);
        self.avatar
            .set_thinking(self.job.is_some() && self.bubble.thinking, now);

        // --- bố cục ---
        let full = ui.max_rect();
        let avatar_size = self.avatar.canvas() * scale;
        let origin = pos2(
            full.center().x - avatar_size.x * 0.5,
            full.top() + BUBBLE_ZONE,
        );
        let avatar_rect = Rect::from_min_size(origin, avatar_size);

        // --- nhân vật ---
        let resp = ui.interact(avatar_rect, Id::unique("avatar"), Sense::click_and_drag());
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let hit = pointer.and_then(|p| self.avatar.hit(p, origin, scale));
        if hit.is_some() {
            self.last_hover_avatar = now;
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // --- kéo thả: macOS tự dời cửa sổ theo chuột (StartDrag không cho lên quá thanh menu) ---
        if resp.drag_started() && hit.is_some() && !self.platform.begin_drag() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if self.platform.dragging() {
            if resp.dragged() && ctx.input(|i| i.pointer.primary_down()) {
                self.platform.drag(self.keep());
            } else {
                self.platform.end_drag();
            }
        }
        if !self.placed && now > 0.3 {
            self.placed = true;
            self.platform.keep_on_screen(self.keep());
        }
        if resp.clicked()
            && let Some(region) = hit
        {
            self.poke(region, now);
        }
        if resp.secondary_clicked() {
            self.characters = character::available();
        }
        let mut menu_open = false;
        resp.context_menu(|ui| {
            menu_open = true;
            self.context_menu(ui);
        });

        // --- phóng to / thu nhỏ: Cmd/Ctrl + lăn chuột (hoặc chụm hai ngón) trên nhân vật, Cmd/Ctrl +/- ---
        let (zoom, key_zoom) = ctx.input(|i| {
            let mut k = 1.0f32;
            if i.modifiers.command {
                if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                    k *= 1.1;
                }
                if i.key_pressed(Key::Minus) {
                    k /= 1.1;
                }
            }
            (i.zoom_delta(), k)
        });
        let over_avatar = pointer.is_some_and(|p| avatar_rect.contains(p));
        let factor = key_zoom * if over_avatar { zoom } else { 1.0 };
        if factor != 1.0 {
            self.set_scale(&ctx, self.cfg.scale * factor, now);
        }
        if self.save_scale_at.is_some_and(|t| now >= t) {
            self.save_scale_at = None;
            if let Err(e) =
                config::save_top_level(&self.cfg_path, "scale", &format!("{}", self.cfg.scale))
            {
                log::warn!("không ghi được config.toml: {e}");
            }
        }

        self.avatar.paint(ui.painter(), origin, scale, now);

        // --- bong bóng + ô chat + nút chat ---
        let mut interactive: Vec<Rect> = Vec::new();
        // phần cửa sổ đang nằm trong màn hình: bong bóng và ô chat không được lọt ra ngoài
        let shown = (self.platform.visible_rect())
            .map(|v| v.intersect(full))
            .filter(|r| r.is_positive())
            .unwrap_or(full);
        let anchor = self.avatar.head_top(origin, scale) + vec2(0.0, 18.0);
        let anchor = pos2(anchor.x, anchor.y.max(shown.top() + self.bubble_h + 6.0));
        if self.settings.is_some() {
            let pos = pos2(full.left() + 8.0, shown.top().max(full.top()) + 8.0);
            if let Some(r) = self.draw_settings(&ctx, pos, full.width() - 16.0, now) {
                interactive.push(r);
            }
        } else if let Some(r) = self.draw_bubble(&ctx, anchor, full.width() - 40.0, now) {
            self.bubble_h = r.height();
            interactive.push(r);
        }
        let bottom = shown.bottom().max(full.top() + BUBBLE_ZONE + INPUT_ZONE);
        let input_area = Rect::from_min_max(
            pos2(full.left() + 8.0, bottom - INPUT_ZONE + 6.0),
            pos2(full.right() - 8.0, bottom - 6.0),
        );
        if let Some(r) = self.draw_input(&ctx, input_area, now) {
            interactive.push(r);
        }

        // Nút 💬 hiện khi rê chuột lên nhân vật
        if !self.chat_open && now - self.last_hover_avatar < 1.5 {
            let center = origin + vec2(avatar_size.x * 0.86, avatar_size.y * 0.70);
            let btn_rect = Rect::from_center_size(center, vec2(34.0, 34.0));
            let btn = ui.interact(btn_rect, Id::unique("chat_btn"), Sense::click());
            let fill = if btn.hovered() {
                Color32::from_rgb(140, 205, 182)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 235)
            };
            ui.painter().circle(
                center,
                17.0,
                fill,
                Stroke::new(1.5, Color32::from_rgb(120, 180, 160)),
            );
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                "💬",
                egui::FontId::proportional(16.0),
                Color32::from_rgb(60, 44, 60),
            );
            if btn.hovered() {
                self.last_hover_avatar = now;
            }
            if btn.clicked() {
                self.toggle_chat(&ctx);
            }
            interactive.push(btn_rect);
        }

        // --- phím tắt ---
        ctx.input(|i| {
            if !self.chat_open && self.settings.is_none() && i.key_pressed(Key::Enter) {
                self.chat_open = true;
                self.focus_input = true;
            }
            if self.chat_open && i.key_pressed(Key::Escape) {
                self.chat_open = false;
            }
        });

        // --- click xuyên qua vùng trong suốt ---
        if self.platform.supports_passthrough() {
            let cursor = self
                .platform
                .cursor_in_window(&ctx)
                .or(ctx.pointer_latest_pos());
            let busy_pointer = ctx.input(|i| i.pointer.any_down()) || resp.dragged();
            let over_ui = cursor.is_some_and(|p| {
                interactive.iter().any(|r| r.expand(4.0).contains(p))
                    || self.avatar.hit(p, origin, scale).is_some()
            });
            // bảng cài đặt mở: không cho click xuyên (danh sách chọn nhà cung cấp có thể nằm ngoài bảng)
            let want = !(over_ui || busy_pointer || menu_open || self.settings.is_some());
            if self.passthrough != Some(want) {
                ctx.send_viewport_cmd(egui::ViewportCommand::MousePassthrough(want));
                self.passthrough = Some(want);
            }
        }

        // --- nhịp khung hình: đứng yên thì chậm, có chuyển động thì nhanh ---
        let busy = self.avatar.is_busy(now)
            || self.job.is_some()
            || resp.dragged()
            || (self.bubble.visible && (self.bubble.revealed as usize) < self.bubble.total());
        let fps = if busy {
            self.cfg.fps_active
        } else {
            self.cfg.fps_idle
        };
        let mut wait = 1.0 / fps as f64;
        // nhân vật video đứng yên: vẽ đúng lúc khung video kế tiếp tới (24 lần/giây), không vẽ thừa giữa các khung
        if let Some(next) = self.avatar.next_repaint_in(now) {
            wait = if busy { wait.min(next) } else { next };
        }
        ctx.request_repaint_after(Duration::from_secs_f64(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, ImeEvent, Modifiers};

    fn preedit(t: &str) -> Event {
        Event::Ime(ImeEvent::Preedit {
            text: t.into(),
            active_range_chars: None,
        })
    }

    fn key(k: Key, pressed: bool) -> Event {
        Event::Key {
            key: k,
            physical_key: Some(k),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn commit(t: &str) -> Event {
        Event::Ime(ImeEvent::Commit(t.into()))
    }

    /// Gõ lại chuỗi sự kiện vào một chuỗi chữ như TextEdit (đủ cho các trường hợp ở đây).
    fn typed(events: &[Event]) -> (String, usize) {
        let (mut s, mut enters) = (String::new(), 0);
        for e in events {
            match e {
                Event::Text(t) | Event::Ime(ImeEvent::Commit(t)) => s.push_str(t),
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    ..
                } => enters += 1,
                _ => {}
            }
        }
        (s, enters)
    }

    #[test]
    fn swallowed_space_after_commit_comes_back() {
        // chuỗi thật từ ime.log: "x" gõ thẳng, "in" qua bộ gõ, phím cách chỉ có sự kiện nhả
        let mut f = ImeOrder::default();
        let mut out = Vec::new();
        out.extend(f.fix(
            vec![
                key(Key::X, true),
                Event::Text("x".into()),
                key(Key::X, false),
            ],
            0.0,
        ));
        out.extend(f.fix(vec![preedit("i"), preedit("in")], 0.1));
        out.extend(f.fix(
            vec![
                preedit(""),
                commit("in"),
                preedit(""),
                key(Key::N, false),
                key(Key::Space, false),
            ],
            0.2,
        ));
        out.extend(f.fix(
            vec![
                preedit("c"),
                preedit("chào"),
                preedit(""),
                commit("chào"),
                preedit(""),
            ],
            0.3,
        ));
        out.extend(f.fix(vec![key(Key::Space, false)], 0.4));
        // một lần Enter vừa chốt vừa gửi
        out.extend(f.fix(
            vec![
                preedit("nhé"),
                preedit(""),
                commit("nhé"),
                preedit(""),
                key(Key::Enter, false),
            ],
            0.5,
        ));
        assert_eq!(typed(&out), ("xin chào nhé".to_string(), 1));
    }

    #[test]
    fn normal_keys_are_not_doubled() {
        let mut f = ImeOrder::default();
        // dấu cách bình thường (đã thấy lúc nhấn) sau khi chốt chữ: không nhân đôi
        let mut out = f.fix(vec![preedit("a"), preedit(""), commit("a")], 0.0);
        out.extend(f.fix(
            vec![
                key(Key::Space, true),
                Event::Text(" ".into()),
                key(Key::Space, false),
            ],
            0.1,
        ));
        // Enter bình thường
        out.extend(f.fix(vec![key(Key::Enter, true), key(Key::Enter, false)], 0.2));
        assert_eq!(typed(&out), ("a ".to_string(), 1));
        // dấu chấm bị nuốt khi chốt chữ
        let mut f = ImeOrder::default();
        let out = f.fix(
            vec![
                preedit("đi"),
                preedit(""),
                commit("đi"),
                key(Key::Period, false),
            ],
            0.0,
        );
        assert_eq!(typed(&out).0, "đi.");
    }

    #[test]
    fn context_starts_with_a_user_message() {
        let msg = |i: usize| ChatMessage {
            role: if i.is_multiple_of(2) {
                Role::User
            } else {
                Role::Assistant
            },
            content: i.to_string(),
        };
        let history: Vec<ChatMessage> = (0..21).map(msg).collect();
        let w = context_window(&history, 20);
        assert_eq!(w.first().map(|m| m.role), Some(Role::User));
        assert_eq!(w.len(), 19);
        assert_eq!(w.last().unwrap().content, "20");
        assert_eq!(context_window(&history[..3], 20).len(), 3);
    }

    #[test]
    fn japanese_enter_only_commits() {
        // bộ gõ tiếng Nhật: Enter chốt "こんにちは", app chỉ thấy phím Enter nhả ra -> không được gửi tin nhắn
        let mut f = ImeOrder::default();
        let mut out = f.fix(
            vec![
                preedit("こんにちは"),
                preedit(""),
                commit("こんにちは"),
                key(Key::Enter, false),
            ],
            0.0,
        );
        assert_eq!(typed(&out), ("こんにちは".to_string(), 0));
        // Enter lần hai (được nhấn thật) mới gửi
        out = f.fix(vec![key(Key::Enter, true), key(Key::Enter, false)], 0.1);
        assert_eq!(typed(&out).1, 1);
    }

    #[test]
    fn text_during_composition_waits_for_commit() {
        let mut f = ImeOrder::default();
        f.fix(vec![preedit("việt")], 0.0);
        assert!(f.fix(vec![Event::Text(" ".into())], 0.01).is_empty());
        let out = f.fix(vec![commit("việt")], 0.02);
        assert_eq!(typed(&out).0, "việt ");
        // bộ gõ không bao giờ chốt: trả lại phím sau một lúc
        f.fix(vec![preedit("x")], 1.0);
        assert!(f.fix(vec![Event::Text(" ".into())], 1.1).is_empty());
        assert_eq!(f.fix(vec![], 2.0).len(), 1);
    }
}
