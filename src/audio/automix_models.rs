//! On-demand AutoMix AI model & ONNX Runtime manager.
//!
//! Keeps `ytm-rs`'s binary small and baseline RAM untouched (~130 MB) when AutoMix is off:
//! neither `onnxruntime.dll` nor the ~32 MB quantized ONNX weights are loaded or even
//! downloaded until the user turns AutoMix on (or clicks Download in Settings).

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use sha2::{Digest, Sha256};

const MODEL_BASE_URL: &str = "https://github.com/kushagrasinghx/BitChord/releases/download/v1.10.1/model_";

#[derive(Clone, Copy)]
struct ModelSpec {
    file: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const BEAT_MODEL: ModelSpec = ModelSpec {
    file: "beat_this_final0_q8.onnx",
    bytes: 23_138_816,
    sha256: "7801f9c1adfd5ff193f37ececa3320bf1fda1ddee2bf7de341cea4c25ffd0acd",
};

const VOCAL_MODEL: ModelSpec = ModelSpec {
    file: "vocals_umxhq_int8.onnx",
    bytes: 9_054_206,
    sha256: "a2be987b55a29bc149d3a6ae99b08175d81f85ee292a8ea21f96c3a473bc94cb",
};

const ORT_VERSION: &str = "1.20.1";

#[cfg(all(windows, target_arch = "x86_64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-win-x64-1.20.1.zip",
    "onnxruntime.dll",
    true,
));
#[cfg(all(windows, target_arch = "aarch64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-win-arm64-1.20.1.zip",
    "onnxruntime.dll",
    true,
));
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-osx-arm64-1.20.1.tgz",
    "libonnxruntime.dylib",
    false,
));
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-osx-x86_64-1.20.1.tgz",
    "libonnxruntime.dylib",
    false,
));
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-linux-x64-1.20.1.tgz",
    "libonnxruntime.so",
    false,
));
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = Some((
    "https://github.com/microsoft/onnxruntime/releases/download/v1.20.1/onnxruntime-linux-aarch64-1.20.1.tgz",
    "libonnxruntime.so",
    false,
));
#[cfg(not(any(
    all(windows, any(target_arch = "x86_64", target_arch = "aarch64")),
    all(any(target_os = "macos", target_os = "linux"), any(target_arch = "x86_64", target_arch = "aarch64")),
)))]
const ORT_ARCHIVE: Option<(&str, &str, bool)> = None;

/// CPU thread budget for background AutoMix neural analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AutomixPerf {
    Efficient,
    #[default]
    Balanced,
    Performance,
}

impl AutomixPerf {
    pub const ALL: [Self; 3] = [Self::Efficient, Self::Balanced, Self::Performance];

    pub fn key(self) -> &'static str {
        match self {
            Self::Efficient => "efficient",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s {
            "efficient" => Self::Efficient,
            "performance" => Self::Performance,
            _ => Self::Balanced,
        }
    }

    pub fn threads(self) -> usize {
        match self {
            Self::Efficient => 1,
            Self::Balanced => 2,
            Self::Performance => 4,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::Efficient => 0,
            Self::Balanced => 1,
            Self::Performance => 2,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Efficient => crate::tr!("settings-automix-perf-efficient"),
            Self::Balanced => crate::tr!("settings-automix-perf-balanced"),
            Self::Performance => crate::tr!("settings-automix-perf-performance"),
        }
    }
}

/// Download & availability status of the AutoMix AI models and ONNX Runtime library.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelStatus {
    Missing,
    Downloading(f32),
    Ready { bytes: u64 },
    Failed(String),
}

/// Verified on-disk paths for the AutoMix neural models and runtime library.
#[derive(Clone, Debug)]
pub struct ModelPaths {
    pub runtime_lib: PathBuf,
    pub beat_model: PathBuf,
    pub vocal_model: PathBuf,
}

static BASE_DIR: OnceLock<PathBuf> = OnceLock::new();
static STATUS: Mutex<ModelStatus> = Mutex::new(ModelStatus::Missing);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
static ORT_ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

