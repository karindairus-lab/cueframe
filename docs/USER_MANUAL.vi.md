# Hướng Dẫn Sử Dụng Lumora (User Manual)

[English](USER_MANUAL.md) · [Quay lại README](../README.md)

**Lumora** là phần mềm thiết kế sân khấu 3D và bàn điều khiển ánh sáng show trực tiếp viết bằng Rust (`egui` + OpenGL 3.3 Core). Bạn có thể dựng sân khấu 3D, patch đèn từ thư viện offline hơn 2.400 mẫu đèn, lập trình scene/cue theo timecode và xuất tín hiệu ra đèn thật qua **Art-Net**, **sACN (E1.31)**, **Enttec USB DMX Pro**, **MIDI**, và **Phone LAN Remote**.

---

## Mục Lục

1. [Khởi Động Nhanh & Định Dạng File](#1-khởi-động-nhanh--định-dạng-file)
2. [Bố Cục Giao Diện & 4 Chế Độ Làm Việc](#2-bố-cục-giao-diện--4-chế-độ-làm-việc)
3. [Chế Độ Build (`Stage` & `Patch`)](#3-chế-độ-build-stage--patch)
4. [Chế Độ Program (`Looks`, `Cues`, `Pixels`)](#4-chế-độ-program-looks-cues-pixels)
5. [Chế Độ Show (`Perform` — Vận Hành Live)](#5-chế-độ-show-perform--vận-hành-live)
6. [Hệ Thống An Toàn Show Thực Tế (`Blind`, `Prog Fade`, `Pyro Safe`)](#6-hệ-thống-an-toàn-show-thực-tế-blind-prog-fade-pyro-safe)
7. [Chế Độ Setup (`Output`, `MIDI`, `Remote`)](#7-chế-độ-setup-output-midi-remote)
8. [Bảng Lệnh Console Nhanh (`/`)](#8-bảng-lệnh-console-nhanh-)
9. [Phím Tắt & Tham Số Dòng Lệnh (CLI)](#9-phím-tắt--tham-số-dòng-lệnh-cli)
10. [Xuất File & Checklist Trước Giờ Diễn](#10-xuất-file--checklist-trước-giờ-diễn)

---

## 1. Khởi Động Nhanh & Định Dạng File

### Biên dịch và mở ứng dụng
```sh
cargo build --release
./target/release/lumora
```
Mở thẳng show mẫu đại nhạc hội 100.000 khán giả (296 đèn trên 12 Universe) ở chế độ đánh live (`Show`):
```sh
./target/release/lumora ../concert_200.cueframe --tab show
```
Hoặc trong app, bấm vào tên show ở góc trên bên trái (`Nightfall ▾`) → chọn **Open festival 100K (296 fixtures)** hoặc **Open example**.

### Các định dạng file hỗ trợ
- **`.lumora`** — Định dạng gốc của Lumora (lưu đầy đủ sân khấu 3D, profile đèn, patch, nhóm đèn + mức submaster, preset, scene, cue, pixel map và cấu hình MIDI).
- **`.cueframe` / `.json`** — Hỗ trợ mở trực tiếp file show cũ; file `.cueframe` có thể lưu đè tại chỗ, còn file JSON v1/v2 import vào sẽ yêu cầu lưu sang file `.lumora` mới để bảo toàn file gốc.
- **Import Profile & Patch (`Import`)** — Hỗ trợ **GDTF**, **QLC+ (`.qxf`)**, **Open Fixture Library (OFL JSON)**, **MVR**, và **Patch CSV**.

---

## 2. Bố Cục Giao Diện & 4 Chế Độ Làm Việc

Thanh điều hướng dọc bên trái chia quy trình làm show thành 4 giai đoạn:

| Chế độ | Phím tắt | Màn hình con | Chức năng chính |
| :--- | :--- | :--- | :--- |
| **Build** | `⌘1` | `Stage`, `Patch` | Dựng sân khấu 3D, màn LED, khán đài, patch đèn và chia nhóm |
| **Program** | `⌘2` | `Looks`, `Cues`, `Pixels` | Lập trình Programmer, Preset, Scene, Cue List timecode và Pixel Map |
| **Show** | `⌘3` | `Show` (`Perform`) | Giao diện đánh live tối giản (Pads, Busk, Group Masters, Beat FX, Pyro Safe) |
| **Setup** | `⌘,` | `Output`, `MIDI`, `Remote` | Cài đặt Art-Net/sACN/USB DMX, DMX Monitor/Park, MIDI Wing, Phone Remote |

### Thanh trên & Thanh trạng thái
- **Top Bar**: Menu Show (`New`, `Open`, `Save`, `Export`, `Undo/Redo`, `Controls`), thanh trượt **Grand Master**, nút trạng thái **DMX LIVE / DMX OFF** (bấm để mở nhanh `Setup → Output`), và nút **Blackout** (`Space`).
- **Status Bar**:
  - **Command Line (`>`)**: Hoạt động ở mọi màn hình trừ `Show` (nhấn `/` để gõ lệnh nhanh).
  - **Thông tin Show**: Cue đang chạy, số lượng đèn/universe, kích thước sân khấu hoặc thông báo hệ thống.
  - **Telemetry**: Nhãn `GPU` / `CPU`, `FPS`, tần số xuất DMX (`40 Hz`), và `Timecode` (`HH:MM:SS:FF`).
- **Toàn màn hình (`Expand`)**: Ẩn thanh trái/trên để tối đa không gian 3D, vẫn giữ nút **Blackout** nổi ở góc trên phải. Nhấn `Escape` hoặc `Exit full view` để thoát.

---

## 3. Chế Độ Build (`Stage` & `Patch`)

### Sân Khấu 3D (`Build → Stage`)
- **Công cụ thao tác**: `Orbit` (xoay góc nhìn), `Move` (`W`, giữ `Option` + kéo để nâng/hạ độ cao Y), `Aim` (click trực tiếp lên sàn/sân khấu để chĩa đầu đèn moving đang chọn), `Rotate` (`E`, giữ `Option` + kéo để nghiêng).
- **Grid Snap**: `Free`, `1 cm`, `5 cm`, `10 cm`, `25 cm`, `50 cm`, `100 cm`.
- **Góc nhìn Camera**: `Front`, `3/4`, `Top`, `Side`, và **`Focus`** (`Shift+F` để phóng cận vào cụm đèn hoặc vật thể đang chọn). Nhấp đúp ở chế độ `Orbit` để về góc `3/4`.
- **Menu View**: `GPU renderer` (OpenGL 3.3 HDR Bloom, khói 3D động, thấu kính Fresnel, chiếu sáng 3D toàn cảnh), `Ground grid`, `Light beams`, `Fixture labels`, `Hide walls and roof`.
- **Chất lượng (`Quality`)**: `Saver`, `Low`, `Medium`, `High` (`24 / 30 / 40 / 60 fps`).

### Vật Thể Sân Khấu, Khán Đài & Màn Hình LED Tạo Hình
- **37 loại Scenery**: Truss, truss tròn, tháp truss, bục riser, loa line array, sub đơn/đôi, loa monitor, hàng rào rào chắn, sàn catwalk, sân khấu tròn, biển khán giả, nhà bạt, quả cầu gương, sàn nhảy, và import mô hình 3D **Wavefront `.obj`**.
- **Màn hình LED (`LED wall` / `LED floor`)**:
  - 6 hình khối: `Rectangle`, `Diamond`, `Triangle`, `Circle`, `Hexagon`, `Chevron`.
  - 8 bố cục sân khấu LED dựng sẵn (`Diamond Center`, `Triangle Prism`, `Hex Honeycomb`, `Curved Arena`, `Arch + Wings`, `EDM Chevrons`, `Portal + Floor`, `Vertical Totems`).
  - Hỗ trợ nội dung `Solid`, `Image` (PNG/JPEG), `Animated` (sóng nhạc), `Off` và chia lưới cabinet (`cols × rows`, pitch).

### Patch Đèn (`Build → Patch`)
- **Hộp thoại Patch (`+ Fixtures`)**:
  - Tìm kiếm trong **hơn 2.400 profile đèn offline** (`Search fixture library…`) theo hãng, dòng đèn, số kênh; chọn template dựng sẵn hoặc import GDTF/QXF/OFL.
  - Chọn tên, số lượng, Universe (`1..63999`), địa chỉ đầu (`1..512`), `Find free range`, và `Mount on the floor`.
- **Quản lý Patch & Nhóm**: Đổi tên, địa chỉ, `Duplicate`, đảo chiều `Invert pan` / `Invert tilt`, và lưu **Fixture Groups** để gọi nhanh hoặc kéo Group Submaster khi diễn.

---

## 4. Chế Độ Program (`Looks`, `Cues`, `Pixels`)

### Programmer (`Quick`, `Pos`, `Beam`, `FX`)
Chọn đèn trên sân khấu 3D hoặc qua nút nhóm, sau đó chỉnh thông số bên bảng **Programmer**:
- **Thao tác nhanh**: `Full`, `50%`, `0%`, `Locate` (sáng trắng 100% ở Pan/Tilt `0°`), `Home`, `Clear` / `Clear all`.
- **Vị trí (`Pos`)**:
  - **12 Position Presets hình học**: `Cross`, `Criss-Cross`, `Fan Out`, `Fan In`, `Center`, `Curtain`, `V-Shape`, `A-Frame`, `High/Low`, `Crowd`, `Sky`, `Split L/R` tự tính theo tọa độ 3D thực của từng đèn + thanh chỉnh **Spread**.
  - **2D Pan/Tilt Pad**: Chế độ phân bổ đa đèn **`Relative`**, **`Mirror` (Sym)**, **`Fan`**, **`Absolute`**; khóa trục độc lập (**`XY`**, **`Pan`**, **`Tilt`** hoặc giữ `Shift` khi kéo); **`Align P`**, **`Align T`**, **`Flip`**. Chỉnh Pan tuyệt đối không làm lệch Tilt (và ngược lại) kể cả khi đang dùng Position Preset. Cuộn chuột trên pad để vi chỉnh 16-bit (`Shift` = nhanh, `Alt/Option` = siêu mịn).
- **Quang học (`Beam`)**: `Zoom`, `Strobe`, `Color wheel`, `Gobo` (kèm ảnh gobo tùy chỉnh), `Gobo rotation`, `Prism` (`Beam count 2..16`, `Beam separation`, `Lock prism angle`, `Prism rotation`), `Frost`, `Focus`, `White / Amber / UV`, và các kênh phụ riêng của đèn.
- **Hiệu ứng & MAtricks (`FX`)**: `Circle`, `Figure eight`, `Pan sweep`, `Tilt sweep`, `Fan`, `Rainbow`, `Color wave`, `Chase`, `Pulse`, `Saw`, `Strobe`, `Pixel`, `Tilt saw` cùng bộ chia **`MAtricks`** (`Wings`, `Blocks`, `Groups`, `Form`, `Phase`).

### Selective Presets & Scene (`Program → Looks`)
- **Presets Pool**: Lưu preset chọn lọc theo loại (`All`, `Position`, `Color`, `Beam`, `Dimmer`). Khi sửa preset và bấm **`Upd`**, mọi Scene đang tham chiếu preset đó sẽ tự cập nhật mà không ghi đè các thuộc tính khác.
- **Scene Bank**: Chia tối đa 20 trang, chỉnh `Fade`, `Momentary flash`, `Scene level`, và **Merge Mode** (`LTP`, `HTP`, `Temp`).
- **Step Chase Builder**: Ghi tối đa 128 bước, đồng bộ BPM hoặc theo giây, chỉnh crossfade và chế độ chạy `Loop / Once / Bounce / Random`.

### Cue List & Timecode (`Program → Cues`)
- Bảng cue đa track với `GO ›`, `‹ Back`, `Play cues`, `Auto follow`, thanh timeline trực quan, `Delay`, `Fade`, `Hold`, và **`MIB` (Move-In-Black)** tự xoay sẵn hướng/gobo khi đèn đang tắt trước cue tiếp theo.
- **Reference Audio**: Nạp file nhạc để tự phân tích BPM, vẽ waveform và rải thời gian cue tự động theo đoạn nhạc hoặc số bar.

### Pixel Mapper (`Program → Pixels`)
- Tạo hiệu ứng `Bands`, `Ripple`, `Checker`, hoặc `Image` (PNG/JPEG), tùy chỉnh lưới `cols × rows`, `Mirror`, `Speed`, `Scale` rồi bấm **Apply to selected fixtures**.

---

## 5. Chế Độ Show (`Perform` — Vận Hành Live)

Màn hình `Show` được thiết kế gọn sạch để chạy show thực tế (ẩn các nút ghi/sửa Scene để tránh bấm nhầm):
- **Cột Master bên phải**:
  - Ô nhập `BPM` + nút `Tap` bắt nhịp tay.
  - **Speed Master**: Nút nhân tốc độ **`½×`**, **`1×`**, **`2×`**.
  - Cần gạt **Grand Master** (`0–100%`).
  - **`Hold freeze`** (hoặc giữ `Tab`), **`Hold strobe`** (hoặc giữ `Shift`), chỉnh tần số Strobe (`1–15 Hz`), kiểu chớp (`All / Sweep / Bounce / Random`), `White` và **`Release all`**.
- **Dock dưới (`Pads` | `Busk` | `Groups`)**:
  - **`Pads`**: Bảng nút bấm Scene kèm phím tắt (`1–9`, `0`, `Q–P`, `A–L`, `Z–M`), đèn báo `ON AIR` / `FLASH` / `CHASE` và cần fader riêng cho từng Scene.
  - **`Busk`**: Deck đánh live tức thì gồm 3 cột: chọn nhóm đèn + mức `Prog Fade` (`0s–4s`), bảng Position Presets + 10 màu sân khấu chuẩn, và 10 hiệu ứng FX động/dimmer.
  - **`Groups`**: Dàn cần gạt **Group Submasters** (`0–100%`) cho từng nhóm đèn kèm nút `100` / `0` nhanh.
- **Dải `BEAT FX` (Bắt nhịp hiệu ứng đặc biệt)**:
  - 4 đèn báo nhịp + nút `Sync 1` đặt lại phách 1.
  - Chế độ bắt nhịp (`Now`, `Beat`, `Bar`), độ dài nhịp nổ (`0.5b–4b`), `Loop` lặp tự động, và nút kích hoạt **`Flame`**, **`CO2`**, **`Spark`**, **`Laser`**, **`Confetti`**, **`All Pyro`**, **`Stop FX`**.

---

## 6. Hệ Thống An Toàn Show Thực Tế (`Blind`, `Prog Fade`, `Pyro Safe`)

### Chế Độ Blind (`⌘B`) & Programmer Crossfade (`Prog Fade`)
- Bật **`Blind`** trong `Program` (hoặc nhấn `⌘B` / lệnh `blind on`) để chỉnh sửa, thử màu/vị trí trên sân khấu 3D trong khi **tín hiệu DMX ra sân khấu thật được cách ly hoàn toàn**.
- Nhấn **`Apply`** (`⇧⌘B` / `blind apply`) để đẩy programmer ra đèn thật. Nếu `Prog Fade` (`0.0–10.0s`) lớn hơn 0, DMX sẽ crossfade mượt mà thay vì nhảy giật. Nếu đang giữ `Freeze`, DMX vẫn giữ nguyên trạng thái đóng băng cho đến khi nhả `Freeze`.

### Khóa An Toàn Pháo/Lửa/Laser (`Pyro Safe`)
- **Mặc định khóa khi mở app**: `Pyro Safe` luôn tự động bật khi khởi động, tạo show mới hoặc mở show.
- **Phạm vi bảo vệ**: Bao gồm **Flame**, **CO2**, **Spark**, **Confetti** và **Laser** (kể cả đèn import từ GDTF/QXF/OFL và các kênh nguy hiểm trên đèn đa năng, trong khi vẫn giữ nguyên pan/tilt).
- **Chốt chặn cuối cùng trước khi xuất DMX**: Mọi kênh thuộc danh sách bảo vệ đều bị ép về `0` ngay trước khi gói DMX rời máy (kể cả khi có giá trị programmer hay channel park). Khi khóa đang bật, các nút kích hoạt Pyro/Laser bị chặn và mọi vòng lặp FX đang chạy sẽ tự hủy. `Hold freeze` không bao giờ giữ lửa/pháo.
- **Chống nổ khi mở khóa (Unlock Hold)**: Khi bạn chuyển sang `Pyro Armed`, các máy hiệu ứng đang có mức > 0 sẽ tiếp tục bị giữ ở `0` cho tới khi tín hiệu điều khiển của chúng về `0` một lần — đảm bảo mở khóa không bao giờ làm phụt lửa ngoài ý muốn.
- **Ngắt khung hình trễ (Stale-Frame Cut) & Dừng sACN an toàn**: Nếu giao diện bị treo quá **200 ms** (ví dụ đang mở hộp thoại chọn file), bộ phát mạng/USB tự động đưa các kênh pyro/laser về `0`. Khi tắt sACN, app gửi 3 frame `0` trước khi gửi gói `Stream_Terminated`.

---

## 7. Chế Độ Setup (`Output`, `MIDI`, `Remote`)

### Xuất Tín Hiệu DMX & Giám Sát (`Setup → Output`)
- **3 Chuẩn xuất DMX (40 Hz)**:
  - **Art-Net** (UDP `6454`): Broadcast (`255.255.255.255`), Localhost, hoặc quét node tự động bằng **`Scan nodes`** (ArtPoll / ArtPollReply).
  - **sACN / E1.31** (UDP `5568`): Multicast hoặc Unicast với `Priority` (`0–200`).
  - **Enttec USB DMX Pro**: Cổng serial `57600 8N2` (`Scan USB` để tìm cổng và chọn Universe).
- **DMX Monitor & Test/Park**: Theo dõi 512 kênh từng Universe (chia 4 trang `1–128` .. `385–512`), rê chuột xem tên đèn/kênh và bấm vào ô kênh để **Test / Park** giá trị cố định (`0–255`).

### MIDI & Timecode (`Setup → MIDI`)
- **Đồng bộ**: Nhận **MIDI Clock** (BPM + Start/Stop) và **MIDI Timecode (MTC)**.
- **Hỗ trợ MIDI Wing (21 đích điều khiển)**: Dùng **`Learn control`** hoặc **`Manual bind`** (Channel `1..16`, `CC` / `Note`, số `0..127`) để gán cho:
  - Cần gạt liên tục (CC): `Grand master`, `Selected intensity`, `Scene level`, `Group master` (gán theo ID nhóm cố định), `Speed master`, `Programmer fade`.
  - Nút / Pad: `Scene`, `Hold scene`, `Next cue`, `Previous cue`, `Blackout`, `Tap tempo`, `Sync downbeat`, `Blind toggle`, `FX: Flame`, `FX: CO2`, `FX: Spark`, `FX: Laser`, `FX: All Pyro`, `Stop FX`, `Release`.

### Điều Khiển Qua Điện Thoại (`Setup → Remote`)
- Mở máy chủ HTTP nội bộ tại **port 7000**, cung cấp đường link ghép nối để bật Scene, chạy Cue, kéo Grand Master, Tap BPM và Blackout trực tiếp trên trình duyệt iOS Safari / Android Chrome cùng mạng Wi-Fi.

---

## 8. Bảng Lệnh Console Nhanh (`/`)

Nhấn `/` ở bất kỳ màn hình nào (trừ `Show`) để nhập lệnh:

| Lệnh | Tác dụng |
| :--- | :--- |
| `fix 1..12 at 80` / `1 thru 8 @ full` | Chọn đèn và đặt cường độ (`full`, `out`, `zero`, `%`) |
| `group <tên\|số>` / `odd` / `even` | Chọn theo nhóm, hoặc chọn đèn lẻ/chẵn |
| `color <red\|green\|blue\|cyan\|magenta\|yellow\|amber\|pink\|white\|warm\|uv>` | Đổi màu cụm đèn đang chọn |
| `pos <cross\|crisscross\|fanout\|fanin\|center\|curtain\|v\|a\|highlow\|crowd\|sky\|split>` | Áp Position Preset hình học |
| `preset <tên\|số>` / `scene <tên\|số>` / `cue <số>` | Gọi Preset, bật Scene hoặc chạy Cue |
| `go` / `back` / `locate` / `home` | Chạy cue tới/lui hoặc Locate/Home đèn đang chọn |
| `clear` / `clear all` | Xóa Programmer của đèn đang chọn hoặc toàn bộ |
| `blackout [on\|off]` | Bật/tắt Blackout |
| `blind [on\|off\|apply]` | Bật/tắt chế độ Blind hoặc đẩy ra DMX |
| `pt <giây>` | Đặt thời gian Programmer Fade (`0–10s`) |
| `speed <hệ số>` | Đặt hệ số Speed Master (`0.25–4.0×`) |
| `pyro [lock\|unlock]` | Khóa (`safe`) hoặc mở khóa (`arm`) Pyro Safe |
| `park [U.]Ch at <0..255\|%>` / `unpark [U.]Ch\|all` | Khóa cứng (Park) hoặc nhả kênh DMX |

---

## 9. Phím Tắt & Tham Số Dòng Lệnh (CLI)

### Phím Tắt
| Phím tắt | Phạm vi | Chức năng |
| :--- | :--- | :--- |
| `Space` | Toàn app (khi không gõ chữ) | Bật/tắt Blackout |
| `Escape` | Toàn app | Thoát Full View, hoặc Release toàn bộ playback |
| `/` | Ngoài màn hình `Show` | Mở ô nhập lệnh Console |
| `1–9`, `0`, `Q–P`, `A–L`, `Z–M` | Toàn app (khi không gõ chữ) | Bật/tắt hoặc Flash các Scene trên trang hiện tại |
| `Giữ Tab` | `Show` | Đóng băng ánh sáng hiện tại (`Freeze`) |
| `Giữ Shift` | `Show` | Nháy Strobe tức thời |
| `Shift+F` | Các màn hình có 3D Stage | Phóng camera (`Focus`) vào đèn/vật thể đang chọn |
| `W` / `E` | `Build → Stage` | Chuyển công cụ Move / Rotate |
| `⌘B` / `⇧⌘B` | Toàn app | Bật/tắt `Blind` / `Apply Blind` ra DMX |
| `⌘1` / `⌘2` / `⌘3` / `⌘,` | Toàn app | Chuyển nhanh `Build` / `Program` / `Show` / `Setup` |
| `⌘S` / `⇧⌘S` / `⌘O` / `⌘N` | Toàn app | Lưu / Lưu mới / Mở / Tạo show mới |
| `⌘Z` / `⇧⌘Z` (`⌘Y`) | Toàn app | Undo / Redo |

### Tham Số Dòng Lệnh (CLI)
```sh
lumora [FILE_SHOW] [--tab <tên>] [--scene <tên|số>] [--select <tên_đèn>] [--size <WxH>] [--screenshot <file.png>] [--library <từ_khóa>] [--icon <file.png>]
```

---

## 10. Xuất File & Checklist Trước Giờ Diễn

### Các định dạng xuất (`Menu Show`)
- **Interactive Client Stage (`.html`)**: File web 3D chạy offline để gửi khách hàng duyệt sân khấu (tự loại bỏ bản vẽ mặt bằng nội bộ).
- **Patch CSV (`.csv`)** & **Equipment Report (`.txt`)**: Bảng địa chỉ DMX từng Universe, thống kê module LED và danh sách Cue.
- **Stage Image (`.png`)**: Ảnh kết xuất sân khấu độ phân giải `1600×900`.

### Checklist Trước Khi Lên Đèn Show Thật
1. **Kiểm tra Patch & DMX**: Vào `Setup → Output`, chọn `Art-Net` / `sACN` / `USB DMX Pro`, quét node/cổng USB và kiểm tra thử từng kênh trong **DMX Monitor**.
2. **Kiểm tra trạng thái `Pyro Safe`**: Luôn giữ `Pyro Safe` khóa trong lúc test đèn và lập trình; chỉ mở sang `Pyro Armed` khi khu vực sân khấu đã an toàn tuyệt đối.
3. **Chỉnh đèn sống an toàn với `Blind` + `Prog Fade`**: Nhấn `⌘B` trước khi chỉnh vị trí/màu giữa show, kiểm tra trên 3D rồi nhấn `⇧⌘B` (`Apply`) với `Prog Fade` `0.5–2.0s`.
4. **Kiểm tra Blackout & Release**: Thử phím `Space` (Blackout) và nút `Release all` trước giờ mở cửa.
