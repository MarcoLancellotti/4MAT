use crate::{files::directories, tools};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::Duration,
};

use tokio_util::sync::CancellationToken;
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;
const IO: &str = "storage";
const NET: &str = "network";
const BAD: &str = "integrity";
const STOP: &str = "cancel";
fn disk<T>(v: io::Result<T>) -> Result<T> {
    v.map_err(|_| IO)
}
fn check(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(BAD)
}
fn alive(token: &CancellationToken) -> Result<()> {
    if token.is_cancelled() {
        Err(STOP)
    } else {
        Ok(())
    }
}

// Offsets are part of the pinned, byte-exact ZIP recipe. Never use an archive name as a path.
struct Member(&'static str, u64, u64, u64, u64);
#[derive(Serialize)]
struct Package {
    name: &'static str,
    origin: &'static str,
    version: &'static str,
    filename: &'static str,
    bytes: u64,
    #[serde(skip)]
    url: &'static str,
    #[serde(skip)]
    sha: &'static str,
    #[serde(skip)]
    members: &'static [Member],
}
static PACKS: [Package; 3] = [
    Package {
        name: "yt-dlp",
        origin: "yt-dlp",
        version: "2026.12.06",
        filename: "yt-dlp.exe",
        bytes: 23634477,
        url: "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06/yt-dlp.exe",
        sha: "ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5",
        members: &[],
    },
    Package {
        name: "Deno",
        origin: "denoland",
        version: "2.9.9",
        filename: "deno-x86_64-pc-windows-msvc.zip",
        bytes: 44360302,
        url: "https://github.com/denoland/deno/releases/download/v2.9.9/deno-x86_64-pc-windows-msvc.zip",
        sha: "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade",
        members: &[Member("deno.exe", 0, 38, 44360188, 101419296)],
    },
    Package {
        name: "FFmpeg + ffprobe",
        origin: "GyanD/codexffmpeg",
        version: "9.1",
        filename: "ffmpeg-9.1-essentials_build.zip",
        bytes: 119467219,
        url: "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
        sha: "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
        members: &[
            Member("ffmpeg.exe", 120, 192, 38917468, 110590976),
            Member("ffprobe.exe", 78370083, 78370156, 38810001, 110374912),
        ],
    },
];

pub fn license(index: u64) -> Result<&'static str> {
    match index {
        0 => Ok("https://github.com/yt-dlp/yt-dlp/tree/2026.12.06#license"),
        1 => Ok("https://github.com/denoland/deno/blob/v2.9.9/LICENSE.md"),
        2 => Ok("https://ffmpeg.org/legal.html"),
        _ => Err(BAD),
    }
}
fn signed() -> Result<()> {
    static VALID: OnceLock<bool> = OnceLock::new();
    check(*VALID.get_or_init(|| {
        tools::verify_checksum_list(
            include_bytes!("../resources/licenses/SHA2-256SUMS"),
            include_bytes!("../resources/licenses/SHA2-256SUMS.sig"),
        )
        .as_deref()
            == Ok(PACKS[0].sha)
    }))
}
fn permitted(u: &Url) -> bool {
    u.scheme() == "https"
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && matches!(
            u.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "api.github.com"
            )
        )
}
pub async fn official(input: &str) -> Result<reqwest::Response> {
    fetch(input, None).await
}
async fn fetch(input: &str, range: Option<(u64, &str)>) -> Result<reqwest::Response> {
    let mut url = Url::parse(input).map_err(|_| BAD)?;
    for _ in 0..=4 {
        check(permitted(&url))?;
        let client = crate::media::network::client_for(None, &url)
            .await
            .map_err(|_| NET)?
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .user_agent(concat!("4MAT/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(900))
            .read_timeout(Duration::from_secs(40))
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| NET)?;
        let mut request = client
            .get(url.clone())
            .header("Accept-Encoding", "identity");
        if let Some((n, tag)) = range {
            request = request
                .header("Range", format!("bytes={n}-"))
                .header("If-Range", tag);
        }
        let r = request.send().await.map_err(|_| NET)?;
        if r.status() == 200
            || (range.is_some() && (r.status() == 206 || r.status() == 416 || r.status() == 412))
        {
            return Ok(r);
        }
        if !r.status().is_redirection() {
            return Err(NET);
        }
        url = url
            .join(
                r.headers()
                    .get("location")
                    .ok_or(BAD)?
                    .to_str()
                    .map_err(|_| BAD)?,
            )
            .map_err(|_| BAD)?;
    }
    Err(BAD)
}

#[derive(Default, Serialize)]
struct Progress {
    phase: &'static str,
    index: usize,
    received: u64,
    // Network bytes for this invocation only. File offsets include saved data.
    transferred: u64,
    offset: u64,
    #[serde(skip)]
    cancel: Option<CancellationToken>,
}
static STATE: Mutex<Progress> = Mutex::new(Progress {
    phase: "idle",
    index: 0,
    received: 0,
    transferred: 0,
    offset: 0,
    cancel: None,
});
fn state() -> std::sync::MutexGuard<'static, Progress> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn cancel() {
    if let Some(token) = &state().cancel {
        token.cancel()
    }
}
pub fn status(data: &Path) -> Value {
    let running = state().cancel.is_some();
    let ready = !running && active(data).is_some();
    let missing = if ready || running { vec![] } else { plan(data) };
    let remaining: u64 = missing.iter().sum();
    let network = TRANSFERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let repair = !running && !ready && directories(&data.join("engine-kit"),false).is_ok_and(|_pin| !selected(&data.join("engine-kit")).is_empty());
    json!({"ready":ready,"repair":repair,"packages":PACKS,"missing":missing,"remaining":remaining,"progress":&*state(),"network":network})
}
fn locked(p: &Path) -> Result<File> {
    let mut opts = fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = disk(opts.open(p))?;
    let meta = disk(f.metadata())?;
    check(meta.is_file())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        check(meta.file_attributes() & 0x400 == 0)?;
    }
    Ok(f)
}
fn selected(root: &Path) -> Vec<String> {
    let mut ids = Vec::new();

    let mut s = String::new();
    if locked(&root.join("active"))
        .and_then(|f| disk(f.take(128).read_to_string(&mut s)))
        .is_ok()
    {
        for id in s.lines().take(2) {
            if uuid::Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id) {
                ids.push(id.to_owned())
            }
        }
    }
    ids
}
pub fn active(data: &Path) -> Option<PathBuf> {
    let root = data.join("engine-kit");
    if !root.exists() {
        return None;
    }
    let _pin = directories(&root, false).ok()?;
    for id in selected(&root) {
        let dir = root.join(id).join("resources/bin");
        if signed().is_ok() && tools::verify_bundle(&dir).is_ok() {
            return Some(dir);
        }
    }
    None
}
fn validate(f: &mut File, p: &Package, token: &CancellationToken) -> Result<()> {
    check(disk(f.metadata())?.len() == p.bytes)?;
    disk(f.rewind())?;
    let mut sha = Sha256::new();
    pump(&mut *f, &mut sha, p.bytes, token, false)?;
    check(format!("{:x}", sha.finalize()) == p.sha)?;
    disk(f.rewind())?;
    Ok(())
}
fn pump(
    mut r: impl Read,
    mut w: impl Write,
    size: u64,
    token: &CancellationToken,
    progress: bool,
) -> Result<()> {
    let mut buf = vec![0; 128 * 1024];
    let mut n = 0;
    loop {
        alive(token)?;
        let got = disk(r.read(&mut buf))?;
        if got == 0 {
            break;
        }
        n += got as u64;
        check(n <= size)?;
        disk(w.write_all(&buf[..got]))?;
        if progress {
            state().received = n
        }
    }
    check(n == size)
}
fn unpack(f: &mut File, p: &Package, bin: &Path, token: &CancellationToken) -> Result<()> {
    if p.members.is_empty() {
        let mut out = disk(File::create_new(bin.join("yt-dlp.exe")))?;
        pump(f, &mut out, p.bytes, token, false)?;
        return disk(out.sync_all());
    }
    for &Member(name, offset, start, compressed, size) in p.members {
        let expected = if name == "deno.exe" {
            name.to_owned()
        } else {
            format!("ffmpeg-9.1-essentials_build/bin/{name}")
        };
        disk(f.seek(SeekFrom::Start(offset)))?;
        let mut header = [0u8; 30];
        disk(f.read_exact(&mut header))?;
        let field = |i: usize| u16::from_le_bytes([header[i], header[i + 1]]) as u64;
        check(
            &header[..4] == b"PK\x03\x04"
                && field(6) & 1 == 0
                && field(8) == 8
                && field(26) == expected.len() as u64
                && offset + 30 + field(26) + field(28) == start
                && start + compressed <= p.bytes,
        )?;
        let mut bytes = vec![0; expected.len()];
        disk(f.read_exact(&mut bytes))?;
        check(bytes == expected.as_bytes())?;
        disk(f.seek(SeekFrom::Start(start)))?;
        let mut out = disk(File::create_new(bin.join(name)))?;
        let mut decoder = flate2::read::DeflateDecoder::new((&mut *f).take(compressed));
        pump(&mut decoder, &mut out, size, token, false)?;
        check(decoder.total_in() == compressed)?;
        disk(out.sync_all())?;
    }
    Ok(())
}

