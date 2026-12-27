//! Colours, the painter and the small controls.
use super::*;

pub(crate) const ACCENT: u32 = rgb(206, 66, 43);
pub(crate) const ON_ACCENT: u32 = rgb(255, 255, 255);

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub(crate) const fn argb(c: u32, a: u8) -> u32 {
    (a as u32) << 24 | (c & 255) << 16 | (c >> 8 & 255) << 8 | (c >> 16 & 255)
}

pub(crate) fn lerp(a: u32, b: u32, t: f32) -> u32 {
    let m = |sh: u32| (((a >> sh & 255) as f32) * (1.0 - t) + ((b >> sh & 255) as f32) * t) as u32;
    m(0) | m(8) << 8 | m(16) << 16
}

pub(crate) type Box4 = [f32; 4];

pub(crate) struct Ui {
    pub(crate) dc: HDC,
    pub(crate) g: *mut GpGraphics,
    pub(crate) s: f32,
}
impl Ui {
    pub(crate) fn px(&self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
    pub(crate) unsafe fn shape(&self, b: Box4, rad: f32, color: u32) {
        let (s, mut path) = (self.s, null_mut::<GpPath>());
        let (x, y, w, h) = (b[0] * s, b[1] * s, (b[2] - b[0]) * s, (b[3] - b[1]) * s);
        let d = (rad * 2.0 * s).min(h).min(w).max(0.01);
        GdipCreatePath(FillModeAlternate, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut br = null_mut::<GpSolidFill>();
        GdipCreateSolidFill(color, &mut br);
        GdipFillPath(self.g, br as *mut GpBrush, path);
        GdipDeleteBrush(br as *mut GpBrush);
        GdipDeletePath(path);
    }
    pub(crate) unsafe fn round(&self, b: Box4, rad: f32, fill: u32, line: u32) {
        if line != fill {
            self.shape(b, rad, argb(line, 255));
            let i = 1.0 / self.s;
            self.shape([b[0] + i, b[1] + i, b[2] - i, b[3] - i], rad - i, argb(fill, 255));
        } else {
            self.shape(b, rad, argb(fill, 255));
        }
    }
    pub(crate) unsafe fn gradient(&self, b: Box4, from: u32, to: u32) {
        let r = RectF { X: b[0] * self.s, Y: b[1] * self.s, Width: (b[2] - b[0]) * self.s, Height: (b[3] - b[1]) * self.s };
        let mut br = null_mut::<GpLineGradient>();
        GdipCreateLineBrushFromRect(&r, argb(from, 255), argb(to, 255), LinearGradientModeForwardDiagonal, WrapModeTileFlipXY, &mut br);
        GdipFillRectangle(self.g, br as *mut GpBrush, r.X, r.Y, r.Width, r.Height);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    pub(crate) unsafe fn font(&self, size: f32, weight: i32, face: &str) -> HFONT {
        CreateFontW(-self.px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr())
    }
    pub(crate) unsafe fn text_in(&self, s: &str, b: Box4, size: f32, weight: i32, color: u32, flags: u32, face: &str) {
        let f = self.font(size, weight, face);
        let of = SelectObject(self.dc, f);
        SetTextColor(self.dc, color);
        SetBkMode(self.dc, TRANSPARENT as i32);
        let mut r = RECT { left: self.px(b[0]), top: self.px(b[1]), right: self.px(b[2]), bottom: self.px(b[3]) };
        DrawTextW(self.dc, wide(s).as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
        SelectObject(self.dc, of);
        DeleteObject(f);
    }
    pub(crate) unsafe fn text(&self, s: &str, b: Box4, size: f32, weight: i32, color: u32, flags: u32) {
        self.text_in(s, b, size, weight, color, flags, winrust_common::style::sans_face());
    }
}

pub(crate) unsafe fn button(ui: &Ui, b: Box4, label: &str, kind: u8, hot: bool) {
    let (fill, line, fg, wt) = match kind {
        0 => (ACCENT, ACCENT, ON_ACCENT, 700),
        1 => (rgb(38, 46, 56), rgb(110, 124, 140), TEXT, 600),
        2 => (BAD, BAD, rgb(255, 255, 255), 700),
        _ => (rgb(52, 52, 52), rgb(52, 52, 52), lerp(DIM, BG, 0.3), 600),
    };
    let (fill, line) = if hot && kind != 3 { (lerp(fill, rgb(255, 255, 255), 0.12), lerp(line, rgb(255, 255, 255), 0.2)) } else { (fill, line) };
    ui.round(b, 4.0, fill, line);
    ui.text(label, b, 13.5, wt, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
}

pub(crate) fn names(v: &[usize]) -> String {
    v.iter().map(|&i| PLUGINS[i].title.get()).collect::<Vec<_>>().join(", ")
}
