//! Gọi mô hình ngôn ngữ, stream từng mẩu chữ về giao diện.
//!
//! Chạy trên một thread riêng với ureq (HTTP đồng bộ, rất nhẹ — không cần tokio).
//! Hỗ trợ: API dạng OpenAI (OpenAI/OpenRouter/Ollama/LM Studio…) và Anthropic.

use crate::config::{LlmConfig, Provider};
use crate::i18n::{Lang, fill};
use eframe::egui;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

#[derive(Debug)]
pub enum LlmEvent {
    Delta(String),
    Done,
    Error(String),
}

pub struct ChatJob {
    pub rx: Receiver<LlmEvent>,
    pub cancel: Arc<AtomicBool>,
}

impl ChatJob {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Bắt đầu một lượt trả lời trên thread nền.
pub fn start_chat(
    cfg: LlmConfig,
    system: String,
    messages: Vec<ChatMessage>,
    lang: Lang,
    ctx: egui::Context,
) -> ChatJob {
    let (tx, rx) = channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel2 = cancel.clone();
    std::thread::Builder::new()
        .name("llm".into())
        .spawn(move || {
            let send = |ev: LlmEvent| {
                let _ = tx.send(ev);
                ctx.request_repaint();
            };
            let result = run(&cfg, &system, &messages, lang, &cancel2, &send);
            match result {
                Ok(()) => send(LlmEvent::Done),
                Err(err) => send(LlmEvent::Error(err)),
            }
        })
        .expect("spawn llm thread");
    ChatJob { rx, cancel }
}

fn run(
    cfg: &LlmConfig,
    system: &str,
    messages: &[ChatMessage],
    lang: Lang,
    cancel: &AtomicBool,
    send: &dyn Fn(LlmEvent),
) -> Result<(), String> {
    let t = lang.t();
    let key = cfg.resolve_api_key();
    if key.is_none() && !cfg.is_local() {
        let hint = if cfg.api_key_env.is_empty() {
            t.no_key_fill.to_owned()
        } else {
            fill(t.no_key_env, &[&cfg.api_key_env])
        };
        return Err(fill(t.no_key, &[&hint]));
    }

    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(90)))
        .build()
        .into();

    let base = cfg.base_url.trim_end_matches('/');
    let (url, body, mut req) = match cfg.provider {
        Provider::Openai | Provider::Google => {
            let mut msgs = vec![json!({"role": "system", "content": system})];
            msgs.extend(messages.iter().map(|m| {
                json!({"role": if m.role == Role::User { "user" } else { "assistant" }, "content": m.content})
            }));
            let body = json!({
                "model": cfg.model,
                "messages": msgs,
                "stream": true,
                "temperature": (cfg.temperature as f64 * 100.0).round() / 100.0,
                "max_tokens": cfg.max_tokens,
            });
            let url = format!("{base}/chat/completions");
            let mut req = agent.post(&url).header("Content-Type", "application/json");
            if let Some(k) = &key {
                req = req.header("Authorization", &format!("Bearer {k}"));
            }
            (url, body, req)
        }
        Provider::Anthropic => {
            let msgs: Vec<Value> = messages
                .iter()
                .map(|m| {
                    json!({"role": if m.role == Role::User { "user" } else { "assistant" }, "content": m.content})
                })
                .collect();
            let body = json!({
                "model": cfg.model,
                "system": system,
                "messages": msgs,
                "stream": true,
                "temperature": (cfg.temperature as f64 * 100.0).round() / 100.0,
                "max_tokens": cfg.max_tokens,
            });
            let url = format!("{base}/messages");
            let mut req = agent
                .post(&url)
                .header("Content-Type", "application/json")
                .header("anthropic-version", "2023-06-01");
            if let Some(k) = &key {
                req = req.header("x-api-key", k.as_str());
            }
            (url, body, req)
        }
    };
    req = req.header("Accept", "text/event-stream");

    let resp = req
        .send(body.to_string())
        .map_err(|e| fill(t.err_connect, &[&url, &e.to_string()]))?;
    let status = resp.status().as_u16();
    let reader = resp.into_body().into_reader();

    if status >= 400 {
        let mut text = String::new();
        let _ = reader.take(4096).read_to_string(&mut text);
        return Err(fill(t.err_api, &[&status.to_string(), &short_error(&text)]));
    }

    let provider = cfg.provider;
    for line in BufReader::new(reader).lines() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let line = line.map_err(|e| fill(t.err_stream, &[&e.to_string()]))?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        match provider {
            Provider::Openai | Provider::Google => {
                if let Some(t) = v["choices"][0]["delta"]["content"].as_str()
                    && !t.is_empty()
                {
                    send(LlmEvent::Delta(t.to_owned()));
                }
                if let Some(err) = v.get("error") {
                    return Err(short_error(&err.to_string()));
                }
            }
            Provider::Anthropic => match v["type"].as_str() {
                Some("content_block_delta") => {
                    if let Some(t) = v["delta"]["text"].as_str() {
                        send(LlmEvent::Delta(t.to_owned()));
                    }
                }
                Some("message_stop") => break,
                Some("error") => return Err(short_error(&v["error"].to_string())),
                _ => {}
            },
        }
    }
    Ok(())
}

