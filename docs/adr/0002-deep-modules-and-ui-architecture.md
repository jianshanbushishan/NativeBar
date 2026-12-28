# ADR-0002: Deep Modules, Unified Native UI System, and Single-Source Configuration

Status: Accepted (Supersedes [ADR-0001](0001-module-size-and-structure.md))
Date: 2026-12-28

## Context

After pruning WinRust down to its core native taskbar product (`plugin-launcher`, `topbar`, `reshell`, `winrust-common`), three structural issues remained:

1. **Shallow file-chopping under ADR-0001**: Enforcing a hard 300-line cap forced cohesive state machines to be split across dozens of `use super::*;` files with shared `thread_local!` globals, increasing cognitive load and side-effect coupling.
2. **Duplicated self-drawn UI stacks**: The installer (`src/ui/`), taskbar flyouts (`plugins/topbar/src/fly/`), and settings window (`plugins/topbar/src/settings/`) each maintained bespoke GDI/GDI+ coordinate and hit-test code, leading to UX fragmentation and external `notepad.exe` fallbacks for tray and shortcut configuration.
3. **Fragmented persistence**: Over 80 individual `topbar-*.txt` files, `style.txt`, `themes.txt`, `windows-looks.txt`, and 5-byte `.wrbar` backups coexisted without a unified schema.

## Decision

1. **5-Crate Layered Workspace**:
   - `winrust-common` (`common/`): Zero-HWND domain & OS service layer (`ProfileConfig` `.wrprofile` with SHA-256 integrity seal and legacy file migration, 3-mode `AutoDark` engine with sunrise/sunset schedule and echo-guarded Windows theme sync, IPC messages, shortcuts, audio, radios, DirectWrite engine).
   - `winrust-ui` (`crates/winrust-ui/`): Shared native design system crate providing 3-tier semantic tokens (4 styles + High Contrast WCAG AA/AAA overrides), declarative layout helpers, velocity-preserving analytic springs (0 timers at rest), Direct2D + DirectWrite rendering canvas, keyboard focus/accessibility tree, standardized widgets, and headless offscreen PNG + layout/contrast verification.
   - `topbar` (`plugins/topbar/`): Native Win32 taskbar shell, cohesive flyouts, jitter-free hardware telemetry & dynamic 3-state system tray host, and the 5-pillar **WinRust Studio** settings workbench (eliminating external `notepad.exe` configuration delegates).
   - `plugin-launcher` (`src/`): Single-product Setup & Lifecycle Hub with upfront workspace preset selection, dry-run transparent system touch audit, and 15-minute zero-registry sandbox trial (`try`).
   - `reshell` (`ReShell/`): Minimal crash-recovery watchdog with named-mutex heartbeat exposure.
2. **Cohesive Deep Modules over Mechanical Line Caps**:
   - Modules are sized by domain cohesion and state encapsulation (target **200–650 lines**, soft review warning at **800 lines**, hard ceiling at **1,200 lines** excluding inline `#[cfg(test)]` blocks and static lookup tables).
   - Never split a single state machine across files solely to hit an arbitrary line count, and encapsulate mutable UI state in structs rather than leaking new cross-module `thread_local!` globals.
3. **Headless Verification & Zero Idle Cost**:
   - All `winrust-ui` views must be verifiable headlessly in `cargo test` (offscreen bitmap + WCAG contrast + non-overlapping focus tree audit) without modifying live host taskbar state.
   - Animations must halt frame timers immediately upon spring convergence (`0` steady CPU/timer wakeups at rest).
