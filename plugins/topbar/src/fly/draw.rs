//! topbar flyouts: drawing the flyouts.
//! (split out of fly.rs; shares its items through `super::*`).
mod glass;
mod pages;
use glass::{
    GlassTokens, argb, draw_bordered_pill, draw_card_footer_band, draw_corner_glow,
    draw_glass_card, draw_soft_shadow, draw_top_catchlight, draw_vertical_accent_bar,
    fill_gradient_round, glass_tokens,
};
use pages::*;
use super::*;

/// The subtle border colour passed to Windows 11 `DWMWA_BORDER_COLOR` for flyout shells.
pub(in crate::fly) fn shell_dwm_border() -> u32 {
    glass_tokens().shell_dwm_border
}

/// A raised rounded surface: soft feathered drop shadow, luminous fill, crisp hairline rim,
/// and subtle top glass catchlight (matches V2 `.glass-card`).
pub(super) unsafe fn surface(dc: HDC, rc: RECT, base: u32, rad: i32) {
    let gt = glass_tokens();
    let diam = rad.max(sc(24));
    draw_glass_card(dc, rc, base, base, 90.0, gt.card_border, diam, &gt);
}

/// The hairline edge of a card or subtle button.
pub(super) fn edge(_base: u32) -> u32 {
    glass_tokens().card_border
}

/// A raised rounded surface with an explicit edge (e.g. Quick Settings active tiles).
pub(super) unsafe fn panel(dc: HDC, rc: RECT, base: u32, edge_col: u32, rad: i32) {
    let gt = glass_tokens();
    draw_glass_card(dc, rc, base, base, 90.0, edge_col, rad, &gt);
}

/// The ground and the edge of what is switched on or chosen: `base` with a soft accent tint,
/// and a crisp accent-tinted hairline border (matches V2 `.qs-tile.on`).
pub(super) fn lit(base: u32) -> (u32, u32) {
    let gt = glass_tokens();
    let ground = mix(base, gt.accent, if gt.dark { 0.18 } else { 0.15 });
    (ground, mix(base, gt.accent, if gt.dark { 0.44 } else { 0.40 }))
}

/// Small grey text on a `lit` ground: `dim` moved towards `text`, as the accent in the ground takes contrast from `dim`.
pub(super) fn lit_dim(dim: u32, text: u32) -> u32 {
    mix(dim, text, 0.6)
}

pub(super) fn inset(rc: RECT, d: i32) -> RECT {
    RECT { left: rc.left + d, top: rc.top + d, right: rc.right - d, bottom: rc.bottom - d }
}

/// Fills a rounded rect with a semi-transparent ARGB colour through GDI+ (used for overlays and drag highlights).
pub(super) unsafe fn fill_alpha(dc: HDC, rc: RECT, argb: u32, rad: i32) {
    fill_outline_alpha(dc, rc, argb, 0, 0.0, rad);
}

