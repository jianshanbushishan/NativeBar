//! Twelve curated MyMusic-inspired colour themes (8 light + 4 dark) with light/dark quick toggle.
use super::{Style, custom_colors, rgb, save_colors, style, try_set_style};
use std::{io, sync::atomic::{AtomicU8, Ordering::Relaxed}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorPreset {
    pub id: &'static str,
    pub dark: bool,
    pub accent: u32,
    pub hot: u32,
    pub light: u32,
    pub top: u32,
    pub bottom: u32,
    pub paper: u32,
    pub ink: u32,
    pub sec: u32,
    pub rail: u32,
    pub hover: u32,
}

/// 8 light presets followed by 4 dark presets, matching the MyMusic palette catalog.
pub const COLOR_PRESETS: [ColorPreset; 12] = [
    // 0: Iris (Light)
    ColorPreset {
        id: "iris", dark: false,
        accent: rgb(0x60, 0x55, 0xDA), hot: rgb(0x50, 0x46, 0xC8), light: rgb(0xEF, 0xEE, 0xFF),
        top: rgb(0xF0, 0xF1, 0xFC), bottom: rgb(0xF8, 0xF8, 0xFD), paper: rgb(0xFF, 0xFF, 0xFF),
        ink: rgb(0x21, 0x22, 0x3B), sec: rgb(0x6E, 0x72, 0x8C), rail: rgb(0xDB, 0xDD, 0xEC), hover: rgb(0xF5, 0xF5, 0xFA),
    },
    // 1: Lake (Light)
    ColorPreset {
        id: "lake", dark: false,
        accent: rgb(0x21, 0x6E, 0xC2), hot: rgb(0x12, 0x59, 0x99), light: rgb(0xE4, 0xF1, 0xFF),
        top: rgb(0xE6, 0xF3, 0xFF), bottom: rgb(0xF5, 0xFA, 0xFF), paper: rgb(0xFF, 0xFF, 0xFF),
        ink: rgb(0x17, 0x2D, 0x46), sec: rgb(0x5A, 0x71, 0x8A), rail: rgb(0xCC, 0xDF, 0xF2), hover: rgb(0xF1, 0xF7, 0xFF),
    },
    // 2: Teal (Light)
    ColorPreset {
        id: "teal", dark: false,
        accent: rgb(0x08, 0x7F, 0x72), hot: rgb(0x05, 0x67, 0x5B), light: rgb(0xDF, 0xF5, 0xEF),
        top: rgb(0xE2, 0xF5, 0xEE), bottom: rgb(0xF4, 0xFB, 0xF8), paper: rgb(0xFF, 0xFF, 0xFF),
        ink: rgb(0x19, 0x38, 0x33), sec: rgb(0x58, 0x73, 0x6E), rail: rgb(0xCA, 0xE1, 0xDB), hover: rgb(0xEF, 0xF8, 0xF4),
    },
    // 3: Sunset (Light)
    ColorPreset {
        id: "sunset", dark: false,
        accent: rgb(0xC3, 0x53, 0x2B), hot: rgb(0xA0, 0x43, 0x25), light: rgb(0xFC, 0xEB, 0xE3),
        top: rgb(0xFD, 0xEE, 0xE6), bottom: rgb(0xFF, 0xFA, 0xF6), paper: rgb(0xFF, 0xFE, 0xFC),
        ink: rgb(0x42, 0x29, 0x1E), sec: rgb(0x82, 0x68, 0x59), rail: rgb(0xEC, 0xDA, 0xCD), hover: rgb(0xFC, 0xF4, 0xEE),
    },
    // 4: Sakura (Light)
    ColorPreset {
        id: "sakura", dark: false,
        accent: rgb(0xBD, 0x47, 0x72), hot: rgb(0xA9, 0x37, 0x60), light: rgb(0xFC, 0xE5, 0xEE),
        top: rgb(0xFD, 0xEB, 0xF2), bottom: rgb(0xFF, 0xF9, 0xFC), paper: rgb(0xFF, 0xFD, 0xFE),
        ink: rgb(0x43, 0x22, 0x31), sec: rgb(0x89, 0x5E, 0x73), rail: rgb(0xED, 0xD1, 0xDE), hover: rgb(0xFB, 0xF1, 0xF6),
    },
    // 5: Celadon (Light)
    ColorPreset {
        id: "celadon", dark: false,
        accent: rgb(0x33, 0x76, 0x4A), hot: rgb(0x26, 0x63, 0x38), light: rgb(0xE3, 0xF2, 0xDE),
        top: rgb(0xEA, 0xF4, 0xE1), bottom: rgb(0xFA, 0xFC, 0xF5), paper: rgb(0xFF, 0xFF, 0xFC),
        ink: rgb(0x20, 0x3A, 0x24), sec: rgb(0x61, 0x77, 0x5F), rail: rgb(0xD8, 0xE7, 0xCD), hover: rgb(0xF1, 0xF6, 0xEC),
    },
    // 6: Amber (Light)
    ColorPreset {
        id: "amber", dark: false,
        accent: rgb(0x9B, 0x66, 0x0A), hot: rgb(0x88, 0x56, 0x06), light: rgb(0xF9, 0xED, 0xCE),
        top: rgb(0xFF, 0xF2, 0xD9), bottom: rgb(0xFF, 0xFC, 0xF4), paper: rgb(0xFF, 0xFE, 0xFA),
        ink: rgb(0x39, 0x2E, 0x1E), sec: rgb(0x80, 0x6F, 0x53), rail: rgb(0xEC, 0xDF, 0xC0), hover: rgb(0xFA, 0xF5, 0xE9),
    },
    // 7: Mist (Light)
    ColorPreset {
        id: "mist", dark: false,
        accent: rgb(0x49, 0x5C, 0x73), hot: rgb(0x2D, 0x41, 0x57), light: rgb(0xE1, 0xE8, 0xF0),
        top: rgb(0xE9, 0xEF, 0xF4), bottom: rgb(0xFA, 0xFB, 0xFC), paper: rgb(0xFF, 0xFF, 0xFF),
        ink: rgb(0x22, 0x2E, 0x38), sec: rgb(0x66, 0x76, 0x86), rail: rgb(0xD1, 0xDD, 0xE6), hover: rgb(0xF0, 0xF3, 0xF6),
    },
    // 8: Midnight (Dark)
    ColorPreset {
        id: "midnight", dark: true,
        accent: rgb(0x97, 0x90, 0xFF), hot: rgb(0xAD, 0xA7, 0xFF), light: rgb(0x33, 0x33, 0x52),
        top: rgb(0x20, 0x23, 0x38), bottom: rgb(0x19, 0x1C, 0x2D), paper: rgb(0x15, 0x18, 0x27),
        ink: rgb(0xF2, 0xF3, 0xFF), sec: rgb(0xAC, 0xB1, 0xC9), rail: rgb(0x40, 0x46, 0x60), hover: rgb(0x24, 0x28, 0x3C),
    },
    // 9: Forest (Dark)
    ColorPreset {
        id: "forest", dark: true,
        accent: rgb(0x65, 0xD5, 0xB0), hot: rgb(0x87, 0xE4, 0xC5), light: rgb(0x23, 0x44, 0x3B),
        top: rgb(0x1A, 0x30, 0x2C), bottom: rgb(0x14, 0x27, 0x23), paper: rgb(0x10, 0x20, 0x1F),
        ink: rgb(0xE7, 0xFA, 0xF4), sec: rgb(0x9A, 0xBB, 0xB1), rail: rgb(0x38, 0x56, 0x4E), hover: rgb(0x1D, 0x34, 0x31),
    },
    // 10: Berry (Dark)
    ColorPreset {
        id: "berry", dark: true,
        accent: rgb(0xF6, 0xA2, 0xC6), hot: rgb(0xFF, 0xBF, 0xDC), light: rgb(0x49, 0x2F, 0x43),
        top: rgb(0x33, 0x23, 0x36), bottom: rgb(0x28, 0x1C, 0x2A), paper: rgb(0x20, 0x16, 0x22),
        ink: rgb(0xFF, 0xF1, 0xFA), sec: rgb(0xC9, 0xA6, 0xBE), rail: rgb(0x58, 0x3B, 0x51), hover: rgb(0x38, 0x26, 0x36),
    },
    // 11: Graphite (Dark)
    ColorPreset {
        id: "graphite", dark: true,
        accent: rgb(0xF0, 0xC3, 0x7D), hot: rgb(0xFC, 0xD5, 0x9D), light: rgb(0x43, 0x38, 0x29),
        top: rgb(0x25, 0x25, 0x29), bottom: rgb(0x1D, 0x1D, 0x20), paper: rgb(0x15, 0x15, 0x17),
        ink: rgb(0xF8, 0xF7, 0xF3), sec: rgb(0xB1, 0xB1, 0xB6), rail: rgb(0x49, 0x49, 0x4F), hover: rgb(0x28, 0x28, 0x2C),
    },
];

static LAST_LIGHT: AtomicU8 = AtomicU8::new(0); // iris
static LAST_DARK: AtomicU8 = AtomicU8::new(8);  // midnight

impl ColorPreset {
    pub fn title(self) -> &'static str {
        match self.id {
            "iris" => crate::t!("Ирис", "Iris", zh: "鸢尾紫", tw: "鳶尾紫"),
            "lake" => crate::t!("Озёрный", "Lake", zh: "湖水蓝", tw: "湖水藍"),
            "teal" => crate::t!("Бирюза", "Teal", zh: "松石绿", tw: "松石綠"),
            "sunset" => crate::t!("Закат", "Sunset", zh: "落日橙", tw: "落日橙"),
            "sakura" => crate::t!("Сакура", "Sakura", zh: "樱花粉", tw: "櫻花粉"),
            "celadon" => crate::t!("Селадон", "Celadon", zh: "青瓷", tw: "青瓷"),
            "amber" => crate::t!("Янтарь", "Amber", zh: "琥珀", tw: "琥珀"),
            "mist" => crate::t!("Туман", "Mist", zh: "薄雾灰", tw: "薄霧灰"),
            "midnight" => crate::t!("Полночь", "Midnight", zh: "深夜蓝", tw: "深夜藍"),
            "forest" => crate::t!("Ночной лес", "Forest", zh: "夜森林", tw: "夜森林"),
            "berry" => crate::t!("Ежевика", "Berry", zh: "暮色莓", tw: "暮色莓"),
            "graphite" => crate::t!("Графит", "Graphite", zh: "石墨黑", tw: "石墨黑"),
            _ => self.id,
        }
    }

    pub const fn style(self) -> Style {
        if self.dark { Style::Win11Dark } else { Style::Win11Light }
    }

    /// 8-slot `colors.txt` array (`[bg, line, hover, active, accent, text, dim, icon]`).
    pub const fn colors(self) -> [u32; 8] {
        [self.top, self.rail, self.hover, self.light, self.accent, self.ink, self.sec, u32::MAX]
    }

    /// Applies this preset immediately and notifies all WinRust windows.
    /// Switches AutoDark back to `Fixed` so an active schedule/system look never clashes
    /// with the explicitly chosen preset polarity.
    pub fn try_apply(self) -> io::Result<()> {
        remember_preset(self);
        let mut cfg = crate::autodark::config();
        if cfg.mode != crate::autodark::AutoDarkMode::Fixed {
            cfg.mode = crate::autodark::AutoDarkMode::Fixed;
            crate::autodark::save_config_quiet(&cfg)?;
        }
        save_colors(self.colors())?;
        try_set_style(self.style())
    }

    pub fn apply(self) {
        let _ = self.try_apply();
    }
}

