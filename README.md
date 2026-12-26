# BorrieVI

A custom Windows x64 runtime & **Vice Neon** launcher for Xbox Series X|S (Scarlett) — featuring automatic hardware-adaptive tuning, 1-click VRAM cleanup, Save Import, fast parallel pipeline compilation, and built-in GitHub auto-updates.

---

## Features

- **BorrieVI Vice Neon Launcher & In-Game UI** — Custom Tauri launcher with matching in-game performance overlay (`F9`) and settings menu (`F10`).
- **Automatic Hardware Tuning (First-Run)** — Automatically detects your GPU vendor (NVIDIA DLSS / AMD & Intel FSR), dedicated VRAM, and CPU core count on first launch to generate an optimal `settings.ini`. Existing `settings.ini` files are **never** overwritten.
- **1-Click VRAM Cleaner** — Closes heavy background VRAM consumers (`VXLT Clips`, `Wallpaper Engine`, `Discord Clips`, `Medal`, overlays) without touching Discord voice or Windows, and reports exactly how many MB of VRAM were freed.
- **Save Import** — Automatically detects existing story saves from **VODKA**, **AURA**, **LarpCity**, and `Downloads`, or lets you pick any custom folder. Existing BorrieVI saves are always backed up first.
- **Fast Pipeline Compilation** — 8 parallel pipeline workers + `LARP_PRELOAD_NO_DEPTH=drawn` for significantly faster startup compilation.
- **Automatic GitHub Updates** — Built-in updater checks [`vxltsk/borrievi` Releases](https://github.com/vxltsk/borrievi/releases), verifies `SHA256SUMS.txt`, atomically updates `BorrieVI.exe` + `runtime\` without touching your saves or settings, and relaunches automatically.

---

## Installation

1. Download **`BorrieVI-Setup.exe`** from the [latest release](https://github.com/vxltsk/borrievi/releases/latest).
2. Run **`BorrieVI-Setup.exe`** (no admin privileges required; installs to `%LOCALAPPDATA%\BorrieVI` by default).
3. Launch **BorrieVI** from your Desktop or Start Menu.
4. Go to **Settings → Game & Paths** and select your game directory (containing `game_scarlett_master.exe`).
5. *(Recommended on 6 GB GPUs)* Click **VRAM Opschonen** in the bottom-left sidebar before hitting **Play**.

---

## Automatic Hardware Presets (First-Run)

| GPU VRAM | Console Profile | Resolution | Upscaler (NVIDIA / AMD) | Textures | Draw Scale / Density |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **≤ 6 GB** (e.g. RTX 3050 6 GB) | Series S | `1664×936` (16:9) | DLSS / FSR Performance + 2× FG | 1 level down | 30% / 35% |
| **8 GB** (e.g. RTX 3060 Ti / 4060) | Series S | `1920×1080` | DLSS / FSR Balanced + 2× FG | 1 level down | 55% / 55% |
| **10–12 GB** (e.g. RTX 3060 12 GB / 4070) | Series X | `1920×1080` | DLSS / FSR Quality + 2× FG | Default | 80% / 80% |
| **16 GB+** (e.g. RTX 4080 / 4090 / 5080) | Series X | `2560×1440` | DLSS / FSR Quality + 2× FG | Default | 100% / 100% |

> **Note:** If you already have a `settings.ini`, BorrieVI will leave it completely untouched.

---

## Importing Saves

1. Click **`Import Saves`** in the bottom action bar (or open **Setup → Saves Importeren**).
2. Existing saves from **VODKA**, **AURA**, or **LarpCity** appear automatically — click **`Import saves`**.
3. For custom locations, click **`Kies map`** and select your root folder, `data`, `7952987A`, or `saves` folder directly.

---

## Multiplayer (1-Line VPS Install)

Deploy a dedicated **BorrieVI Multiplayer Server** (UDP `7777` 30 Hz state sync + WebSocket/HTTP `7778` lobby, chat & `/status`) on any Ubuntu/Debian VPS with a single command:

```bash
curl -fsSL https://raw.githubusercontent.com/vxltsk/borrievi/main/multiplayer/install-vps.sh | sudo bash
```

Then open **BorrieVI → Multiplayer**, enter `<YOUR_VPS_IP>:7778` + your username, and click **Connect**.
*(3D remote ped/vehicle spawning in-world hooks into `multiplayer/offsets.toml` for build `b99f876b`.)*

---

## Building a New Release (Maintainers)

1. Bump the version number in:
   - `borrie-launcher/src-tauri/Cargo.toml` (`version = "1.0.1"`)
   - `borrie-launcher/src-tauri/tauri.conf.json` (`"version": "1.0.1"`)
   - `installer/BorrieVI.iss` (`#define MyAppVersion "1.0.1"`)
2. Run the release script:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\build-release.ps1
   ```
3. Upload all 3 files from `release\` to a new [GitHub Release](https://github.com/vxltsk/borrievi/releases/new) (e.g. tag `v1.0.1`):
   - `BorrieVI-Setup.exe` *(Windows installer for new users)*
   - `BorrieVI-win64.zip` *(payload for in-launcher auto-updates)*
   - `SHA256SUMS.txt` *(SHA-256 integrity verification)*

All existing BorrieVI installations will automatically detect the new release and update with 1 click.
