//! On-demand native OCR model downloader.
//!
//! Desktop packages stage the verified ONNX models beside the binary, so normal installations
//! run offline with zero network calls. If the model files are ever absent (for instance, a local
//! `cargo install` or stripped build), the Recognize Text dialog offers a one-click download into
//! [`folio_ocr::Models::user_data_dir`], verifying both SHA-256 digests through
//! [`folio_ocr::Ocr::from_bytes`] before writing to disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use folio_ocr::{DETECTION_MODEL, Ocr, RECOGNITION_MODEL};

const DETECTION_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx";
const RECOGNITION_URL: &str = "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx";
const LICENCE_URL: &str = "https://creativecommons.org/licenses/by-sa/4.0/legalcode.txt";
const MAX_MODEL_BYTES: u64 = 50 * 1024 * 1024;
const MAX_LICENCE_BYTES: u64 = 256 * 1024;

/// Progress of an interactive desktop model download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Downloading,
    Ready,
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

/// Snapshot of the current download state.
pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_state(next: State) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = next;
}

/// Start downloading and installing the OCR models on a background thread.
pub fn start(ctx: egui::Context) {
    {
        let mut slot = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*slot, State::Downloading | State::Ready) {
            return;
        }
        *slot = State::Downloading;
    }
    ctx.request_repaint();

    let worker_ctx = ctx.clone();
    let spawn = std::thread::Builder::new().name("folio-ocr-download".into()).spawn(move || {
        let next = match download_and_install() {
            Ok(()) => State::Ready,
            Err(err) => State::Failed(err),
        };
        set_state(next);
        worker_ctx.request_repaint();
    });

    if let Err(err) = spawn {
        set_state(State::Failed(format!("couldn't start download thread: {err}")));
        ctx.request_repaint();
    }
}

fn build_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(Duration::from_secs(180)))
        .http_status_as_error(false)
        .user_agent("Folio")
        .build()
        .new_agent()
}

fn fetch_bytes(agent: &ureq::Agent, url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(format!("HTTP {status} while fetching {url}"));
    }
    response.body_mut().with_config().limit(max_bytes).read_to_vec().map_err(|e| e.to_string())
}

fn write_atomic(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let dest = dir.join(file_name);
    let tmp = dir.join(format!(".{file_name}.{}.part", std::process::id()));
    if let Err(err) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("writing {}: {err}", tmp.display()));
    }
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("saving {}: {err}", dest.display()));
    }
    Ok(dest)
}

fn save_models(dir: &Path, det: &[u8], rec: &[u8], licence: Option<&[u8]>) -> Result<(), String> {
    write_atomic(dir, DETECTION_MODEL, det)?;
    write_atomic(dir, RECOGNITION_MODEL, rec)?;
    if let Some(lic) = licence {
        let _ = write_atomic(dir, &format!("{DETECTION_MODEL}.LICENCE.txt"), lic);
        let _ = write_atomic(dir, &format!("{RECOGNITION_MODEL}.LICENCE.txt"), lic);
    }
    Ok(())
}

fn download_and_install() -> Result<(), String> {
    let target_dir = folio_ocr::Models::user_data_dir().ok_or_else(|| "couldn't determine user data directory for models".to_string())?;
    let agent = build_agent();
    let det = fetch_bytes(&agent, DETECTION_URL, MAX_MODEL_BYTES)?;
    let rec = fetch_bytes(&agent, RECOGNITION_URL, MAX_MODEL_BYTES)?;
    // Verify both pinned SHA-256 digests and load before touching disk.
    let ocr = Ocr::from_bytes(det.clone(), rec.clone()).map_err(|e| e.to_string())?;
    let licence = fetch_bytes(&agent, LICENCE_URL, MAX_LICENCE_BYTES).ok();
    save_models(&target_dir, &det, &rec, licence.as_deref())?;
    folio_engine::ocr::install(ocr);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{DETECTION_MODEL, RECOGNITION_MODEL, State, save_models, state, write_atomic};

    struct TempDirGuard(std::path::PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs_remove(&self.0);
        }
    }

    fn fs_remove(path: &std::path::Path) -> std::io::Result<()> {
        std::fs::remove_dir_all(path)
    }

    #[test]
    fn initial_state_is_idle() {
        assert_eq!(state(), State::Idle);
    }

    #[test]
    fn save_models_writes_atomic_files_without_leaving_part_files() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("folio-ocr-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let guard = TempDirGuard(dir.clone());

        let written = write_atomic(&guard.0, "probe.bin", b"hello")?;
        assert_eq!(std::fs::read(&written).map_err(|e| e.to_string())?, b"hello");

        save_models(&guard.0, b"det-bytes", b"rec-bytes", Some(b"cc-by-sa-4.0"))?;
        assert_eq!(std::fs::read(guard.0.join(DETECTION_MODEL)).map_err(|e| e.to_string())?, b"det-bytes");
        assert_eq!(std::fs::read(guard.0.join(RECOGNITION_MODEL)).map_err(|e| e.to_string())?, b"rec-bytes");
        assert_eq!(std::fs::read(guard.0.join(format!("{DETECTION_MODEL}.LICENCE.txt"))).map_err(|e| e.to_string())?, b"cc-by-sa-4.0");
        for entry in std::fs::read_dir(&guard.0).map_err(|e| e.to_string())? {
            let name = entry.map_err(|e| e.to_string())?.file_name();
            assert!(!name.to_string_lossy().ends_with(".part"), "leftover staging file: {name:?}");
        }
        Ok(())
    }
}
