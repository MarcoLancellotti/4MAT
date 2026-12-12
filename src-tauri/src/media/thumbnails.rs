use super::{Tools, command, render, run, text, web_url};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};
use tokio_util::sync::CancellationToken;

const MAX_FILES: usize = 512;
const MAX_BYTES: u64 = 48 * 1024 * 1024;
const FAILURE_TTL: Duration = Duration::from_secs(60);

pub(crate) struct Cache {
    dir: PathBuf,
    // Independent lanes keep an offline thumbnail request from blocking a local frame.
    remote: tokio::sync::Mutex<()>,
    local: tokio::sync::Mutex<()>,
    failures: Mutex<HashMap<PathBuf, Instant>>,
    pub(crate) stop: CancellationToken,
}

impl Cache {
    pub(crate) fn new(profile: &Path) -> Self {
        Self {
            dir: profile.join("vignettes"),
            remote: Default::default(),
            local: Default::default(),
            failures: Default::default(),
            stop: CancellationToken::new(),
        }
    }

    fn path(&self, namespace: &str, identity: &str) -> PathBuf {
        let hash = Sha256::digest(format!("{namespace}\0{identity}"));
        self.dir.join(format!("{hash:x}.jpg"))
    }

    fn failed(&self, path: &Path) -> bool {
        self.failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .is_some_and(|at| at.elapsed() < FAILURE_TTL)
    }

    fn remember_failure(&self, path: PathBuf) {
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        failures.retain(|_, t| t.elapsed() < FAILURE_TTL);
        if failures.len() >= 256 {
            failures.clear();
        }
        failures.insert(path, Instant::now());
    }

    async fn publish(&self, source: Option<PathBuf>, path: PathBuf) -> Option<PathBuf> {
        let Some(source) = source else {
            self.remember_failure(path);
            return None;
        };
        let size = tokio::fs::metadata(&source).await.ok()?.len();
        if size == 0 || size > 1 << 20 {
            self.remember_failure(path);
            return None;
        }
        tokio::fs::rename(source, &path).await.ok()?;
        let dir = self.dir.clone();
        let keep = path.clone();
        let _ = tokio::task::spawn_blocking(move || trim(&dir, &keep, MAX_FILES, MAX_BYTES)).await;
        Some(path)
    }

    pub(crate) async fn source(
        &self,
        tools: &Tools,
        url: &str,
        cancel: &CancellationToken,
    ) -> Option<PathBuf> {
        web_url(url).ok()?;
        let path = self.path("source", url);
        if tokio::fs::try_exists(&path).await.ok()? {
            return Some(path);
        }
        if self.failed(&path) {
            return None;
        }
        let fetch = async {
            let _slot = self.remote.lock().await;
            if tokio::fs::try_exists(&path).await.ok()? {
                return Some(path);
            }
            if self.failed(&path) {
                return None;
            }
            tokio::fs::create_dir_all(&self.dir).await.ok()?;
            let scratch = tempfile::tempdir_in(&self.dir).ok()?;
            let image = render::cover(tools, url, scratch.path(), cancel).await;
            self.publish(image, path).await
        };
        tokio::select! {
            biased;
            _ = self.stop.cancelled() => None,
            _ = cancel.cancelled() => None,
            result = tokio::time::timeout(Duration::from_secs(12), fetch) => result.ok().flatten(),
        }
    }