mod operation;
pub(crate) use operation::recover;
use operation::{TRANSFERS, install, plan};
pub async fn start(data: &Path, local: bool) -> Result<()> {
    if active(data).is_some() {
        return Ok(());
    }
    let token = CancellationToken::new();
    {
        let mut s = state();
        if s.cancel.is_some() {
            return Err("busy");
        }
        *s = Progress {
            phase: "prepare",
            cancel: Some(token.clone()),
            ..Default::default()
        };
    }
    let folder = if local {
        rfd::AsyncFileDialog::new()
            .pick_folder()
            .await
            .map(|p| p.path().to_owned())
    } else {
        None
    };
    let result = if local && folder.is_none() {
        Err(STOP)
    } else {
        install(data, folder, &token).await
    };
    let mut s = state();
    s.cancel = None;
    s.phase = result.err().unwrap_or("ready");
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_signatures() {
        signed().unwrap();
        for p in &PACKS {
            assert!(permitted(&Url::parse(p.url).unwrap()))
        }
        for v in [
            "https://github.com.evil.test/",
            "https://foo@github.com",
            "http://github.com",
            "https://github.com:123",
            "https://127.0.0.1/",
        ] {
            assert!(!permitted(&Url::parse(v).unwrap()))
        }
    }
    #[test]
    fn modified_import_and_limits() {
        let t = CancellationToken::new();
        let mut f = tempfile::tempfile().unwrap();
        f.set_len(PACKS[0].bytes).unwrap();
        assert_eq!(validate(&mut f, &PACKS[0], &t), Err(BAD));
        assert_eq!(pump(&b"long"[..], io::sink(), 2, &t, false), Err(BAD));
        t.cancel();
        assert_eq!(pump(&b"ok"[..], io::sink(), 2, &t, false), Err(STOP));
    }
    #[tokio::test]
    #[ignore = "Uses a local directory with the three authentic supplier files"]
    async fn offline_import_rejects_bad_hash_then_recovers() {
        let folder = PathBuf::from(std::env::var_os("FOURMAT_TEST_IMPORT").unwrap());
        let scratch = tempfile::tempdir().unwrap();
        let data = scratch.path().join("data");
        let bad = scratch.path().join("bad");
        fs::create_dir(&bad).unwrap();
        let altered = bad.join(PACKS[0].filename);
        File::create_new(&altered)
            .unwrap()
            .set_len(PACKS[0].bytes)
            .unwrap();
        let token = CancellationToken::new();
        assert_eq!(install(&data, Some(bad), &token).await, Err(BAD));
        assert!(active(&data).is_none());
        install(&data, Some(folder), &token).await.unwrap();
        assert!(active(&data).is_some());
        assert_eq!(state().received, PACKS[2].bytes);
    }
    #[test]
    fn incomplete_set_is_inert() {
        let root = tempfile::tempdir().unwrap();
        let kit = root.path().join("engine-kit");
        fs::create_dir(&kit).unwrap();
        fs::write(
            kit.join("active"),
            format!("../\n{}\n", uuid::Uuid::new_v4()),
        )
        .unwrap();
        assert_eq!(selected(&kit).len(), 1);
        assert!(active(root.path()).is_none());
    }
}
