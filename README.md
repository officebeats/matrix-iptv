# 🟢 Matrix IPTV CLI

![Matrix IPTV CLI Hero](./assets/hero.png)

**// THE_PREMIUM_TERMINAL_IPTV_DECODER //**

Matrix IPTV CLI is a blazing fast, keyboard-driven interface for browsing Live TV, Movies, and Series. Inspired by the Matrix and built with Rust, it's designed to be the ultimate premium TUI (Terminal User Interface) for IPTV power users.

This project is being actively optimized by **Ernesto "Beats"** with a primary focus on **Live TV and Sports** performance, ensuring zero-latency navigation and professional-grade video clarity.

---

## 📸 Gallery

<p align="center">
  <img src="./assets/selector.png" width="48%" />
  <img src="./assets/categories.png" width="48%" />
  <br />
  <img src="./assets/news.png" width="48%" />
  <img src="./assets/nba.png" width="48%" />
  <br />
  <img src="./assets/vod.png" width="48%" />
  <img src="./assets/playback.png" width="48%" />
  <br />
  <img src="./assets/movie_details.png" width="98%" />
</p>

---

## 🚀 Instant Installation

**Prerequisite:** Matrix IPTV CLI requires **MPV Player** (for video). Node.js is *not* required — releases are standalone binaries published on GitHub.

**Pre-built binary targets:** Windows x86-64, Apple Silicon macOS (arm64), and Linux x86-64.
Intel Macs and ARM Linux are not covered by the pre-built binaries; the Mac/Linux installer exits before making changes on unsupported architectures.

#### **Don't have MPV Player?**

- **Windows:** `winget install mpv`
- **Mac:** `brew install mpv`
- **Linux:** `sudo apt install mpv`

### **One-Click Install (Recommended)**

#### **Windows**

```powershell
powershell -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/officebeats/matrix-iptv/main/install.ps1 | iex"
```

#### **Mac & Linux**

```bash
curl -sSL https://raw.githubusercontent.com/officebeats/matrix-iptv/main/install.sh -o install_matrix.sh && bash install_matrix.sh && rm install_matrix.sh
```