/// Fills and/or outlines a rounded rect with semi-transparent ARGB colours through GDI+.
pub(super) unsafe fn fill_outline_alpha(dc: HDC, rc: RECT, fill_argb: u32, stroke_argb: u32, stroke_w: f32, rad: i32) {
    let rad = if style().square() { 0 } else { rad };
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let (x, y, d) = (rc.left as f32, rc.top as f32, (rad as f32).min(w).min(h).max(1.0));
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        GdipDeleteGraphics(g);
        return;
    }
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    if fill_argb != 0 {
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(fill_argb, &mut br) == 0 && !br.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    }
    if stroke_argb != 0 && stroke_w > 0.0 {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(stroke_argb, stroke_w, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            windows_sys::Win32::Graphics::GdiPlus::GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
    }
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

// The open panel's picture and fonts, kept between its frames; released when it closes.
thread_local! { static CANVAS: RefCell<crate::surface::Surface> = RefCell::default(); }

pub(super) fn take_canvas() -> crate::surface::Surface { CANVAS.take() }

pub(super) fn release_canvas() {
    pages::start_weather::reset_widths();
    let canvas = CANVAS.take();
    if !canvas.dc.is_null() { crate::residency::after_burst(); }
    forget_moving();
}

pub(super) fn cached_canvas_dc() -> HDC { CANVAS.with_borrow(|s| s.dc) }

// A nested window message can close or replace the panel while its canvas is checked out.
pub(super) unsafe fn finish_frame(hw: HWND, canvas: crate::surface::Surface) {
    if FH.get() != hw { return; }
    CANVAS.set(canvas);
    if wants_frame() {
        winrust_common::frames::next(hw, 2); // next animation frame
    } else {
        KillTimer(hw, 2);
    }
}

pub(super) unsafe fn paint(hw: HWND, k: Kind) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hw, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    if cr.right <= 0 || cr.bottom <= 0 { EndPaint(hw, &ps); return; }
    let current = cr;
    if k == Kind::Cal {
        // Render at the new size while the previous frame is still in its original position.
        cr.right = sc(CAL_W);
        cr.bottom = sc(active_cal_metrics().total_h);
    }
    BUSY.set(false);
    // Keep the many antialiased GDI+ writes in a CPU-accessible DIB.
    let needs_dib = matches!(k, Kind::Start | Kind::Menu | Kind::Quick | Kind::Cal | Kind::Notes);
    let mut canvas = CANVAS.take();
    if !canvas.resize(wdc, cr.right, cr.bottom, needs_dib) { EndPaint(hw, &ps); return; }
    let dc = canvas.dc;
    let clean = SaveDC(dc); // a painter may leave a clip or colours behind
    if k == Kind::Start {
        // only what is out of date is drawn: under a moving pointer, a few rows
        IntersectClipRect(dc, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
    }
    PatBlt(dc, 0, 0, cr.right, cr.bottom, BLACKNESS); // the smooth corners blend with what is under them
    if let Some(look) = menus::desktop::current(k) {
        look.paint(&mut canvas, cr);
    } else {
        paint_panel(k, &mut canvas, cr);
    }
    if FH.get() == hw {
        panel_keys::ring(dc, k);
        if k != Kind::Cal || !present_calendar(hw, dc, current, cr) {
            BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY);
        }
    }
    RestoreDC(dc, clean);
    EndPaint(hw, &ps);
    finish_frame(hw, canvas);
}

