<div align="center">

<img src="./assets/banner.svg" alt="DinoDisk Banner" width="100%" />

<br />

[![Latest Release](https://img.shields.io/github/v/release/solstxce/DinoDisk?style=for-the-badge&color=10b981&label=Release)](https://github.com/solstxce/DinoDisk/releases/latest)
[![CI](https://img.shields.io/github/actions/workflow/status/solstxce/DinoDisk/ci.yml?style=for-the-badge&label=CI)](https://github.com/solstxce/DinoDisk/actions)
[![Platforms](https://img.shields.io/badge/Windows%20%7C%20macOS%20%7C%20Linux-1e293b?style=for-the-badge&logo=tauri&logoColor=24c8db)](https://github.com/solstxce/DinoDisk/releases)
[![Built with Rust](https://img.shields.io/badge/Rust%20%2B%20Tauri%20v2-0f172a?style=for-the-badge&logo=rust&logoColor=f97316)](https://tauri.app)
[![Charts](https://img.shields.io/badge/Apache%20ECharts-0f172a?style=for-the-badge&logo=apacheecharts&logoColor=34d399)](https://echarts.apache.org)

<p>
  <strong>A fast, lightweight, cross-platform drive health monitor &amp; disk space analyzer.</strong><br />
  Combining <em>Hard Disk Sentinel</em>-style SMART telemetry &amp; live system tray temperature widgets with <em>SquirrelDisk / DaisyDisk</em>-style parallel disk space analysis — in one native Rust + Tauri desktop app.
</p>

[Download Latest Release](https://github.com/solstxce/DinoDisk/releases/latest) · [Report a Bug](https://github.com/solstxce/DinoDisk/issues) · [Contributing Guide](./CONTRIBUTING.md)

</div>

---

## ✨ Features

### 🩺 Drive Health & Thermal Monitoring
- **Real-Time SMART & NVMe Telemetry** — Monitors temperature, SMART health status, power-on hours, power cycles, reallocated/pending sectors, NVMe wear %, spare capacity, and TB read/written via `smartctl` (bundled on Windows for zero-setup installation).
- **Apache ECharts Area-Under-Curve Graphs** — Interactive temperature history with `24H / 7D / 30D / All` ranges, Min/Avg/Max stat pills, thermal threshold guides (`45°C Warm`, `55°C Hot`), zoom slider, and live radial **Thermal & NVMe Gauges**.
- **Hard Disk Sentinel-Style System Tray Widgets** — Dynamic per-drive live temperature badge icons rendered directly in the system tray with thermal color coding, rich hover tooltips, click-to-focus drive selection, and minimize-to-tray background monitoring.
- **Hard Disk Sentinel History Import** — Import historical daily average & peak temperatures from existing `HDSentinel.sta` databases via the Settings drawer.
- **Hardware Self-Tests** — Run non-destructive `short`, `extended`, and `conveyance` SMART self-tests directly on your drives.

### 🧭 Disk Space Analyzer
- **Blazing-Fast Parallel Rust Scanner** — Multi-threaded work-stealing directory traversal (`rayon`) with live streaming progress (`files`, `folders`, `GB` scanned) and instant cancel.
- **Interactive Sunburst & Treemap Views** — Switch between radial **Sunburst** and proportional **Treemap** visualizations powered by ECharts; click any segment to drill down in sync with the breadcrumb bar and ranked folder list.
- **Smart Accuracy** — Skips symlinks/junctions to prevent double-counting and treats Windows cloud-only placeholder files (OneDrive / offline stubs) as `0 B`.
- **Largest Files Finder** — Instantly surfaces the top 60 largest files across any scanned drive or custom directory.
- **Safe Cleanup Collector** — Stage files and folders across directories, preview total reclaimable space, and clean safely via **Move to Trash / Recycle Bin** (or 2-step permanent delete) with instant live tree updates.

### 🎨 Modern, Customizable Desktop UX
- **42 Authentic TweakCN Themes** — Full Light & Dark mode library with authentic color tokens, on-demand Google Fonts (`Architects Daughter`, `Oxanium`, `Libre Baskerville`, `Montserrat`, `Outfit`, `Geist`, `JetBrains Mono`, etc.), custom border radii, and theme shadows.
- **Fullscreen & Dynamically Resizable Workspace** — Full-bleed responsive canvas (`F11`), draggable sidebar splitter, collapsible sidebar, 4 built-in layout presets (**Balanced**, **Widescreen**, **Thermal Focus**, **Compact**), plus live **mouse-drag tile resizing** (width, height, and corner grip) and drag-to-reorder.
- **Multi-Threaded In-App Updater** — Checks GitHub Releases automatically, downloads updates across **6 parallel byte-range streams** with chunk-level resume and verified temp caching, and applies Windows updates **in-place** without uninstalling.

---

## 📦 Download & Install

Grab the latest prebuilt package for your platform from the **[GitHub Releases](https://github.com/solstxce/DinoDisk/releases/latest)** page:

| Platform | Architectures | Available Formats |
| :--- | :--- | :--- |
| **Windows** | `x64`, `ARM64` | NSIS Installer (`.exe`), MSI (`.msi`), Portable `.zip` *(includes bundled `smartctl`)* |
| **macOS** | Apple Silicon (`arm64`), Intel (`x86_64`) | Disk Image (`.dmg`), Archive (`.app.tar.gz`) |
| **Linux** | `x86_64`, `ARM64` | `.AppImage`, `.deb`, `.rpm`, Portable `.tar.zst`, Arch Linux `.pkg.tar.zst` |

> **Note:** On macOS and Linux, install `smartmontools` (e.g. `brew install smartmontools` or `sudo apt install smartmontools` / `sudo pacman -S smartmontools`) for SMART telemetry. On Windows, `smartctl` is bundled automatically — click **Run as Admin** inside the app if a SATA HDD requires elevated permissions for SMART attributes.

---

## 🛠️ Development

### Prerequisites
- [Bun](https://bun.sh) (v1.2+)
- [Rust](https://rustup.rs) (stable toolchain)
- [Tauri v2 system prerequisites](https://v2.tauri.app/start/prerequisites/)

### Run Locally

```bash
# Install frontend dependencies
bun install

# Start in development mode (Vite HMR + Tauri)
bun run tauri dev

# Build production executable & native installers
bun run tauri build
```

---

## 🏗️ Tech Stack

| Layer | Technology |
| :--- | :--- |
| **Desktop Shell & Backend** | [Tauri v2](https://tauri.app), [Rust](https://www.rust-lang.org), `rayon`, `sysinfo`, `trash`, `reqwest` |
| **Frontend** | [React 19](https://react.dev), TypeScript, [Tailwind CSS v4](https://tailwindcss.com), Radix UI |
| **Visualizations** | [Apache ECharts 6](https://echarts.apache.org) (Area, Sparklines, Gauges, Sunburst, Treemap) |
| **Themes** | [TweakCN](https://tweakcn.com) preset library (42 presets, Light & Dark, Google Fonts) |

---

## 🤝 Contributing

Contributions, bug reports, and feature ideas are very welcome! Please read **[CONTRIBUTING.md](./CONTRIBUTING.md)** for setup instructions, architecture overview, and pull request guidelines.