pub fn preset_index(id: &str) -> Option<usize> {
    COLOR_PRESETS.iter().position(|p| p.id.eq_ignore_ascii_case(id))
}

pub fn preset_by_id(id: &str) -> Option<&'static ColorPreset> {
    preset_index(id).map(|i| &COLOR_PRESETS[i])
}

pub fn remember_preset(preset: ColorPreset) {
    if let Some(i) = preset_index(preset.id) {
        if preset.dark { LAST_DARK.store(i as u8, Relaxed); }
        else { LAST_LIGHT.store(i as u8, Relaxed); }
    }
}

/// Matches a style + custom colors table back to one of the 12 presets.
pub fn match_preset(st: Style, colors: Option<[u32; 8]>) -> Option<usize> {
    let c = colors?;
    COLOR_PRESETS.iter().position(|p| {
        p.dark == !st.light() && p.colors()[..7] == c[..7]
    })
}

/// Currently active MyMusic color preset, if the active style + custom colors match one.
pub fn active_preset() -> Option<&'static ColorPreset> {
    let idx = match_preset(style(), custom_colors())?;
    let p = &COLOR_PRESETS[idx];
    remember_preset(*p);
    Some(p)
}

/// Returns the opposite light/dark preset to switch to, remembering the last used preset of each polarity.
pub fn quick_toggle_preset() -> &'static ColorPreset {
    if let Some(cur) = active_preset() {
        remember_preset(*cur);
    }
    let idx = if style().light() {
        (LAST_DARK.load(Relaxed) as usize).clamp(8, COLOR_PRESETS.len() - 1)
    } else {
        (LAST_LIGHT.load(Relaxed) as usize).min(7)
    };
    &COLOR_PRESETS[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_presets_split_into_eight_light_and_four_dark() {
        assert_eq!(COLOR_PRESETS.len(), 12);
        assert_eq!(COLOR_PRESETS.iter().filter(|p| !p.dark).count(), 8);
        assert_eq!(COLOR_PRESETS.iter().filter(|p| p.dark).count(), 4);
        let mut ids = std::collections::HashSet::new();
        for (i, p) in COLOR_PRESETS.iter().enumerate() {
            assert!(ids.insert(p.id), "duplicate id {}", p.id);
            assert!(!p.title().is_empty());
            assert_eq!(match_preset(p.style(), Some(p.colors())), Some(i));
            assert_eq!(preset_by_id(p.id), Some(p));
        }
    }

    #[test]
    fn mismatch_returns_none_and_toggle_flips_polarity() {
        assert_eq!(match_preset(Style::Win11Dark, Some(COLOR_PRESETS[0].colors())), None);
        assert_eq!(match_preset(Style::Win11Light, None), None);
        remember_preset(COLOR_PRESETS[5]); // celadon
        remember_preset(COLOR_PRESETS[9]); // forest
        let next = quick_toggle_preset();
        assert_eq!(next.dark, style().light());
    }
}
