# BorrieVI

Een geoptimaliseerde Windows x64 runtime & custom **Vice Neon** launcher voor Xbox Series X|S (Scarlett) — met automatische hardware-tuning, 1-klik VRAM-opschoning, Save Import en automatische GitHub-updates.

---

## Features

- **BorrieVI Vice Neon Launcher & In-Game UI** — Aangepaste Tauri-launcher met matching in-game performance overlay (`F9`) en menu (`F10`).
- **Automatische PC-tuning (First-Run)** — Detecteert automatisch je GPU-merk (NVIDIA DLSS / AMD & Intel FSR), dedicated VRAM en CPU-cores bij de eerste start en maakt direct de beste `settings.ini` aan. Bestaande `settings.ini` bestanden worden **nooit** overschreven.
- **1-Klik VRAM Opschonen** — Sluit met één druk op de knop zware achtergrond VRAM-vreters (`VXLT Clips`, `Wallpaper Engine`, `Discord Clips`, `Medal`, overlays) zonder Discord-voice of Windows te verstoren, en toont direct hoeveel MB VRAM is vrijgemaakt.
- **Saves Importeren** — Herkent automatisch bestaande story saves uit **VODKA**, **AURA**, **LarpCity** en `Downloads`, of via een eigen map (`Kies map`). Bestaande BorrieVI-saves worden altijd eerst geback-upt.
- **Snelle Pipeline-compilatie** — 8 parallelle pipeline-workers + `LARP_PRELOAD_NO_DEPTH=drawn` voor snellere opstarttijden.
- **Automatische GitHub Updates** — De launcher checkt automatisch [`vxltsk/borrievi` Releases](https://github.com/vxltsk/borrievi/releases), verifieert `SHA256SUMS.txt`, vervangt `BorrieVI.exe` + `runtime\` veilig zonder saves of settings aan te raken en herstart zichzelf.

---

## Installatie

1. Download **`BorrieVI-Setup.exe`** van de [Releases pagina](https://github.com/vxltsk/borrievi/releases/latest).
2. Start **`BorrieVI-Setup.exe`** (geen administrator-rechten nodig; installeert standaard in `%LOCALAPPDATA%\BorrieVI`).
3. Open **BorrieVI** via het bureaublad-icoon.
4. Selecteer bij **Settings → Game & Paths** je game-map (met `game_scarlett_master.exe`).
5. *(Aanrader voor 6 GB GPUs)* Klik linksonder op **VRAM Opschonen** voordat je op **Play** drukt.

---

## Automatische Hardware-Presets (bij eerste start)

| GPU VRAM | Console Profiel | Resolutie | Upscaler (NVIDIA / AMD) | Textures | Draw Scale / Density |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **≤ 6 GB** (bv. RTX 3050 6 GB) | Series S | `1664×936` (16:9) | DLSS / FSR Performance + 2× FG | 1 level down | 30% / 35% |
| **8 GB** (bv. RTX 3060 Ti / 4060) | Series S | `1920×1080` | DLSS / FSR Balanced + 2× FG | 1 level down | 55% / 55% |
| **10–12 GB** (bv. RTX 3060 12 GB / 4070) | Series X | `1920×1080` | DLSS / FSR Quality + 2× FG | Default | 80% / 80% |
| **16 GB+** (bv. RTX 4080 / 4090 / 5080) | Series X | `2560×1440` | DLSS / FSR Quality + 2× FG | Default | 100% / 100% |

> **Let op:** Als je al een eigen `settings.ini` hebt, laat BorrieVI die 100% met rust.

---

## Saves Importeren

1. Klik onderaan de launcher op **`Import Saves`** (of ga naar **Setup → Saves Importeren**).
2. Bestaande saves van **VODKA**, **AURA** of **LarpCity** verschijnen automatisch in de lijst — klik op **`Import saves`**.
3. Staat je save ergens anders? Klik op **`Kies map`** en selecteer de hoofdmap, `data`, `7952987A` of direct de `saves`-map.

---

## Nieuwe Release bouwen & uitbrengen (voor maintainers)

1. Verhoog het versienummer in:
   - `borrie-launcher/src-tauri/Cargo.toml` (`version = "1.0.1"`)
   - `borrie-launcher/src-tauri/tauri.conf.json` (`"version": "1.0.1"`)
   - `installer/BorrieVI.iss` (`#define MyAppVersion "1.0.1"`)
2. Draai het release-script:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\build-release.ps1
   ```
3. Upload alle 3 bestanden uit `release\` naar een nieuwe [GitHub Release](https://github.com/vxltsk/borrievi/releases/new) (bv. tag `v1.0.1`):
   - `BorrieVI-Setup.exe` *(voor nieuwe installaties)*
   - `BorrieVI-win64.zip` *(voor automatische in-launcher updates)*
   - `SHA256SUMS.txt` *(SHA-256 integriteitscheck)*

Iedereen met een oudere versie krijgt daarna automatisch een update-melding in **BorrieVI** en kan met 1 klik updaten.
