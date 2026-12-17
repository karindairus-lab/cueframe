use serde::{Deserialize, Serialize};

/// Supported UI display languages for Lumora.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    En,
    Vi,
    Es,
    Zh,
}

/// All supported languages in display order.
pub const ALL: [Lang; 4] = [Lang::En, Lang::Vi, Lang::Es, Lang::Zh];

impl Lang {
    /// All supported languages in display order.
    pub const ALL: [Lang; 4] = ALL;

    /// Short uppercase language code for compact UI badges.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Vi => "VI",
            Lang::Es => "ES",
            Lang::Zh => "ZH",
        }
    }

    /// Native display label for language pickers and menus.
    pub fn label(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Vi => "Tiếng Việt",
            Lang::Es => "Español",
            Lang::Zh => "中文",
        }
    }

    /// Parse a POSIX or BCP-47 locale string (e.g. `"vi_VN.UTF-8"`, `"es-ES"`, `"zh_CN"`)
    /// into a supported `Lang`, falling back to `Lang::En`.
    pub fn from_locale_str(locale: &str) -> Self {
        let trimmed = locale.trim();
        if trimmed.is_empty() {
            return Lang::En;
        }
        let primary = trimmed
            .split(['_', '-', '.', '@', ':'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        match primary.as_str() {
            "vi" => Lang::Vi,
            "es" => Lang::Es,
            "zh" => Lang::Zh,
            _ => Lang::En,
        }
    }

    /// Detect the system UI language from environment locale variables.
    ///
    /// Always returns `Lang::En` when compiled under `cfg(test)` so existing
    /// English-label UI tests remain deterministic regardless of host locale.
    pub fn detect_system() -> Self {
        if cfg!(test) {
            return Lang::En;
        }
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(key) {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    return Self::from_locale_str(trimmed);
                }
            }
        }
        Lang::En
    }
}

impl Default for Lang {
    fn default() -> Self {
        Self::detect_system()
    }
}

/// All core UI translation keys covered by [`tr`].
#[allow(dead_code)]
pub const CORE_KEYS: &[&str] = &[
    // Modes & Screens
    "Build",
    "Program",
    "Show",
    "Setup",
    "Stage",
    "Patch",
    "Looks",
    "Cues",
    "Pixels",
    "Output",
    "MIDI",
    "Remote",
    // Top Bar & Menus
    "Blackout",
    "Master",
    "DMX LIVE",
    "DMX OFF",
    "Smoke",
    "Actions…  ⌘K",
    "New show",
    "Open show…",
    "Save show",
    "Save as (.lumora)…",
    "Undo",
    "Redo",
    "Controls",
    "★ Favorites",
    "Venue Rigs (Montaje)…",
    "Restore Backup…",
    "Language",
    // Stage & Patch
    "Fixture patch",
    "+ Patch fixtures",
    "Import…",
    "Export…",
    "New Profile",
    "Create on Faders",
    "Rig on Truss",
    "Add scenery",
    "Lock object",
    "Group objects",
    "Ungroup",
    // Show & Automation
    "Pads",
    "Busk",
    "Groups",
    "AI / Audio",
    "Al ritmo",
    "AI Show",
    "AI Auto-Program",
    "Cue list",
    "GO ›",
    "‹ Back",
    "Release all",
    "Pyro Safe",
    "Pyro Armed",
    "Blind",
    "Apply",
    // Common Actions & Lighting Controls
    "Cancel",
    "Close",
    "Delete",
    "Duplicate",
    "Rename",
    "Reset",
    "Clear",
    "Search…",
    "Fixtures",
    "Channels",
    "Universe",
    "Dimmer",
    "Color",
    "Position",
    "Effects",
    "Presets",
    "Scenes",
    "Strobe",
    "Speed",
    "Fade",
    // Wave 2 & 3: Output Subtabs, Nodes & RDM, Live Fixture Test & Interchange
    "DMX I/O & Monitor",
    "Nodes & RDM",
    "Live Fixture Test",
    "Live Test…",
    "Console Patch Report…",
    "Export lighting plot (.pdf)",
    "Export OpenEXR frame (.exr)",
    "Export Radiance frame (.hdr)",
    "A3 landscape · stage plan, patch and warnings",
    "Current camera · linear RGB · uncompressed HALF",
    "Current camera · linear RGBE · Radiance HDR",
    "Lighting plot exported.",
    "OpenEXR frame exported.",
    "Radiance HDR frame exported.",
    "GPU preview is required for HDR export.",
    "Export GDTF…",
    "Export MVR…",
    "Re-import MVR (Diff)…",
    "Discover RDM",
    "Identify",
    "Confirm RDM Write",
    "ArtSync / sACN Sync",
    "Audit Log",
    "Lamp & Reset (Hold 5s)",
    "Reset Test Overrides",
    // MVR-xchange
    "MVR-xchange (LAN)",
    "Station Name",
    "MVR Group",
    "Start Station",
    "Stop Station",
    "Listening on",
    "Peer IP:port",
    "Join",
    "Discover",
    "mDNS unavailable · use IP:port",
    "No stations in this group",
    "Connected",
    "Comment (optional)",
    "Push MVR Commit",
    "Pull MVR (Diff)",
    "Last MVR diff",
    "Added",
    "Updated",
    "Unpatched",
    "Unchanged",
    "Missing (kept)",
    "Warnings",
    "Invalid station name or MVR group",
    "Station unavailable",
    "Exit Show mode to pull MVR",
    "MVR diff applied · Pyro Safe",
    "Connected to MVR station",
    "MVR commit published",
    "Published · unreachable peers",
    "No MVR commit available",
    // LED screens
    "Display", "Animated visual", "Solid color", "Artwork image", "Video", "Off",
    "Brightness", "Video/GIF/WebP path…", "Loop media", "Change image…", "Load image…",
    "IMAG camera", "Camera position (m)", "Target (m)", "Vertical FOV",
    "All IMAG screens share this camera.", "Syphon servers", "Server name",
    "The first active Syphon screen feeds mapped LED bars.",
    "Refresh", "No servers found", "Syphon requires macOS.",
];

