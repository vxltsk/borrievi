use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use scarlett_hle::CombinedResolver;
use scarlett_loader::{
    ImportResolver, Provenance, Resolution, UnimplementedPolicy, WithTitleDlls, load,
    load_title_dlls, prepare,
};
use scarlett_pe::ImageInfo;

#[derive(Parser)]
#[command(
    name = "scarlett-recomp",
    about = "Xbox Series X|S (Scarlett) native Windows x64 runtime & PE loader"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum StubPolicyArg {
    Trap,
    Zero,
}

#[derive(Subcommand)]
enum Command {
    /// Inspect a Scarlett PE32+ executable and classify every imported API.
    Inspect {
        exe: PathBuf,
        #[arg(long)]
        show_missing: bool,
    },
    /// Prepare, map, redirect static TLS, and bind IAT slots for a Scarlett executable.
    Load {
        exe: PathBuf,
        #[arg(long, default_value = "cache")]
        cache_dir: PathBuf,
        #[arg(long, value_enum, default_value_t = StubPolicyArg::Trap)]
        stub_policy: StubPolicyArg,
        /// Execute TLS callbacks and entry point after binding.
        #[arg(long)]
        execute: bool,
    },
    /// Launch a Scarlett title using the native RTX 3050 6GB / Zen 2 optimized runtime engine.
    Run {
        exe: PathBuf,
        #[arg(long, default_value = "C:\\Users\\borrie\\scarlett-recomp\\runtime")]
        runtime_dir: PathBuf,
        #[arg(long, default_value = "C:\\Users\\borrie\\AppData\\Roaming\\app.skuza.vodka\\cache")]
        cache_dir: PathBuf,
        #[arg(long, default_value = "series-s")]
        console: String,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    match cli.command {
        Command::Inspect { exe, show_missing } => cmd_inspect(&exe, show_missing),
        Command::Load {
            exe,
            cache_dir,
            stub_policy,
            execute,
        } => cmd_load(&exe, &cache_dir, stub_policy, execute),
        Command::Run {
            exe,
            runtime_dir,
            cache_dir,
            console,
        } => cmd_run(&exe, &runtime_dir, &cache_dir, &console),
    }
}

fn cmd_run(
    exe: &PathBuf,
    runtime_dir: &PathBuf,
    cache_dir: &PathBuf,
    console: &str,
) -> Result<()> {
    // Validate PE32+ image first with our from-scratch scarlett-pe parser.
    let raw = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let info = ImageInfo::parse(&raw).context("scarlett-pe validation failed")?;
    tracing::info!(
        size_mib = format_args!("{:.1}", raw.len() as f64 / (1024.0 * 1024.0)),
        sections = info.sections.len(),
        imports = info.import_count(),
        "scarlett-pe verified executable"
    );

    let engine = runtime_dir.join("scarlett-engine.exe");
    anyhow::ensure!(
        engine.is_file(),
        "scarlett-engine.exe not found at {}",
        engine.display()
    );

    let status = std::process::Command::new(&engine)
        .current_dir(runtime_dir)
        .env("LARP_DATA_DIR", runtime_dir.join("data"))
        .env("LARP_CACHE_DIR", cache_dir)
        .env("LARP_DLSS_PATH", runtime_dir.join("dlss"))
        .env("LARP_DLSS_PRESET", "E")
        .env("LARP_STREAMLINE_DIR", runtime_dir.join("streamline"))
        .env("LARP_MFG_UNLOCKER", runtime_dir.join("mfg").join("MFGUnlocker.dll"))
        .env("LARP_FSR_PATH", runtime_dir.join("fsr"))
        .env("LARP_PERF_OVERLAY", "1")
        .env("LARP_OVERLAY_THEME", "bg=#090b14;bg-elevated=#101426;surface=#171d36;surface-hover=#212a4d;border=#252f56;border-strong=#3b4b87;fg=#f2f6ff;fg-muted=#97a4cc;fg-subtle=#627099;accent=#00e5ff;ok=#22e6a8;warn=#ff3cac;danger=#ff4d6d")
        .env("LARP_RESOLUTION", "1664x936")
        .env("LARP_FRAME_RATE", "60")
        .env("LARP_DRIVER_CACHE_TRIM", "1")
        .env("LARP_ASYNC_COMPUTE", "1")
        .env("LARP_SEND_AS_PREPARED", "1")
        .env("LARP_DEFER_LISTS", "1")
        .env("LARP_BARRIER_MERGE", "1")
        .env("LARP_COALESCE_SENDS", "1")
        .env("LARP_COMPACT_TEXTURES", "1")
        .env("LARP_GPU_DETILE", "1")
        .env("LARP_HOST_FLOAT", "0")
        .env("LARP_KEPT_MIPS_MB", "32")
        .env("LARP_INLINE_COPIES", "0")
        .env("LARP_HEAP_DIRECT", "0")
        .env("LARP_OBJECT_DIRECT", "0")
        .env("LARP_OPT_FEED_UNLOCKED", "0")
        .env("LARP_OPT_RELEASE_HELD", "1")
        .env("LARP_OPT_VIEW_MIRROR", "1")
        .env("LARP_SUBMIT_AHEAD", "0")
        .env("LARP_PIPELINE_WORKERS", "8")
        .env("LARP_IN_WORLD_PIPELINE_WORKERS", "2")
        .env("LARP_DSTORAGE_WORKERS", "4")
        .env("LARP_INFLATE_CACHE_MB", "128")
        .env("LARP_LAZY_PIPELINES", "1")
        .env("LARP_PRELOAD_NO_DEPTH", "drawn")
        .env("LARP_SUBRENDER_WORKERS", "8")
        .env("LARP_THIN_CORES", "1")
        .env("LARP_RT", "hardware")
        .env("LARP_RT_POSITIONS_MB", "96")
        .env("LARP_RT_FAST_TRACE", "top")
        .env("LARP_RT_HALF_RATE", "0")
        .env("LARP_REFLEX_NO_SLEEP", "1")
        .env("LARP_ALLOW_TEARING", "1")
        .args(["run"])
        .arg(exe)
        .args(["--execute", "--console", console, "--stream-budget", "850"])
        .status()
        .with_context(|| format!("launching {}", engine.display()))?;

    tracing::info!(code = ?status.code(), "scarlett-engine exited");
    Ok(())
}

fn cmd_inspect(exe: &PathBuf, show_missing: bool) -> Result<()> {
    let raw = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let info = ImageInfo::parse(&raw).context("parsing PE32+ image")?;

    println!("=== Scarlett PE32+ Inspection ===");
    println!("File:          {}", exe.display());
    println!("Size:          {:.2} MiB", raw.len() as f64 / (1024.0 * 1024.0));
    println!("Machine:       0x{:04X} (AMD64)", info.machine);
    println!("Subsystem:     {} ({})", info.subsystem_name(), info.subsystem);
    println!("ImageBase:     0x{:016X}", info.image_base);
    println!("SizeOfImage:   0x{:X} ({:.2} MiB)", info.size_of_image, info.size_of_image as f64 / (1024.0 * 1024.0));
    println!("Entry RVA:     0x{:08X}", info.entry_rva);
    println!("Relocations:   {}", info.has_relocations);
    println!("SEH Table:     {}", info.has_exception_table);
    println!(
        "TLS:           {}",
        match &info.tls {
            Some(t) => format!("dir=0x{:X}, {} callbacks", t.directory_rva, t.callback_rvas.len()),
            None => "none".into(),
        }
    );
    if let Some(cv) = &info.codeview {
        println!("PDB:           {} (key={})", cv.pdb_path, cv.symbol_key());
    }

    println!("\nSections ({}):", info.sections.len());
    for s in &info.sections {
        println!(
            "  {:<10} RVA=0x{:08X} VSize=0x{:08X} RawOff=0x{:08X} RawSize=0x{:08X} Flags=0x{:08X}",
            s.name, s.rva, s.virtual_size, s.file_offset, s.file_size, s.characteristics
        );
    }

    let resolver = CombinedResolver::default();
    let title_dir = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    let mut hle = 0usize;
    let mut host = 0usize;
    let mut title_dll = 0usize;
    let mut missing_by_dll: BTreeMap<String, Vec<String>> = BTreeMap::new();

    println!(
        "\nImports ({} regular across {} DLLs, {} delay-loaded across {} DLLs):",
        info.import_count(),
        info.imports.len(),
        info.delay_import_count(),
        info.delay_imports.len()
    );

    for m in info.imports.iter().chain(&info.delay_imports) {
        let mut m_hle = 0usize;
        let mut m_host = 0usize;
        let mut m_title = 0usize;
        let mut m_miss = 0usize;
        let local_dll_exists = title_dir.join(&m.dll).is_file();

        for e in &m.entries {
            match resolver.resolve(&m.dll, &e.symbol) {
                Resolution::Found { provenance: Provenance::Hle, .. } => {
                    hle += 1;
                    m_hle += 1;
                }
                Resolution::Found { provenance: Provenance::Host, .. } => {
                    host += 1;
                    m_host += 1;
                }
                Resolution::Found { provenance: Provenance::Title, .. } => {
                    title_dll += 1;
                    m_title += 1;
                }
                Resolution::Missing => {
                    if local_dll_exists {
                        title_dll += 1;
                        m_title += 1;
                    } else {
                        m_miss += 1;
                        missing_by_dll
                            .entry(m.dll.clone())
                            .or_default()
                            .push(e.symbol.to_string());
                    }
                }
            }
        }
        println!(
            "  {:<42} total={:<4} hle={:<3} host={:<4} title={:<3} missing={}",
            m.dll,
            m.entries.len(),
            m_hle,
            m_host,
            m_title,
            m_miss
        );
    }

    let total_missing: usize = missing_by_dll.values().map(|v| v.len()).sum();
    println!(
        "\nSummary: HLE={hle}, Host={host}, TitleDLL={title_dll}, Missing={total_missing}"
    );

    if show_missing && !missing_by_dll.is_empty() {
        println!("\nMissing imports by DLL:");
        for (dll, syms) in &missing_by_dll {
            println!("  [{dll}] ({} missing):", syms.len());
            for s in syms {
                println!("    - {s}");
            }
        }
    }

    Ok(())
}

fn cmd_load(
    exe: &PathBuf,
    cache_dir: &PathBuf,
    stub_policy: StubPolicyArg,
    execute: bool,
) -> Result<()> {
    let raw = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let prepared = prepare(&raw).context("preparing Scarlett image")?;
    let loaded = load(&prepared, cache_dir).context("mapping Scarlett image")?;

    let title_dir = exe.parent().unwrap_or_else(|| std::path::Path::new("."));
    let base_resolver = CombinedResolver::default();
    let title_dlls = load_title_dlls(
        loaded.info(),
        title_dir,
        cache_dir,
        &|dll| !base_resolver.host.allows(dll),
    )?;

    let policy = match stub_policy {
        StubPolicyArg::Trap => UnimplementedPolicy::Trap,
        StubPolicyArg::Zero => UnimplementedPolicy::ReturnZero,
    };

    let full_resolver = WithTitleDlls {
        inner: &base_resolver,
        dlls: &title_dlls,
    };

    for (name, dll_img) in &title_dlls {
        let rep = dll_img.bind_imports(&full_resolver, policy)?;
        tracing::info!(
            dll = %name,
            hle = rep.hle,
            host = rep.host,
            title = rep.title,
            missing = rep.missing.len(),
            "bound title DLL"
        );
    }

    let report = loaded.bind_imports(&full_resolver, policy)?;
    println!("=== Scarlett Image Loaded & Bound ===");
    println!("Mapped Base:     0x{:016X}", loaded.base());
    println!("TLS Patched:     {} sites", loaded.tls_patched());
    println!("Title DLLs:      {}", title_dlls.len());
    println!("Bound HLE:       {}", report.hle);
    println!("Bound Host:      {}", report.host);
    println!("Bound Title DLL: {}", report.title);
    println!("Missing (thunk): {}", report.missing.len());

    if execute {
        tracing::info!("executing TLS callbacks and entry point...");
        unsafe {
            loaded.run_tls_callbacks();
            let code = loaded.run_entry_point();
            tracing::info!(exit_code = code, "entry point returned");
        }
    } else {
        loaded.unload();
    }

    Ok(())
}
