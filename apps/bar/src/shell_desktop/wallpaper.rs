//! Explorer may not have populated the desktop painted by USER32 at logon.
//! Decode once on a worker. Only a deselected, screen-compatible bitmap crosses
//! threads, so repainting a single icon costs one small BitBlt.
use super::*;
use std::{path::Path, sync::mpsc};
use windows_sys::Win32::Graphics::GdiPlus as gdip;

pub(super) const READY: u32 = WM_APP + 3;
const DESKTOP: &str = r"HKCU\Control Panel\Desktop";
const SETTINGS: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";

#[derive(Default)]
pub(super) struct Wallpaper {
    frame: Frame,
    pending: Option<mpsc::Receiver<Frame>>,
    again: bool,
}

#[derive(Default)]
enum Frame {
    #[default]
    System,
    Solid,
    Picture(Bitmap),
}

impl Wallpaper {
    pub(super) fn refresh(&mut self, hwnd: HWND) {
        if self.pending.is_some() {
            self.again = true;
            return;
        }
        let host = hwnd as usize;
        let retry = matches!(self.frame, Frame::System);
        let (tx, rx) = mpsc::channel();
        if crate::shared::spawn(move || {
            let mut frame = unsafe { load() };
            // At sign-in the profile's theme cache may still be arriving.
            // Retry once off the window thread, with no idle polling.
            if retry && matches!(frame, Frame::System) {
                thread::sleep(std::time::Duration::from_millis(1500));
                frame = unsafe { load() };
            }
            if tx.send(frame).is_ok() {
                notify_worker_result(host as HWND, READY);
            }
        }) {
            self.pending = Some(rx);
        }
    }

    pub(super) unsafe fn drain(&mut self, hwnd: HWND) {
        let Some(frame) = self.pending.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.pending = None;
        if std::mem::take(&mut self.again) {
            drop(frame);
            self.refresh(hwnd);
        } else {
            self.frame = frame;
            InvalidateRect(hwnd, null(), 0);
        }
    }

    pub(super) unsafe fn paint(&self, dc: HDC, dirty: &RECT) {
        let (x, y) = (dirty.left, dirty.top);
        let (w, h) = (dirty.right - x, dirty.bottom - y);
        if w <= 0 || h <= 0 { return; }
        if let Frame::Picture(bitmap) = &self.frame && dirty.right <= bitmap.w && dirty.bottom <= bitmap.h
            && bitmap.with_dc(dc, |src| BitBlt(dc, x, y, w, h, src, x, y, SRCCOPY) != 0) {
            return;
        }
        if matches!(self.frame, Frame::Solid) || PaintDesktop(dc) == 0 {
            FillRect(dc, dirty, GetSysColorBrush(COLOR_BACKGROUND));
        }
    }
}

unsafe fn system_path() -> PathBuf {
    let mut buf = [0u16; MAX_PATH as usize];
    if SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr().cast(), 0) != 0
        && let Some(end) = buf.iter().position(|&ch| ch == 0) {
        return std::ffi::OsString::from_wide(&buf[..end]).into();
    }
    PathBuf::new()
}

fn candidates(system: PathBuf, configured: Option<PathBuf>, cache: Option<PathBuf>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // A cleared wallpaper must not resurrect a stale TranscodedWallpaper.
    for path in [Some(system), configured].into_iter().flatten() {
        if path.is_absolute() && !paths.contains(&path) { paths.push(path); }
    }
    if !paths.is_empty() && let Some(path) = cache && path.is_absolute() && !paths.contains(&path) {
        paths.push(path);
    }
    paths
}