/// Internal lookup returning `(Vietnamese, Spanish, Chinese)` for a known English UI key.
fn lookup_translations(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match key {
        // Modes & Screens
        "Build" => Some(("Thiết kế", "Montar", "搭建")),
        "Program" => Some(("Lập trình", "Programar", "编程")),
        "Show" => Some(("Trình diễn", "Espectáculo", "演出")),
        "Setup" => Some(("Cài đặt", "Ajustes", "设置")),
        "Stage" => Some(("Sân khấu", "Escenario", "舞台")),
        "Patch" => Some(("Đấu nối", "Parcheo", "配接")),
        "Looks" => Some(("Cảnh sáng", "Escenas", "场景")),
        "Cues" => Some(("Cảnh diễn", "Cues", "演出步")),
        "Pixels" => Some(("Điểm ảnh", "Píxeles", "像素")),
        "Output" => Some(("Ngõ ra", "Salida", "输出")),
        "MIDI" => Some(("MIDI", "MIDI", "MIDI")),
        "Remote" => Some(("Điều khiển xa", "Remoto", "远程控制")),

        // Top Bar & Menus
        "Blackout" => Some(("Tắt toàn bộ", "Apagón", "全黑")),
        "Master" => Some(("Tổng", "Maestro", "总控")),
        "DMX LIVE" => Some(("DMX TRỰC TIẾP", "DMX EN VIVO", "DMX 实时")),
        "DMX OFF" => Some(("DMX TẮT", "DMX APAGADO", "DMX 关闭")),
        "Smoke" => Some(("Khói", "Humo", "烟雾")),
        "Actions…  ⌘K" => Some(("Thao tác…  ⌘K", "Acciones…  ⌘K", "操作…  ⌘K")),
        "New show" => Some(("Tạo show mới", "Nuevo show", "新建演出")),
        "Open show…" => Some(("Mở show…", "Abrir show…", "打开演出…")),
        "Save show" => Some(("Lưu show", "Guardar show", "保存演出")),
        "Save as (.lumora)…" => Some((
            "Lưu thành (.lumora)…",
            "Guardar como (.lumora)…",
            "另存为 (.lumora)…",
        )),
        "Undo" => Some(("Hoàn tác", "Deshacer", "撤销")),
        "Redo" => Some(("Làm lại", "Rehacer", "重做")),
        "Controls" => Some(("Điều khiển", "Controles", "控制")),
        "★ Favorites" => Some(("★ Yêu thích", "★ Favoritos", "★ 收藏")),
        "Venue Rigs (Montaje)…" => Some((
            "Khung giàn sân khấu…",
            "Montaje de escenario…",
            "场地桁架布局…",
        )),
        "Restore Backup…" => Some((
            "Khôi phục bản sao lưu…",
            "Restaurar copia…",
            "恢复备份…",
        )),
        "Language" => Some(("Ngôn ngữ", "Idioma", "语言")),

        // Stage & Patch
        "Fixture patch" => Some(("Bảng đấu nối đèn", "Parcheo de luminarias", "灯具配接")),
        "+ Patch fixtures" => Some((
            "+ Thêm đèn vào patch",
            "+ Parchear luminarias",
            "+ 配接灯具",
        )),
        "Import…" => Some(("Nhập…", "Importar…", "导入…")),
        "Export…" => Some(("Xuất…", "Exportar…", "导出…")),
        "New Profile" => Some(("Hồ sơ đèn mới", "Nuevo perfil", "新建灯库")),
        "Create on Faders" => Some(("Tạo bằng Fader", "Crear con faders", "推子创建")),
        "Rig on Truss" => Some(("Treo lên giàn Truss", "Montar en truss", "挂载到桁架")),
        "Add scenery" => Some(("Thêm bối cảnh", "Añadir escenografía", "添加布景")),
        "Lock object" => Some(("Khóa đối tượng", "Bloquear objeto", "锁定对象")),
        "Group objects" => Some(("Nhóm đối tượng", "Agrupar objetos", "组合对象")),
        "Ungroup" => Some(("Tách nhóm", "Desagrupar", "取消组合")),

        // Show & Automation
        "Pads" => Some(("Phím chạm", "Pads", "触发垫")),
        "Busk" => Some(("Đánh trực tiếp", "En directo", "现场即兴")),
        "Groups" => Some(("Nhóm đèn", "Grupos", "灯组")),
        "AI / Audio" => Some(("AI / Âm thanh", "AI / Audio", "AI / 音频")),
        "Al ritmo" => Some(("Theo nhịp", "Al ritmo", "节拍同步")),
        "AI Show" => Some(("Show AI", "Show IA", "AI 演出")),
        "AI Auto-Program" => Some(("AI Tự lập trình", "Auto-programa IA", "AI 自动编程")),
        "Cue list" => Some(("Danh sách Cue", "Lista de cues", "演出步列表")),
        "GO ›" => Some(("CHẠY ›", "IR ›", "执行 ›")),
        "‹ Back" => Some(("‹ Lùi", "‹ Atrás", "‹ 上一步")),
        "Release all" => Some(("Thả tất cả", "Liberar todo", "全部释放")),
        "Pyro Safe" => Some(("Khóa pháo sáng", "Piro seguro", "烟火安全锁")),
        "Pyro Armed" => Some(("Sẵn sàng pháo sáng", "Piro armado", "烟火已解锁")),
        "Blind" => Some(("Chỉnh ẩn", "Ciego", "盲编")),
        "Apply" => Some(("Áp dụng", "Aplicar", "应用")),

        // Common Actions & Lighting Controls
        "Cancel" => Some(("Hủy", "Cancelar", "取消")),
        "Close" => Some(("Đóng", "Cerrar", "关闭")),
        "Delete" => Some(("Xóa", "Eliminar", "删除")),
        "Duplicate" => Some(("Nhân bản", "Duplicar", "复制")),
        "Rename" => Some(("Đổi tên", "Renombrar", "重命名")),
        "Reset" => Some(("Đặt lại", "Restablecer", "重置")),
        "Clear" => Some(("Xóa sạch", "Limpiar", "清除")),
        "Search…" => Some(("Tìm kiếm…", "Buscar…", "搜索…")),
        "Fixtures" => Some(("Đèn", "Luminarias", "灯具")),
        "Channels" => Some(("Kênh DMX", "Canales", "通道")),
        "Universe" => Some(("Vũ trụ DMX", "Universo", "域")),
        "Dimmer" => Some(("Độ sáng", "Atenuador", "调光")),
        "Color" => Some(("Màu sắc", "Color", "颜色")),
        "Position" => Some(("Vị trí", "Posición", "位置")),
        "Effects" => Some(("Hiệu ứng", "Efectos", "效果")),
        "Presets" => Some(("Mẫu sẵn", "Preajustes", "预设")),
        "Scenes" => Some(("Cảnh", "Escenas", "场景")),
        "Strobe" => Some(("Chớp", "Estrobo", "频闪")),
        "Speed" => Some(("Tốc độ", "Velocidad", "速度")),
        "Fade" => Some(("Chuyển mờ", "Fundido", "渐变")),

        // Wave 2 & 3: Output Subtabs, Nodes & RDM, Live Fixture Test & Interchange
        "DMX I/O & Monitor" => Some((
            "DMX vào/ra & Giám sát",
            "DMX E/S y monitor",
            "DMX 输入/输出与监控",
        )),
        "Nodes & RDM" => Some(("Nút mạng & RDM", "Nodos y RDM", "网络节点与 RDM")),
        "Live Fixture Test" => Some((
            "Test đèn thật",
            "Prueba de luminaria en vivo",
            "实灯测试",
        )),
        "Live Test…" => Some(("Test đèn thật…", "Prueba en vivo…", "实灯测试…")),
        "Console Patch Report…" => Some((
            "Báo cáo đấu nối bàn…",
            "Informe de parcheo…",
            "控台配接报告…",
        )),
        "Export lighting plot (.pdf)" => Some(("Xuất sơ đồ đèn (.pdf)", "Exportar plano de luces (.pdf)", "导出灯位图 (.pdf)")),
        "Export OpenEXR frame (.exr)" => Some(("Xuất khung hình OpenEXR (.exr)", "Exportar fotograma OpenEXR (.exr)", "导出 OpenEXR 帧 (.exr)")),
        "Export Radiance frame (.hdr)" => Some(("Xuất khung hình Radiance (.hdr)", "Exportar fotograma Radiance (.hdr)", "导出 Radiance 帧 (.hdr)")),
        "A3 landscape · stage plan, patch and warnings" => Some(("A3 ngang · mặt bằng sân khấu, patch và cảnh báo", "A3 horizontal · plano, parcheo y avisos", "横向 A3 · 舞台平面图、配接及警告")),
        "Current camera · linear RGB · uncompressed HALF" => Some(("Góc máy hiện tại · RGB tuyến tính · HALF không nén", "Cámara actual · RGB lineal · HALF sin comprimir", "当前相机 · 线性 RGB · 未压缩 HALF")),
        "Current camera · linear RGBE · Radiance HDR" => Some(("Góc máy hiện tại · RGBE tuyến tính · Radiance HDR", "Cámara actual · RGBE lineal · Radiance HDR", "当前相机 · 线性 RGBE · Radiance HDR")),
        "Lighting plot exported." => Some(("Đã xuất sơ đồ đèn.", "Plano de luces exportado.", "灯位图已导出。")),
        "OpenEXR frame exported." => Some(("Đã xuất khung hình OpenEXR.", "Fotograma OpenEXR exportado.", "OpenEXR 帧已导出。")),
        "Radiance HDR frame exported." => Some(("Đã xuất khung hình Radiance HDR.", "Fotograma Radiance HDR exportado.", "Radiance HDR 帧已导出。")),
        "GPU preview is required for HDR export." => Some(("Cần bật xem trước bằng GPU để xuất HDR.", "Activa la vista previa con GPU para exportar en HDR.", "导出 HDR 需要启用 GPU 预览。")),
        "Export GDTF…" => Some(("Xuất GDTF…", "Exportar GDTF…", "导出 GDTF…")),
        "Export MVR…" => Some(("Xuất MVR…", "Exportar MVR…", "导出 MVR…")),
        "Re-import MVR (Diff)…" => Some((
            "Nhập lại MVR (So sánh)…",
            "Reimportar MVR (Diff)…",
            "重新导入 MVR (差异)…",
        )),
        "Discover RDM" => Some(("Quét thiết bị RDM", "Descubrir RDM", "发现 RDM 设备")),
        "Identify" => Some(("Nhận diện đèn", "Identificar", "识别灯具")),
        "Confirm RDM Write" => Some((
            "Xác nhận ghi RDM",
            "Confirmar escritura RDM",
            "确认写入 RDM",
        )),
        "ArtSync / sACN Sync" => Some((
            "Đồng bộ ArtSync / sACN",
            "Sincronización ArtSync / sACN",
            "ArtSync / sACN 同步",
        )),
        "Audit Log" => Some(("Nhật ký RDM", "Registro de auditoría", "审计日志")),
        "Lamp & Reset (Hold 5s)" => Some((
            "Bóng đèn & Reset (Giữ 5 giây)",
            "Lámpara y reinicio (Mantener 5s)",
            "点灯与复位 (长按 5 秒)",
        )),
        "Reset Test Overrides" => Some((
            "Khôi phục kênh thử",
            "Restablecer prueba",
            "恢复测试通道",
        )),
        // MVR-xchange
        "MVR-xchange (LAN)" => Some(("MVR-xchange (mạng LAN)", "MVR-xchange (red local)", "MVR-xchange（局域网）")),
        "Station Name" => Some(("Tên trạm", "Nombre de estación", "站点名称")),
        "MVR Group" => Some(("Nhóm MVR", "Grupo MVR", "MVR 组")),
        "Start Station" => Some(("Bật trạm", "Iniciar estación", "启动站点")),
        "Stop Station" => Some(("Tắt trạm", "Detener estación", "停止站点")),
        "Listening on" => Some(("Địa chỉ trạm", "Escuchando en", "监听地址")),
        "Peer IP:port" => Some(("IP:cổng trạm khác", "IP:puerto remoto", "对方 IP:端口")),
        "Join" => Some(("Kết nối", "Conectar", "加入")),
        "Discover" => Some(("Tìm trạm", "Buscar estaciones", "发现站点")),
        "mDNS unavailable · use IP:port" => Some(("Không có mDNS · nhập IP:cổng", "mDNS no disponible · usa IP:puerto", "mDNS 不可用 · 请使用 IP:端口")),
        "No stations in this group" => Some(("Chưa tìm thấy trạm trong nhóm", "No hay estaciones en este grupo", "此组中尚无其他站点")),
        "Connected" => Some(("Đã kết nối", "Conectada", "已连接")),
        "Comment (optional)" => Some(("Ghi chú (tùy chọn)", "Comentario (opcional)", "备注（可选）")),
        "Push MVR Commit" => Some(("Gửi bản MVR", "Publicar versión MVR", "发布 MVR 版本")),
        "Pull MVR (Diff)" => Some(("Nhận thay đổi MVR", "Recibir cambios MVR", "拉取 MVR 差异")),
        "Last MVR diff" => Some(("Thay đổi MVR gần nhất", "Últimos cambios MVR", "最近的 MVR 差异")),
        "Added" => Some(("Đã thêm", "Añadidos", "新增")),
        "Updated" => Some(("Đã cập nhật", "Actualizados", "更新")),
        "Unpatched" => Some(("Chưa gán địa chỉ", "Sin dirección", "未配接")),
        "Unchanged" => Some(("Không đổi", "Sin cambios", "未更改")),
        "Missing (kept)" => Some(("Thiếu (giữ lại)", "Ausentes (conservados)", "缺失（已保留）")),
        "Warnings" => Some(("Cảnh báo", "Avisos", "警告")),
        "Invalid station name or MVR group" => Some(("Tên trạm hoặc nhóm MVR không hợp lệ", "Nombre de estación o grupo MVR no válido", "站点名称或 MVR 组无效")),
        "Station unavailable" => Some(("Trạm chưa sẵn sàng", "Estación no disponible", "站点不可用")),
        "Exit Show mode to pull MVR" => Some(("Thoát chế độ Trình diễn để nhận MVR", "Sal del modo Espectáculo para recibir MVR", "请退出演出模式后再拉取 MVR")),
        "MVR diff applied · Pyro Safe" => Some(("Đã áp dụng thay đổi MVR · Đã khóa Pyro", "Cambios MVR aplicados · Pirotecnia bloqueada", "已应用 MVR 差异 · 烟火已锁定")),
        "Connected to MVR station" => Some(("Đã kết nối với trạm MVR", "Conexión con estación MVR establecida", "已连接 MVR 站点")),
        "MVR commit published" => Some(("Đã chia sẻ bản MVR", "Versión MVR publicada", "已发布 MVR 版本")),
        "Published · unreachable peers" => Some(("Đã chia sẻ · số trạm không liên lạc được", "Publicado · estaciones inaccesibles", "已发布 · 无法连接的站点数")),
        "No MVR commit available" => Some(("Trạm chưa chia sẻ bản MVR nào", "No hay versiones MVR disponibles", "暂无可用的 MVR 版本")),
        "Lux Heatmap" => Some((
            "Bản đồ nhiệt Lux",
            "Mapa de calor Lux",
            "照度热力图",
        )),
        "Estimated lux — assumed parameters, verify with datasheet" => Some((
            "Ước lượng từ thông số giả định — cần đo/kiểm tra với datasheet",
            "Lux estimado — parámetros supuestos, verificar con ficha técnica",
            "估算照度 — 假设参数，请以规格书为准",
        )),
        "Mirror surface" => Some((
            "Bề mặt gương",
            "Superficie espejo",
            "镜面反射",
        )),
        "Display" => Some(("Hiển thị", "Pantalla", "显示")),
        "Animated visual" => Some(("Hình động", "Animación", "动画")),
        "Solid color" => Some(("Màu đơn", "Color sólido", "纯色")),
        "Artwork image" => Some(("Hình ảnh", "Imagen", "图片")),
        "Off" => Some(("Tắt", "Apagado", "关闭")),
        "Brightness" => Some(("Độ sáng", "Brillo", "亮度")),
        "Video/GIF/WebP path…" => Some(("Đường dẫn video/GIF/WebP…", "Ruta de vídeo/GIF/WebP…", "视频/GIF/WebP 路径…")),
        "Loop media" => Some(("Phát lặp", "Repetir", "循环播放")),
        "Change image…" => Some(("Đổi ảnh…", "Cambiar imagen…", "更换图片…")),
        "Load image…" => Some(("Tải ảnh…", "Cargar imagen…", "载入图片…")),
        "IMAG camera" => Some(("Camera IMAG", "Cámara IMAG", "IMAG 摄像机")),
        "Camera position (m)" => Some(("Vị trí camera (m)", "Posición de cámara (m)", "摄像机位置（米）")),
        "Target (m)" => Some(("Điểm ngắm (m)", "Objetivo (m)", "目标点（米）")),
        "Vertical FOV" => Some(("Góc nhìn dọc", "Ángulo vertical", "垂直视场角")),
        "All IMAG screens share this camera." => Some(("Các màn IMAG dùng chung camera này.", "Todas las pantallas IMAG comparten esta cámara.", "所有 IMAG 屏幕共用此摄像机。")),
        "Syphon servers" => Some(("Máy chủ Syphon", "Servidores Syphon", "Syphon 服务器")),
        "Server name" => Some(("Tên máy chủ", "Nombre del servidor", "服务器名称")),
        "The first active Syphon screen feeds mapped LED bars." => Some((
            "Màn Syphon đầu tiên đang bật cấp màu cho các thanh LED đã ánh xạ.",
            "La primera pantalla Syphon activa controla las barras LED mapeadas.",
            "首个启用的 Syphon 屏幕为已映射的 LED 灯条提供颜色。",
        )),
        "Refresh" => Some(("Làm mới", "Actualizar", "刷新")),
        "No servers found" => Some(("Chưa tìm thấy máy chủ", "No se encontraron servidores", "未找到服务器")),
        "Syphon requires macOS." => Some(("Syphon cần macOS.", "Syphon requiere macOS.", "Syphon 需要 macOS。")),
        "Video" => Some((
            "Video",
            "Video",
            "视频",
        )),
        // Wave 4 · View ▾ stage look controls
        "Tone map" => Some(("Ánh xạ tông màu", "Mapeo tonal", "色调映射")),
        "Exposure" => Some(("Phơi sáng", "Exposición", "曝光")),
        "Haze detail" => Some(("Chi tiết khói", "Detalle de niebla", "烟雾细节")),
        "Shadows" => Some(("Bóng đổ", "Sombras", "阴影")),
        "Standard" => Some(("Chuẩn", "Estándar", "标准")),
        "High" => Some(("Cao", "Alta", "高")),
        "AgX keeps saturated stage LED colors true" => Some((
            "AgX giữ đúng sắc độ LED sân khấu bão hòa",
            "AgX conserva fieles los colores LED saturados del escenario",
            "AgX 保持舞台饱和 LED 色彩真实",
        )),
        "ACES filmic contrast; saturated LED colors may shift hue" => Some((
            "Tương phản điện ảnh ACES; màu LED bão hòa có thể lệch sắc",
            "Contraste fílmico ACES; los LED saturados pueden cambiar de tono",
            "ACES 电影级对比度；饱和 LED 色彩可能偏色",
        )),
        "32×32 shadows (8 beams)" => Some((
            "Bóng đổ 32×32 (8 tia)",
            "Sombras 32×32 (8 haces)",
            "32×32 阴影（8 道光束）",
        )),
        "64×64 PCF soft shadows (16 beams)" => Some((
            "Bóng đổ mềm PCF 64×64 (16 tia)",
            "Sombras suaves PCF 64×64 (16 haces)",
            "64×64 PCF 柔和阴影（16 道光束）",
        )),

        // Wave 5 · Auto-Show Studio, Multi-Lane Timeline, Vibe Brief, LED Visual Sync, Track Sync, Auto Haze
        "Reference audio & Auto-Show Studio" => Some((
            "Âm thanh tham chiếu & Auto-Show Studio",
            "Audio de referencia y Auto-Show Studio",
            "参考音频与自动演出工作室",
        )),
        "Load Audio / Video…" => Some((
            "Nạp Âm thanh / Video…",
            "Cargar Audio / Video…",
            "加载音频 / 视频…",
        )),
        "Sync to LED Wall" => Some((
            "Đồng bộ lên màn LED",
            "Sincronizar con pantalla LED",
            "同步到 LED 大屏",
        )),
        "Save to Setlist" => Some((
            "Lưu vào Setlist",
            "Guardar en Setlist",
            "保存到曲目单",
        )),
        "Edit cues" => Some(("Sửa cue", "Editar cues", "编辑提示")),
        "Watch the stage with the song" => Some(("Xem sân khấu cùng nhạc", "Ver escenario con música", "随音乐预览舞台")),
        "Beam geometry" => Some(("Đội hình tia", "Geometría de haces", "光束队形")),
        "Set by brief" => Some(("Theo chỉ dẫn trong brief", "Según la descripción", "由描述指定")),
        "High angle" => Some(("Góc cao", "Vista elevada", "高视角")),
        "Auto mix" => Some(("Phối tự động", "Mezcla automática", "自动组合")),
        "Single beams lead. Prism accents follow strong rises. Speed controls chase and rotation. Create B to apply." => Some(("Beam đơn là chính. Prism chỉ mở khi nhạc lên mạnh. Tốc độ áp dụng cho cả chase và xoay prism. Chọn Tạo B để áp dụng.", "Predominan los haces simples. El prisma acentúa las subidas fuertes. La velocidad controla la secuencia y la rotación. Crea B para aplicar.", "以单束光为主，音乐明显增强时才加入棱镜。速度同时控制追逐和旋转。创建 B 版以应用。")),
        "Pair chase" => Some(("Chase theo cặp", "Secuencia por pares", "成对追逐")),
        "Inward spiral" => Some(("Xoáy vào tâm", "Espiral al centro", "向心螺旋")),
        "Twin hourglass" => Some(("Đồng hồ cát đôi", "Doble reloj de arena", "双沙漏")),
        "Bank sweep" => Some(("Quét so le", "Barrido por bloques", "分组扫动")),
        "Flyout" => Some(("Quét vút lên", "Barrido ascendente", "上扬飞扫")),
        "Depth wave" => Some(("Sóng chiều sâu", "Ola de profundidad", "纵深波浪")),
        "Prism beams" => Some(("Prism nhiều tia", "Haces de prisma", "棱镜多光束")),
        "Warm Amber" => Some(("Vàng ấm", "Ámbar cálido", "暖琥珀")),
        "Cool Cyan" => Some(("Xanh lạnh", "Cian frío", "冷青蓝")),
        "Cyber Neon" => Some(("Neon rực", "Neón ciber", "赛博霓虹")),
        "Gala Champagne" => Some(("Champagne Gala", "Champán Gala", "香槟金")),
        "Rock Red/White" => Some(("Đỏ trắng Rock", "Rojo/Blanco Rock", "摇滚红白")),
        "Pastel" => Some(("Pastel dịu", "Tonos pastel", "柔和粉彩")),
        "Fan width" => Some(("Độ rộng quạt", "Amplitud de abanico", "扇形宽度")),
        "Compact" => Some(("Gọn", "Compacto", "紧凑")),
        "Wide" => Some(("Rộng", "Amplio", "宽幅")),
        "Arena" => Some(("Khán đài", "Estadio", "全场")),
        "Prism" => Some(("Lăng kính", "Prisma", "棱镜")),
        "Accent" => Some(("Điểm nhấn", "Acento", "高潮点缀")),
        "Always" => Some(("Toàn bài", "Siempre", "全程开启")),
        "Blinder" => Some(("Blinder ấm", "Cegadora", "暖光观众灯")),
        "Floor & Halo" => Some(("Sàn & Halo", "Suelo y Halo", "地面与光环")),
        "Stage FX" => Some(("Hiệu ứng sân khấu", "Efectos de escena", "舞台效果")),
        "Timing tools" => Some(("Căn thời gian", "Herramientas de tiempo", "时间工具")),
        "Settings changed · Create B to apply" => Some(("Đã đổi thiết lập · Tạo bản B để áp dụng", "Ajustes cambiados · Crea B para aplicar", "设置已更改 · 创建 B 版以应用")),
        "Prev drop" => Some(("Drop trước", "Caída anterior", "上一高潮")),
        "Next drop" => Some(("Drop tiếp", "Siguiente caída", "下一高潮")),
        "Open Music Map + 3D" => Some(("Mở Bản đồ nhạc + 3D", "Abrir Mapa musical + 3D", "打开音乐图谱 + 3D")),
        "Open Auto-Show Studio" => Some(("Mở Auto-Show Studio", "Abrir Estudio Auto-Show", "打开自动灯光工作室")),
        "Mute lane" => Some(("Tắt tiếng track", "Silenciar pista", "静音轨道")),
        "Lock lane" => Some(("Khóa track", "Bloquear pista", "锁定轨道")),
        "Regen lane" => Some(("Tạo lại track này", "Regenerar esta pista", "重新生成此轨道")),
        "AUDIO SOURCE (LISTEN)" => Some(("NGUỒN ÂM THANH (NGHE LIVE)", "FUENTE DE AUDIO (ESCUCHA)", "音频源（实时监听）")),
        "SOUND-TO-LIGHT (AL RITMO)" => Some(("ĐÈN THEO NHỊP (AL RITMO)", "LUZ AL RITMO (AL RITMO)", "声控灯光（AL RITMO）")),
        "AI SHOW GENERATOR" => Some(("TẠO CẢNH AI NHANH", "GENERADOR DE ESCENAS AI", "AI 快速场景生成")),
        "AI Show Configuration" => Some(("Cấu hình AI Show", "Configuración de AI Show", "AI Show 配置")),
        "Al Ritmo Configuration" => Some(("Cấu hình Al Ritmo", "Configuración de Al Ritmo", "Al Ritmo 配置")),
        "STYLE MIX WEIGHTS (%)" => Some(("TỶ LỆ PHỐI PHONG CÁCH (%)", "PESOS DE ESTILO (%)", "风格混合权重（%）")),
        "PARTICIPATING GROUPS" => Some(("NHÓM ĐÈN THAM GIA", "GRUPOS PARTICIPANTES", "参与灯具分组")),
        "Leave all unchecked to include every non-pyro light." => Some(("Bỏ chọn hết để dùng toàn bộ đèn ánh sáng (trừ pháo/lửa).", "Deja todo sin marcar para incluir todas las luces sin pirotecnia.", "全部不选则包含所有非烟火灯具。")),
        "Front bias" => Some(("Hướng về khán giả", "Sesgo frontal", "面向观众偏好")),
        "Size min" => Some(("Biên độ nhỏ nhất", "Tamaño mínimo", "最小幅度")),
        "Size max" => Some(("Biên độ lớn nhất", "Tamaño máximo", "最大幅度")),
        "White ratio" => Some(("Tỷ lệ ánh sáng trắng", "Proporción de blanco", "白光比例")),
        "Gobo / Prism ratio" => Some(("Tỷ lệ Gobo / Prism", "Proporción Gobo / Prisma", "图案 / 棱镜比例")),
        "Min phrase" => Some(("Độ dài câu tối thiểu", "Frase mínima", "最短乐句")),
        "Max phrase" => Some(("Độ dài câu tối đa", "Frase máxima", "最长乐句")),
        "Silence hold" => Some(("Giữ khi im lặng", "Espera en silencio", "静音保持")),
        "3D beams" => Some(("Số tia 3D", "Haces 3D", "3D 光束数")),
        "beats/turn" => Some(("phách/vòng", "pulsos/vuelta", "拍/圈")),
        "Prism rotation" => Some(("Xoay prism", "Giro del prisma", "棱镜旋转")),
        "Beams per head in 3D. The physical prism determines the real count." => Some(("Số tia mỗi đầu đèn trong 3D. Số tia thực phụ thuộc vào lăng kính của đèn.", "Haces por cabeza en 3D. El prisma físico determina el número real.", "每台灯具的 3D 光束数。实际数量由棱镜决定。")),
        "Auto follows the song. Fast, Medium, Slow = 4, 8, 16 beats per turn. Create B to apply." => Some(("Auto bám theo từng đoạn nhạc. Nhanh, Vừa, Chậm tương ứng 4, 8, 16 phách mỗi vòng. Tạo B để áp dụng.", "Auto sigue la canción. Rápido, medio y lento giran en 4, 8 y 16 pulsos. Crea B para aplicar.", "自动跟随乐段。快、中、慢分别为每圈 4、8、16 拍。创建 B 以应用。")),
        "Music map" => Some(("Bản đồ nhạc", "Mapa musical", "音乐图谱")),
        "Beats" => Some(("Nhịp", "Pulsos", "拍数")),
        "Sections" => Some(("Phân đoạn", "Secciones", "段落")),
        "Hits" => Some(("Điểm nhấn", "Acentos", "重音")),
        "Drops" => Some(("Cao trào", "Caídas", "高潮")),
        "Breaks" => Some(("Khoảng nghỉ", "Pausas", "间奏")),
        "Energy" => Some(("Năng lượng", "Energía", "能量")),
        "Hit rate" => Some(("Tốc độ hit", "Ritmo de acentos", "重音速度")),
        "Fast" => Some(("Nhanh", "Rápido", "快")),
        "Medium" => Some(("Vừa", "Medio", "中")),
        "Slow" => Some(("Chậm", "Lento", "慢")),
        "Full song" => Some(("Toàn bài", "Tema completo", "全曲")),
        "Create B" => Some(("Tạo bản B", "Crear B", "创建 B 版")),
        "Chase cycle in beats. Create B to apply." => Some(("Chu kỳ chase tính theo phách. Tạo bản B để áp dụng.", "Ciclo en pulsos. Crea B para aplicarlo.", "按拍数设置追逐周期。创建 B 版以应用。")),
        "Audio hits detected in the recording" => Some(("Điểm nhấn phát hiện từ bản thu", "Acentos detectados en la grabación", "录音中检测到的重音")),
        "Click to seek" => Some(("Nhấp để tua", "Haz clic para saltar", "单击定位")),
        "Zoom in" => Some(("Phóng to", "Acercar", "放大")),
        "Zoom out" => Some(("Thu nhỏ", "Alejar", "缩小")),
        "Cross fans" => Some(("Quạt giao nhau", "Abanicos cruzados", "交叉扇形")),
        "Mirror" => Some(("Đối xứng", "Simetría", "镜像")),
        "Parallel" => Some(("Song song", "Paralelo", "平行")),
        "Movement" => Some(("Chuyển động", "Movimiento", "运动")),
        "MOVE (s)" => Some(("XOAY (s)", "GIRO (s)", "移动 (秒)")),
        "Pan and tilt time in seconds" => Some(("Thời gian xoay pan và tilt tính bằng giây", "Tiempo de giro e inclinación en segundos", "水平和垂直旋转时间（秒）")),
        "Set a separate movement time" => Some(("Đặt thời gian xoay riêng", "Configurar el tiempo de movimiento por separado", "单独设置移动时间")),
        "Use the cue fade time for movement" => Some(("Dùng thời gian Fade của cue cho chuyển động", "Usar el fundido de la cue para el movimiento", "使用该提示的淡入淡出时间控制移动")),
        "Choose movement before import, or create B to try it with this song." => Some((
            "Chọn trước khi nạp nhạc hoặc tạo bản B để thử với bài này.",
            "Elige antes de importar o crea B para probarlo con esta canción.",
            "导入前选择动作，或创建 B 版本以在本曲中试用。",
        )),
        "Create B · Beams" => Some(("Tạo bản B · Beam", "Crear B · Haces", "创建 B · 光束")),
        "Rebuild Beams & Movers in a separate version. Keep the current show." => Some((
            "Tạo lại riêng track Beams & Movers trong bản B. Giữ nguyên show hiện tại.",
            "Regenera Beams & Movers en una versión independiente. Conserva el show actual.",
            "在单独版本中重新生成 Beams & Movers，保留当前演出。",
        )),
        "Static" => Some(("Đứng yên", "Estático", "静止")),
        "Auto" => Some(("Tự động", "Automático", "自动")),
        "Vibe Brief" => Some((
            "Mô tả Vibe",
            "Resumen de Vibe",
            "氛围简报",
        )),
        "Vibe brief (EN / VI)..." => Some((
            "Mô tả vibe (EN / VI)...",
            "Descripción del vibe (EN / VI)...",
            "输入氛围描述 (EN / VI)...",
        )),
        "LED Sync %" => Some((
            "Đồng bộ LED %",
            "Sinc. LED %",
            "LED 同步 %",
        )),
        "Pre-Drop Blackout" => Some((
            "Tắt đèn trước Drop",
            "Blackout pre-Drop",
            "Drop 前黑场",
        )),
        "Auto Haze" => Some((
            "Khói tự động",
            "Humo automático",
            "自动烟雾",
        )),
        "Auto Haze uses only Fog/Hazer machines (bounded <= 3.5s burst, >= 18s cooldown) and never touches Pyro or Laser." => Some((
            "Khói tự động chỉ điều khiển máy Fog/Hazer (xả <= 3.5s, nghỉ >= 18s) và không bao giờ chạm vào Pyro hay Laser.",
            "Humo automático solo usa máquinas Fog/Hazer (ráfaga <= 3.5s, espera >= 18s) y nunca toca Pirotecnia ni Láser.",
            "自动烟雾仅控制烟机/薄雾机（喷射 <= 3.5秒，冷却 >= 18秒），绝不触碰烟火或激光。",
        )),
        "✨ Auto-Generate Show" => Some((
            "✨ Tự động tạo Show",
            "✨ Auto-generar Show",
            "✨ 自动生成演出",
        )),
        "Multi-Lane Cue Timeline" => Some((
            "Dòng thời gian Cue đa làn",
            "Línea de tiempo multipista",
            "多轨 Cue 时间线",
        )),
        "Mute" => Some(("Tắt", "Silenciar", "静音")),
        "Lock" => Some(("Khóa", "Bloquear", "锁定")),
        "Regen" => Some(("Tạo lại", "Regenerar", "重新生成")),
        "Rig" => Some(("Hệ đèn", "Equipo", "灯具拓扑")),
        "LIVE AUTO DIRECTOR" => Some((
            "ĐẠO DIỄN TỰ ĐỘNG TRỰC TIẾP",
            "DIRECTOR AUTO EN VIVO",
            "实时自动灯光导演",
        )),
        "Auto Director" => Some((
            "Đạo diễn tự động",
            "Director automático",
            "自动导演",
        )),
        "Source" => Some(("Nguồn", "Fuente", "信号源")),
        "Audio In" => Some(("Âm thanh vào", "Entrada de audio", "音频输入")),
        "LED Visual" => Some(("Hình ảnh LED", "Visual LED", "LED 视觉")),
        "Hybrid" => Some(("Kết hợp", "Híbrido", "混合模式")),
        "Track Sync" => Some(("Nhận diện bài", "Sinc. de pista", "曲目同步")),
        "Build Tension" => Some(("Độ căng Build", "Tensión Build", "Build 张力")),
        "LED Swatches" => Some(("Bảng màu LED", "Muestras LED", "LED 色板")),
        "LED Sync" => Some(("Đồng bộ LED", "Sinc. LED", "LED 同步")),
        "Palette" => Some(("Bảng màu", "Paleta", "调色板")),
        "Spatial" => Some(("Không gian", "Espacial", "空间分区")),
        "Full Pixel" => Some(("Toàn điểm ảnh", "Píxel completo", "全像素")),
        "Vibe Preset" => Some(("Mẫu Vibe", "Preset de Vibe", "氛围预设")),
        "LED Color Ribbon" => Some((
            "Dải màu video LED",
            "Cinta de color LED",
            "LED 视频色彩带",
        )),
        "No LED wall on stage" => Some((
            "Chưa có màn LED trên sân khấu",
            "No hay pantalla LED en el escenario",
            "舞台上没有 LED 大屏",
        )),
        "Saved track to Auto Setlist" => Some((
            "Đã lưu bài vào Auto Setlist",
            "Pista guardada en Auto Setlist",
            "已保存曲目到自动曲目单",
        )),
        "Synced video to primary LED wall" => Some((
            "Đã đồng bộ video lên màn LED chính",
            "Video sincronizado con la pantalla LED principal",
            "已将视频同步到主 LED 大屏",
        )),
        "Unlock lane to regenerate" => Some((
            "Mở khóa làn để tạo lại",
            "Desbloquea la pista para regenerar",
            "解锁轨道以重新生成",
        )),
        "Timecode Media" => Some((
            "Media Timecode",
            "Medios Timecode",
            "时间码媒体",
        )),
        "Run timecode for this media" => Some((
            "Chạy timecode cho media này",
            "Ejecutar timecode para este medio",
            "为此媒体运行时间码",
        )),
        "Remove media slot" => Some((
            "Xóa media khỏi danh sách",
            "Quitar medio",
            "移除媒体",
        )),
        "Play cues" => Some(("Chạy cue", "Reproducir cues", "播放提示")),
        "Pause cues" => Some(("Dừng cue", "Pausar cues", "暂停提示")),
        "▶ Play" => Some(("▶ Phát", "▶ Reproducir", "▶ 播放")),
        "▶ Play timecode" => Some(("▶ Chạy timecode", "▶ Iniciar código", "▶ 播放时间码")),
        "Preview" => Some(("Xem thử", "Vista previa", "预览")),
        "Pause" => Some(("Tạm dừng", "Pausa", "暂停")),
        "End" => Some(("Kết", "Fin", "结束")),
        "Preview A" => Some(("Xem thử A", "Vista previa A", "预览 A")),
        "Preview B" => Some(("Xem thử B", "Vista previa B", "预览 B")),
        "Use B" => Some(("Dùng bản B", "Usar B", "使用 B")),
        "Preparing a separate version…" => Some(("Đang tạo phiên bản riêng…", "Preparando otra versión…", "正在创建独立版本…")),
        "Stop playback and outputs before switching versions." => Some(("Dừng phát, tắt Follow và đầu ra DMX trước khi đổi bản.", "Detén la reproducción, Follow y las salidas DMX antes de cambiar de versión.", "切换版本前请停止播放、跟随和 DMX 输出。")),
        "Resume follow" => Some(("Bám lại", "Reanudar", "恢复跟随")),
        "Return to Live" => Some(("Về Live", "Volver al directo", "返回现场")),
        "Follow" => Some(("Bám nguồn", "Seguir", "跟随")),
        "Clock start" => Some(("Mốc đầu", "Inicio", "开始")),
        "Coast 12 fr" => Some(("Giữ sau 12 khung", "Margen 12 fot.", "续行12帧")),
        "Select input" => Some(("Chọn đầu thu", "Seleccionar entrada", "选择输入")),
        "Scan audio" => Some(("Dò thiết bị", "Buscar audio", "扫描音频")),
        "Waiting" => Some(("Chờ nguồn", "Esperando", "等待")),
        "Locked" => Some(("Đã đồng bộ", "Sincronizado", "已同步")),
        "Coasting" => Some(("Đang chạy bù", "En espera de señal", "续行中")),
        "Hold" => Some(("Giữ cảnh", "Mantener", "保持")),
        "Paused" => Some(("Đã tạm dừng", "En pausa", "已暂停")),
        "Analysing music and preparing cues…" => Some(("Đang phân tích nhạc và dựng cue…", "Analizando audio y creando cues…", "正在分析音乐并创建提示…")),
        "Timecode" => Some(("Mã thời gian", "Código de tiempo", "时间码")),
        "New variation" => Some(("Tạo kiểu mới", "Nueva variación", "新变化")),
        "Variation" => Some(("Biến thể", "Variación", "变体")),
        "Generate a fresh choreography & palette variation" => Some(("Tạo mới bố cục chuyển động & bảng màu khác biệt", "Genera una nueva variación de coreografía y paleta", "生成全新的运动编排和配色方案")),

        _ => None,
    }
}