/// Initialize the AutoMix model directory (zero network I/O, zero DLL loading).
pub fn init(data_dir: &Path) {
    let dir = data_dir.join("automix");
    // If the user deleted models in a prior session while onnxruntime.dll was locked in-process,
    // clean up the leftover runtime library now before anything can load it.
    let sentinel = dir.join(".cleanup_runtime");
    if sentinel.exists() {
        if let Some(lib) = runtime_lib_path(&dir) {
            let _ = fs::remove_file(lib);
        }
        let _ = fs::remove_file(&sentinel);
    }
    let _ = BASE_DIR.set(dir);
    refresh_status();
}

pub fn base_dir() -> Option<PathBuf> {
    BASE_DIR.get().cloned()
}

pub fn cache_dir() -> Option<PathBuf> {
    base_dir().map(|d| d.join("cache"))
}

fn runtime_lib_path(dir: &Path) -> Option<PathBuf> {
    ORT_ARCHIVE.map(|(_, lib, _)| dir.join(lib))
}

fn model_present(dir: &Path, spec: ModelSpec) -> bool {
    fs::metadata(dir.join(spec.file)).is_ok_and(|m| m.len() == spec.bytes)
}

fn runtime_present(dir: &Path) -> bool {
    runtime_lib_path(dir).is_some_and(|p| fs::metadata(p).is_ok_and(|m| m.len() > 100_000))
}

/// Returns verified on-disk paths when both ONNX models and the runtime library are installed.
pub fn paths() -> Option<ModelPaths> {
    let dir = base_dir()?;
    let runtime_lib = runtime_lib_path(&dir)?;
    if !runtime_present(&dir) || !model_present(&dir, BEAT_MODEL) || !model_present(&dir, VOCAL_MODEL) {
        return None;
    }
    Some(ModelPaths {
        runtime_lib,
        beat_model: dir.join(BEAT_MODEL.file),
        vocal_model: dir.join(VOCAL_MODEL.file),
    })
}

/// Recomputes disk availability without touching active downloads.
pub fn refresh_status() -> ModelStatus {
    if DOWNLOADING.load(Ordering::Acquire) {
        return status();
    }
    let next = match paths() {
        Some(p) => {
            let b0 = fs::metadata(&p.beat_model).map_or(0, |m| m.len());
            let b1 = fs::metadata(&p.vocal_model).map_or(0, |m| m.len());
            let b2 = fs::metadata(&p.runtime_lib).map_or(0, |m| m.len());
            ModelStatus::Ready { bytes: b0 + b1 + b2 }
        }
        None => ModelStatus::Missing,
    };
    if let Ok(mut guard) = STATUS.lock() {
        *guard = next.clone();
    }
    next
}

pub fn status() -> ModelStatus {
    STATUS.lock().map(|g| g.clone()).unwrap_or(ModelStatus::Missing)
}

fn set_status(st: ModelStatus) {
    if let Ok(mut g) = STATUS.lock() {
        *g = st;
    }
}

/// Lazily loads `onnxruntime.dll` and builds the shared ORT environment the first time
/// neural analysis actually runs (never called when AutoMix is disabled).
pub fn ort_environment(runtime_lib: &Path) -> anyhow::Result<ort::environment::Environment> {
    let res = ORT_ENV.get_or_init(|| {
        log::info!("automix: loading ONNX Runtime dynamically from {}", runtime_lib.display());
        let builder = ort::init_from(runtime_lib).map_err(|e| format!("load ONNX Runtime: {e}"))?;
        builder
            .with_name("ytm-rs-automix")
            .with_execution_providers([ort::ep::CPU::default().with_arena_allocator(false).build()])
            .build()
            .map_err(|e| format!("init ONNX Runtime: {e}"))
    });
    match res {
        Ok(env) => Ok(env.clone()),
        Err(msg) => Err(anyhow::anyhow!("{msg}")),
    }
}

