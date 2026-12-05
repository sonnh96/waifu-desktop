//! Cấu hình ứng dụng (config.toml).
//!
//! Mặc định nằm ở thư mục cấu hình của hệ điều hành:
//!   macOS:   ~/Library/Application Support/waifu-desktop/config.toml
//!   Linux:   ~/.config/waifu-desktop/config.toml
//!   Windows: %APPDATA%\waifu-desktop\config.toml
//! Lần chạy đầu tiên sẽ tự tạo file mẫu.

use crate::i18n::{Lang, fill};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "waifu-desktop";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// API dạng OpenAI: OpenAI, OpenRouter, Ollama, LM Studio, vLLM, MLX server…
    Openai,
    /// Anthropic Messages API (Claude)
    Anthropic,
    /// Google Gemini qua endpoint dạng OpenAI của Google AI Studio
    Google,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Anthropic, Provider::Google, Provider::Openai];

    pub fn label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic (Claude)",
            Provider::Google => "Google (Gemini)",
            Provider::Openai => "OpenAI-compatible",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Provider::Anthropic => "anthropic",
            Provider::Google => "google",
            Provider::Openai => "openai",
        }
    }

    /// Giá trị mặc định khi chọn nhà cung cấp này: (base_url, model, biến môi trường chứa key)
    pub fn defaults(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Provider::Anthropic => (
                "https://api.anthropic.com/v1",
                "claude-haiku-5-5",
                "ANTHROPIC_API_KEY",
            ),
            Provider::Google => (
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini-3.5-flash-lite",
                "GEMINI_API_KEY",
            ),
            Provider::Openai => ("https://api.openai.com/v1", "gpt-4o-mini", "OPENAI_API_KEY"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LlmConfig {
    pub provider: Provider,
    pub base_url: String,
    pub model: String,
    /// Tên biến môi trường chứa API key (ưu tiên dùng cách này)
    pub api_key_env: String,
    /// Hoặc ghi thẳng key ở đây (file nằm trong thư mục người dùng — đừng chia sẻ file này)
    pub api_key: String,
    pub max_tokens: u32,
    pub temperature: f32,
    /// Số tin nhắn gần nhất gửi kèm làm ngữ cảnh
    pub history_limit: usize,
}

impl Default for LlmConfig {
    fn default() -> Self {
        Self {
            provider: Provider::Anthropic,
            base_url: "https://api.anthropic.com/v1".into(),
            model: "claude-haiku-5-5".into(),
            api_key_env: "ANTHROPIC_API_KEY".into(),
            api_key: String::new(),
            max_tokens: 400,
            temperature: 0.8,
            history_limit: 20,
        }
    }
}

impl LlmConfig {
    pub fn resolve_api_key(&self) -> Option<String> {
        if !self.api_key.trim().is_empty() {
            return Some(self.api_key.trim().to_owned());
        }
        if !self.api_key_env.is_empty()
            && let Ok(v) = std::env::var(&self.api_key_env)
            && !v.trim().is_empty()
        {
            return Some(v.trim().to_owned());
        }
        None
    }

    /// Server chạy trên máy (Ollama, LM Studio…) thường không cần key.
    pub fn is_local(&self) -> bool {
        self.base_url.contains("localhost") || self.base_url.contains("127.0.0.1")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Tên thư mục nhân vật (trong characters/)
    pub character: String,
    /// Ngôn ngữ giao diện và lời thoại: "vi", "en" hoặc "ja"
    pub language: Lang,
    /// Tỉ lệ hiển thị avatar so với canvas gốc (0.55 ≈ cao 420pt)
    pub scale: f32,
    /// Số khung hình/giây khi đứng yên (thở, chớp mắt). 24–30 là đủ mượt và rất nhẹ.
    pub fps_idle: u32,
    /// Số khung hình/giây khi đang nói, bị chọc hoặc kéo thả.
    pub fps_active: u32,
    pub always_on_top: bool,
    /// macOS: ẩn icon ở Dock (thoát bằng menu chuột phải)
    pub hide_dock_icon: bool,
    /// macOS: hiện trên mọi Space và cả trên app toàn màn hình
    pub all_spaces: bool,
    /// Giây hiển thị bong bóng sau khi nói xong (cộng thêm theo độ dài câu)
    pub bubble_seconds: f32,
    /// Tốc độ "nói" (ký tự/giây) — điều khiển hiệu ứng chữ chạy và nhép miệng
    pub speak_cps: f32,
    pub llm: LlmConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            character: "uma".into(),
            language: Lang::Vi,
            scale: 0.55,
            fps_idle: 30,
            fps_active: 60,
            always_on_top: true,
            hide_dock_icon: false,
            all_spaces: true,
            bubble_seconds: 6.0,
            speak_cps: 28.0,
            llm: LlmConfig::default(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_ID)
}

pub fn default_config_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub const CONFIG_TEMPLATE: &str = include_str!("../config.example.toml");

impl AppConfig {
    /// Đọc config; nếu chưa có thì tạo file mẫu rồi dùng giá trị mặc định.
    pub fn load_or_create(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<AppConfig>(&text) {
                Ok(cfg) => (cfg.sanitized(), None),
                Err(err) => {
                    // file hỏng: vẫn cố đọc dòng language để báo lỗi đúng ngôn ngữ người dùng đã chọn
                    let language = sniff_language(&text);
                    let note = fill(language.t().config_syntax, &[&err.to_string()]);
                    (
                        Self {
                            language,
                            ..Self::default()
                        },
                        Some(note),
                    )
                }
            },
            Err(_) => {
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = write_private(path, CONFIG_TEMPLATE);
                let cfg = toml::from_str::<AppConfig>(CONFIG_TEMPLATE).unwrap_or_default();
                (cfg.sanitized(), None)
            }
        }
    }

    fn sanitized(mut self) -> Self {
        self.scale = self.scale.clamp(0.2, 2.0);
        self.fps_idle = self.fps_idle.clamp(5, 120);
        self.fps_active = self.fps_active.clamp(self.fps_idle, 240);
        self.speak_cps = self.speak_cps.clamp(5.0, 200.0);
        self.bubble_seconds = self.bubble_seconds.clamp(1.0, 120.0);
        self.llm.history_limit = self.llm.history_limit.clamp(2, 200);
        self
    }
}

/// Tìm dòng `language = "..."` trong config.toml không đọc được.
fn sniff_language(text: &str) -> Lang {
    text.lines()
        .filter_map(|l| {
            l.split('#')
                .next()?
                .trim()
                .strip_prefix("language")?
                .trim()
                .strip_prefix('=')
                .map(str::trim)
        })
        .find_map(|v| toml::from_str::<LangOnly>(&format!("language = {v}")).ok())
        .map(|c| c.language)
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct LangOnly {
    language: Lang,
}

/// Ghi một khoá ở phần đầu config.toml (trước mục [llm]) mà vẫn giữ nguyên chú thích và phần còn lại.
/// `value` là giá trị TOML đã định dạng, ví dụ `0.7` hoặc `"nami_video"`.
pub fn save_top_level(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    write_private(path, &set_top_level(&text, key, value))
}

/// Ghi phần cài đặt mô hình (mục [llm]) do người dùng sửa trong bảng Cài đặt.
pub fn save_llm(path: &Path, llm: &LlmConfig) -> Result<(), String> {
    let mut text = std::fs::read_to_string(path).unwrap_or_default();
    let quote = |v: &str| toml::Value::String(v.to_owned()).to_string();
    for (key, value) in [
        ("provider", quote(llm.provider.code())),
        ("base_url", quote(&llm.base_url)),
        ("model", quote(&llm.model)),
        ("api_key_env", quote(&llm.api_key_env)),
        ("api_key", quote(&llm.api_key)),
    ] {
        text = set_key(&text, Some("llm"), key, &value);
    }
    write_private(path, &text)
}

/// config.toml có thể chứa API key: trên Unix chỉ chủ tài khoản được đọc (0600).
fn write_private(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn set_top_level(text: &str, key: &str, value: &str) -> String {
    set_key(text, None, key, value)
}

/// Thêm một khoá vào cuối mục đang đọc. Mục có tên thì đặt ngay sau khoá cuối cùng (trước dòng trống và các
/// mẫu đã chú thích), phần đầu file thì đặt ngay trước mục kế tiếp.
fn insert_in_section(out: &mut Vec<String>, named: bool, line: String) {
    let at = if named {
        out.iter()
            .rposition(|l| {
                let t = l.trim();
                !t.is_empty() && !t.starts_with('#')
            })
            .map_or(out.len(), |i| i + 1)
    } else {
        out.len()
    };
    out.insert(at, line);
}

/// Đặt `key = value` trong mục `section` (None = phần đầu file, trước mục đầu tiên).
/// Giữ nguyên chú thích và các dòng khác; chưa có khoá thì thêm vào cuối mục, chưa có mục thì thêm mục.
fn set_key(text: &str, section: Option<&str>, key: &str, value: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    let mut in_target = section.is_none();
    let mut seen_section = section.is_none();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            if in_target && !done {
                insert_in_section(&mut out, section.is_some(), format!("{key} = {value}"));
                done = true;
            }
            let name = trimmed
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("")
                .trim();
            in_target = section == Some(name);
            seen_section |= in_target;
        }
        let is_key = in_target
            && !done
            && trimmed
                .strip_prefix(key)
                .is_some_and(|rest| rest.trim_start().starts_with('='));
        if is_key {
            // giữ chú thích cuối dòng (giá trị ở đây không chứa '#')
            let head = format!("{key} = {value}");
            out.push(match line.find(" #") {
                // chú thích giữ nguyên cột cũ nếu còn chỗ
                Some(i) => {
                    let col = (i + 1).max(head.len() + 1);
                    format!("{head:<col$}{}", line[i..].trim_start())
                }
                None => head,
            });
            done = true;
        } else {
            out.push(line.to_owned());
        }
    }
    if !done {
        if in_target {
            insert_in_section(&mut out, section.is_some(), format!("{key} = {value}"));
        } else {
            if !seen_section {
                out.push(format!("[{}]", section.unwrap_or_default()));
            }
            out.push(format!("{key} = {value}"));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_parses() {
        let cfg: AppConfig = toml::from_str(CONFIG_TEMPLATE).expect("template must parse");
        assert_eq!(cfg.character, "uma");
    }

    #[test]
    fn set_top_level_keeps_comments_and_sections() {
        let text = "# đầu\ncharacter = \"uma\"     # thư mục\nscale = 0.55          # kích thước\n\n[llm]\nscale = 9\n";
        let out = set_top_level(text, "scale", "0.7");
        let cfg: AppConfig = toml::from_str(&out.replace("scale = 9\n", "")).unwrap();
        assert_eq!(cfg.scale, 0.7);
        assert!(out.contains("# kích thước"));
        assert!(out.contains("[llm]\nscale = 9"));
        let out = set_top_level(&out, "character", "\"nami_video\"");
        assert!(out.contains("character = \"nami_video\""));
        assert!(out.contains("# thư mục"));
        // khoá trong mục [llm]: không đụng tới khoá cùng tên ở phần đầu
        let out = set_key(&out, Some("llm"), "scale", "1");
        assert!(out.contains("[llm]\nscale = 1"));
        assert!(out.contains("scale = 0.7"));
        // khoá chưa có trong mục: thêm sau khoá cuối của mục, trước các mẫu đã chú thích
        let out = set_key(
            "[llm]\nmodel = \"x\"\n\n# model = \"y\"\n",
            Some("llm"),
            "api_key",
            "\"k\"",
        );
        assert!(out.starts_with("[llm]\nmodel = \"x\"\napi_key = \"k\"\n\n# model"));
        // chưa có mục: thêm mục
        assert_eq!(
            set_key("a = 1\n", Some("llm"), "model", "\"m\""),
            "a = 1\n[llm]\nmodel = \"m\"\n"
        );
        // khoá chưa có: thêm vào trước mục đầu tiên
        let out = set_top_level("[llm]\nmodel = \"x\"\n", "scale", "0.5");
        assert!(out.starts_with("scale = 0.5\n[llm]"));
    }
}