/// Wave 4 `View ▾` stage look labels and hover tips (Tone map, Exposure, Haze detail, Shadows).
#[allow(dead_code)]
pub const VIEW_VISUAL_KEYS: &[&str] = &[
    "Tone map",
    "Exposure",
    "Haze detail",
    "Shadows",
    "Standard",
    "High",
    "AgX keeps saturated stage LED colors true",
    "ACES filmic contrast; saturated LED colors may shift hue",
    "32×32 shadows (8 beams)",
    "64×64 PCF soft shadows (16 beams)",
];

/// Wave 5 Auto-Show Studio, Multi-Lane Timeline, Vibe Brief, LED Visual Sync, Track Sync, and Auto Haze keys.
#[allow(dead_code)]
pub const AUTO_SHOW_KEYS: &[&str] = &[
    "Reference audio & Auto-Show Studio",
    "Load Audio / Video…",
    "Sync to LED Wall",
    "Save to Setlist",
    "Vibe Brief",
    "Vibe brief (EN / VI)...",
    "Movement",
    "Edit cues",
    "Watch the stage with the song",
    "Beam geometry",
    "Set by brief",
    "High angle",
    "Auto mix",
    "Single beams lead. Prism accents follow strong rises. Speed controls chase and rotation. Create B to apply.",
    "Pair chase",
    "Inward spiral",
    "Twin hourglass",
    "Bank sweep",
    "Flyout",
    "Depth wave",
    "Prism beams",
    "Warm Amber",
    "Cool Cyan",
    "Cyber Neon",
    "Gala Champagne",
    "Rock Red/White",
    "Pastel",
    "Fan width",
    "Compact",
    "Wide",
    "Arena",
    "Prism",
    "Accent",
    "Always",
    "Blinder",
    "Floor & Halo",
    "Stage FX",
    "Timing tools",
    "Settings changed · Create B to apply",
    "Prev drop",
    "Next drop",
    "Open Music Map + 3D",
    "Open Auto-Show Studio",
    "Mute lane",
    "Lock lane",
    "Regen lane",
    "AUDIO SOURCE (LISTEN)",
    "SOUND-TO-LIGHT (AL RITMO)",
    "AI SHOW GENERATOR",
    "AI Show Configuration",
    "Al Ritmo Configuration",
    "STYLE MIX WEIGHTS (%)",
    "PARTICIPATING GROUPS",
    "Leave all unchecked to include every non-pyro light.",
    "Front bias",
    "Size min",
    "Size max",
    "White ratio",
    "Gobo / Prism ratio",
    "Min phrase",
    "Max phrase",
    "Silence hold",
    "3D beams",
    "beats/turn",
    "Prism rotation",
    "Beams per head in 3D. The physical prism determines the real count.",
    "Auto follows the song. Fast, Medium, Slow = 4, 8, 16 beats per turn. Create B to apply.",
    "Music map",
    "Beats",
    "Sections",
    "Hits",
    "Drops",
    "Breaks",
    "Energy",
    "Hit rate",
    "Fast",
    "Medium",
    "Slow",
    "Full song",
    "Create B",
    "Chase cycle in beats. Create B to apply.",
    "Audio hits detected in the recording",
    "Click to seek",
    "Zoom in",
    "Zoom out",
    "Cross fans",
    "Mirror",
    "Parallel",
    "MOVE (s)",
    "Pan and tilt time in seconds",
    "Set a separate movement time",
    "Use the cue fade time for movement",
    "Static",
    "Auto",
    "Create B · Beams",
    "Choose movement before import, or create B to try it with this song.",
    "Rebuild Beams & Movers in a separate version. Keep the current show.",
    "LED Sync %",
    "Pre-Drop Blackout",
    "Strobe",
    "Auto Haze",
    "Auto Haze uses only Fog/Hazer machines (bounded <= 3.5s burst, >= 18s cooldown) and never touches Pyro or Laser.",
    "✨ Auto-Generate Show",
    "Multi-Lane Cue Timeline",
    "Mute",
    "Lock",
    "Regen",
    "Rig",
    "LIVE AUTO DIRECTOR",
    "Auto Director",
    "Source",
    "Audio In",
    "LED Visual",
    "Hybrid",
    "Track Sync",
    "Build Tension",
    "LED Swatches",
    "LED Sync",
    "Off",
    "Palette",
    "Spatial",
    "Full Pixel",
    "Vibe Preset",
    "LED Color Ribbon",
    "No LED wall on stage",
    "Saved track to Auto Setlist",
    "Synced video to primary LED wall",
    "Unlock lane to regenerate",
    "Timecode Media",
    "Run timecode for this media",
    "Remove media slot",
    "Timecode",
    "New variation",
    "Variation",
    "Generate a fresh choreography & palette variation",
];

