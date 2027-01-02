# AGENTS.md — TandemOS Engineering & UI Design Guardrails

## 1. Mandatory UI / UX Design Specification (`apps/shell`)

Before creating, modifying, or reviewing ANY user interface in `apps/shell` (`tandem-shell` or `tandem-installer`), you **MUST** read and strictly follow:

- **[docs/DESIGN-GUIDELINES.md](docs/DESIGN-GUIDELINES.md)** — *TandemOS V4 桌面与原生应用设计规范（精炼空间光学 × Apple HIG 准入标准）*

Key non-negotiables enforced by `docs/DESIGN-GUIDELINES.md`:
1. **Domain-Authentic Spatial Archetypes**: Never reuse a generic "left text-tab sidebar + right stack of white list cards" admin template across different apps. Choose the layout archetype (`app_shell_layout`, `single_canvas_shell`, `three_pane_shell`, `right_rail_shell`, `floating_hud_shell`) that genuinely matches the real-world workflow (macOS Finder, Activity Monitor, QuickTime, `Cmd+Shift+5` HUD, Preview, TextEdit, Disk Utility, Passwords, Reminders, Clock, System Settings).
2. **Zero "AI UI Slop"**:
   - No self-explanatory meta banners or tutorial subtitles inside the UI.
   - No decorative ALL-CAPS English eyebrows, internal layout jargon, or bilingual parenthetical labels (`容量 (Capacity)` -> `容量`).
   - No window titlebar sub-slogans (use `"主目录"`, `"系统监视器"`, `"时钟"`, never `"App · TandemOS — Slogan"`).
   - No keyboard-shortcut cheatsheet footers or raw `~/.local/share/...json` paths printed on screen.
   - No "pill soup" (multi-badge clutter) or fake 2-letter square avatars / `[DIR]` `[FILE]` text tags; use quiet ` · `-separated `text_muted` metadata and graphical icons.
   - Search placeholders say simply `"搜索"`.
   - Never use color emojis (`📂`, `🔑`, `⏮`, `⏭`) that render as missing tofu boxes (`▯`) under Noto Sans CJK.
   - Inside `.flex_1().min_h_0().overflow_y_scroll()`, mark fixed summary cards / inner wrappers `.flex_shrink_0()` so Taffy never clips content vertically.
3. **Mandatory Visual Screenshot Verification**: Never ship UI changes based solely on `cargo check`. Always render the modified window in Wayland (e.g. isolated headless `sway` + `grim`) and visually inspect the captured PNG for clipping, alignment, contrast, and HIG compliance.

## 2. Architecture & Verification Gates

- Keep domain logic, parsers, persistence, and OS integration in `apps/shell/crates/tandem-core` (`#![forbid(unsafe_code)]`, zero GPUI dependency, unit-tested).
- Keep `services/aci/` synchronized with `scripts/aci-compat.json` (zero UI dependencies).
- Run before committing:
  ```bash
  (cd apps/shell && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings)
  ./scripts/check.sh
  ```
