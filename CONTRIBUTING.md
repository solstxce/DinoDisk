# Contributing to DinoDisk

Thank you for your interest in contributing to **DinoDisk**! Whether you're fixing a bug, improving hardware compatibility, adding visualizations, or polishing the UI, we're glad you're here.

---

## 📋 Prerequisites

Make sure you have the following installed:

- **[Bun](https://bun.sh)** (v1.2 or newer)
- **[Rust](https://rustup.rs)** (latest stable toolchain)
- **Tauri v2 platform dependencies**:
  - **Windows**: Visual Studio C++ Build Tools & WebView2 (preinstalled on Windows 10/11)
  - **macOS**: Xcode Command Line Tools (`xcode-select --install`) + `brew install smartmontools`
  - **Linux (Debian/Ubuntu)**:
    ```bash
    sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf libssl-dev pkg-config smartmontools
    ```

---

## 🚀 Getting Started

1. **Fork & clone** the repository:
   ```bash
   git clone https://github.com/solstxce/DinoDisk.git
   cd DinoDisk
   ```

2. **Install dependencies**:
   ```bash
   bun install
   ```

3. **Run in development mode** (instant frontend HMR + native Rust backend):
   ```bash
   bun run tauri dev
   ```

---

## 🗂️ Project Structure

```text
dinodisk/
├── src/                        # React + TypeScript + Tailwind v4 frontend
│   ├── App.tsx                 # App shell, header, resizable sidebar, Health/Space switcher
│   ├── components/
│   │   ├── DiskCard.tsx        # Sidebar drive summary card with ECharts sparkline
│   │   ├── DiskDetail.tsx      # Modular 12-col resizable dashboard, SMART/NVMe/Self-tests
│   │   ├── SpaceAnalyzer.tsx   # Sunburst & Treemap disk space analyzer + Trash collector
│   │   ├── TempCharts.tsx      # ECharts area-under-curve charts & radial gauges
│   │   ├── EChart.tsx          # Tree-shaken, ResizeObserver-backed ECharts wrapper
│   │   ├── ThemeSwitcher.tsx   # Searchable 42-preset TweakCN theme & mode picker
│   │   └── SettingsDrawer.tsx  # App updates, auto-refresh, layouts, HDS import
│   └── lib/
│       ├── themes.ts           # TweakCN theme applier & on-demand Google Fonts loader
│       ├── layout.ts           # Layout presets, tile spans/heights & persistence
│       ├── history.ts          # Local temperature history & HDS merge logic
│       └── format.ts           # Capacity, time, NVMe data units & status helpers
└── src-tauri/                  # Rust backend (Tauri v2)
    ├── src/
    │   ├── lib.rs              # Tauri commands, smartctl orchestration, OS disk enrichment
    │   ├── scanner.rs          # Parallel rayon filesystem scanner, volumes & Trash cleanup
    │   ├── tray.rs             # Live 32x32 RGBA per-drive temperature system tray widgets
    │   ├── updater.rs          # 6-thread resumable HTTP downloader & in-place updater
    │   └── hds.rs              # Hard Disk Sentinel (.sta) history parser
    └── tauri.conf.json         # App metadata, window config & bundler settings
```

---

## ✅ Before Submitting a Pull Request

Please verify that both the frontend and Rust backend build cleanly with zero errors:

```bash
# TypeScript check + production Vite bundle
bun run build

# Rust compile check
cd src-tauri && cargo check
```

### Guidelines
- **Keep it fast & lightweight**: Avoid adding heavy runtime dependencies when native Rust or tree-shaken ECharts/Web APIs can do the job cleanly.
- **Cross-platform safety**: Gate OS-specific code (`#[cfg(windows)]`, `#[cfg(target_os = "macos")]`, `#[cfg(target_os = "linux")]`) so CI stays green across Windows, macOS, and Linux.
- **Theme compatibility**: Use Tailwind semantic tokens (`bg-card`, `text-foreground`, `border-border`, `text-muted-foreground`) rather than hardcoded light/dark colors so all 42 TweakCN themes look great.
- **Focused PRs**: Keep pull requests scoped to one feature or fix, with a clear description (and screenshots for UI changes!).

---

## 🐛 Reporting Issues

When opening a bug report, please include:
- Your OS & architecture (e.g., Windows 11 x64, macOS Apple Silicon, Ubuntu 24.04)
- DinoDisk version (shown in the Settings drawer)
- Drive model/interface (if reporting a SMART or detection issue)
- Steps to reproduce or relevant error messages
