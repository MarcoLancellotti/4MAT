use crate::files::MediaFile;
use std::{
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::http::{Method, Request, Response};

const CHUNK: u64 = 1024 * 1024;
struct Preview {
    token: String,
    file: MediaFile,
    mime: &'static str,
}

#[derive(Default)]
pub(crate) struct Playback {
    preview: Mutex<Option<Preview>>,
    external: Mutex<Option<ExternalCopy>>,
}

impl Playback {
    pub(crate) fn preview(&self, file: MediaFile, path: &Path) -> String {
        let mime = match path.extension().and_then(|v| v.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
            "mp4" => "video/mp4", "m4a" => "audio/mp4", "mkv" => "video/x-matroska",
            "webm" => "video/webm", "wav" => "audio/wav", "mp3" => "audio/mpeg",
            "flac" => "audio/flac", _ => "application/octet-stream",
        };
        let token = uuid::Uuid::new_v4().to_string();
        *self.preview.lock().unwrap() = Some(Preview { token: token.clone(), file, mime });
        token
    }

    pub(crate) fn close(&self, token: &str) {
        let mut current = self.preview.lock().unwrap();
        if current.as_ref().is_some_and(|p| p.token == token) { current.take(); }
    }

    pub(crate) fn respond(&self, request: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let error = |code| Response::builder().status(code).body(Vec::new()).unwrap();
        if request.method() != Method::GET && request.method() != Method::HEAD { return error(405); }
        let mut state = self.preview.lock().unwrap();
        let Some(p) = state.as_mut().filter(|p| request.uri().path().strip_prefix('/') == Some(&p.token)) else {
            return error(404);
        };
        let Ok(total) = p.file.length() else { return error(404); };
        let headers = Response::builder().header("Content-Type", p.mime).header("Accept-Ranges", "bytes")
            .header("X-Content-Type-Options", "nosniff").header("Cache-Control", "no-store");
        if request.method() == Method::HEAD {
            return headers.header("Content-Length", total).body(Vec::new()).unwrap();
        }
        let range = request.headers().get("range");
        let interval = match range {
            None => Some((0, total - 1)),
            Some(raw) => raw.to_str().ok().and_then(|raw| single_range(raw, total)),
        };
        let Some((start, end)) = interval else {
            return headers.status(416).header("Content-Range", format!("bytes */{total}")).body(Vec::new()).unwrap();
        };
        let count = (end - start + 1).min(CHUNK);
        let mut out = vec![0; count as usize];
        if p.file.file.seek(SeekFrom::Start(start)).is_err() || p.file.file.read_exact(&mut out).is_err() {
            return error(500);
        }
        let headers = if range.is_some() || count < total {
            headers.status(206).header("Content-Range", format!("bytes {start}-{}/{total}",start + count - 1))
        } else { headers };
        headers.header("Content-Length", count).body(out).unwrap()
    }

    // ShellExecute can return before the associated player has opened its file.
    // A copy in a fresh directory keeps that asynchronous lookup separate from
    // the user's replaceable filename. Keep the copy pinned while it is offered.
    pub(crate) fn open_external(&self, profile: &Path, path: &Path, mut media: MediaFile,
        launch: impl FnOnce(&Path) -> crate::store::Result<()>) -> crate::store::Result<()> {
        let mut slot = self.external.lock().unwrap();
        let id = media.identity()?;
        if let Some(copy) = slot.as_ref().filter(|s| s.identity == id) { return launch(&copy.path); }
        let dir = tempfile::Builder::new().prefix("4mat-player-").tempdir_in(profile)?;
        let name = path.file_name().ok_or(crate::files::RESELECT)?;
        let output = dir.path().join(name);
        crate::files::validate_space(dir.path(), media.length()?)?;
        let mut copy = std::fs::OpenOptions::new().create_new(true).write(true).open(&output)?;
        media.file.rewind()?;
        std::io::copy(&mut media.file, &mut copy)?;
        let saved_id = crate::files::identity_of(&copy)?;
        drop(copy);
        let pinned = crate::files::checked_media(&output)?;
        if pinned.identity()? != saved_id || pinned.length()? != media.length()? { return Err(crate::files::RESELECT.into()); }
        launch(&output)?;
        *slot = Some(ExternalCopy { identity: id, path: output, _file: pinned, _dir: dir });
        Ok(())
    }
}

struct ExternalCopy {
    identity: String,
    path: PathBuf,
    _file: MediaFile,
    _dir: tempfile::TempDir,
}

fn single_range(raw: &str, total: u64) -> Option<(u64, u64)> {
    let (a, b) = raw.strip_prefix("bytes=")?.split_once('-')?;
    if a.is_empty() {
        let tail = b.parse::<u64>().ok()?;
        return (tail > 0).then(|| (total.saturating_sub(tail), total - 1));
    }
    let start = a.parse::<u64>().ok()?;
    let end = if b.is_empty() { total - 1 } else { b.parse::<u64>().ok()?.min(total - 1) };
    (start <= end).then_some((start,end))
}

pub(crate) fn protocol(ctx: tauri::UriSchemeContext<'_, tauri::Wry>, request: Request<Vec<u8>>, responder: tauri::UriSchemeResponder) {
    use tauri::Manager;
    if ctx.webview_label() != "main" {
        responder.respond(Response::builder().status(403).body(Vec::new()).unwrap());
        return;
    }
    let state = ctx.app_handle().state::<Arc<Playback>>().inner().clone();
    tauri::async_runtime::spawn_blocking(move || responder.respond(state.respond(&request)));
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::files::{self, library_media};
    use serde_json::json;
    use std::{fs, path::Path};

    fn wav(sample: u8) -> Vec<u8> {
        // 100 ms of mono unsigned 8-bit PCM at 8 kHz.
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(836u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(8000u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(8u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(800u32.to_le_bytes());
        bytes.resize(844, sample);
        bytes
    }

    fn entry(path: &Path) -> serde_json::Value {
        json!({"size":fs::metadata(path).unwrap().len(),"fileIdentity":files::identity_at(path).unwrap()})
    }

    #[test]
    fn internal_player_reads_the_held_file_and_revokes_old_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        fs::write(&path, wav(70)).unwrap();
        let original = entry(&path);
        let playback = Playback::default();
        let token = playback.preview(library_media(&path, &original).unwrap(), &path);
        let req = Request::builder().uri(format!("/{token}")).header("range","bytes=744-843").body(vec![]).unwrap();
        let moved = dir.path().join("selected.wav");
        std::thread::scope(|s| { s.spawn(|| assert!(fs::rename(&path, &moved).is_err())); });
        let response = playback.respond(&req);
        assert_eq!(response.status(),206);
        assert_eq!(response.body(), &vec![70;100]);
        playback.close(&token);
        fs::rename(&path, moved).unwrap();
        fs::write(&path, wav(180)).unwrap();
        assert_eq!(playback.respond(&req).status(),404);
        assert!(library_media(&path,&original).is_err());
        assert!(library_media(&path,&json!({"size":844})).is_err());
        assert!(library_media(&path,&entry(&path)).is_ok());
    }

    #[test]
    fn external_player_gets_a_stable_file_for_delayed_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        fs::write(&path, wav(70)).unwrap();
        let original = entry(&path);
        let playback = Playback::default();
        let mut handed_off = PathBuf::new();
        playback.open_external(dir.path(), &path, library_media(&path,&original).unwrap(), |p| {
            handed_off = p.to_owned();
            Ok(())
        }).unwrap();
        fs::rename(&path, dir.path().join("previous.wav")).unwrap();
        fs::write(&path, wav(180)).unwrap();
        assert_ne!(handed_off, path);
        assert_eq!(fs::read(&handed_off).unwrap(), wav(70));
        assert!(fs::rename(&handed_off, dir.path().join("elsewhere.wav")).is_err());
        assert!(library_media(&path, &original).is_err());
        drop(playback);
        assert!(!handed_off.exists());
    }

    #[test]
    fn recycle_rejects_same_size_replacement_and_legacy_entry() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        fs::write(&path, wav(70)).unwrap();
        let original = entry(&path);
        fs::rename(&path, dir.path().join("previous.wav")).unwrap();
        fs::write(&path,wav(180)).unwrap();
        assert!(files::recycle_media(&path,&original).is_err());
        assert!(files::recycle_media(&path,&json!({"size":844})).is_err());
        assert_eq!(fs::read(&path).unwrap(),wav(180));
    }

    #[test]
    #[ignore = "Utilise la corbeille Windows avec un seul fichier audio de recette."]
    fn recycles_only_the_registered_media_by_handle() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("4MAT-test-audio.wav");
        fs::write(&path, wav(70)).unwrap();
        files::recycle_media(&path,&entry(&path)).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(),0);
    }

    #[test]
    fn junction_is_not_an_authorized_parent() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("real")).unwrap();
        let path = dir.path().join("real/clip.wav");
        fs::write(&path, wav(70)).unwrap();
        // The script uses only literal names in the disposable working directory.
        let system = std::env::var_os("SystemRoot").unwrap();
        let output = std::process::Command::new(Path::new(&system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
            .current_dir(dir.path()).args(["-NoProfile", "-NonInteractive", "-Command",
                "$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path 'alias' -Target (Resolve-Path -LiteralPath 'real').Path | Out-Null"])
            .output().unwrap();
        assert!(output.status.success(),"{}", String::from_utf8_lossy(&output.stderr));
        let alias = dir.path().join("alias/clip.wav");
        assert!(library_media(&alias,&entry(&path)).is_err());
        assert!(files::recycle_media(&alias,&entry(&path)).is_err());
        assert_eq!(fs::read(&path).unwrap(),wav(70));
        fs::remove_dir(dir.path().join("alias")).unwrap();
    }
}