pub(in crate::fly) unsafe fn paint_panel(k: Kind, canvas: &mut crate::surface::Surface, cr: RECT) {
    let dc = canvas.dc;
    let gt = glass_tokens();
    let cal_rgn = k == Kind::Cal;
    let shell_rad = if cal_rgn { sc(28) } else { sc(16) };
    // Start paints opaque rectangles over the right column and footer. Keep the full gradient
    // coordinates, but rasterize only the visible portion. Search uses the whole background.
    let clip = if k == Kind::Start && !app_search::showing() { SaveDC(dc) } else { 0 };
    let shell_visible = if clip == 0 { true } else {
        let b = start_bento::bento_compute();
        let right = if b.cabin_x > 0 { sc(b.cabin_x) } else { cr.right };
        IntersectClipRect(dc, 0, 0, right, sc(b.footer_y)) != NULLREGION
    };
    if shell_visible {
        // Full-bleed vertical frosted shell gradient (`t.top` -> `t.bottom`) so Win11 DWM rounded
        // corners clip cleanly without dark fringes; Calendar clips via rounded region (`sc(28)`).
        if cal_rgn {
            fill_gradient_round(dc, cr, gt.shell_top, gt.shell_bot, 90.0, shell_rad);
            let rim = RECT { left: cr.left, top: cr.top, right: cr.right - 1, bottom: cr.bottom - 1 };
            fill_outline_alpha(dc, rim, 0, argb(gt.shell_dwm_border, 255), 1.0, shell_rad);
            let inner = inset(rim, 1);
            fill_outline_alpha(dc, inner, 0, gt.shell_rim_argb, 1.0, (shell_rad - 2).max(0));
        } else {
            fill_gradient_round(dc, cr, gt.shell_top, gt.shell_bot, 90.0, 0);
            // Delicate luminous inner glass rim (`rgba(255,255,255,0.72)` light / `0.11` dark)
            let inner = RECT { left: cr.left + 1, top: cr.top + 1, right: cr.right - 2, bottom: cr.bottom - 2 };
            fill_outline_alpha(dc, inner, 0, gt.shell_rim_argb, 1.0, (shell_rad - 2).max(0));
        }
        // Restrained 1px top frosted-glass catchlight fading gently at left & right edges
        draw_top_catchlight(dc, cr.left + sc(20), cr.right - sc(20), cr.top + 1, gt.shell_spec_argb);
    }
    if clip != 0 { RestoreDC(dc, clip); }
    SetBkMode(dc, TRANSPARENT as i32);
    let (face, gface) = (ui_face(), winrust_common::style::icon_face());
    let mut font = |f, px, wt| canvas.font(f, sc(px), wt);
    let (f_txt, f_small, f_glyph, f_title, f_big) = (font(face, 13, 400), font(face, 12, 400), font(gface, 16, 400), font(face, 15, 600), font(face, 28, 600));
    let (f_semi, _f_head, f_gs, f_label, f_tiny) = (font(face, 13, 600), font(face, 18, 700), font(gface, 11, 400), font(face, 12, 600), font(face, 11, 400));
    let f_hero = font(face, 40, 300); // airy light display weight for Weather hero temp
    let f_glyph_sm = font(gface, 13, 400); // refined compact action glyphs matching V2 13px icons
    let f_serif = canvas.font("SimSun", sc(16), 400);
    let f_serif_sm = canvas.font("SimSun", sc(14), 400);
    let f_seal = canvas.font("KaiTi", sc(11), 600);
    let of = SelectObject(dc, f_txt);
    let (w, h) = size(k);
    // one pass for all the labels: each on its own cost most of a millisecond
    winrust_common::dwrite::begin_text_frame(dc, cr.right, cr.bottom);
    match k {
        Kind::Quick => paint_quick(dc, k, w, h, f_txt, f_small, f_glyph, f_semi, f_gs, f_tiny),
        Kind::Cal => paint_cal(dc, w, f_txt, f_small, f_glyph, f_title, f_big, f_semi, f_gs, f_label, f_tiny),
        Kind::Wifi => paint_wifi(dc, k, w, f_txt, f_small, f_glyph, f_title, f_semi, f_gs),
        Kind::Bt => paint_bt(dc, k, w, f_txt, f_small, f_glyph, f_title, f_semi, f_gs),
        Kind::Menu => paint_menu(dc, k, w, f_txt, f_small, f_glyph, f_title, f_semi, f_gs),
        Kind::Start => paint_start(dc, k, w, h, f_txt, f_small, f_glyph, f_glyph_sm, f_semi, f_title, f_label, f_hero, f_serif_sm, f_tiny, f_serif, f_seal),
        Kind::Notes => paint_notes(dc, f_txt, f_small, f_glyph, f_title, f_semi, f_tiny),
    }
    winrust_common::dwrite::finish_text_frame();
    SelectObject(dc, of);
}

/// The section captions of the open menu (a jump list's "Tasks", "Recently closed"): small dim text over their rows, a
/// line above when they start a new section. They have no rect of their own, so they are drawn from the row layout.
pub(super) unsafe fn menu_heads(dc: HDC, f_small: HFONT, line: u32) {
    MITEMS.with_borrow(|items| {
        if !items.iter().any(|it| it.head) {
            return;
        }
        let w = mw();
        SelectObject(dc, f_small);
        for (it, (t, b)) in items.iter().zip(menu_rows().0).filter(|(it, _)| it.head) {
            if it.sep {
                fill(dc, r(12, t - 5, w - 12, t - 4), line, 0);
            }
            text(dc, &it.label, r(20, t + 8, w - 14, b), pal().dim, DT_LEFT | DT_END_ELLIPSIS);
        }
    });
}