    pub(crate) async fn finished(&self, tools: &Tools, item: &Value) -> Option<PathBuf> {
        // A completed library entry never makes a network request on display.
        if let Some(url) = item["thumbnail"].as_str() {
            let image = self.path("source", url);
            if tokio::fs::try_exists(&image).await.ok()? {
                return Some(image);
            }
        }
        if text(item, "kind") != "video" {
            return None;
        }
        let path = self.path("file", item["id"].as_str()?);
        if tokio::fs::try_exists(&path).await.ok()? {
            return Some(path);
        }
        let file = Path::new(item["path"].as_str()?);
        let extension = file.extension()?.to_str()?.to_ascii_lowercase();
        if !file.is_absolute() || !matches!(extension.as_str(), "mp4" | "mkv" | "webm") {
            return None;
        }
        // A relocated file gets a fresh attempt, even after a recent missing-path error.
        let failure = self.path(
            "failed-frame",
            &format!("{}\0{}", text(item, "id"), file.display()),
        );
        if self.failed(&failure) || self.failed(&path) {
            return None;
        }
        let extract = async {
            let _slot = self.local.lock().await;
            if tokio::fs::try_exists(&path).await.ok()? {
                return Some(path);
            }
            if self.failed(&failure) || self.failed(&path) {
                return None;
            }
            let Ok(_file) = crate::files::library_media(file, item) else {
                self.remember_failure(failure.clone());
                return None;
            };
            tokio::fs::create_dir_all(&self.dir).await.ok()?;
            let scratch = tempfile::tempdir_in(&self.dir).ok()?;
            let duration = item["duration"]
                .as_f64()
                .filter(|n| n.is_finite() && *n > 0.0)
                .unwrap_or(0.0);
            let times = if duration <= 0.5 {
                [0.0, duration * 0.6]
            } else {
                [(duration * 0.18).min(35.0), duration * 0.65]
            };
            let mut selected = None;
            let mut brightest = -1.0;
            for (index, seconds) in times.into_iter().enumerate() {
                let target = scratch.path().join(format!("frame-{index}.jpg"));
                if let Some(luma) = frame(tools, file, seconds, &target, &self.stop).await {
                    if luma > brightest {
                        selected = Some(target);
                        brightest = luma;
                    }
                    if luma > 23.0 {
                        break;
                    }
                }
            }
            if selected.is_none() {
                self.remember_failure(failure.clone());
                return None;
            }
            self.publish(selected, path).await
        };
        tokio::select! {
            _ = self.stop.cancelled() => None,
            result = extract => result,
        }
    }
}

fn trim(dir: &Path, keep: &Path, max_files: usize, max_bytes: u64) -> std::io::Result<()> {
    let mut files = Vec::new();
    let mut bytes = 0u64;
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "jpg")
            || !path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            bytes = bytes.saturating_add(meta.len());
            files.push((
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
                meta.len(),
            ));
        }
    }
    let mut count = files.len();
    files.sort_unstable();
    for (_, path, size) in files {
        if count <= max_files && bytes <= max_bytes {
            break;
        }
        if path != keep && fs::remove_file(path).is_ok() {
            count -= 1;
            bytes = bytes.saturating_sub(size);
        }
    }
    Ok(())
}

async fn frame(
    tools: &Tools,
    file: &Path,
    seconds: f64,
    target: &Path,
    cancel: &CancellationToken,
) -> Option<f64> {
    let mut cmd = command(tools, &tools.ffmpeg);
    cmd.args(["-nostdin","-v","error","-y","-protocol_whitelist","file","-format_whitelist","mov,matroska,webm","-max_pixels","67108864","-threads","1","-ss"])
        .arg(format!("{seconds:.4}")).arg("-i").arg(file)
        .args(["-map","0:V:0","-frames:v","1","-an","-sn","-dn","-vf",
            "scale=w='min(iw,640)':h='min(ih,448)':force_original_aspect_ratio=decrease:reset_sar=1,format=yuv420p,signalstats,metadata=mode=print:key=lavfi.signalstats.YAVG:file=-",
            "-threads","1","-c:v","mjpeg","-q:v","4"]).arg(target);
    let mut luma = None;
    tokio::time::timeout(
        Duration::from_secs(6),
        run(cmd, cancel, "FFmpeg", 8192, |line| {
            if let Some(v) = std::str::from_utf8(line)
                .ok()
                .and_then(|s| s.trim().strip_prefix("lavfi.signalstats.YAVG="))
                .and_then(|s| s.parse::<f64>().ok())
            {
                luma = Some(v);
            }
        }),
    )
    .await
    .ok()?
    .ok()?;
    luma
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_only_remove_cache_entries() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let unrelated = dir.join("personnel.jpg");
        fs::write(&unrelated, [0; 10]).unwrap();
        let mut files = vec![];
        for i in 0..4 {
            let file = dir.join(format!("{i:064x}.jpg"));
            fs::write(&file, [0; 100]).unwrap();
            let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400 + i);
            fs::File::options()
                .write(true)
                .open(&file)
                .unwrap()
                .set_times(fs::FileTimes::new().set_modified(modified))
                .unwrap();
            files.push(file);
        }
        trim(dir, &files[0], 3, 500).unwrap();
        assert!(
            files[0].is_file() && !files[1].exists() && files[2].is_file() && files[3].is_file()
        );
        trim(dir, &files[0], 3, 150).unwrap();
        assert!(files[0].is_file() && !files[2].exists() && !files[3].exists());
        assert!(unrelated.is_file());
    }

    #[test]
    fn usable_poster_survives_invalid_descriptors() {
        let good = "https://example.test/cover.jpg?key=fixture";
        let metadata = serde_json::json!({"thumbnail":"data:cover", "thumbnails":[{"url":good},{"url":"file:///bad.jpg"}]});
        assert_eq!(super::super::image_url(&metadata), Some(good));
    }
}
