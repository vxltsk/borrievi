use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::settings::{self, DEFAULT, SETTINGS};

pub const GAME_EXE: &str = "game_scarlett_master.exe";
pub const THEME_TOKENS: &[&str] = &[
    "bg",
    "bg-elevated",
    "surface",
    "surface-hover",
    "border",
    "border-strong",
    "fg",
    "fg-muted",
    "fg-subtle",
    "accent",
    "accent-fg",
    "ok",
    "warn",
    "danger",
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Paths {
    pub game_dir: PathBuf,
    pub larp_exe: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub bindings: PathBuf,
    pub shader_replace: PathBuf,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LaunchOptions {
    pub console: String,
    pub resolution: String,
    pub skip_intro: bool,
    pub stream_budget: Option<u64>,
    pub card_budget: Option<u64>,
    pub kept_mips_mb: Option<u64>,
    pub ultimate_edition: bool,
    pub vice_city_pack: bool,
    pub dlss_preset: String,
    pub dlss_int8: String,
    pub rt: String,
    pub mip_bias: Option<f32>,
    pub subrender_workers: u8,
    pub lazy_pipelines: bool,
    pub perf_overlay: bool,
    pub hide_pipeline_banner: bool,
    pub auto_minimize: bool,
    pub game_language: String,
    pub ultrawide: bool,
    pub allow_tearing: bool,
    pub vsync: bool,
    pub async_compute: bool,
    pub weather_fix: bool,
    pub ds_triggers: bool,
    pub ds_trigger_strength: String,
    pub ds_lightbar: String,
    pub ds_haptics: bool,
    pub dstorage_cache_gb: Option<u64>,
    pub use_mfg_unlocker: bool,
    pub mfg_unlocker: PathBuf,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        Self {
            console: "series-s".into(),
            resolution: "1664x936".into(),
            skip_intro: true,
            stream_budget: Some(1000),
            card_budget: None,
            kept_mips_mb: Some(32),
            ultimate_edition: false,
            vice_city_pack: false,
            dlss_preset: "E".into(),
            dlss_int8: "off".into(),
            rt: "hardware".into(),
            mip_bias: None,
            subrender_workers: 8,
            lazy_pipelines: false,
            perf_overlay: true,
            hide_pipeline_banner: false,
            auto_minimize: true,
            game_language: "auto".into(),
            ultrawide: false,
            allow_tearing: true,
            vsync: false,
            async_compute: true,
            weather_fix: false,
            ds_triggers: true,
            ds_trigger_strength: "strong".into(),
            ds_lightbar: "dynamic".into(),
            ds_haptics: true,
            dstorage_cache_gb: None,
            use_mfg_unlocker: true,
            mfg_unlocker: PathBuf::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Theme {
    pub preset: String,
    pub colors: settings::Values,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            preset: "borrie".into(),
            colors: Default::default(),
        }
    }
}

/// Hardware auto-tuning:
/// Detects the PC's GPU vendor/series, dedicated VRAM, and CPU cores to pick the
/// best launch preset (including DLSS Preset K on 8 GB+ / RTX 50xx, MFGUnlocker OFF
/// on RTX 50xx & AMD, Lazy Pipelines OFF) and writes `settings.ini` when
/// `force_overwrite` is true or when `settings.ini` does not already exist.
pub fn auto_tune_for_pc(data_dir: &Path, force_overwrite: bool) -> (LaunchOptions, String) {
    let hw = crate::hardware::detect();
    let vram_gb = hw
        .vram_bytes
        .map_or(6.0, |b| b as f64 / (1024.0 * 1024.0 * 1024.0));
    let gpu_name = hw.gpu.as_deref().unwrap_or("Unknown GPU");
    let gpu_lower = gpu_name.to_ascii_lowercase();
    let is_nvidia = gpu_lower.is_empty() || gpu_lower.contains("nvidia");
    // RTX 50-series (Blackwell) has native DLSS 4 Multi-Frame Gen in the driver;
    // loading MFGUnlocker.dll on RTX 50xx causes visual glitches & corruption!
    let is_rtx_50 = gpu_lower.contains("rtx 50")
        || gpu_lower.contains("5090")
        || gpu_lower.contains("5080")
        || gpu_lower.contains("5070")
        || gpu_lower.contains("5060")
        || gpu_lower.contains("5050");
    let workers = (hw.logical_cores / 2).clamp(5, 8) as u8;

    let mut launch = LaunchOptions::default();
    launch.subrender_workers = workers;
    launch.lazy_pipelines = false;
    launch.use_mfg_unlocker = is_nvidia && !is_rtx_50;
    launch.dlss_preset = if vram_gb <= 6.5 {
        "E".into()
    } else {
        "K".into()
    };

    let (upscaler_mode, tex_detail, draw_scale, density, low_gpu_savers) = if vram_gb <= 6.5 {
        launch.console = "series-s".into();
        launch.resolution = "1664x936".into();
        launch.stream_budget = Some(950);
        launch.kept_mips_mb = Some(32);
        launch.subrender_workers = 8;
        ("performance", "1 level down", "30%", "25%", true)
    } else if vram_gb <= 9.5 {
        launch.console = "series-s".into();
        launch.resolution = "1920x1080".into();
        launch.stream_budget = Some(1800);
        launch.kept_mips_mb = Some(64);
        ("balanced", "1 level down", "50%", "50%", true)
    } else if vram_gb <= 13.5 {
        launch.console = "series-x".into();
        launch.resolution = "1920x1080".into();
        launch.stream_budget = None;
        launch.kept_mips_mb = Some(256);
        ("quality", "default", "80%", "75%", false)
    } else {
        launch.console = "series-x".into();
        launch.resolution = "2560x1440".into();
        launch.stream_budget = None;
        launch.kept_mips_mb = Some(512);
        ("quality", "default", "100%", "100%", false)
    };

    let ini_path = data_dir.join("7952987A").join("settings.ini");
    if force_overwrite || !ini_path.is_file() {
        if let Some(parent) = ini_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // On <= 6.5 GB GPUs (RTX 20/30 series without native Ada OFA), AMD FSR 3.1 2x FG
        // costs ~2.0 ms vs ~7.0 ms for emulated DLSS FG (+3-4 base FPS) while keeping DLSS SR!
        let (upscaler, fg_gen, reflex) = if is_nvidia && vram_gb <= 6.5 {
            ("dlss", "fsr", "off")
        } else if is_nvidia {
            ("dlss", "dlss", "boost")
        } else {
            ("fsr", "fsr", "off")
        };
        let mut content = format!(
            "[picture]\n\
upscaler = {upscaler}\n\
upscaler_mode = {upscaler_mode}\n\
upscaler_sharpening = 0.55\n\
upscaler_sharpener = cas\n\
frame_generation = 2x\n\
frame_generator = {fg_gen}\n\
reflex = {reflex}\n\
taa = 1\n\
motion_blur = off\n\
depth_of_field = off\n\
vignette = off\n\
aim_vignette = off\n\
heat_haze = off\n\
texture_detail = {tex_detail}\n\
draw_scale = {draw_scale}\n\
crowd_density = {density}\n\
traffic_density = {density}\n\
first_person = off\n\
display_mode = borderless\n\
frame_rate = 60\n\n\
[untested]\n\
max_tex_upgrades_per_frame = 40\n"
        );
        if low_gpu_savers {
            content.push_str(
                "vrs_enabled = on\n\
tree_quality = low\n\
tree_tessellation_enabled = off\n\
alpha_transmission = low\n\
grass_lod = 0.25\n\
tessellation = low\n\
pom_quality = low\n\
deepsurface_quality = low\n\
imposter_quality = low\n\
tex_lod_scale_slod2 = 2\n\
tex_lod_scale_slod3 = 4\n\
tex_lod_scale_slod4 = 8\n\
bvh_quality = low\n\
global_illumination_quality = low\n\
lighting_quality = low\n\
directional_shadow_quality = low\n\
local_shadow_quality = low\n\
subsurface_scatter_quality = low\n\
rt_directional_shadows = low\n\
rt_local_shadows = low\n\
rt_lod_light_shadows = off\n\
rt_dynamic_shadows = off\n\
small_cull_threshold = 4\n\
directional_screen_space_shadow_quality = 0\n\
world_height_shadow_quality = 0\n\
shadow_grass_shadows = low\n\
shadow_particle_shadows = off\n\
shadow_long_shadows = off\n\
shadow_soft_shadows = low\n\
shadow_alpha_shadow_quality = low\n\
shadow_alpha_tinted_shadows = off\n\
ssro_sample_count = 1\n\
volumetrics_quality = low\n\
volumetrics_lighting_quality = low\n\
volumetrics_raymarch_resolution_unclamped = off\n\
mirror_quality = low\n\
reflection_quality = low\n\
hair_gpu_memory_budget = low\n\
hair_simulation_quality = low\n\
fur_display_quality = low\n\
particle_quality = low\n\
decal_quality = low\n\
vehicle_hd_count = 2\n\
vehicle_lod_bias = 0.5\n\
lens_flares_screen_res_div_exponent = 2\n\
map_msaa = off\n\
water_quality = low\n\
water_lighting_quality = low\n\
water_reflection_ssr = off\n\
water_reflection_res_x = 256\n\
water_reflection_res_y = 128\n\
water_tessellation_quality = low\n\
water_simulation_quality = low\n\
water_surface_wave_sim_quality = low\n",
            );
        }
        let _ = fs::write(&ini_path, content);
    }

    let upscaler_label = if is_nvidia {
        format!("DLSS {upscaler_mode} (Preset {})", launch.dlss_preset)
    } else {
        format!("FSR {upscaler_mode}")
    };
    let summary = format!(
        "Geoptimaliseerd voor {gpu_name} ({:.0} GB VRAM): {}, {}, {}, MFGUnlocker {}, Lazy Pipelines UIT.",
        vram_gb,
        launch.console,
        launch.resolution,
        upscaler_label,
        if launch.use_mfg_unlocker { "AAN" } else { "UIT" }
    );
    (launch, summary)
}

fn auto_tune_launch_and_settings(data_dir: &Path) -> LaunchOptions {
    auto_tune_for_pc(data_dir, false).0
}

/// Use the Windows display language, which may differ from the regional format.
pub fn system_language() -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
        let mut name = [0u16; 85];
        // SAFETY: the default sort ID is zero. The binding supplies the buffer length.
        let n = unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0) };
        if n > 1 {
            return String::from_utf16(&name[..n as usize - 1]).ok();
        }
    }
    None
}