/// A slider: a thick rounded track filled in the accent up to `frac`, and a white knob with a soft shadow.
/// What the nine tiles show now: the Wi-Fi signal (-1: not connected), which are switched on, and of each its icon,
/// name and state line.
/// Visual glyph, primary label, and mode subtitle for Quick Settings tile 10 (3-Mode AutoDark split tile).
pub(super) fn autodark_tile_face(
    is_light: bool,
    mode: winrust_common::autodark::AutoDarkMode,
    override_active: bool,
) -> (&'static str, &'static str, &'static str) {
    use winrust_common::autodark::AutoDarkMode;
    let glyph = if is_light { "\u{E706}" } else { "\u{E708}" };
    let title = if is_light {
        t!("Светлая", "Light", ar: "فاتح", zh: "浅色", tw: "淺色", ja: "ライト", pt: "Claro", cs: "Světlý", es: "Claro", de: "Hell", fr: "Clair", tr: "Açık", ko: "라이트", uk: "Світлий", pl: "Jasny")
    } else {
        t!("Тёмная", "Dark", ar: "داكن", zh: "深色", tw: "深色", ja: "ダーク", pt: "Escuro", cs: "Tmavý", es: "Oscuro", de: "Dunkel", fr: "Sombre", tr: "Koyu", ko: "다크", uk: "Темний", pl: "Ciemny")
    };
    let sub = if override_active {
        t!("Временно", "Override", ar: "تجاوز مؤقت", zh: "临时覆盖", tw: "暫時覆蓋", ja: "一時上書き", pt: "Temporário", es: "Temporal", de: "Überschrieben", fr: "Temporaire", tr: "Geçici", uk: "Тимчасово", pl: "Tymczasowo")
    } else {
        match mode {
            AutoDarkMode::Fixed => t!("Фиксировано", "Fixed", ar: "ثابت", zh: "固定", tw: "固定", ja: "固定", pt: "Fixo", es: "Fijo", de: "Fest", fr: "Fixe", tr: "Sabit", uk: "Фіксовано", pl: "Stały"),
            AutoDarkMode::FollowSystem => t!("Авто · Windows", "Auto · System", ar: "تلقائي · النظام", zh: "自动 · 系统", tw: "自動 · 系統", ja: "自動 · システム", pt: "Auto · Sistema", es: "Auto · Sistema", de: "Auto · System", fr: "Auto · Système", tr: "Oto · Sistem", uk: "Авто · Система", pl: "Auto · System"),
            AutoDarkMode::Schedule => t!("Авто · График", "Auto · Schedule", ar: "تلقائي · جدول", zh: "自动 · 定时", tw: "自動 · 排程", ja: "自動 · 時間", pt: "Auto · Agenda", es: "Auto · Horario", de: "Auto · Zeitplan", fr: "Auto · Horaire", tr: "Oto · Zaman", uk: "Авто · Графік", pl: "Auto · Harmonogram"),
        }
    };
    (glyph, title, sub)
}