Or download the binary for your platform directly from
[GitHub Releases](https://github.com/officebeats/matrix-iptv/releases/latest).

### **npm (legacy, optional)**

Releases are GitHub-first and no longer depend on npm. The legacy npm
packages (`matrix-iptv`, `@officebeats/matrix-iptv-cli`) are published only
occasionally and may lag the latest GitHub release:

```bash
npx matrix-iptv
# or
npm install -g matrix-iptv
```

### **Updating**

Matrix IPTV checks for new GitHub releases after startup without blocking the app.
When an update is available, press `u` in the prompt to install it, `l` to be
reminded later, or `s` to skip that version.

You can also update directly from the terminal:

```bash
matrix-iptv update
```

The updater downloads the release asset for your platform, verifies size,
checksum, and `--version`, installs through a temporary file, and restores the
previous binary if the new one fails verification.

Older scoped npm installs are repaired automatically during a Windows
self-update. If Matrix IPTV detects the legacy
`@officebeats/matrix-iptv-cli` package layout, it updates that compatibility
wrapper after the new binary is installed and relaunches through the repaired
global `matrix-iptv` command.

### **Maintainer Release Command**

Releases are GitHub-only (Linux, macOS, and Windows binaries ship together;
npm is legacy and no longer published). Bump the versions, then review,
commit, and push the release commit to `main`:

```bash
npm run release:update -- 4.3.25
```

Run **Release Build** from `main` in GitHub Actions with `tag_name=v4.3.25`,
or dispatch it with the GitHub CLI:

```bash
gh workflow run release.yml --ref main -f tag_name=v4.3.25
```

Do not push a tag first. The workflow verifies the versions, builds Linux
natively and cross-compiles Windows on Ubuntu runners, and builds macOS on a
native macOS runner. It checks each binary before creating the tag and
publishing all three together. On a build or upload failure, use **Re-run
failed jobs** to keep the artifacts from successful builds.

---

## 🎬 How to Run

The app will **auto-launch** instantly after installation! 🚀

For future sessions, simply open any terminal and type:

```bash
matrix-iptv
```

---

## ✨ Features

- **🛡️ Multi-Select Playlist Modes**: Combine optimizations like **'Merica**, **Sports**, and **All-English** in real-time.
- **⚡ Instant Response**: Built in Rust for maximum performance. Navigate tens of thousands of channels with zero lag.
- **📡 Xtream API Native + M3U**: Optimized for **Xtream API** providers, with explicit **M3U playlist** support (full playlist URL, no username/password needed).
- **🔎 Global Search**: Press **`Ctrl`+`Space`** (displayed as `🔎🌐 Ctrl+Space`) to search across Live TV, Movies, and Series content instantly. Results are limited to 100 items total (channels, movies, and series combined).
- **📁 Unified Navigation**: "All" views for Channels, Movies, and Series allow for rapid browsing without digging into categories. Use **Tab** to switch between categories and streams, **Left/Right** arrows to navigate panes. Use **Tab** to switch between categories and streams, **Left/Right** arrows to navigate panes.
- **🎨 Color-Coded UX**: Rebuilt footer with screen-aware hints and color coding.
- **🚥 Mode Indicators**: Colorful header indicators (Red/White/Blue for 'Merica, Yellow for Sports, Blue for All-English).
- **📋 Paste Support**: Support for `Ctrl+V` in login fields for quick credentials setup.
- **🎬 Full Series Support**: Dedicated browsing for TV Shows with Season/Episode hierarchy and tracking.
- **🎞️ VOD Experience**: Browse movies with rich metadata and instant playback.
- **📟 Matrix Rain Screensaver**: A high-performance, authentic digital rain screensaver that activates when idle.
- **🔒 Secure**: Uses Private DNS-over-HTTPS (DoH) for secure provider connection.
- **⚡ Jump Navigation**: Press **`g`** to jump to bottom, **`G`** to jump to top, or **`0`-`9`** to jump directly to items 0-9 in any list.
- **⚡ Jump Navigation**: Press **`g`** to jump to bottom, **`G`** to jump to top, or **`0`-`9`** to jump directly to items 0-9 in any list.

## 🛡️ Playlist Modes

Matrix IPTV CLI features advanced preprocessing engines called **Playlist Modes**. These filters run _before_ content reaches your screen to optimize the experience.

#### **Multi-Selectable Modes**

You can now toggle multiple modes simultaneously!

- **'Merica Mode 🇺🇸**: Geo-filters for English content and renames "American Football" to "Football".
- **Sports Mode 🏟️**: Hoists sports categories and adds icons (🏀 NBA, 🏈 NFL, etc.).
- **All-English 🇬🇧**: strictly filters for English, UK, and CA content, hiding all international categories.

To change modes:

1. Press **`m`** (Universal Mode Toggle).
2. Use **`Space`** or **`Enter`** to toggle checkboxes for each mode.
3. Select **`APPLY & SAVE`** to rebuild your playlist matrix.

---

## 📽️ MPV Enhancements

We leverage advanced **MPV** flags to ensure professional-level video quality even on lower-end hardware:

- **Fullscreen Mode**: Launches directly into fullscreen (`--fs`) for a professional, TV-like experience.
- **On Screen Controller**: Enables `--osc=yes` for usability and control.
- **Advanced Anti-Aliasing**: Uses `spline36` scaling, providing superior edge smoothing.
- **Oversample Upscaling**: High-quality temporal upscaling that sharpens images.
- **Motion Smoothing**: High-performance `display-resample` interpolation for fluid sports playback.
- **Hardware Acceleration**: Automatic `hwdec=auto-safe` with modern Windows `d3d11-flip` presentation.

---

## ⚙️ Advanced Features

Matrix IPTV CLI provides several core utilities to manage complex setups safely:

- **VLC Fallback Integration**: While MPV provides the ultimate playback tier, you can configure the app to fall back to launching VLC Media Player instead, maximizing compatibility.
- **Dynamic Background Sync**: Automatically handles large playlist parsing without hanging the UI, providing fluid progress updates and ETAs while it indexes tens of thousands of channels.

---

## ⌨️ Common Controls

| Key                     | Action                                        |
| :---------------------- | :-------------------------------------------- |
| **`Enter`**             | **Play Channel / Select / Confirm**           |
| **`Esc` / `Backspace`** | **Go Back / Cancel**                          |
| **`Ctrl` + `Space`**    | **Global Search** (Search everything)         |
| **`f`** or **`/`**      | **Local Search** (Filter current view)        |
| **`v`**                 | **Toggle Favorite**                           |
| **`j` / `↓`**           | Move Down                                     |
| **`k` / `↑`**           | Move Up                                       |
| **`g`**                 | **Toggle Grid View / Group Menu**             |
| **`G`**                 | **Manage Groups / Jump to Bottom (VOD)**      |
| **`0`-`9`**             | **Jump to Item / Switch Account (Home)**      |
| **`m`**                 | **Settings: Playlist Mode**                   |
| **`x`**                 | **Settings**                                  |
| **`n`**                 | **New Playlist** (Home Screen)                |
| **`e`**                 | **Edit Playlist** (Home Screen)               |
| **`d`**                 | **Delete Playlist** (Home Screen)             |
| **`r`**                 | **Refresh Playlist** (Global)                 |
| **`q`**                 | **Quit**                                      |

---

## 🛠️ Prerequisites

The installation scripts will attempt to install these for you:

- **MPV Player**: [mpv.io](https://mpv.io)
- **Rust Compiler**: [rustup.rs](https://rustup.rs) (Only required for manual builds)

---

> **⚠️ Disclaimer:** Matrix IPTV CLI and its creator, are **not affiliated** with z2u, g2g, or any IPTV provider. We do not sell or distribute content. All transactions on these platforms are at your own risk. This guide is for informational purposes only (experimental "USA Mode" testing).

<details>
<summary><strong>🛒 Where to Buy Playlists (Click to Expand)</strong></summary>

<br>

The experimental "USA Mode" is optimized for **Strong 8K**, **TRex**, and **Mega OTT** playlists. These are typically sourced from third-party marketplaces:

- **Platforms**: **z2u.com** or **g2g.com**
- **Search Terms**: "Strong 8k IPTV", "Trex IPTV", "Mega OTT"
- **Duration**: Usually sold in **1-month**, **6-month**, or **1-year** increments.

### ✅ Buying Tips

1.  **Check Ratings**: Always choose a seller with a **high rating (98%+)** and a high sales count. These are 2-sided marketplaces, so reputation is everything.
2.  **Safe Payment**: Use strictly secure payment methods like **Google Pay** or **Apple Pay** directly through your device. Avoid direct bank transfers or obscure payment links.

</details>

---

## ⚡ Community & Support

Built and optimized with ❤️ by **Ernesto "Beats"** with the help of google antigravity and vibe coding during his PTO vacation time.

[![Twitter](https://img.shields.io/badge/Twitter-1DA1F2?style=for-the-badge&logo=twitter&logoColor=white)](https://x.com/officebeats)
[![Discord](https://img.shields.io/badge/Discord-5865F2?style=for-the-badge&logo=discord&logoColor=white)](https://discord.com/users/317887730703138826)

---

## 📜 License

MIT // [ProductMG.com](https://www.productmg.com)