fn default_language() -> String {
    "auto".into()
}

pub const SUPPORTED_LANGUAGES: &[&str] = &[
    "auto", "ar", "en", "zh-CN", "zh-TW", "es", "pt-BR", "fr", "de", "ru", "it", "pl", "tr", "ko",
];

pub const SUPPORTED_GAME_LANGUAGES: &[&str] = &[
    "auto", "en-US", "fr-FR", "de-DE", "it-IT", "es-ES", "es-MX", "pt-BR", "pt-PT", "ru-RU",
    "pl-PL", "ko-KR", "zh-CN", "zh-TW",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Config {
    pub paths: Paths,
    pub launch: LaunchOptions,
    pub theme: Theme,
    #[serde(default = "default_language")]
    pub language: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            paths: Paths::default(),
            launch: LaunchOptions::default(),
            theme: Theme::default(),
            language: default_language(),
        }
    }
}

impl Config {
    pub fn initial(base: &Path) -> Self {
        let from_env = |key| {
            env::var_os(key)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let cwd = env::current_dir().ok();
        let launcher = env::current_exe().ok();
        let beside = launcher.as_deref().and_then(Path::parent);
        let game_dir = from_env("LARP_GAME_DIR")
            .or_else(|| {
                let default_borrie = PathBuf::from(r"C:\Users\borrie\Downloads\borrie");
                [cwd.as_deref(), beside, beside.and_then(Path::parent), Some(default_borrie.as_path())]
                    .into_iter()
                    .flatten()
                    .find(|dir| dir.join(GAME_EXE).is_file())
                    .map(Path::to_owned)
            })
            .unwrap_or_default();
        let larp_exe = [beside, cwd.as_deref(), Some(game_dir.as_path())]
            .into_iter()
            .flatten()
            .filter(|dir| !dir.as_os_str().is_empty())
            .flat_map(|dir| {
                [
                    dir.join("runtime").join("scarlett-engine.exe"),
                    dir.join("scarlett-engine.exe"),
                    dir.join("vodka.exe"),
                    dir.join("bin").join("vodka.exe"),
                    dir.join("larp.exe"),
                    dir.join("bin").join("larp.exe"),
                ]
            })
            .find(|file| file.is_file())
            .unwrap_or_default();
        let bindings = from_env("LARP_MNK_BINDINGS").unwrap_or_else(|| {
            let file = game_dir.join("bindings.ini");
            if file.is_absolute() && file.is_file() {
                file
            } else {
                PathBuf::new()
            }
        });
        let data_dir = from_env("LARP_DATA_DIR").unwrap_or_else(|| {
            let runtime_data = beside.map(|d| d.join("runtime").join("data"));
            if let Some(rd) = runtime_data.filter(|d| d.is_dir()) {
                return rd;
            }
            let packaged = game_dir.join("data");
            if packaged.is_absolute() && packaged.is_dir() {
                packaged
            } else {
                base.join("data")
            }
        });
        let cache_dir = from_env("LARP_CACHE_DIR").unwrap_or_else(|| {
            let local_cache = beside.map(|d| d.join("cache"));
            if let Some(lc) = local_cache.filter(|d| d.is_dir()) {
                return lc;
            }
            base.join("cache")
        });
        let launch = auto_tune_launch_and_settings(&data_dir);
        Self {
            paths: Paths {
                game_dir,
                larp_exe,
                data_dir,
                bindings,
                cache_dir,
                shader_replace: from_env("LARP_SHADER_REPLACE").unwrap_or_default(),
            },
            launch,
            ..Self::default()
        }
    }

    pub fn load(base: &Path) -> Result<Self> {
        let path = base.join("launcher-config.json");
        match fs::read(&path) {
            Ok(bytes) => {
                let mut config: Self = serde_json::from_slice(&bytes)
                    .with_context(|| format!("Reading {}", path.display()))?;
                let beside = env::current_exe()
                    .ok()
                    .and_then(|exe| exe.parent().map(Path::to_owned));
                let mut dirty = migrate_core_exe(&mut config.paths, beside.as_deref());
                let clamped = config.launch.subrender_workers.clamp(5, 8);
                if clamped != config.launch.subrender_workers {
                    config.launch.subrender_workers = clamped;
                    dirty = true;
                }
                if config.launch.rt != "hardware" {
                    config.launch.rt = "hardware".into();
                    dirty = true;
                }
                if !SUPPORTED_LANGUAGES.contains(&config.language.as_str()) {
                    config.language = default_language();
                    dirty = true;
                }
                if !SUPPORTED_GAME_LANGUAGES.contains(&config.launch.game_language.as_str()) {
                    config.launch.game_language = "auto".into();
                    dirty = true;
                }
                if dirty {
                    let _ = config.save(base);
                }
                Ok(config)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::initial(base)),
            Err(error) => Err(error).with_context(|| format!("Opening {}", path.display())),
        }
    }

    pub fn save(&self, base: &Path) -> Result<()> {
        self.validate()?;
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        settings::atomic_write(&base.join("launcher-config.json"), &bytes)
    }

    pub fn validate(&self) -> Result<()> {
        let options = &self.launch;
        ensure!(
            matches!(options.console.as_str(), "series-x" | "series-s"),
            "Choose a console"
        );
        ensure!(
            options.resolution == DEFAULT
                || SETTINGS.iter().any(|def| {
                    def.key == "resolution"
                        && def
                            .choices
                            .iter()
                            .any(|choice| choice.text == options.resolution)
                }),
            "Choose a supported resolution"
        );
        ensure!(
            matches!(
                options.dlss_preset.as_str(),
                "default" | "M" | "L" | "K" | "J" | "E" | "D" | "C" | "B" | "A"
            ),
            "Choose a supported DLSS preset"
        );
        ensure!(
            matches!(
                options.dlss_int8.as_str(),
                "off"
                    | "auto-precision"
                    | "auto-performance"
                    | "m-int8"
                    | "m-perf"
                    | "l-int8"
                    | "l-perf"
            ),
            "Choose a supported DLSS INT8 mode"
        );
        ensure!(
            matches!(options.rt.as_str(), "hardware" | "off"),
            "Choose a ray tracing mode"
        );
        ensure!(
            SUPPORTED_LANGUAGES.contains(&self.language.as_str()),
            "Choose a supported launcher language"
        );
        ensure!(
            SUPPORTED_GAME_LANGUAGES.contains(&options.game_language.as_str()),
            "Choose a supported game language"
        );
        ensure!(
            options.mip_bias.is_none_or(f32::is_finite),
            "Mip bias must be a finite number"
        );
        ensure!(
            (5..=8).contains(&options.subrender_workers),
            "Subrender workers must be between 5 and 8"
        );
        for (label, value) in [
            ("Stream budget", options.stream_budget),
            ("Card budget", options.card_budget),
        ] {
            ensure!(
                value.is_none_or(|amount| (1..=(u64::MAX >> 20)).contains(&amount)),
                "{label} must be a positive number of MB"
            );
        }
        ensure!(
            options
                .dstorage_cache_gb
                .is_none_or(|amount| amount <= (u64::MAX >> 30)),
            "DirectStorage cache cap is too large"
        );
        ensure!(
            matches!(
                self.theme.preset.as_str(),
                "borrie" | "ember" | "obsidian" | "paper" | "zinc" | "chalk"
            ),
            "Unknown theme"
        );
        for (key, value) in &self.theme.colors {
            let digits = value.strip_prefix('#').unwrap_or("");
            ensure!(
                THEME_TOKENS.contains(&key.as_str())
                    && digits.len() == 6
                    && digits.bytes().all(|digit| digit.is_ascii_hexdigit()),
                "Invalid theme color {key}"
            );
        }
        Ok(())
    }
}

pub fn absolute(path: &Path) -> Result<PathBuf> {
    ensure!(path.is_absolute(), "Choose an absolute path");
    // Keep the user-facing Windows path syntax for arguments and environment variables.
    Ok(path.to_owned())
}

fn is_in_source_tree(path: &Path) -> bool {
    path.ancestors().any(|dir| dir.join(".larp-root").is_file())
}

pub fn writable_dir(path: &Path) -> Result<PathBuf> {
    let path = absolute(path)?;
    let parent = path
        .ancestors()
        .find(|dir| dir.exists())
        .context("This drive does not exist")?;
    let resolved = parent.canonicalize()?;
    ensure!(resolved.is_dir(), "{} is a file", parent.display());
    ensure!(
        !is_in_source_tree(&resolved),
        "Choose a folder outside the LARP source tree"
    );
    Ok(path)
}

pub fn data_dir(path: &Path) -> Result<PathBuf> {
    let dir = writable_dir(path)?;
    writable_dir(&dir.join("7952987A"))?;
    Ok(dir)
}

pub fn is_launcher_exe(path: &Path) -> bool {
    let by_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            n.eq_ignore_ascii_case("vodka-launcher.exe")
                || n.eq_ignore_ascii_case("larp-launcher.exe")
        });
    if by_name {
        return true;
    }
    if let (Ok(given), Ok(current)) = (path.canonicalize(), std::env::current_exe().and_then(|p| p.canonicalize())) {
        return given == current;
    }
    false
}