/// Translate an English UI key into the requested `Lang`.
///
/// When `lang == Lang::En`, returns `key` directly without lookup.
/// Unknown keys fall back to `key` verbatim.
pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    if lang == Lang::En {
        return key;
    }
    match lookup_translations(key) {
        Some((vi, es, zh)) => match lang {
            Lang::En => key,
            Lang::Vi => vi,
            Lang::Es => es,
            Lang::Zh => zh,
        },
        None => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn detect_system_always_english_in_tests() {
        assert_eq!(Lang::detect_system(), Lang::En);
        assert_eq!(Lang::default(), Lang::En);
    }

    #[test]
    fn locale_parsing_maps_supported_languages() {
        assert_eq!(Lang::from_locale_str("vi_VN.UTF-8"), Lang::Vi);
        assert_eq!(Lang::from_locale_str("vi-VN"), Lang::Vi);
        assert_eq!(Lang::from_locale_str("VI"), Lang::Vi);
        assert_eq!(Lang::from_locale_str("es_ES.UTF-8"), Lang::Es);
        assert_eq!(Lang::from_locale_str("es-419"), Lang::Es);
        assert_eq!(Lang::from_locale_str("zh_CN.UTF-8"), Lang::Zh);
        assert_eq!(Lang::from_locale_str("zh-Hant-TW"), Lang::Zh);
        assert_eq!(Lang::from_locale_str("en_US.UTF-8"), Lang::En);
        assert_eq!(Lang::from_locale_str("C"), Lang::En);
        assert_eq!(Lang::from_locale_str("POSIX"), Lang::En);
        assert_eq!(Lang::from_locale_str(""), Lang::En);
    }

    #[test]
    fn lang_metadata_is_complete() {
        assert_eq!(Lang::ALL, [Lang::En, Lang::Vi, Lang::Es, Lang::Zh]);
        assert_eq!(ALL, Lang::ALL);
        assert_eq!(Lang::En.code(), "EN");
        assert_eq!(Lang::Vi.code(), "VI");
        assert_eq!(Lang::Es.code(), "ES");
        assert_eq!(Lang::Zh.code(), "ZH");
        assert_eq!(Lang::En.label(), "English");
        assert_eq!(Lang::Vi.label(), "Tiếng Việt");
        assert_eq!(Lang::Es.label(), "Español");
        assert_eq!(Lang::Zh.label(), "中文");
    }

    #[test]
    fn core_keys_have_full_translation_coverage() {
        assert!(
            CORE_KEYS.len() >= 60,
            "expected at least 60 core keys, got {}",
            CORE_KEYS.len()
        );
        let mut seen = HashSet::new();
        for &key in CORE_KEYS {
            assert!(seen.insert(key), "duplicate key in CORE_KEYS: {key}");
            assert!(
                lookup_translations(key).is_some(),
                "missing translation entry for CORE_KEYS item: {key}"
            );
            assert_eq!(tr(Lang::En, key), key);
            for lang in [Lang::Vi, Lang::Es, Lang::Zh] {
                let translated = tr(lang, key);
                assert!(
                    !translated.is_empty(),
                    "empty translation for {key:?} in {lang:?}"
                );
            }
        }
    }

    #[test]
    fn unknown_key_falls_back_to_input() {
        for lang in Lang::ALL {
            assert_eq!(tr(lang, "Unmapped Custom Label"), "Unmapped Custom Label");
        }
    }

    #[test]
    fn serde_roundtrip_works() {
        for lang in Lang::ALL {
            let json = serde_json::to_string(&lang).unwrap();
            let parsed: Lang = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, lang);
        }
    }
}
