use super::*;
use std::io::Seek;
use uuid::Uuid;

// One profile lock in Core, then one non-blocking acquisition lock. No scan of
// unrelated temporary folders, no recursive removal, and no archive-controlled paths.
pub(super) static TRANSFERS: Mutex<Vec<Value>> = Mutex::new(Vec::new());
const ENGINE_NAMES: [&str; 4] = ["yt-dlp.exe", "deno.exe", "ffmpeg.exe", "ffprobe.exe"];

fn text_file(path: &Path) -> Option<String> {
    let f = locked(path).ok()?;
    if f.metadata().ok()?.len() > 256 {
        return None;
    }
    let mut value = String::new();
    f.take(257).read_to_string(&mut value).ok()?;
    Some(value)
}
fn exclusive(path: &Path, create: bool) -> Result<File> {
    open_exclusive(path, create, false)
}
fn open_exclusive(path: &Path, create: bool, deleting: bool) -> Result<File> {
    let mut opt = fs::OpenOptions::new();
    opt.read(true).write(true).create_new(create);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        if deleting {
            use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_READ};
            opt.access_mode(DELETE | FILE_GENERIC_READ);
        }
        opt.share_mode(0)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = disk(opt.open(path))?;
    check(disk(file.metadata())?.is_file())?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::*;
        let mut info = std::mem::MaybeUninit::uninit();
        check(unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } != 0)?;
        let info = unsafe { info.assume_init() };
        check(
            info.nNumberOfLinks == 1 && info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        )?;
    }
    Ok(file)
}
fn create_text(path: &Path, s: &str) -> Result<()> {
    let mut f = exclusive(path, true)?;
    disk(f.write_all(s.as_bytes()))?;
    disk(f.sync_all())
}
fn remove(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        return Ok(());
    }
    // Parent handles stay pinned. Only unlink the named entry, never follow a link.
    drop(exclusive(path, false)?);
    disk(fs::remove_file(path))
}
// No directory traversal during collection. Pin ancestors and take every file
// exclusively before deleting any member. A changed or unknown file vetoes the lot.
fn allowed(dir: &Path, names: &[&str]) -> Result<Vec<String>> {
    let mut found = vec![];
    for entry in disk(fs::read_dir(dir))? {
        let name = disk(entry)?.file_name().into_string().map_err(|_| BAD)?;
        check(names.contains(&name.as_str()))?;
        found.push(name);
    }
    Ok(found)
}
#[cfg(windows)]
fn unlink_handle(f: &File) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    check(
        unsafe {
            SetFileInformationByHandle(
                f.as_raw_handle(),
                FileDispositionInfo,
                (&info as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } != 0,
    )
}
struct Lease {
    root: PathBuf,
    cache: PathBuf,
    _pins: Vec<File>,
    _lock: File,
}
impl Lease {
    fn take(data: &Path) -> Result<Self> {
        let root = data.join("engine-kit");
        let mut pins = directories(&root, true).map_err(|_| IO)?;
        let lock = root.join("install.lock");
        let lock = exclusive(&lock, true)
            .or_else(|_| exclusive(&lock, false))
            .map_err(|_| "busy")?;
        fs2::FileExt::try_lock_exclusive(&lock).map_err(|_| "busy")?;
        let cache = root.join("cache");
        pins.extend(directories(&cache, true).map_err(|_| IO)?);
        let tag = cache.join(".owner");
        if !tag.exists() {
            create_text(&tag, "4mat-packages-v2")?
        }
        check(text_file(&tag).as_deref() == Some("4mat-packages-v2"))?;
        Ok(Self {
            root,
            cache,
            _pins: pins,
            _lock: lock,
        })
    }
    fn clear_cache(&self) -> Result<()> {
        for pack in &PACKS {
            let path = self.cache.join(pack.sha);
            for f in [
                &path,
                &path.with_extension("part"),
                &path.with_extension("part.etag"),
            ] {
                remove(f)?;
            }
        }
        Ok(())
    }
    fn begin(&self) -> Result<String> {
        let id = Uuid::new_v4().to_string();
        let stage = self.root.join(&id);
        disk(fs::create_dir(&stage))?;
        let _dir = directories(&stage, false).map_err(|_| IO)?;
        create_text(&stage.join(".owner"), &id)?;
        create_text(&self.root.join("pending"), &id)?;
        Ok(id)
    }
    fn publish(&self, id: &str) -> Result<()> {
        let stage = self.root.join(id);
        let _pin = directories(&stage, false).map_err(|_| IO)?;
        check(text_file(&stage.join(".owner")).as_deref() == Some(id))?;
        let bin = stage.join("resources/bin");
        signed()?;
        let backup = selected(&self.root).into_iter().find(|old| {
            old != id && tools::verify_bundle(&self.root.join(old).join("resources/bin")).is_ok()
        });
        tools::verify_bundle(&bin).map_err(|_| BAD)?;
        let next = stage.join("next");
        remove(&next)?;
        let mut contents = format!("{id}\n");
        if let Some(old) = backup {
            contents.push_str(&old);
            contents.push('\n');
        }
        create_text(&next, &contents)?;
        // Both files live on the same volume. The old selection stays intact
        // until every member is locked and authenticated and the record is durable.
        disk(fs::rename(next, self.root.join("active")))?;
        Ok(())
    }
    fn retire(&self, id: &str) -> Result<()> {
        let stage = self.root.join(id);
        let mut held = directories(&stage, false).map_err(|_| IO)?;
        check(text_file(&stage.join(".owner")).as_deref() == Some(id))?;
        let resources = stage.join("resources");
        let bin = resources.join("bin");
        if fs::symlink_metadata(&resources).is_ok() {
            let _guard = directories(&resources, false).map_err(|_| IO)?;
            if fs::symlink_metadata(&bin).is_ok() {
                let bin_guard = directories(&bin, false).map_err(|_| IO)?;
                for name in ENGINE_NAMES {
                    remove(&bin.join(name))?
                }
                drop(bin_guard);
                disk(fs::remove_dir(&bin))?;
            }
            drop(_guard);
            disk(fs::remove_dir(&resources))?;
        }
        remove(&stage.join("next"))?;
        remove(&stage.join(".owner"))?;
        held.clear();
        disk(fs::remove_dir(stage))
    }
    #[cfg(windows)]
    fn collect_one(&self, id: &str) -> Result<()> {
        check(Uuid::parse_str(id).is_ok_and(|v| v.to_string() == id))?;
        let dir = self.root.join(id);
        let stage_pin = directories(&dir, false).map_err(|_| IO)?;
        let resources = dir.join("resources");
        let bin = resources.join("bin");
        allowed(&dir, &[".owner", "resources"])?;
        let mut owner = open_exclusive(&dir.join(".owner"), false, true)?;
        let mut record = String::new();
        disk((&mut owner).take(37).read_to_string(&mut record))?;
        check(record == id)?;
        let resources_pin = directories(&resources, false).map_err(|_| IO)?;
        allowed(&resources, &["bin"])?;
        let bin_pin = directories(&bin, false).map_err(|_| IO)?;
        let manifest: Value =
            serde_json::from_str(include_str!("../../resources/versions.json")).map_err(|_| BAD)?;
        let mut files = vec![];
        for name in allowed(&bin, &ENGINE_NAMES)? {
            let mut file = open_exclusive(&bin.join(&name), false, true)?;
            let n = disk(file.metadata())?.len();
            let size = PACKS
                .iter()
                .flat_map(|p| p.members)
                .find(|m| m.0 == name)
                .map_or(PACKS[0].bytes, |m| m.4);
            check(n == size)?;
            let mut h = Sha256::new();
            pump(&mut file, &mut h, n, &CancellationToken::new(), false)?;
            check(manifest["sha256"][&name] == format!("{:x}", h.finalize()))?;
            files.push(file);
        }
        for f in &files {
            unlink_handle(f)?;
        }
        drop(files);
        drop(bin_pin);
        disk(fs::remove_dir(bin))?;
        drop(resources_pin);
        disk(fs::remove_dir(resources))?;
        unlink_handle(&owner)?;
        drop(owner);
        drop(stage_pin);
        disk(fs::remove_dir(dir))
    }
    #[cfg(windows)]
    fn collect_old(&self, data: &Path) -> Result<()> {
        // Fail closed on ambiguous state, an active operation or an invalid selection.
        // Keep BOTH references even if the second can only supply some files.
        let pointer = self.root.join("active");
        check(
            fs::symlink_metadata(self.root.join("pending"))
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
        )?;
        let _selection = locked(&pointer)?;
        let ids = selected(&self.root);
        check(
            !ids.is_empty()
                && text_file(&pointer)
                    .is_some_and(|s| s.lines().eq(ids.iter().map(String::as_str))),
        )?;
        check(active(data) == Some(self.root.join(&ids[0]).join("resources/bin")))?;
        for entry in disk(fs::read_dir(&self.root))? {
            let Ok(name) = disk(entry)?.file_name().into_string() else {
                continue;
            };
            if !ids.contains(&name) && Uuid::parse_str(&name).is_ok() {
                let _ = self.collect_one(&name);
            }
        }
        Ok(())
    }
    fn reconcile(&self, data: &Path) -> Result<()> {
        let pointer = self.root.join("pending");
        if let Some(id) = text_file(&pointer) {
            check(Uuid::parse_str(&id).is_ok_and(|v| v.to_string() == id))?;
            if !selected(&self.root).contains(&id) {
                let stage = self.root.join(&id);
                let pins = directories(&stage, false).map_err(|_| IO)?;
                check(text_file(&stage.join(".owner")).as_deref() == Some(id.as_str()))?;
                drop(pins);
                if signed().is_ok() && tools::verify_bundle(&stage.join("resources/bin")).is_ok() {
                    self.publish(&id)?;
                } else {
                    self.retire(&id)?
                }
            }
            remove(&pointer)?;
        }
        if active(data).is_some() {
            self.clear_cache()?;
            #[cfg(windows)]
            let _ = self.collect_old(data);
            return Ok(());
        }
        for p in &PACKS {
            let dest = self.cache.join(p.sha);
            let part = dest.with_extension("part");
            let tag = dest.with_extension("part.etag");
            if let Ok(mut f) = locked(&part) {
                let n = disk(f.metadata())?.len();
                if n == p.bytes && validate(&mut f, p, &CancellationToken::new()).is_ok() {
                    drop(f);
                    disk(fs::rename(&part, &dest))?;
                    remove(&tag)?;
                } else if n == 0 || n >= p.bytes || !text_file(&tag).is_some_and(|s| strong_tag(&s))
                {
                    drop(f);
                    remove(&part)?;
                    remove(&tag)?;
                }
            } else if !part.exists() {
                remove(&tag)?
            }
        }
        Ok(())
    }
}
pub(crate) fn recover(data: &Path) {
    if !data.join("engine-kit").exists() {
        return;
    }
    if let Ok(lease) = Lease::take(data) {
        let _ = lease.reconcile(data);
    }
}
fn strong_tag(s: &str) -> bool {
    (3..=160).contains(&s.len())
        && s.starts_with('"')
        && s.ends_with('"')
        && s.as_bytes()[1..s.len() - 1]
            .iter()
            .all(|c| matches!(c, 33 | 35..=126))
}
fn partial(dest: &Path, p: &Package) -> Option<(u64, String)> {
    let tag = text_file(&dest.with_extension("part.etag"))?;
    let n = locked(&dest.with_extension("part"))
        .ok()?
        .metadata()
        .ok()?
        .len();
    (strong_tag(&tag) && n > 0 && n < p.bytes).then_some((n, tag))
}
fn cached(path: &Path, p: &Package, token: &CancellationToken) -> Option<File> {
    let mut f = locked(path).ok()?;
    validate(&mut f, p, token).ok()?;
    Some(f)
}
type SourceFiles = (Vec<File>, Vec<(&'static str, File, u64)>);
fn reusable(root: &Path, i: usize, token: &CancellationToken) -> Option<SourceFiles> {
    let names = &ENGINE_NAMES[match i {
        0 => 0..1,
        1 => 1..2,
        _ => 2..4,
    }];
    let manifest: Value =
        serde_json::from_str(include_str!("../../resources/versions.json")).ok()?;
    selected(root).into_iter().find_map(|id| {
        let bin = root.join(id).join("resources/bin");
        let dirs = directories(&bin, false).ok()?;
        let mut files = vec![];
        for &name in names {
            let mut f = locked(&bin.join(name)).ok()?;
            let n = f.metadata().ok()?.len();
            let expected = if i == 0 {
                PACKS[0].bytes
            } else {
                PACKS[i].members.iter().find(|m| m.0 == name)?.4
            };
            if n != expected {
                return None;
            }
            let mut h = Sha256::new();
            pump(&mut f, &mut h, n, token, false).ok()?;
            if manifest["sha256"][name] != format!("{:x}", h.finalize()) {
                return None;
            }
            f.rewind().ok()?;
            files.push((name, f, n));
        }
        Some((dirs, files))
    })
}
pub(super) fn plan(data: &Path) -> Vec<u64> {
    let root = data.join("engine-kit");
    let all = || PACKS.iter().map(|p| p.bytes).collect();
    let Ok(_root) = directories(&root, false) else {
        return all();
    };
    let cache = root.join("cache");
    let pins = directories(&cache, false).ok();
    let token = CancellationToken::new();
    PACKS
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if reusable(&root, i, &token).is_some() {
                return 0;
            }
            if pins.is_none() {
                return p.bytes;
            }
            let dest = cache.join(p.sha);
            if cached(&dest, p, &token).is_some() {
                return 0;
            }
            p.bytes - partial(&dest, p).map_or(0, |x| x.0)
        })
        .collect()
}
fn header<'a>(r: &'a reqwest::Response, key: &str) -> Option<&'a str> {
    r.headers().get(key)?.to_str().ok()
}
fn consistent(
    status: u16,
    range: Option<&str>,
    etag: Option<&str>,
    expected: &str,
    n: u64,
    size: u64,
) -> bool {
    status == 206
        && strong_tag(expected)
        && etag == Some(expected)
        && range == Some(format!("bytes {n}-{}/{size}", size - 1).as_str())
}
async fn download(i: usize, p: &Package, dest: &Path, token: &CancellationToken) -> Result<()> {
    let part = dest.with_extension("part");
    let tag = dest.with_extension("part.etag");
    let resume = partial(dest, p);
    let mut r = fetch(p.url, resume.as_ref().map(|(n, t)| (*n, t.as_str()))).await?;
    let mut offset = 0;
    if let Some((n, old)) = resume {
        if consistent(
            r.status().as_u16(),
            header(&r, "content-range"),
            header(&r, "etag"),
            &old,
            n,
            p.bytes,
        ) {
            offset = n;
        } else if r.status() != 200 {
            r = fetch(p.url, None).await?;
        }
    }
    check(r.content_length().is_none_or(|n| n == p.bytes - offset))?;
    let mut out = if offset > 0 {
        let mut f = exclusive(&part, false)?;
        check(disk(f.seek(SeekFrom::End(0)))? == offset)?;
        f
    } else {
        remove(&part)?;
        remove(&tag)?;
        if let Some(value) = header(&r, "etag").filter(|s| strong_tag(s)) {
            create_text(&tag, value)?
        }
        exclusive(&part, true)?
    };
    let transfer = {
        let mut calls = TRANSFERS.lock().unwrap_or_else(|e| e.into_inner());
        if calls.len() >= 60 {
            calls.remove(0);
        }
        calls.push(json!({"index":i,"offset":offset,"status":r.status().as_u16(),"received":0}));
        calls.len() - 1
    };
    let mut n = offset;
    {
        let mut s = state();
        s.offset = offset;
        s.received = offset;
        s.phase = "download";
    }
    while let Some(bytes) = r.chunk().await.map_err(|_| NET)? {
        alive(token)?;
        n += bytes.len() as u64;
        check(n <= p.bytes)?;
        disk(out.write_all(&bytes))?;
        {
            let mut s = state();
            s.received = n;
            s.transferred += bytes.len() as u64;
        }
        TRANSFERS.lock().unwrap_or_else(|e| e.into_inner())[transfer]["received"] =
            json!(n - offset);
    }
    disk(out.sync_all())?;
    if n != p.bytes {
        return Err(NET);
    }
    Ok(())
}