pub fn validate_path(key: &str, path: &Path) -> Result<()> {
    match key {
        "gameDir" => {
            ensure!(
                absolute(path)?.join(GAME_EXE).is_file(),
                "Select the folder containing {GAME_EXE}"
            );
        }
        "larpExe" => {
            ensure!(
                absolute(path)?.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")),
                "Select the VODKA executable (vodka.exe)"
            );
            ensure!(
                !is_launcher_exe(path),
                "That is the launcher itself (vodka-launcher.exe). Select vodka.exe instead."
            );
        }
        "dataDir" => {
            data_dir(path)?;
        }
        "cacheDir" => {
            writable_dir(path)?;
        }
        "shaderReplace" => {
            ensure!(
                path.as_os_str().is_empty() || absolute(path)?.is_dir(),
                "Select a shader replacement folder"
            );
        }
        "bindings" | "mfgUnlocker" => {
            let ext = if key == "bindings" { "ini" } else { "dll" };
            ensure!(
                path.as_os_str().is_empty()
                    || (absolute(path)?.is_file()
                        && path
                            .extension()
                            .is_some_and(|given| given.eq_ignore_ascii_case(ext))),
                "Select an existing .{ext} file"
            );
        }
        _ => anyhow::bail!("Unknown path field"),
    }
    Ok(())
}