/// Starts downloading any missing AutoMix AI model weights and ONNX Runtime library
/// in a background thread. No-op if already installed or currently downloading.
pub fn start_download() {
    let Some(dir) = base_dir() else { return };
    if paths().is_some() {
        refresh_status();
        return;
    }
    if DOWNLOADING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    set_status(ModelStatus::Downloading(0.0));

    std::thread::Builder::new()
        .name("automix-model-dl".into())
        .spawn(move || {
            let outcome = run_download(&dir);
            DOWNLOADING.store(false, Ordering::Release);
            match outcome {
                Ok(()) => {
                    refresh_status();
                    log::info!("automix: neural models and ONNX Runtime v{ORT_VERSION} ready");
                }
                Err(e) => {
                    log::warn!("automix: model download failed: {e}");
                    set_status(ModelStatus::Failed(e.to_string()));
                }
            }
        })
        .ok();
}

/// Deletes the downloaded models and cached analysis files from disk to reclaim space.
/// Returns `false` if a download is currently active.
pub fn delete() -> bool {
    if DOWNLOADING.load(Ordering::Acquire) {
        return false;
    }
    let Some(dir) = base_dir() else { return false };
    for name in [BEAT_MODEL.file, VOCAL_MODEL.file] {
        let _ = fs::remove_file(dir.join(name));
        let _ = fs::remove_file(dir.join(format!("{name}.part")));
    }
    if let Some(lib) = runtime_lib_path(&dir) {
        if lib.exists() && fs::remove_file(&lib).is_err() {
            // On Windows, a loaded DLL stays locked until process exit; schedule cleanup on next launch.
            let _ = fs::write(dir.join(".cleanup_runtime"), []);
        }
        let _ = fs::remove_file(dir.join("ort.archive.part"));
    }
    let _ = fs::remove_dir_all(dir.join("cache"));
    refresh_status();
    log::info!("automix: deleted downloaded models and analysis cache");
    true
}

fn run_download(dir: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(dir)?;
    let _ = fs::remove_file(dir.join(".cleanup_runtime"));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let http = reqwest::Client::builder()
        .user_agent("ytm-rs-automix")
        .connect_timeout(std::time::Duration::from_secs(20))
        .build()?;

    let need_beat = !model_present(dir, BEAT_MODEL);
    let need_vocal = !model_present(dir, VOCAL_MODEL);
    let need_rt = !runtime_present(dir);

    let est_rt_bytes: u64 = 22_000_000;
    let total_est = (if need_beat { BEAT_MODEL.bytes } else { 0 })
        + (if need_vocal { VOCAL_MODEL.bytes } else { 0 })
        + (if need_rt { est_rt_bytes } else { 0 });
    let total_est = total_est.max(1) as f32;
    let mut base_done: u64 = 0;

    if need_beat {
        rt.block_on(download_verified_model(&http, dir, BEAT_MODEL, |read| {
            set_status(ModelStatus::Downloading(((base_done + read) as f32 / total_est).clamp(0.0, 0.99)));
        }))?;
        base_done += BEAT_MODEL.bytes;
    }
    if need_vocal {
        rt.block_on(download_verified_model(&http, dir, VOCAL_MODEL, |read| {
            set_status(ModelStatus::Downloading(((base_done + read) as f32 / total_est).clamp(0.0, 0.99)));
        }))?;
        base_done += VOCAL_MODEL.bytes;
    }
    if need_rt {
        let (url, lib_name, is_zip) = ORT_ARCHIVE.ok_or_else(|| anyhow::anyhow!("unsupported platform for ONNX Runtime"))?;
        rt.block_on(download_and_extract_runtime(&http, dir, url, lib_name, is_zip, |read, content_len| {
            let denom = if content_len > 0 {
                (base_done + content_len) as f32
            } else {
                total_est
            };
            set_status(ModelStatus::Downloading(((base_done + read) as f32 / denom.max(1.0)).clamp(0.0, 0.99)));
        }))?;
    }
    Ok(())
}

