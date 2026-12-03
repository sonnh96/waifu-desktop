# Waifu Desktop 🌸

Bạn đồng hành anime AI đứng ngay trên màn hình, **không cần trình duyệt**.
Viết bằng Rust thuần: cửa sổ và giao diện dùng [eframe/egui](https://github.com/emilk/egui),
vẽ bằng GPU qua wgpu (Metal trên macOS), **không có WebView/Chromium**.

> Giai đoạn 1 (bản này): nhân vật trong suốt luôn nằm trên cùng, kéo thả được, chọc vào thì phản ứng,
> chớp mắt, thở, đổi biểu cảm, và chat với LLM (Claude / OpenAI / Ollama chạy trên máy).
> Chữ trả lời hiện dần trong bong bóng, miệng nhép theo.

## Chạy

Cần Rust ≥ 1.95 (`rustup update`).

```bash
cd waifu-desktop
export ANTHROPIC_API_KEY=sk-ant-...     # hoặc điền api_key trong config.toml
cargo run --release
```

Lần chạy đầu sẽ tạo file cấu hình tại
`~/Library/Application Support/waifu-desktop/config.toml` (macOS).
Chuột phải vào nhân vật → **📂 Mở thư mục cấu hình** để sửa.

Muốn chạy **hoàn toàn offline, miễn phí**: cài [Ollama](https://ollama.com), `ollama pull qwen2.5:7b`,
rồi trong `config.toml` đổi sang khối cấu hình Ollama có sẵn (provider `openai`, base_url `http://localhost:11434/v1`).

## Ngôn ngữ

`language = "vi" | "en" | "ja"` trong `config.toml` (hoặc chuột phải → 🌐 Ngôn ngữ) chọn ngôn ngữ cho:

- chữ trên menu, ô chat và thông báo lỗi;
- ngôn ngữ mô hình trả lời: một dòng cuối system prompt bắt trả lời bằng ngôn ngữ đó, kể cả khi persona viết bằng
  tiếng Việt (bỏ qua cách xưng hô tiếng Việt, giữ tính cách);
- câu chào và câu khi bị chọc. Các câu ở `[persona]` coi là viết bằng `persona.language` (mặc định `"vi"`). Với ngôn
  ngữ khác, app dùng bảng `[persona.en]` / `[persona.ja]` nếu nhân vật có, câu nào thiếu thì lấy câu chung của app:

```toml
[persona.en]
greeting = "Hi, I'm Nami! Right-click me for the menu, or press 💬 to chat."
poke_head = ["[happy] Hehe, that tickles!"]

[persona.ja]
greeting = "こんにちは、ナミだよ！"
```

Chữ tiếng Nhật dùng font Hiragino của macOS (Noto Sans CJK trên Linux, Yu Gothic/Meiryo trên Windows). Với bộ gõ tiếng
Nhật, Enter để chốt chữ không gửi tin nhắn; nhấn Enter lần nữa mới gửi. Từ khoá nhờ làm động tác ("wave", "手を振って",
"くるっと回って"…) nhận cả ba thứ tiếng.

## Cách dùng

| Thao tác | Kết quả |
|---|---|
| Kéo nhân vật | Di chuyển (vị trí được nhớ cho lần sau); trên macOS kéo được tới khi đỉnh đầu chạm thanh menu |
| Click vào đầu / người | Nhân vật phản ứng; chọc liên tục sẽ… dỗi |
| Click vào ngực | Ngực nảy tưng tưng (dao động tắt dần), rồi nhân vật ngượng/dỗi |
| **Cmd/Ctrl + lăn chuột** (hoặc chụm hai ngón) trên nhân vật, **Cmd/Ctrl +/-** | Phóng to / thu nhỏ (được nhớ trong `config.toml`) |
| Chuột phải → **🌐 Ngôn ngữ** | Tiếng Việt / English / 日本語: đổi chữ trên menu, câu thoại có sẵn và ngôn ngữ nhân vật trả lời (ghi `language` trong `config.toml`) |
| Chuột phải → **👤 Đổi nhân vật** | Đổi ngay sang nhân vật khác (Uma, Miu, `nami_video`) |
| Rê chuột lên nhân vật → nút 💬, hoặc nhấn **Enter** | Mở ô chat |
| **Esc** | Đóng ô chat |
| Chuột phải | Menu: trò chuyện, xoá hội thoại, đổi nhân vật, ngôn ngữ, thanh kích thước, luôn nằm trên cùng, mở cấu hình, thoát |

Vùng trong suốt quanh nhân vật **cho click xuyên qua** xuống app bên dưới (macOS).

Gõ tiếng Việt: bộ gõ Telex/VNI của macOS giữ chữ đang gõ ở dạng gạch chân; nhấn dấu cách thì nó chốt chữ nhưng nuốt
luôn phím cách (app chỉ nhận sự kiện nhả phím), nên "xin chào" thành "xinchào". App nhận ra phím được nhả ngay sau khi
chốt chữ mà chưa từng thấy lúc nhấn, và trả lại nó: dấu cách/dấu câu thành chữ, Enter thành Enter (một lần Enter vừa chốt
vừa gửi). Chữ tới trong lúc đang soạn được giữ tới khi chốt xong (`ImeOrder` trong `app.rs`). Nếu bộ gõ khác vẫn lỗi,
ghi lại sự kiện: `WAIFU_LOG_IME=1 cargo run --release 2> ime.log`, gõ một từ có dấu rồi dấu cách, gửi file `ime.log`.

Cửa sổ luôn vừa khít nhân vật: nếu bị phóng to hết cỡ (kể cả trạng thái được eframe nhớ trong `app.ron`) hoặc sai
cỡ, app tự đặt lại; mức phóng to bị giới hạn để cửa sổ không cao quá màn hình.

> Nhân vật mới từ một bức ảnh: xem mục [Tạo nhân vật mới từ một bức ảnh](#tạo-nhân-vật-mới-từ-một-bức-ảnh).

## Tối ưu phần cứng đã làm

- **Không WebView**: RAM thấp hơn hẳn Electron/Tauri. Một binary duy nhất, nhân vật mặc định nhúng sẵn bên trong.
- **Raster hoá 1 lần**: SVG được vẽ thành texture đúng độ phân giải màn hình (tính cả Retina) lúc khởi động
  và khi đổi màn hình. Mỗi khung hình chỉ là vài lệnh vẽ texture trên GPU.
- **Texture cắt sát**: mỗi lớp (mắt, miệng…) chỉ giữ vùng có hình, giảm mạnh VRAM.
- **Nhịp khung hình thích ứng**: 30 fps khi đứng yên, 60 fps khi đang nói/bị chọc/kéo (chỉnh `fps_idle`, `fps_active`).
- **GPU tiết kiệm điện** (`PowerPreference::LowPower`).
- **HTTP đồng bộ trên 1 thread** (ureq), không kéo theo async runtime.
- Build release: LTO + `codegen-units = 1` + strip.
- **Nhân vật video** (đo 03/12/2026, Apple Silicon, nhân vật đứng yên: CPU 33–35% → khoảng 15–23%):
  - Giải mã WebP bằng libwebp (`libwebp-sys`, có NEON), ghi thẳng RGBA đã nhân alpha vào bộ đệm texture của egui.
  - Vẽ lại đúng lúc khung video tới hạn (24 lần/giây khi đứng yên). Thread giải mã ngủ tới khung kế tiếp thay vì dậy
    mỗi 4 ms. Byte nén của các clip vừa phát được giữ trong RAM (tối đa 32 MB). Mặt nạ vùng bấm lấy mẫu 1/4 điểm ảnh.
  - macOS thường chạy thread giải mã trên nhân tiết kiệm điện: khoảng 7,5 ms/khung ở đó so với 3,2 ms trên nhân hiệu
    năng, nên "% CPU" trông cao hơn mức điện thực tốn.
  - Khi màn hình khoá/tắt hoặc cửa sổ bị che, app ngừng vẽ và ngừng giải mã (CPU về 0).
- **Đo khi chạy**: `WAIFU_STATS=1 cargo run --release` ghi mỗi 10 giây số khung giải mã/giây, ms/khung, cỡ bộ đệm và
  số khung vẽ/giây, thời gian `ui()`.

## Nhân vật mặc định: Uma

Binary nhúng sẵn Uma (một bức tranh anime liền, lớp mắt và miệng cắt từ ảnh biểu cảm vẽ bằng Qwen-Image). Miu (SVG) vẫn ở
`assets/characters/miu`; đặt `character = "miu"` để dùng lại.

Hiệu ứng ngực nảy dùng `chest_region = [x, y, rộng, cao]` trong `character.toml` (có ở Uma và `nami_video`): ảnh được vẽ bằng một lưới đỉnh, các đỉnh trong vùng elip dao động tắt dần, nên dùng được cho cả nhân vật
ghép lớp lẫn nhân vật video. Mép trên của vùng (chân ngực) đứng yên và biên độ lớn nhất ở giữa bầu ngực, nên cổ,
xương quai xanh và vai không bị kéo theo; đặt mép trên ngay dưới xương quai xanh. Uma là tranh liền nên `character.toml` có hai trường mới: `head_rot_scale = 0` (đầu không xoay, tránh lớp mắt/miệng lệch
khỏi bức tranh) và `head_region = [x, y, rộng, cao]` (vùng tính là "đầu" khi chọc, và điểm neo bong bóng). Nhân vật có đủ
lớp đầu riêng như Miu thì bỏ qua hai trường này. Chưa có lớp lông mày riêng; lông mày nằm trong lớp mắt.

## Nhân vật video: Nami

`assets/characters/nami_video/` gồm 23 clip động tác (WebP có alpha trong `clips/<id>/NNNN.webp`, danh sách ở
`clips.json`). Mọi clip bắt đầu và kết thúc ở cùng tư thế hub, nên app nối clip nào với clip nào cũng liền. Thư mục
này nằm trong `.gitignore` (khoảng 124 MB). Đặt `character = "nami_video"` trong `config.toml` để dùng.

```bash
cargo run --release -- --preview out.png wave_hello 60      # xem thử khung 60 của clip vẫy tay
```

App phát clip theo trạng thái (mục `[video]` trong `character.toml`):

| Lúc | Clip |
|---|---|
| Đứng yên | `idle_breathe` lặp; thỉnh thoảng chen `look_around` / `head_tilt` / `stretch_yawn`; để yên 5 phút thì `nod_off` |
| Chờ LLM / đang nói | `thinking` / `talk_gesture` lặp |
| Mở app / Thoát | `wave_hello` / `goodbye_wave` (app chờ vẫy xong mới đóng) |
| Bị chọc đầu, người, chọc liên tục | `head_tilt`, `surprised_flinch`, `shy_cheeks`; `angry_pout` |
| Thẻ cảm xúc `[happy]` `[sad]`… | `happy_jump` / `clap` / `heart_hands`, `sad_droop`, `surprised_flinch`, `angry_pout`, `shy_cheeks` |
| Thẻ hành động `[wave]` `[bow]` `[nod]` `[shake]` `[tilt]` `[point]` `[clap]` `[jump]` `[heart]` `[spin]` `[peek]` `[stretch]` `[dance]` `[bye]` | clip tương ứng |
| Chọc ngực | nảy tưng tưng ~1,1 s, rồi `poke_chest` (Uma: `hop_bounce` / `shy_cheeks`) |

**Nhờ nhân vật làm động tác**: cứ nói bình thường ("vẫy tay đi", "xoay 1 vòng xem nào", "cúi chào", "nhảy múa đi"…).
System prompt liệt kê từng thẻ kèm mô tả tiếng Việt của clip; nếu mô hình quên chèn thẻ, app tự nhận ra từ khoá trong
câu (có dấu hoặc không dấu, `llm::detect_action`) và vẫn diễn, kể cả khi không gọi được mô hình.

Rời clip lặp (đang nói, suy nghĩ): nếu khung đang hiện xa tư thế hub, app tua nhanh về hub theo đường ngắn hơn
(~0,45 s, dựa trên `hub_dist` của từng khung trong `clips.json`) rồi mới sang clip sau, để không lộ bóng mờ của hai
tư thế khác nhau; gần hub thì chuyển ngay (mờ chuyển 0,25 s). Clip một lần luôn chạy hết, việc tới sau phải xếp hàng. Thẻ cảm xúc không
xếp hàng: đang có động tác khác thì bỏ qua. Mỗi clip cảm xúc không lặp lại trong 20 s (`emotion_cooldown`).
Danh sách thẻ hành động được thêm vào system prompt tự động.

Khung hình không nằm sẵn trong RAM: một thread nền giải mã trước vài khung (~9 ms/khung trên Apple Silicon, khoảng
21 % một nhân ở 24 fps) và đẩy vào một texture GPU. Mặt nạ vùng bấm tính theo từng khung. App vẽ lại ít nhất 30 fps khi
dùng nhân vật video, đo được khoảng 36 % một nhân CPU và 120 MB RAM. Nhân vật video không nhép miệng theo chữ (clip đã có
cử động riêng). Kiểm tra tốc độ: `cargo test --release -- --ignored --nocapture decode_speed`.

## Tự làm nhân vật

Tạo thư mục `~/Library/Application Support/waifu-desktop/characters/<ten>/` gồm `character.toml`
(xem mẫu `assets/characters/miu/character.toml`) và các lớp ảnh **SVG hoặc PNG, cùng kích thước canvas**:

```
hair_back   body   head   blush
eyes_open   eyes_closed   eyes_happy  eyes_sad  eyes_angry  eyes_surprised   (eyes_shy…)
brows_neutral  brows_<cảm xúc>
mouth_neutral  mouth_talk  mouth_<cảm xúc>
```

Cảm xúc: `neutral happy sad surprised angry shy`. Thiếu lớp nào sẽ tự dùng bản neutral.
Rồi đặt `character = "<ten>"` trong config.

Xem thử mà không mở cửa sổ:

```bash
cargo run --release -- --preview out.png happy        # hoặc: ... neutral talk / neutral blink
cargo run --release -- --preview big.png neutral - 3  # tham số cuối: tỉ lệ phóng to
```

LLM được yêu cầu mở đầu câu bằng thẻ như `[happy]`, `[shy]`… để điều khiển biểu cảm.
Thẻ được tách khỏi chữ ngay cả khi bị cắt giữa hai gói stream.

## Cấu trúc

```
src/
  main.rs        khởi tạo cửa sổ trong suốt, đọc config, chế độ --preview
  app.rs         giao diện: avatar, bong bóng, ô chat, menu, click-through, nhịp khung hình
  avatar.rs      hoạt ảnh: thở, lắc đầu, chớp mắt, cảm xúc, nhép miệng, nảy khi bị chọc
  character.rs   nạp nhân vật, raster SVG/PNG → texture, mặt nạ vùng bấm
  video.rs       nhân vật video: thread giải mã WebP, chọn clip theo trạng thái, mờ chuyển, mặt nạ theo khung
  llm.rs         stream từ Anthropic / API dạng OpenAI; tách thẻ cảm xúc và thẻ hành động
  config.rs      config.toml
  fonts.rs       font hệ thống: có đủ dấu tiếng Việt + font tiếng Nhật dự phòng
  i18n.rs        ngôn ngữ vi / en / ja: chữ giao diện, câu thoại chung, quy tắc ngôn ngữ trả lời
  platform/      macOS: NSWindow (click-through, mọi Space, ẩn Dock); bản dự phòng cho OS khác
assets/characters/uma/          nhân vật mặc định (PNG, nhúng vào binary)
assets/characters/miu/          nhân vật SVG
assets/characters/nami_video/   nhân vật video (không nằm trong git)
```

## Lộ trình tiếp theo

- **Giai đoạn 2 — giọng nói**: thu micro + VAD → Whisper chạy trên máy (whisper.cpp/Metal) → LLM → TTS;
  nhép miệng theo biên độ âm thanh thay cho theo chữ.
- **Giai đoạn 3 — bộ nhớ + nhìn màn hình**: SQLite cho hồ sơ người dùng theo từng nhân vật;
  chụp màn hình bằng ScreenCaptureKit khi được hỏi, gửi cho mô hình có thị giác.
- **Giai đoạn 4 — agent điều khiển máy**: Accessibility API + CGEvent, hiển thị từng bước, nút dừng, hỏi xác nhận việc nhạy cảm.
- Live2D (Cubism Core qua FFI) hoặc VRM 3D (wgpu) nếu muốn hoạt ảnh mượt hơn kiểu ghép lớp.
- Click-through cho Windows (GetCursorPos) và Linux.
