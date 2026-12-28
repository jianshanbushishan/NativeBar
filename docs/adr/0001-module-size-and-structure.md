# ADR-0001: Module Size and Structure

Status: Superseded by [ADR-0002](0002-deep-modules-and-ui-architecture.md)
Date: 2026-12-23
Superseded: 2026-12-28

## Context

Several crates in WinRust had accumulated large monolithic files alongside dozens of flat sibling modules in `plugins/topbar/src/`. ADR-0001 introduced a strict 300-line ceiling per Rust source file to break up monoliths.

In practice, the mechanical 300-line limit caused shallow file-chopping (`use super::*;` across 80+ micro-files and 45+ leaked `pub(crate)` thread-local globals) and discouraged building a unified native UI component layer. It is now superseded by [ADR-0002](0002-deep-modules-and-ui-architecture.md), which governs deep-module cohesion, state encapsulation, and the shared `winrust-ui` design system crate.
