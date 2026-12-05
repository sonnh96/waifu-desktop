//! Ngôn ngữ giao diện và lời thoại: tiếng Việt, tiếng Anh, tiếng Nhật.
//!
//! `language` trong config.toml chọn chữ trên menu, thông báo lỗi, câu thoại có sẵn của nhân vật (nếu nhân vật
//! có bảng `[persona.en]` / `[persona.ja]`, không thì dùng câu chung ở đây) và ngôn ngữ mô hình trả lời.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    #[serde(rename = "vi", alias = "vietnamese", alias = "tiếng việt")]
    Vi,
    #[serde(rename = "en", alias = "english")]
    En,
    #[serde(rename = "ja", alias = "jp", alias = "japanese", alias = "日本語")]
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::Vi, Lang::En, Lang::Ja];

    /// Mã ghi vào config.toml.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Vi => "vi",
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    /// Tên ngôn ngữ bằng chính ngôn ngữ đó (hiện trong menu).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Vi => "Tiếng Việt",
            Lang::En => "English",
            Lang::Ja => "日本語",
        }
    }

    pub fn t(self) -> &'static Texts {
        match self {
            Lang::Vi => &VI,
            Lang::En => &EN,
            Lang::Ja => &JA,
        }
    }
}

/// Chữ trên giao diện. Chuỗi có `{}` được điền bằng [`fill`] theo thứ tự.
pub struct Texts {
    pub chat_open: &'static str,
    pub chat_close: &'static str,
    pub clear_chat: &'static str,
    pub switch_character: &'static str,
    pub language: &'static str,
    pub zoom_out: &'static str,
    pub zoom_in: &'static str,
    pub size: &'static str,
    pub always_on_top: &'static str,
    pub open_config: &'static str,
    /// bảng cài đặt mô hình / API key
    pub settings: &'static str,
    pub provider: &'static str,
    pub model: &'static str,
    pub base_url: &'static str,
    pub api_key: &'static str,
    /// {biến môi trường}
    pub api_key_hint: &'static str,
    pub show_key: &'static str,
    pub save: &'static str,
    pub cancel: &'static str,
    /// {lỗi}
    pub save_failed: &'static str,
    pub saved: &'static str,
    pub quit: &'static str,
    /// lời tạm biệt khi thoát (có thẻ cảm xúc)
    pub goodbye: &'static str,
    /// {tên nhân vật}
    pub input_hint: &'static str,
    pub no_key_fill: &'static str,
    /// {biến môi trường}
    pub no_key_env: &'static str,
    /// {cách sửa}
    pub no_key: &'static str,
    /// {url} {lỗi}
    pub err_connect: &'static str,
    /// {mã} {lỗi}
    pub err_api: &'static str,
    /// {lỗi}
    pub err_stream: &'static str,
    /// {thư mục} {lỗi}
    pub char_load_failed: &'static str,
    /// {tên}
    pub char_not_found: &'static str,
    /// {lỗi}
    pub config_syntax: &'static str,
    /// thêm vào cuối system prompt: bắt mô hình trả lời bằng ngôn ngữ này
    pub reply_rule: &'static str,
    /// câu chào mặc định khi nhân vật không có câu chào cho ngôn ngữ này: {tên}
    pub greeting: &'static str,
    pub poke_head: &'static [&'static str],
    pub poke_body: &'static [&'static str],
    pub poke_chest: &'static [&'static str],
    pub poke_spam: &'static [&'static str],
}