unsafe fn load() -> Frame {
    if i18n::style::high_contrast() || i18n::reg::get_dword(SETTINGS, "BackgroundType") == Some(1) {
        return Frame::Solid;
    }
    let read = |name| i18n::reg::get_text(DESKTOP, name);
    let paths = candidates(system_path(), read("WallPaper").map(|s| expand_env(&s).into()),
        std::env::var_os("APPDATA").map(|dir| PathBuf::from(dir).join(r"Microsoft\Windows\Themes\TranscodedWallpaper")));
    if paths.is_empty() { return Frame::System; }
    let mode = Mode::from_settings(read("WallpaperStyle").as_deref(), read("TileWallpaper").as_deref());
    let Some(canvas) = Canvas::screens(mode) else { return Frame::System };
    canvas.render(&paths, mode).map_or(Frame::System, Frame::Picture)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode { Center, Tile, Stretch, Fit, Fill, Span }

// [x, y, width, height], in physical pixels.
type Area = [i32; 4];

impl Mode {
    fn from_settings(style: Option<&str>, tile: Option<&str>) -> Self {
        match style {
            Some("0") if tile == Some("1") => Self::Tile,
            Some("0") => Self::Center,
            Some("2") => Self::Stretch,
            Some("6") => Self::Fit,
            Some("22") => Self::Span,
            _ => Self::Fill,
        }
    }

    // Crop the source for Fill, and letterbox the destination for Fit. Center
    // clips to the monitor so an oversized image never overlaps a neighbour.
    fn placement(self, (iw, ih): (i32, i32), [x, y, w, h]: Area) -> (Area, Area) {
        let (mut sw, mut sh, mut dw, mut dh) = (iw, ih, w, h);
        let wide = i64::from(iw) * i64::from(h) > i64::from(ih) * i64::from(w);
        let scale = |a: i32, b: i32, c: i32| ((i64::from(a) * i64::from(b) + i64::from(c / 2)) / i64::from(c)).max(1) as i32;
        match self {
            Self::Fill | Self::Span if wide => sw = scale(ih, w, h),
            Self::Fill | Self::Span => sh = scale(iw, h, w),
            Self::Fit if wide => dh = scale(ih, w, iw),
            Self::Fit => dw = scale(iw, h, ih),
            Self::Center => {
                (sw, sh) = (w.min(iw), h.min(ih));
                (dw, dh) = (sw, sh);
            }
            _ => {}
        }
        ([(iw - sw) / 2, (ih - sh) / 2, sw, sh], [x + (w - dw) / 2, y + (h - dh) / 2, dw, dh])
    }
}

struct Bitmap { handle: usize, w: i32, h: i32 }

impl Drop for Bitmap {
    fn drop(&mut self) { unsafe { DeleteObject(self.handle as HBITMAP); } }
}

impl Bitmap {
    unsafe fn with_dc(&self, output: HDC, draw: impl FnOnce(HDC) -> bool) -> bool {
        let dc = CreateCompatibleDC(output);
        if dc.is_null() { return false; }
        let old = SelectObject(dc, self.handle as HBITMAP);
        let ok = !old.is_null() && draw(dc);
        if !old.is_null() { SelectObject(dc, old); }
        DeleteDC(dc);
        ok
    }
}

struct Canvas { w: i32, h: i32, areas: Vec<Area> }

impl Canvas {
    unsafe fn screens(mode: Mode) -> Option<Self> {
        unsafe extern "system" fn each(_: HMONITOR, _: HDC, rect: *mut RECT, data: LPARAM) -> i32 {
            (*(data as *mut Vec<RECT>)).push(*rect);
            1
        }
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        // Bound even a sparse virtual screen. Allow four 4K displays.
        if w <= 0 || h <= 0 || i64::from(w) * i64::from(h) > 8192 * 4096 { return None; }
        let areas = if matches!(mode, Mode::Span | Mode::Tile) {
            vec![[0, 0, w, h]]
        } else {
            let mut rects = Vec::<RECT>::new();
            if EnumDisplayMonitors(null_mut(), null(), Some(each), &mut rects as *mut _ as LPARAM) == 0 { return None; }
            rects.into_iter().map(|r| [r.left - x, r.top - y, r.right - r.left, r.bottom - r.top]).collect()
        };
        (!areas.is_empty()).then_some(Self { w, h, areas })
    }

    unsafe fn render(&self, paths: &[PathBuf], mode: Mode) -> Option<Bitmap> {
        let screen = GetDC(null_mut());
        if screen.is_null() { return None; }
        let handle = CreateCompatibleBitmap(screen, self.w, self.h);
        ReleaseDC(null_mut(), screen);
        if handle.is_null() { return None; }
        let bitmap = Bitmap { handle: handle as usize, w: self.w, h: self.h };
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, SuppressExternalCodecs: 1, ..Default::default() };
        if GdiplusStartup(&mut token, &input, null_mut()) != 0 { return None; }
        let ok = bitmap.with_dc(null_mut(), |dc| paths.iter().any(|path| self.draw(dc, path, mode)));
        GdiFlush();
        gdip::GdiplusShutdown(token);
        ok.then_some(bitmap)
    }

    unsafe fn draw(&self, dc: HDC, path: &Path, mode: Mode) -> bool {
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut image = null_mut();
        if gdip::GdipLoadImageFromFile(name.as_ptr(), &mut image) != 0 || image.is_null() { return false; }
        let (mut iw, mut ih, mut kind) = (0, 0, 0);
        let mut g = null_mut();
        let bounds = RECT { left: 0, top: 0, right: self.w, bottom: self.h };
        let ok = gdip::GdipGetImageType(image, &mut kind) == 0 && kind == gdip::ImageTypeBitmap
            && gdip::GdipGetImageWidth(image, &mut iw) == 0 && gdip::GdipGetImageHeight(image, &mut ih) == 0
            && (1..=64 * 1024 * 1024).contains(&(u64::from(iw) * u64::from(ih)))
            && FillRect(dc, &bounds, GetSysColorBrush(COLOR_BACKGROUND)) != 0
            && GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null();
        let drawn = if !ok {
            false
        } else if mode == Mode::Tile {
            let mut brush = null_mut();
            let created = gdip::GdipCreateTexture(image, gdip::WrapModeTile, &mut brush) == 0 && !brush.is_null();
            let filled = created && gdip::GdipFillRectangleI(g, brush.cast(), 0, 0, self.w, self.h) == 0;
            if created { GdipDeleteBrush(brush.cast()); }
            filled
        } else {
            gdip::GdipSetInterpolationMode(g, gdip::InterpolationModeHighQualityBilinear);
            self.areas.iter().all(|&area| {
                let ([sx, sy, sw, sh], [x, y, w, h]) = mode.placement((iw as i32, ih as i32), area);
                gdip::GdipDrawImageRectRectI(g, image, x, y, w, h, sx, sy, sw, sh, UnitPixel, null(), 0, null_mut()) == 0
            })
        };
        if ok { GdipDeleteGraphics(g); }
        gdip::GdipDisposeImage(image);
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_without_an_spi_path_uses_the_configured_file_but_never_an_orphaned_cache() {
        let file = PathBuf::from(r"C:\Users\用户\Pictures\desktop.png");
        let cache = PathBuf::from(r"C:\Themes\TranscodedWallpaper");
        assert_eq!(candidates(PathBuf::new(), Some(file.clone()), Some(cache.clone())), [file.clone(), cache.clone()]);
        assert_eq!(candidates(file.clone(), Some(file.clone()), None), [file]);
        assert!(candidates(PathBuf::new(), Some(PathBuf::new()), Some(cache)).is_empty());
    }

    #[test]
    fn screen_offsets_and_aspect_ratios_are_applied_once() {
        let area = [100, 20, 100, 100];
        let source = (200, 100);
        assert_eq!(Mode::Fill.placement(source, area), ([50, 0, 100, 100], area));
        assert_eq!(Mode::Fit.placement(source, area), ([0, 0, 200, 100], [100, 45, 100, 50]));
        assert_eq!(Mode::Center.placement((40, 140), area), ([0, 20, 40, 100], [130, 20, 40, 100]));
        assert_eq!(Mode::Stretch.placement(source, area), ([0, 0, 200, 100], area));
        assert_eq!(Mode::Span.placement((100, 200), area), ([0, 50, 100, 100], area));
        assert!(Mode::from_settings(Some("0"), Some("1")) == Mode::Tile);
        assert!(Mode::from_settings(Some("22"), None) == Mode::Span);
    }

    #[test]
    fn one_in_flight_refresh_merges_broadcasts_without_queuing_more_frames() {
        let (_tx, rx) = mpsc::channel();
        let mut wallpaper = Wallpaper { pending: Some(rx), ..Default::default() };
        for _ in 0..100 { wallpaper.refresh(null_mut()); }
        assert!(wallpaper.again);
        unsafe { wallpaper.drain(null_mut()); } // a stray READY cannot block the window
        assert!(wallpaper.pending.is_some());
    }

    #[test]
    fn extensionless_picture_survives_file_removal_and_only_blits_the_dirty_region() {
        let dir = std::env::temp_dir().join(format!("nativebar-wallpaper-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("TranscodedWallpaper");
        // 4x4, 24-bit, opaque red BMP. No decoder should depend on the suffix.
        let mut bytes = vec![0u8; 54];
        bytes[..2].copy_from_slice(b"BM");
        for (at, value) in [(2, 102), (10, 54), (14, 40), (18, 4), (22, 4), (26, 1), (28, 24)] {
            bytes[at] = value;
        }
        for _ in 0..16 { bytes.extend([0, 0, 255]); }
        std::fs::write(&path, bytes).unwrap();
        let canvas = Canvas { w: 8, h: 4, areas: vec![[0, 0, 4, 4], [4, 0, 4, 4]] };
        let picture = thread::spawn(move || unsafe { canvas.render(&[path.with_extension("missing"), path], Mode::Fill) }).join().unwrap();
        std::fs::remove_file(dir.join("TranscodedWallpaper")).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let wallpaper = Wallpaper { frame: Frame::Picture(picture.unwrap()), ..Default::default() };
        unsafe {
            let mut target = crate::surface::Surface::default();
            assert!(target.resize(null_mut(), 8, 4, true));
            PatBlt(target.dc, 0, 0, 8, 4, BLACKNESS);
            wallpaper.paint(target.dc, &RECT { left: 4, top: 0, right: 8, bottom: 4 });
            assert_eq!(GetPixel(target.dc, 1, 1), 0);
            assert_eq!(GetPixel(target.dc, 5, 1), 0xff);
        }
    }
}