pub fn migrate_core_exe(paths: &mut Paths, beside: Option<&Path>) -> bool {
    let is_legacy_name = paths
        .larp_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("larp.exe"));
    if is_legacy_name
        && let Some(parent) = paths.larp_exe.parent()
    {
        let sibling = parent.join("vodka.exe");
        if sibling.is_file() {
            paths.larp_exe = sibling;
            return true;
        }
    }
    if (paths.larp_exe.as_os_str().is_empty() || !paths.larp_exe.is_file())
        && let Some(dir) = beside
    {
        let beside_vodka = dir.join("vodka.exe");
        if beside_vodka.is_file() {
            paths.larp_exe = beside_vodka;
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlss_int8_defaults_to_off_and_validates_modes() {
        let mut config: Config =
            serde_json::from_str(r#"{"launch": {"dlssPreset": "K"}}"#).unwrap();
        assert_eq!(config.launch.dlss_int8, "off");
        for mode in [
            "off",
            "auto-precision",
            "auto-performance",
            "m-int8",
            "m-perf",
            "l-int8",
            "l-perf",
        ] {
            config.launch.dlss_int8 = mode.into();
            config.validate().unwrap();
        }
        config.launch.dlss_int8 = "unsupported".into();
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "Choose a supported DLSS INT8 mode"
        );
    }

    #[test]
    fn launcher_language_follows_windows_unless_explicitly_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        for (json, expected) in [
            ("{}", "auto"),
            (r#"{"language":"en"}"#, "en"),
            (r#"{"language":"ar"}"#, "ar"),
            (r#"{"language":"unknown"}"#, "auto"),
        ] {
            fs::write(&path, json).unwrap();
            let config = Config::load(dir.path()).unwrap();
            assert_eq!(config.language, expected);
            assert_eq!(config.launch.game_language, "auto");
            config.validate().unwrap();
        }
    }

    #[test]
    fn migrates_legacy_rt_off_to_hardware() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("launcher-config.json"),
            r#"{"launch": {"rt": "off"}}"#,
        )
        .unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.launch.rt, "hardware");
    }

    #[test]
    fn migrates_legacy_larp_exe_to_vodka_exe() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("larp.exe");
        let vodka = dir.path().join("vodka.exe");
        fs::write(&legacy, b"old").unwrap();
        fs::write(&vodka, b"new").unwrap();
        let mut paths = Paths {
            larp_exe: legacy,
            ..Paths::default()
        };
        assert!(migrate_core_exe(&mut paths, None));
        assert_eq!(paths.larp_exe, vodka);
    }

    #[test]
    fn config_round_trips_paths_launch_and_palette() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = Config::initial(dir.path());
        config.launch.resolution = "2560x1440".into();
        config.launch.card_budget = Some(6144);
        config.theme.preset = "paper".into();
        config
            .theme
            .colors
            .insert("accent".into(), "#333333".into());
        config.save(dir.path()).unwrap();
        assert_eq!(Config::load(dir.path()).unwrap(), config);
        config
            .theme
            .colors
            .insert("accent".into(), "#xyzxyz".into());
        assert!(config.save(dir.path()).is_err());
        assert_eq!(
            Config::load(dir.path()).unwrap().theme.colors["accent"],
            "#333333"
        );
    }
}