async fn prepare(
    lease: &Lease,
    id: &str,
    source: Option<&Path>,
    token: &CancellationToken,
) -> Result<()> {
    let bin = lease.root.join(id).join("resources/bin");
    let _pins = directories(&bin, true).map_err(|_| IO)?;
    for (i, p) in PACKS.iter().enumerate() {
        alive(token)?;
        {
            let mut s = state();
            s.phase = "verify";
            s.index = i;
            s.received = 0;
        }
        if let Some((_dirs, files)) = reusable(&lease.root, i, token) {
            for (name, file, n) in files {
                let mut out = disk(File::create_new(bin.join(name)))?;
                pump(file, &mut out, n, token, false)?;
                disk(out.sync_all())?;
            }
            state().received = p.bytes;
            continue;
        }
        let path = lease.cache.join(p.sha);
        let mut verified = cached(&path, p, token);
        if verified.is_none() {
            alive(token)?;
            let part = path.with_extension("part");
            let tag = path.with_extension("part.etag");
            if let Some(folder) = source {
                state().phase = "import";
                let mut input = locked(&folder.join(p.filename)).map_err(|_| "local")?;
                validate(&mut input, p, token)?;
                remove(&part)?;
                remove(&tag)?;
                let mut output = exclusive(&part, true)?;
                pump(input, &mut output, p.bytes, token, true)?;
                disk(output.sync_all())?;
            } else {
                state().phase = "connect";
                tokio::select! { _=token.cancelled()=>return Err(STOP),r=download(i,p,&path,token)=>r? }
            }
            state().phase = "verify";
            if cached(&part, p, token).is_none() {
                alive(token)?;
                remove(&part)?;
                remove(&tag)?;
                return Err(BAD);
            }
            remove(&path)?;
            disk(fs::rename(&part, &path))?;
            remove(&tag)?;
            verified = cached(&path, p, token);
        }
        {
            let mut s = state();
            s.received = p.bytes;
            s.phase = "extract";
        }
        unpack(&mut verified.ok_or(BAD)?, p, &bin, token)?;
    }
    alive(token)?;
    state().phase = "activate";
    lease.publish(id)
}
pub(super) async fn install(
    data: &Path,
    source: Option<PathBuf>,
    token: &CancellationToken,
) -> Result<()> {
    signed()?;
    let lease = Lease::take(data)?;
    lease.reconcile(data)?;
    if active(data).is_some() {
        return Ok(());
    }
    let _input = if let Some(folder) = &source {
        #[cfg(windows)]
        check(
            matches!(folder.components().next(),Some(std::path::Component::Prefix(x)) if matches!(x.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_))),
        )?;
        Some(directories(folder, false).map_err(|_| IO)?)
    } else {
        None
    };
    let id = lease.begin()?;
    let result = prepare(&lease, &id, source.as_deref(), token).await;
    if result.is_err() && !selected(&lease.root).contains(&id) {
        if lease.retire(&id).is_ok() {
            remove(&lease.root.join("pending"))?
        }
    } else if result.is_ok() {
        remove(&lease.root.join("pending"))?;
        lease.clear_cache()?;
        #[cfg(windows)]
        let _ = lease.collect_old(data);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn old_generations_require_exclusive_provenance() {
        let tmp = tempfile::tempdir().unwrap();
        let lease = Lease::take(tmp.path()).unwrap();
        let id = Uuid::new_v4().to_string();
        let stage = lease.root.join(&id);
        let bin = stage.join("resources/bin");
        fs::create_dir_all(&bin).unwrap();
        assert!(lease.collect_one(&id).is_err());
        let owner = stage.join(".owner");
        fs::write(&owner, &id).unwrap();
        let held = locked(&owner).unwrap();
        assert!(lease.collect_one(&id).is_err());
        drop(held);
        let foreign = bin.join("personal.dat");
        fs::write(&foreign, b"witness").unwrap();
        assert!(lease.collect_one(&id).is_err());
        assert_eq!(fs::read(&foreign).unwrap(), b"witness");
        let disguised = bin.join("deno.exe");
        fs::rename(foreign, &disguised).unwrap();
        assert!(lease.collect_one(&id).is_err());
        assert_eq!(fs::read(&disguised).unwrap(), b"witness");
        fs::remove_file(disguised).unwrap();
        lease.collect_one(&id).unwrap();
        assert!(!stage.exists());
    }
    #[test]
    fn ranges_require_strong_unchanged_validators() {
        let tag = "\"fixed\"";
        assert!(consistent(206, Some("bytes 5-9/10"), Some(tag), tag, 5, 10));
        for (code, range, etag) in [
            (200, "bytes 5-9/10", tag),
            (206, "bytes 0-9/10", tag),
            (206, "bytes 5-9/10", "\"other\""),
        ] {
            assert!(!consistent(code, Some(range), Some(etag), tag, 5, 10))
        }
        assert!(!strong_tag("W/\"weak\""));
    }
    #[test]
    fn recovery_waits_for_the_lease_and_preserves_a_witness() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let lease = Lease::take(data).unwrap();
        let id = lease.begin().unwrap();
        let bin = lease.root.join(&id).join("resources/bin");
        fs::create_dir_all(&bin).unwrap();
        let path = bin.join("deno.exe");
        fs::write(&path, b"partial").unwrap();
        let witness = data.join("outside");
        fs::write(&witness, b"unrelated").unwrap();
        recover(data);
        assert!(path.exists());
        drop(lease);
        recover(data);
        recover(data);
        assert!(!path.exists());
        assert_eq!(fs::read(witness).unwrap(), b"unrelated");
    }
    #[cfg(windows)]
    #[test]
    fn junction_in_an_abandoned_operation_is_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let lease = Lease::take(data).unwrap();
        let id = lease.begin().unwrap();
        let stage = lease.root.join(id);
        let witness = data.join("outside/bin/ffmpeg.exe");
        fs::create_dir_all(witness.parent().unwrap()).unwrap();
        fs::write(&witness, b"unrelated").unwrap();
        let result=std::process::Command::new("powershell.exe").current_dir(&stage)
         .args(["-NoProfile","-Command","$ErrorActionPreference='Stop'; New-Item -ItemType Junction -Path 'resources' -Target (Resolve-Path '../../outside').Path | Out-Null"]).output().unwrap();
        assert!(result.status.success());
        assert!(
            lease
                .collect_one(stage.file_name().unwrap().to_str().unwrap())
                .is_err()
        );
        drop(lease);
        recover(data);
        assert_eq!(fs::read(witness).unwrap(), b"unrelated");
        fs::remove_dir(stage.join("resources")).unwrap();
    }
    #[test]
    fn rejects_truncated_and_modified_gyan_zip_before_inflation() {
        let mut f = tempfile::tempfile().unwrap();
        let p = &PACKS[2];
        let t = CancellationToken::new();
        f.write_all(b"PK\x03\x04").unwrap();
        assert_eq!(validate(&mut f, p, &t), Err(BAD));
        f.set_len(p.bytes).unwrap();
        assert_eq!(validate(&mut f, p, &t), Err(BAD));
    }
}
