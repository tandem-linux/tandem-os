# TandemOS Native Rust Wayland Desktop (`apps/shell`)

Standalone, zero-Sway, zero-Qt next-generation desktop environment for TandemOS (all UI changes must conform to [../../docs/DESIGN-GUIDELINES.md](../../docs/DESIGN-GUIDELINES.md)):
- **L2 Compositor (`tandem-compositor`)**: soft-fork of `pop-os/cosmic-comp` (Smithay) with isolated `src/tandem/` extensions:
  - `src/tandem/ipc.rs`: niri-inspired declarative newline-delimited JSON IPC + `EventStream` over `TANDEM_COMP_SOCKET` (`Workspaces`, `Windows`, `FocusedWindow`, `FocusWindow`, `MinimizeWindow`, `UnminimizeWindow`, `ToggleMinimizeWindow`, `FocusWorkspace`, `CloseWindow`, `ToggleTiling`, `Quit`).
  - `src/tandem/glass.rs` + `src/tandem/shaders/tandem_glass.frag`: `tandem_glass_v1` double-buffered Wayland protocol + Smithay framebuffer-effect pipeline implementing WacOS analytical Snell (`n = 1.5`) bezel refraction, RGB `±10%` dispersion, `1.8×` vibrancy, 4×4 subpixel specular bevel, squircle native frost, and `3σ + d_max` extended FBO capture & damage expansion.
- **L5 Desktop Shell (`tandem-shell`)**: single-process multi-`zwlr-layer-shell-v1` GPUI desktop (`Background` V4 Daylight/Obsidian wallpapers & widgets, `TopBar` with `exclusive_zone = 34px`, floating `TandemDeck` with native third-party icons + pure `///` icon button, `RightDrawer` with continuous drag sliders / SNI tray / grouped notifications / clipboard history, `///` Global Launcher, lazy `ToastOverlay`, and 16 first-party built-in native GPUI apps adhering to `docs/DESIGN-GUIDELINES.md`: `Files`, `Settings`, `Software`, `Monitor`, `Capture`, `Disks`, `Archive`, `Keyring`, `Preview`, `Videos`, `Editor`, `Tasks`, `Clock`, `Assistant`, `Audit`, and `Models`).
- **Live Media System Installer (`tandem-installer` + `tandem-installd`)**: standalone unprivileged GPUI visual wizard (`crates/tandem-installer`) + privileged UDS backend (`crates/tandem-installd`) built for Dual-SquashFS Live media (`02-live.squashfs` overlay, keeping `01-base.squashfs` / `tandem-shell` completely free of installer code). Supports full-disk GPT partitioning (UEFI/BIOS), optional `argon2id` LUKS2 root encryption with dedicated 1 GiB `/boot` (`TandemBoot`), Dual-SquashFS extraction, chroot locale/timezone/account/initramfs/GRUB setup, and zero-risk `--mock` / `--allow-loop-only` safety modes.
- **L4 Core Services (`tandem-core`, `#![forbid(unsafe_code)]`)**:
  - `compositor.rs`: `TANDEM_COMP_SOCKET` JSON IPC + real-time `EventStream` (zero Sway dependency)
  - `notifications.rs`: native `org.freedesktop.Notifications` D-Bus daemon
  - `tray.rs`: native `org.kde.StatusNotifierWatcher` SNI system tray host
  - `files.rs`: Finder-grade directory browser, localized kind & modified-date metadata, 4-field sorting, breadcrumb path segments, folder creation, collision-safe rename, GIO Trash & 30-step Undo
  - `apps/*.rs`: pure Rust `#![forbid(unsafe_code)]` domain backends and parsers for the 14 built-in productivity, utility, security, media, and AI-native apps
  - `clipboard.rs`: Wayland clipboard history & persistence
  - `installer.rs`: Dual-SquashFS installer pipeline, disk safety locks, UEFI/BIOS + LUKS2 GPT layouts, XKB/locale/timezone catalogs, and UDS JSON-lines protocol
  - `catalog.rs`, `system_status.rs`, `brightness.rs`, `media.rs`, `settings.rs`, `theme.rs`

## Build & Verify

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd apps/shell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build --release -p tandem-shell
```

## Debian 13 Packaging & Parallel 174 Validation

Build a standalone Debian 13 `.deb` (zero Sway / zero legacy Qt dependencies) with `SHA256SUMS`:

```bash
bash apps/shell/packaging/build-tandem-next-deb.sh apps/shell/dist
```

To build a pure G5 replacement package that installs directly as the sole `tandem.desktop`:

```bash
bash apps/shell/packaging/build-tandem-next-deb.sh apps/shell/dist-pure --replace-default
```

To install non-destructively alongside the existing 174 SDDM session:

```bash
sudo bash apps/shell/packaging/install-174-parallel.sh apps/shell/dist/tandem-desktop-next_*.deb
```

## Visual System Installer (Zero-Risk Verification)

Build the standalone Live installer frontend and backend:

```bash
./build.sh --installer
```

1. **Pure UI Mock Preview** (unprivileged, zero disk/socket access):
   ```bash
   ./run.sh --installer --mock
   ```
2. **UDS Client-Daemon Mock Flow** (unprivileged end-to-end IPC stream):
   ```bash
   ./apps/shell/target/release/tandem-installd --mock --socket /tmp/tandem-installd.sock &
   TANDEM_INSTALLD_SOCKET=/tmp/tandem-installd.sock ./run.sh --installer
   ```
3. **Loop-Image Verification** (locks all host physical disks, allows only `/dev/loop*`):
   ```bash
   sudo ./apps/shell/target/release/tandem-installd --allow-loop-only --base-squashfs /path/to/01-base.squashfs
   ```
