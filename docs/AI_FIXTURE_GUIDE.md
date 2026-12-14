# Hướng dẫn tạo Profile Đèn DMX cho Lumora bằng AI / AI Fixture Profile Guide

Tài liệu này giúp bạn dùng AI (Claude, ChatGPT, Gemini...) để chuyển bảng kênh DMX từ **manual PDF** thành file JSON chuẩn UTF-8 cho **Lumora** (tương thích `catalog::read_profile` và có thể import trực tiếp qua `.json`, hoặc dùng file `.fxt` / `.pff` có sẵn).

This guide shows how to prompt an AI with any fixture **PDF manual** to generate a UTF-8 JSON fixture profile for **Lumora** (matching `catalog::read_profile`, importable directly as `.json`, alongside `.fxt` / `.pff` support).

---

## 1. Cách thực hiện / How to Use

1. **Chuẩn bị / Prepare:** Tải file PDF manual của đèn và xác định **DMX channel mode** bạn đang dùng trên đèn (ví dụ: `Standard 24CH`, `16CH`).
2. **Gửi cho AI / Prompt the AI:** Đính kèm file PDF manual và dán prompt mẫu bên dưới (thay `<MODEL>` và `<MODE>` bằng tên đèn và số kênh của bạn).
3. **Import vào Lumora / Import into Lumora:** Lưu kết quả JSON thành file UTF-8 `ten_den.json` và import trực tiếp vào Lumora.

---

## 2. Prompt mẫu gửi AI / Prompt Template

```text
Read the DMX channel table for <MODEL> in <MODE> mode from the attached PDF manual and output ONLY a valid UTF-8 JSON object matching this Lumora profile schema:

{
  "name": "<Brand> · <Model> (<N>ch)",
  "visual": "moving" | "beam" | "laser" | "fog" | "par",
  "panRange": 540,
  "tiltRange": 270,
  "frostRange": [128, 191],   // Optional: only if frost occupies a sub-range of its channel
  "lampOn": 202,              // Optional: DMX value for Lamp On (midpoint of range)
  "lampOff": 102,             // Optional: DMX value for Lamp Off
  "resetVal": 252,            // Optional: DMX value for Reset
  "channels": [
    {
      "attr": "<attr>",
      "label": "<Manual channel name>",
      "default": 0,
      "ranges": [{"from": 0, "to": 3, "kind": "closed"}, {"from": 4, "to": 103, "kind": "strobe"}, {"from": 104, "to": 255, "kind": "open"}],
      "colors": [{"from": 0, "to": 6, "color": "#ffffff"}],
      "gobos": [{"from": 0, "to": 9, "gobo": "open", "shake": false}]
    }
  ]
}
```

---

## 3. Danh sách `attr` hợp lệ / Valid Channel `attr` Values

| Nhóm / Group | `attr` |
|---|---|
| Chuyển động / Movement | `pan`, `panFine`, `tilt`, `tiltFine`, `speed` |
| Cường độ & Màn trập / Intensity & Shutter | `dimmer`, `strobe` (dùng cho cả Shutter & Strobe / used for both Shutter & Strobe) |
| Màu sắc / Color | `red`, `green`, `blue`, `white`, `amber`, `uv`, `cyan`, `magenta`, `yellow`, `colorWheel` |
| Quang học / Optics | `gobo`, `gobo2`, `gobo3`, `goboRotation`, `prism`, `prism2`, `prismRotation`, `focus`, `zoom`, `iris`, `frost` |
| Điều khiển & Hiệu ứng / Control & FX | `lamp`, `reset`, `fog`, `unused` |

- **Gobos hợp lệ / Valid `gobo` names:** `open`, `dots`, `ring`, `star`, `triangle`, `cross`, `lines`, `sun`, `flower`, `spiral`, `squares`, `breakup`, `galaxy`, `heart`, `scroll`.
- **Prism ranges:** Trên kênh `prism`, dùng `"ranges": [{"from": <on_val>, "to": 255, "kind": "on"}]`.

---

## 4. Quy tắc an toàn bắt buộc / Mandatory Safety Rules

> [!CAUTION]
> **Không bao giờ để `default` của kênh `lamp` hoặc `reset` rơi vào vùng `resetVal ± 5`!**
> Nhiều đèn đặt `Reset` ở `250–255`. Nếu `default` là `255`, đèn sẽ tự reset và tắt bóng mỗi khi mở phần mềm.

1. **`lampOn` / `lampOff` / `resetVal`:** Luôn lấy giá trị **ở giữa dải** (ví dụ dải `200–205` -> chọn `202`, dải `250–255` -> chọn `252`), tránh lấy giá trị mép.
2. **Startup `default` cho kênh `lamp` & `reset`:**
   - Kênh `lamp` (hoặc `Lamp / Reset` chung kênh): đặt `default` = `lampOn` (ví dụ `202`) hoặc `0`, **tuyệt đối không nằm trong `[resetVal - 5, resetVal + 5]`**.
   - Kênh `reset` riêng: đặt `default: 0` (hoặc giá trị an toàn ngoài vùng `resetVal ± 5`).
3. **Startup `default` cho `dimmer` & `strobe`:**
   - `dimmer`: đặt `255` (hoặc giá trị `100%` nếu dimmer đảo ngược).
   - `strobe` (shutter): đặt giá trị **Open** (ví dụ `255` hoặc `open.from`), không đặt vào vùng `closed` nếu muốn đèn sáng ngay.
4. **`frostRange`:** Chỉ thêm `"frostRange": [from, to]` khi kênh `frost` chia nhiều chức năng (ví dụ `128–191` là Frost, `192–255` là Rainbow). Nếu cả `0–255` là Frost thì không cần.
5. **UTF-8 & `unverified`:** Lưu file với mã hóa UTF-8 (không BOM). Nếu đèn thuộc loại chưa rõ và có kênh `unused`, thêm `"unverified": true` để kiểm tra lại trước khi chạy show.