unsafe fn tile_faces() -> (i32, [bool; TILES as usize], [(&'static str, String, String); TILES as usize]) {
    let (q, won) = (WIFI.get(), wifi_on());
    let ssid = NETS.with_borrow(|n| n.iter().find(|n| n.connected).map(|n| n.ssid.clone()));
    let wsub = match (q >= 0, ssid) {
        (true, Some(s)) => s,
        (true, None) => t!("Подключено", "Connected", ar: "متصل", ja: "接続済み", pt: "Conectado", zh: "已连接", es: "Conectado", de: "Verbunden", fr: "Connecté", tr: "Bağlı", tw: "已連線", uk: "Підключено", pl: "Połączono").into(),
        _ if !won => t!("Выключен", "Off", ar: "إيقاف", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉", uk: "Вимкнено", pl: "Wył.").into(),
        _ => t!("Не подключено", "Not connected", ar: "غير متصل", ja: "未接続", pt: "Não conectado", zh: "未连接", es: "No conectado", de: "Nicht verbunden", fr: "Non connecté", tr: "Bağlı değil", tw: "未連線", uk: "Не підключено", pl: "Nie połączono").into(),
    };
    let QuickState { access: acc, saver: eco, night_light: night, night_k } = QUICK_CACHE.get();
    let cur_light = style().light();
    let ad_cfg = winrust_common::autodark::config();
    let ad_ov = winrust_common::autodark::manual_override_active();
    let (ad_glyph, ad_title, ad_sub) = autodark_tile_face(cur_light, ad_cfg.mode, ad_ov);
    let (bt, air) = (crate::quick::bluetooth(), crate::quick::airplane());
    let onoff = |b: Option<bool>| match b {
        Some(true) => t!("Вкл.", "On", ar: "مفعّل", ja: "オン", pt: "Ligado", zh: "开", es: "Activado", de: "Ein", fr: "Activé", tr: "Açık", tw: "開啟", uk: "Увімк.", pl: "Wł.").to_string(),
        Some(false) => t!("Выкл.", "Off", ar: "إيقاف", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉", uk: "Вимк.", pl: "Wył.").to_string(),
        None => t!("Нет", "None", ar: "لا شيء", ja: "なし", pt: "Nenhum", zh: "无", es: "Ninguno", de: "Keine", fr: "Aucun", tr: "Yok", tw: "無", uk: "Немає", pl: "Brak").to_string(),
    };
    let (hot, vpn) = (crate::quick::hotspot(), crate::quick::vpn());
    let bt_sub = {
        let connected: Vec<String> = BT_DEVS.with_borrow(|d| d.iter().filter(|x| x.connected).map(|x| x.name.clone()).collect());
        if bt == Some(true) && !connected.is_empty() { connected.join(", ") } else { onoff(bt) }
    };
    let states = [won, bt == Some(true), air == Some(true), acc, eco, false, hot == Some(true), night == Some(true), false, vpn == Some(true), !cur_light, crate::quiet::on()];
    let vpn_sub = if crate::quick::vpn_connecting() { t!("Подключение…", "Connecting…", ar: "جارٍ الاتصال…", ja: "接続中…", pt: "Conectando…", zh: "正在连接…", es: "Conectando…", de: "Verbindung wird hergestellt…", fr: "Connexion…", tr: "Bağlanıyor…", tw: "正在連線…", uk: "Підключення…", pl: "Łączenie…").to_string() } else { onoff(vpn) };
    let tiles = [
        ("\u{E701}", "Wi‑Fi".to_string(), wsub),
        ("\u{E702}", t!("Bluetooth", "Bluetooth", ar: "Bluetooth", ja: "Bluetooth", pt: "Bluetooth", zh: "蓝牙", es: "Bluetooth", tw: "藍牙", uk: "Bluetooth", de: "Bluetooth", pl: "Bluetooth").to_string(), bt_sub),
        ("\u{E709}", t!("Авиарежим", "Airplane mode", ar: "وضع الطيران", ja: "機内モード", pt: "Modo avião", zh: "飞行模式", es: "Modo avión", de: "Flugzeugmodus", fr: "Mode avion", tr: "Uçak modu", tw: "飛航模式", uk: "Режим польоту", pl: "Tryb samolotowy").to_string(), onoff(air)),
        ("\u{E776}", t!("Спец. возможности", "Accessibility", ar: "إمكانية الوصول", ja: "アクセシビリティ", pt: "Acessibilidade", zh: "辅助功能", es: "Accesibilidad", de: "Barrierefreiheit", fr: "Accessibilité", tr: "Erişilebilirlik", tw: "協助工具", uk: "Спец. можливості", pl: "Ułatwienia dostępu").to_string(), onoff(Some(acc))),
        ("\u{E945}", t!("Экономия энергии", "Energy saver", ar: "موفّر الطاقة", ja: "省エネ", pt: "Economia de energia", zh: "节能模式", es: "Modo ahorro", de: "Energiesparmodus", fr: "Économiseur d’énergie", tr: "Enerji tasarrufu", tw: "省電模式", uk: "Енергозбереження", pl: "Oszczędzanie energii").to_string(), onoff(Some(eco))),
        ("\u{E7F0}", t!("Субтитры", "Live captions", ar: "التسميات التوضيحية المباشرة", ja: "ライブ キャプション", pt: "Legendas ao vivo", zh: "实时字幕", es: "Subtítulos", de: "Live-Untertitel", fr: "Sous-titres en direct", tr: "Canlı altyazılar", tw: "即時字幕", uk: "Субтитри наживо", pl: "Napisy na żywo").to_string(), String::new()),
        ("\u{E704}", t!("Точка доступа", "Mobile hotspot", ar: "نقطة اتصال محمولة", ja: "モバイル ホットスポット", pt: "Hotspot móvel", zh: "移动热点", es: "Zona Wi-Fi", de: "Mobiler Hotspot", fr: "Point d’accès mobile", tr: "Mobil erişim noktası", tw: "行動熱點", uk: "Мобільна точка доступу", pl: "Hotspot mobilny").to_string(), onoff(hot)),
        ("\u{E708}", t!("Ночной свет", "Night light", ar: "الإضاءة الليلية", ja: "夜間モード", pt: "Luz noturna", zh: "去蓝光模式", cs: "Noční osvětlení", es: "Luz nocturna", de: "Nachtlicht", fr: "Éclairage nocturne", tr: "Gece ışığı", tw: "夜間光線", ko: "야간 모드", uk: "Нічне світло", pl: "Tryb nocny").to_string(), if night == Some(true) && night_k > 0 { format!("{night_k} K") } else { onoff(night) }),
        ("\u{E7F4}", t!("Проецировать", "Project", ar: "العرض", ja: "表示", pt: "Projetar", zh: "投影", es: "Proyectar", de: "Projizieren", fr: "Projeter", tr: "Yansıt", tw: "投影", uk: "Проєктувати", pl: "Wyświetlanie").to_string(), String::new()),
        ("\u{E705}", "VPN".to_string(), vpn_sub),
        (ad_glyph, ad_title.to_string(), ad_sub.to_string()),
        ("\u{E7ED}", t!("Не беспокоить", "Do not disturb", ar: "عدم الإزعاج", ja: "応答不可", pt: "Não incomodar", zh: "勿扰", cs: "Nerušit", es: "No molestar", de: "Nicht stören", fr: "Ne pas déranger", tr: "Rahatsız etmeyin", tw: "勿擾模式", ko: "방해 금지", uk: "Не турбувати", pl: "Nie przeszkadzać").to_string(), onoff(Some(crate::quiet::on()))),
    ];
    (q, states, tiles)
}

unsafe fn track(dc: HDC, rc: RECT, frac: f32) {
    let gt = glass_tokens();
    let (g, m, th) = (crate::slider::track_draw(slider_span(rc), frac), (rc.top + rc.bottom) / 2, sc(3).max(2));
    let rail_col = if gt.dark { mix(gt.card_bg, gt.rail, 0.72) } else { mix(gt.card_bg, gt.rail, 0.90) };
    fill(dc, RECT { left: g.left, top: m - th, right: g.right, bottom: m + th }, rail_col, 2 * th);
    fill(dc, RECT { left: g.left, top: m - th, right: g.thumb_x.max(g.left + 2 * th), bottom: m + th }, gt.accent, 2 * th);
    let kr = sc(8);
    let knob_rc = RECT { left: g.thumb_x - kr, top: m - kr, right: g.thumb_x + kr, bottom: m + kr };
    draw_soft_shadow(dc, knob_rc, 2 * kr, gt.dark, false);
    // Clean V2 thumb: accent core with crisp on_accent ring
    fill(dc, knob_rc, gt.on_accent, 2 * kr);
    fill(dc, inset(knob_rc, sc(2).max(2)), gt.accent, (2 * kr - sc(4)).max(2));
}

#[test]
fn small_text_on_the_lit_row_is_readable_in_every_style() {
    use winrust_common::style::PALS;
    let luminance = |c: u32| {
        let part = |shift: u32| {
            let v = ((c >> shift) & 255) as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(0) + 0.7152 * part(8) + 0.0722 * part(16)
    };
    for p in PALS.iter() {
        let card = if luminance(p.bg) > 0.4 { rgb(255, 255, 255) } else { mix(p.bg, p.text, 0.06) };
        let base = mix(card, p.accent, if luminance(p.bg) > 0.4 { 0.15 } else { 0.18 });
        let (a, b) = (luminance(lit_dim(p.dim, p.text)), luminance(base));
        let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        assert!(contrast >= 4.5, "{contrast:.2} with the accent {:06x}", p.accent);
    }
}