/// Điền lần lượt các `{}` trong `template` bằng `args`.
pub fn fill(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut args = args.iter();
    let mut rest = template;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        out.push_str(args.next().copied().unwrap_or(""));
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

static VI: Texts = Texts {
    chat_open: "💬 Trò chuyện",
    chat_close: "💬 Đóng ô chat",
    clear_chat: "🧹 Xoá hội thoại",
    switch_character: "👤 Đổi nhân vật",
    language: "🌐 Ngôn ngữ",
    zoom_out: "Thu nhỏ (Cmd/Ctrl -)",
    zoom_in: "Phóng to (Cmd/Ctrl +)",
    size: "Kích thước (Cmd/Ctrl + lăn chuột trên nhân vật)",
    always_on_top: "Luôn nằm trên cùng",
    open_config: "📂 Mở thư mục cấu hình",
    settings: "⚙ Cài đặt AI & API key",
    provider: "Nhà cung cấp",
    model: "Mô hình",
    base_url: "Địa chỉ API",
    api_key: "API key",
    api_key_hint: "để trống = dùng biến môi trường {}",
    show_key: "Hiện key",
    save: "Lưu",
    cancel: "Huỷ",
    save_failed: "Không lưu được config.toml: {}",
    saved: "[happy] Đã lưu cài đặt rồi nè!",
    quit: "❌ Thoát",
    goodbye: "[happy] Tạm biệt nha!",
    input_hint: "Nói gì đó với {}… (Enter gửi, Esc đóng)",
    no_key_fill: "điền api_key",
    no_key_env: "đặt biến môi trường {} hoặc điền api_key",
    no_key: "Mình chưa có API key nè… Mở config.toml (chuột phải → Mở thư mục cấu hình) rồi {} nhé!",
    err_connect: "Không kết nối được tới {}: {}",
    err_api: "Lỗi API {}: {}",
    err_stream: "Mất kết nối khi đang nhận: {}",
    char_load_failed: "Không nạp được nhân vật ở {}: {}",
    char_not_found: "Không tìm thấy nhân vật \"{}\", dùng Uma.",
    config_syntax: "config.toml lỗi cú pháp, đang dùng mặc định: {}",
    reply_rule: "\n\nNgôn ngữ (ưu tiên hơn mọi chỉ dẫn ở trên): luôn trả lời bằng tiếng Việt tự nhiên, \
kể cả khi người dùng viết bằng ngôn ngữ khác. Thẻ trong ngoặc vuông giữ nguyên tiếng Anh.",
    greeting: "Chào bạn, mình là {} nè! Chuột phải vào mình để mở menu, hoặc bấm 💬 để trò chuyện nhé.",
    poke_head: &[
        "[surprised] Á! Chọc đầu mình đó hả?",
        "[happy] Hihi, nhột quá!",
        "[shy] Xoa đầu mình hả…",
    ],
    poke_body: &[
        "[surprised] Ui! Giật cả mình!",
        "[happy] Bạn cần mình giúp gì không nè?",
    ],
    poke_chest: &[
        "[shy] Ơ… chọc vào đâu đó hả!",
        "[angry] Này! Chỗ đó không được chọc đâu nha!",
    ],
    poke_spam: &["[angry] Đủ rồi đó nha!", "[angry] Hừ! Mình dỗi rồi đó!"],
};

static EN: Texts = Texts {
    chat_open: "💬 Chat",
    chat_close: "💬 Close chat",
    clear_chat: "🧹 Clear conversation",
    switch_character: "👤 Switch character",
    language: "🌐 Language",
    zoom_out: "Smaller (Cmd/Ctrl -)",
    zoom_in: "Bigger (Cmd/Ctrl +)",
    size: "Size (Cmd/Ctrl + scroll over the character)",
    always_on_top: "Always on top",
    open_config: "📂 Open config folder",
    settings: "⚙ AI & API key settings",
    provider: "Provider",
    model: "Model",
    base_url: "API URL",
    api_key: "API key",
    api_key_hint: "empty = use the {} environment variable",
    show_key: "Show key",
    save: "Save",
    cancel: "Cancel",
    save_failed: "Couldn't save config.toml: {}",
    saved: "[happy] Settings saved!",
    quit: "❌ Quit",
    goodbye: "[happy] Bye bye!",
    input_hint: "Say something to {}… (Enter to send, Esc to close)",
    no_key_fill: "fill in api_key",
    no_key_env: "set the {} environment variable or fill in api_key",
    no_key: "I don't have an API key yet… Open config.toml (right-click → Open config folder) and {}, okay?",
    err_connect: "Couldn't connect to {}: {}",
    err_api: "API error {}: {}",
    err_stream: "Connection lost while receiving: {}",
    char_load_failed: "Couldn't load the character in {}: {}",
    char_not_found: "Character \"{}\" not found, using Uma.",
    config_syntax: "config.toml has a syntax error, using defaults: {}",
    reply_rule: "\n\nLanguage (this overrides any instruction above): always reply in natural, casual English, \
even if the user writes in another language or the character description is written in another language. \
Ignore instructions about Vietnamese pronouns or speaking Vietnamese, but keep the character's personality, \
age and way of talking. Keep the bracketed tags in English.",
    greeting: "Hi, I'm {}! Right-click me to open the menu, or press 💬 to chat with me.",
    poke_head: &[
        "[surprised] Eek! Did you just poke my head?",
        "[happy] Hehe, that tickles!",
        "[shy] Are you patting my head…?",
    ],
    poke_body: &[
        "[surprised] Whoa! You startled me!",
        "[happy] Need something from me?",
    ],
    poke_chest: &[
        "[shy] H-hey… where do you think you're poking!",
        "[angry] Hey! That spot is off limits!",
    ],
    poke_spam: &[
        "[angry] Okay, that's enough!",
        "[angry] Hmph! I'm sulking now!",
    ],
};

static JA: Texts = Texts {
    chat_open: "💬 おしゃべり",
    chat_close: "💬 チャットを閉じる",
    clear_chat: "🧹 会話を消す",
    switch_character: "👤 キャラクターを変える",
    language: "🌐 言語",
    zoom_out: "小さく (Cmd/Ctrl -)",
    zoom_in: "大きく (Cmd/Ctrl +)",
    size: "サイズ（キャラの上で Cmd/Ctrl + スクロール）",
    always_on_top: "常に手前に表示",
    open_config: "📂 設定フォルダを開く",
    settings: "⚙ AI・API キー設定",
    provider: "プロバイダー",
    model: "モデル",
    base_url: "API の URL",
    api_key: "API キー",
    api_key_hint: "空欄 = 環境変数 {} を使用",
    show_key: "キーを表示",
    save: "保存",
    cancel: "キャンセル",
    save_failed: "config.toml を保存できませんでした: {}",
    saved: "[happy] 設定を保存したよ！",
    quit: "❌ 終了",
    goodbye: "[happy] またね！",
    input_hint: "{}に話しかけてね…（Enter で送信、Esc で閉じる）",
    no_key_fill: "api_key を入力",
    no_key_env: "環境変数 {} を設定するか api_key を入力",
    no_key: "まだ API キーがないよ… config.toml を開いて（右クリック → 設定フォルダを開く）{}してね！",
    err_connect: "{} に接続できませんでした: {}",
    err_api: "API エラー {}: {}",
    err_stream: "受信中に接続が切れました: {}",
    char_load_failed: "{} のキャラクターを読み込めませんでした: {}",
    char_not_found: "キャラクター「{}」が見つからないので Uma を使います。",
    config_syntax: "config.toml の書き方に誤りがあるため既定値を使います: {}",
    reply_rule: "\n\nLanguage (this overrides any instruction above): always reply in natural, casual Japanese (日本語), \
even if the user writes in another language or the character description is written in another language. \
Ignore instructions about Vietnamese pronouns or speaking Vietnamese, but keep the character's personality, \
age and way of talking. Keep the bracketed tags in English, e.g. \"[happy] こんにちは！\".",
    greeting: "こんにちは、{}だよ！右クリックでメニュー、💬 を押すとおしゃべりできるよ。",
    poke_head: &[
        "[surprised] わっ！頭つついた？",
        "[happy] えへへ、くすぐったい！",
        "[shy] 頭なでてくれるの…？",
    ],
    poke_body: &["[surprised] ひゃっ！びっくりした！", "[happy] 何か用かな？"],
    poke_chest: &[
        "[shy] ちょ、ちょっと…どこ触ってるの！",
        "[angry] こら！そこはダメだよ！",
    ],
    poke_spam: &[
        "[angry] もう、しつこい！",
        "[angry] ふんっ！すねちゃうんだから！",
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_replaces_in_order() {
        assert_eq!(fill("a {} b {} c", &["1", "2"]), "a 1 b 2 c");
        assert_eq!(fill("{}", &[]), "");
        assert_eq!(
            fill(EN.input_hint, &["Nami"]),
            "Say something to Nami… (Enter to send, Esc to close)"
        );
    }

    #[test]
    fn config_codes_round_trip() {
        #[derive(Deserialize)]
        struct C {
            language: Lang,
        }
        for l in Lang::ALL {
            let c: C = toml::from_str(&format!("language = \"{}\"", l.code())).unwrap();
            assert_eq!(c.language, l);
        }
        let c: C = toml::from_str("language = \"japanese\"").unwrap();
        assert_eq!(c.language, Lang::Ja);
    }
}