fn short_error(text: &str) -> String {
    let msg = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| {
            v["error"]["message"]
                .as_str()
                .or_else(|| v["message"].as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| text.trim().to_owned());
    msg.chars().take(200).collect()
}

/// Hướng dẫn thêm vào system prompt để mô hình gắn thẻ cảm xúc cho avatar (viết bằng tiếng Anh cho mọi ngôn ngữ
/// trả lời; ngôn ngữ trả lời do `Texts::reply_rule` quyết định).
pub const EMOTION_INSTRUCTIONS: &str = "\n\nFormat rule (required): start EVERY reply with exactly one emotion tag \
from [neutral] [happy] [sad] [surprised] [angry] [shy], for example \"[happy] ...\". \
You may switch tags mid-reply when the emotion changes. Never explain the tags.";

/// Thêm vào system prompt khi nhân vật diễn được động tác (nhân vật video): (thẻ, mô tả).
pub fn action_instructions(catalog: &[(String, String)]) -> String {
    if catalog.is_empty() {
        return String::new();
    }
    let list: Vec<String> = catalog
        .iter()
        .map(|(t, d)| {
            if d.is_empty() {
                format!("[{t}]")
            } else {
                format!("[{t}] = {d}")
            }
        })
        .collect();
    format!(
        "\n\nYou have a body on the screen and can perform these moves with action tags: {}.\n\
When the user asks you to do a move (for example \"wave\", \"spin around\", \"bow\", \"dance\", in any language), \
do it right away: put that tag at the start of the reply, after the emotion tag, then say one short line, \
for example \"[happy] [spin] ...\". If no tag fits the request, pick the closest one or kindly say you can't do it yet. \
Otherwise use an action tag only when it really fits, at most one per reply. Never explain the tags.",
        list.join(", ")
    )
}

/// Từ khoá trong lời người dùng -> thẻ hành động (dự phòng khi mô hình quên chèn thẻ).
const ACTION_KEYWORDS: &[(&str, &[&str])] = &[
    // tiếng Việt (có và không dấu), tiếng Anh, tiếng Nhật
    (
        "wave",
        &["vẫy tay", "vay tay", "vẫy chào", "wave", "手を振", "手をふ"],
    ),
    (
        "bow",
        &[
            "cúi chào",
            "cui chao",
            "cúi đầu",
            "cui dau",
            "bow",
            "お辞儀",
            "おじぎ",
        ],
    ),
    ("nod", &["gật đầu", "gat dau", "nod", "頷", "うなず"]),
    (
        "shake",
        &["lắc đầu", "lac dau", "shake your head", "首を振", "首をふ"],
    ),
    (
        "tilt",
        &[
            "nghiêng đầu",
            "nghieng dau",
            "tilt your head",
            "首をかし",
            "首を傾",
        ],
    ),
    (
        "point",
        &[
            "chỉ tay",
            "chi tay",
            "chỉ sang",
            "chi sang",
            "point at",
            "point to",
            "指さ",
            "指差",
        ],
    ),
    ("clap", &["vỗ tay", "vo tay", "clap", "拍手"]),
    (
        "jump",
        &[
            "nhảy lên",
            "nhay len",
            "nhảy cẫng",
            "nhay cang",
            "jump",
            "ジャンプ",
            "跳ねて",
        ],
    ),
    (
        "heart",
        &[
            "bắn tim",
            "ban tim",
            "thả tim",
            "tha tim",
            "trái tim",
            "heart",
            "ハート",
        ],
    ),
    (
        "spin",
        &[
            "xoay một vòng",
            "xoay 1 vòng",
            "xoay vòng",
            "xoay mot vong",
            "xoay 1 vong",
            "xoay vong",
            "quay một vòng",
            "quay 1 vòng",
            "quay vòng",
            "quay mot vong",
            "quay 1 vong",
            "xoay người",
            "spin",
            "turn around",
            "回って",
            "一回転",
            "くるっと",
        ],
    ),
    (
        "peek",
        &[
            "quay lưng",
            "quay lung",
            "quay người lại",
            "ngoái lại",
            "ngoai lai",
            "look back",
            "振り返",
        ],
    ),
    (
        "stretch",
        &[
            "vươn vai",
            "vuon vai",
            "duỗi người",
            "ngáp",
            "stretch",
            "伸びを",
            "あくび",
        ],
    ),
    (
        "dance",
        &[
            "nhảy múa",
            "nhay mua",
            "múa",
            "nhảy đi",
            "nhay di",
            "nhảy một bài",
            "nhảy 1 bài",
            "dance",
            "踊",
            "ダンス",
        ],
    ),
    (
        "bye",
        &[
            "tạm biệt",
            "tam biet",
            "bye bye",
            "goodbye",
            "さようなら",
            "バイバイ",
            "またね",
        ],
    ),
];

/// Người dùng có đang nhờ làm động tác nào không? Chọn từ khoá dài nhất khớp được (vd "nhảy múa" thắng "nhảy").
pub fn detect_action(text: &str, available: &[String]) -> Option<String> {
    let text = text.to_lowercase();
    ACTION_KEYWORDS
        .iter()
        .filter(|(tag, _)| available.iter().any(|a| a == tag))
        .flat_map(|(tag, kws)| kws.iter().map(move |k| (*tag, *k)))
        .filter(|(_, k)| text.contains(k))
        .max_by_key(|(_, k)| k.chars().count())
        .map(|(tag, _)| tag.to_owned())
}

/// Tách thẻ cảm xúc (và thẻ hành động, nếu có) khỏi luồng chữ đang stream (thẻ có thể bị cắt giữa hai mẩu).
#[derive(Default)]
pub struct TagParser {
    pending: String,
    actions: Vec<String>,
}

pub enum Piece {
    Text(String),
    Emotion(crate::avatar::Emotion),
    Action(String),
}

impl TagParser {
    pub fn with_actions(actions: Vec<String>) -> Self {
        Self {
            pending: String::new(),
            actions,
        }
    }

    fn parse_tag(&self, inner: &str) -> Option<Piece> {
        if let Some(e) = crate::avatar::Emotion::parse(inner) {
            return Some(Piece::Emotion(e));
        }
        let key = inner.trim().to_ascii_lowercase();
        self.actions.contains(&key).then_some(Piece::Action(key))
    }

    pub fn push(&mut self, chunk: &str, out: &mut Vec<Piece>) {
        self.pending.push_str(chunk);
        loop {
            let Some(open) = self.pending.find('[') else {
                if !self.pending.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut self.pending)));
                }
                return;
            };
            if open > 0 {
                let text: String = self.pending.drain(..open).collect();
                out.push(Piece::Text(text));
            }
            // pending bắt đầu bằng '['
            match self.pending.find(']') {
                Some(close) => {
                    let tag: String = self.pending.drain(..=close).collect();
                    let inner = &tag[1..tag.len() - 1];
                    match self.parse_tag(inner) {
                        Some(piece) => {
                            out.push(piece);
                            // bỏ khoảng trắng ngay sau thẻ
                            let trimmed = self.pending.trim_start().len();
                            let skip = self.pending.len() - trimmed;
                            self.pending.drain(..skip);
                        }
                        None => out.push(Piece::Text(tag)),
                    }
                }
                None => {
                    if self.pending.chars().count() > 14 {
                        // không phải thẻ — trả nguyên '[' ra ngoài
                        let first: String = self.pending.drain(..1).collect();
                        out.push(Piece::Text(first));
                    } else {
                        return; // đợi thêm dữ liệu
                    }
                }
            }
        }
    }

    pub fn finish(&mut self, out: &mut Vec<Piece>) {
        if !self.pending.is_empty() {
            out.push(Piece::Text(std::mem::take(&mut self.pending)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::Emotion;

    fn run(chunks: &[&str]) -> (String, Vec<Emotion>) {
        run_with(TagParser::default(), chunks).0
    }

    fn run_with(mut p: TagParser, chunks: &[&str]) -> ((String, Vec<Emotion>), Vec<String>) {
        let mut out = Vec::new();
        for c in chunks {
            p.push(c, &mut out);
        }
        p.finish(&mut out);
        let mut text = String::new();
        let mut emos = Vec::new();
        let mut acts = Vec::new();
        for piece in out {
            match piece {
                Piece::Text(t) => text.push_str(&t),
                Piece::Emotion(e) => emos.push(e),
                Piece::Action(a) => acts.push(a),
            }
        }
        ((text, emos), acts)
    }

    #[test]
    fn detects_requested_action() {
        let all: Vec<String> = ACTION_KEYWORDS.iter().map(|(t, _)| t.to_string()).collect();
        assert_eq!(
            detect_action("Em vẫy tay chào anh đi", &all).as_deref(),
            Some("wave")
        );
        assert_eq!(
            detect_action("Xoay 1 vòng xem nào", &all).as_deref(),
            Some("spin")
        );
        assert_eq!(
            detect_action("XOAY MỘT VÒNG", &all).as_deref(),
            Some("spin")
        );
        assert_eq!(
            detect_action("nhảy múa cho anh xem", &all).as_deref(),
            Some("dance")
        );
        assert_eq!(
            detect_action("em nhảy lên đi", &all).as_deref(),
            Some("jump")
        );
        assert_eq!(detect_action("hôm nay trời đẹp", &all), None);
        assert_eq!(detect_action("vẫy tay đi", &["bow".to_string()]), None);
        // tiếng Anh, tiếng Nhật
        assert_eq!(
            detect_action("Can you wave at me?", &all).as_deref(),
            Some("wave")
        );
        assert_eq!(
            detect_action("turn around please", &all).as_deref(),
            Some("spin")
        );
        assert_eq!(detect_action("手を振って！", &all).as_deref(), Some("wave"));
        assert_eq!(
            detect_action("くるっと回って", &all).as_deref(),
            Some("spin")
        );
        assert_eq!(
            detect_action("ちょっと踊ってみて", &all).as_deref(),
            Some("dance")
        );
        assert_eq!(detect_action("今日はいい天気だね", &all), None);
    }

    #[test]
    fn action_tags_only_when_known() {
        let p = TagParser::with_actions(vec!["wave".into(), "nod".into()]);
        let ((t, e), a) = run_with(p, &["[happy] [wa", "ve] Chào anh! [bow] [NOD]Ừ."]);
        assert_eq!(t, "Chào anh! [bow] Ừ.");
        assert_eq!(e, vec![Emotion::Happy]);
        assert_eq!(a, vec!["wave".to_string(), "nod".to_string()]);
        let ((t, _), a) = run_with(TagParser::default(), &["[wave] Hi"]);
        assert_eq!(t, "[wave] Hi");
        assert!(a.is_empty());
    }

    #[test]
    fn split_tag() {
        let (t, e) = run(&["[ha", "ppy] Chào", " cậu! [sh", "y]Hihi"]);
        assert_eq!(t, "Chào cậu! Hihi");
        assert_eq!(e, vec![Emotion::Happy, Emotion::Shy]);
    }

    #[test]
    fn non_tag_brackets_survive() {
        let (t, e) = run(&["mảng [1, 2] và [link dài quá mười bốn ký tự"]);
        assert_eq!(t, "mảng [1, 2] và [link dài quá mười bốn ký tự");
        assert!(e.is_empty());
    }
}