async fn download_verified_model<F: Fn(u64)>(
    http: &reqwest::Client,
    dir: &Path,
    spec: ModelSpec,
    on_progress: F,
) -> anyhow::Result<()> {
    let url = format!("{MODEL_BASE_URL}{}", spec.file);
    let target = dir.join(spec.file);
    let part = dir.join(format!("{}.part", spec.file));
    log::info!("automix: downloading {url}");

    let mut resp = http.get(&url).send().await?.error_for_status()?;
    let mut out = File::create(&part)?;
    let mut hasher = Sha256::new();
    let mut read: u64 = 0;
    let mut last_report: u64 = 0;

    while let Some(chunk) = resp.chunk().await? {
        out.write_all(&chunk)?;
        hasher.update(&chunk);
        read += chunk.len() as u64;
        if read > spec.bytes {
            drop(out);
            let _ = fs::remove_file(&part);
            return Err(anyhow::anyhow!("{} exceeded expected size", spec.file));
        }
        if read - last_report >= 128 * 1024 {
            last_report = read;
            on_progress(read);
        }
    }
    out.flush()?;
    drop(out);

    let digest = format!("{:x}", hasher.finalize());
    if read != spec.bytes || digest != spec.sha256 {
        let _ = fs::remove_file(&part);
        return Err(anyhow::anyhow!(
            "{} failed SHA-256 verification (got {read} bytes, {digest})",
            spec.file
        ));
    }
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&part, &target)?;
    on_progress(spec.bytes);
    Ok(())
}

async fn download_and_extract_runtime<F: Fn(u64, u64)>(
    http: &reqwest::Client,
    dir: &Path,
    url: &str,
    lib_name: &str,
    is_zip: bool,
    on_progress: F,
) -> anyhow::Result<()> {
    let archive_part = dir.join("ort.archive.part");
    log::info!("automix: downloading ONNX Runtime from {url}");

    let mut resp = http.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut out = File::create(&archive_part)?;
    let mut read: u64 = 0;
    let mut last_report: u64 = 0;

    while let Some(chunk) = resp.chunk().await? {
        out.write_all(&chunk)?;
        read += chunk.len() as u64;
        if read - last_report >= 256 * 1024 {
            last_report = read;
            on_progress(read, total);
        }
    }
    out.flush()?;
    drop(out);

    let target = dir.join(lib_name);
    let lib_part = dir.join(format!("{lib_name}.part"));
    let extracted = if is_zip {
        extract_from_zip(&archive_part, lib_name, &lib_part)
    } else {
        extract_from_tgz(&archive_part, lib_name, &lib_part)
    };
    let _ = fs::remove_file(&archive_part);
    extracted?;

    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&lib_part, &target)?;
    on_progress(read, total);
    Ok(())
}

fn extract_from_zip(archive: &Path, lib_name: &str, out_path: &Path) -> anyhow::Result<()> {
    let file = File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name()?.replace('\\', "/");
        if name.ends_with(&format!("/lib/{lib_name}")) || name.ends_with(&format!("/{lib_name}")) {
            let mut out = File::create(out_path)?;
            std::io::copy(&mut entry, &mut out)?;
            out.flush()?;
            return Ok(());
        }
    }
    Err(anyhow::anyhow!("{lib_name} not found in ONNX Runtime zip archive"))
}

fn extract_from_tgz(archive: &Path, lib_name: &str, out_path: &Path) -> anyhow::Result<()> {
    let file = File::open(archive)?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(gz);
    for entry in tar.entries()? {
        let mut entry = entry?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path()?.to_string_lossy().replace('\\', "/");
        let base = path.rsplit('/').next().unwrap_or("");
        let matches = base == lib_name
            || base.starts_with(&format!("{lib_name}."))
            || (lib_name == "libonnxruntime.dylib" && base.starts_with("libonnxruntime.") && base.ends_with(".dylib"));
        if matches && entry.size() > 100_000 {
            let mut out = File::create(out_path)?;
            let mut buf = [0u8; 64 * 1024];
            loop {
                let n = entry.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
            }
            out.flush()?;
            return Ok(());
        }
    }
    Err(anyhow::anyhow!("{lib_name} not found in ONNX Runtime archive"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automix_perf_round_trips_keys_and_threads() {
        for p in AutomixPerf::ALL {
            assert_eq!(AutomixPerf::from_key(p.key()), p);
            assert!(p.threads() >= 1 && p.threads() <= 4);
        }
    }
}
