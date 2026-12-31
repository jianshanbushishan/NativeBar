//! `nativebar-ui` — Unified Native Direct2D/DirectWrite Design System & Headless Verification Kit.
//!
//! Built on zero-bloat Win32 + software Direct2D (`ID2D1DCRenderTarget`) + DirectWrite so NativeBar
//! Studio (`topbar`) and the Setup & Sandbox Trial Hub (`NativeBar-Admin`) share one token hierarchy,
//! layout engine, analytic spring bank, keyboard/screen-reader focus tree, and headless WCAG audit suite.

pub mod canvas;
pub mod compact;
pub mod focus;
pub mod headless;
pub mod layout;
pub mod motion;
pub mod studio_widgets;
pub mod tokens;
pub mod widgets;

pub use canvas::{D2dCanvas, TextAlign};
pub use focus::{FocusTree, UiNode, UiRole};
pub use headless::{OffscreenFrame, SceneAudit, audit_scene, render_offscreen};
pub use layout::{FlexCol, FlexRow, RectI, ScrollViewport, grid_cells, grid_total_height};
pub use motion::{SpringBank, SpringSpec, SpringTrack};
pub use tokens::{Metrics, Tokens, contrast_ratio, ensure_contrast, is_light_color, relative_luminance};
