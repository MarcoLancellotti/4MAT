use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;

pub fn clean(value: &str, max: usize) -> String {
    let replaced: String = crate::private_links::public_text(value)
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut name = String::new();
    let mut units = 0;
    for c in replaced.trim().chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        name.push(c);
    }
    let trimmed = name.trim_end_matches([' ', '.']);
    let first = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let device = matches!(
        first.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        first.strip_prefix(prefix).is_some_and(|s| {
            ["1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³"].contains(&s)
        })
    });
    if trimmed.is_empty() {
        "Média".into()
    } else if device {
        format!("_{trimmed}")
    } else {
        trimmed.into()
    }
}

pub fn destination(spec: &Value) -> Result<PathBuf, String> {
    let base = PathBuf::from(
        spec["destination"]
            .as_str()
            .ok_or("Choisissez une destination.")?,
    );
    if !base.is_absolute() {
        return Err("Le dossier doit avoir un chemin absolu.".into());
    }
    let path = match spec["collection"].as_str().filter(|s| !s.trim().is_empty()) {
        Some(c) => base.join(clean(c, 70)),
        None => base,
    };
    let _parents = directories(&path, true)?;
    Ok(path)
}

// Keep each Windows directory in place while resolving its child. A junction
// selected in the native chooser is resolved there to its real destination.
pub(crate) fn directories(path: &Path, create: bool) -> Result<Vec<fs::File>, String> {
    use std::path::Component;
    if !path.is_absolute() || path.components().any(|c| match c {
        Component::ParentDir | Component::CurDir => true,
        Component::Normal(s) => s.to_str().is_none_or(|n| n.contains(':')),
        #[cfg(windows)]
        Component::Prefix(p) => !matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_) | std::path::Prefix::UNC(_, _) | std::path::Prefix::VerbatimUNC(_, _)),
        _ => false,
    }) {
        return Err("Choisissez un dossier de destination.".into());
    }
    let mut held = Vec::new();
    let mut ancestors: Vec<_> = path.ancestors().filter(|p| p.is_absolute()).collect();
    ancestors.reverse();
    for dir in ancestors {
        if create {
            match fs::create_dir(dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists && !dir.is_dir() => return Err("Dossier inaccessible.".into()),
                _ => {}
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
            use windows_sys::Win32::Storage::FileSystem::*;
            let handle = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(dir).map_err(|_| "Dossier inaccessible.")?;
            let metadata = handle.metadata().map_err(|_| "Dossier inaccessible.")?;
            if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err("Dossier inaccessible.".into());
            }
            held.push(handle);
        }
        #[cfg(not(windows))]
        {
            if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
                return Err("Dossier inaccessible.".into());
            }
            held.push(fs::File::open(dir).map_err(|_| "Dossier inaccessible.")?);
        }
    }
    Ok(held)
}

pub(crate) struct MediaFile {
    _directories: Vec<fs::File>,
    pub(crate) file: fs::File,
}

impl MediaFile {
    pub(crate) fn identity(&self) -> Result<String, String> {
        file_identity(&self.file).map_err(|_| "Ce fichier a été déplacé ou supprimé.".into())
    }

    pub(crate) fn length(&self) -> Result<u64, String> {
        self.file.metadata().map(|m| m.len()).map_err(|_| RESELECT.into())
    }

    fn matches_entry(self, entry: &Value) -> Result<Self, String> {
        if entry["fileIdentity"].as_str() != Some(self.identity()?.as_str())
            || entry["size"].as_u64() != Some(self.length()?) {
            return Err(RESELECT.into());
        }
        Ok(self)
    }
}

pub(crate) const RESELECT: &str = "Le fichier ne correspond plus à la sélection. Utilisez « Relocaliser le fichier » pour le sélectionner à nouveau.";

pub(crate) fn library_media(path: &Path, entry: &Value) -> Result<MediaFile, String> {
    checked_media(path).map_err(|_| RESELECT.to_string())?.matches_entry(entry)
}

pub(crate) fn checked_media(path: &Path) -> Result<MediaFile, String> {
    open_media(path, false)
}

const RECYCLE_ERROR: &str = "Windows n’a pas pu déplacer le fichier vers la corbeille.";

#[cfg(windows)]
fn dispose_handle(file: &fs::File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_DISPOSITION_INFO, FileDispositionInfo, SetFileInformationByHandle};
    let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
    if unsafe { SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo,
        (&disposition as *const FILE_DISPOSITION_INFO).cast(), size_of_val(&disposition) as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(windows)]
fn recycled_handle(file: &fs::File) -> bool {
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buffer = vec![0u16; 32768];
    let length = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), buffer.as_mut_ptr(), buffer.len() as u32, 0) } as usize;
    if length == 0 || length >= buffer.len() { return false; }
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..length]));
    let Some(sid) = path.parent() else { return false; };
    let Some(bin) = sid.parent() else { return false; };
    bin.file_name().is_some_and(|s| s.eq_ignore_ascii_case("$Recycle.Bin"))
        && bin.parent().is_some_and(|p| p.parent().is_none())
        && sid.file_name().is_some_and(|s| s.to_string_lossy().starts_with("S-1-"))
        && path.file_name().is_some_and(|s| s.to_string_lossy().starts_with("$R"))
}

#[cfg(windows)]
fn dispose_registered(path: &Path, entry: &Value) -> Result<(), String> {
    let file = open_media(path, true).map_err(|_| RESELECT.to_string())?.matches_entry(entry)?;
    dispose_handle(&file.file).map_err(|_| RECYCLE_ERROR.to_string())
}

#[cfg(windows)]
pub(crate) fn recycle_media(path: &Path, entry: &Value) -> Result<(), String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ};
    let chosen = library_media(path, entry)?;
    let identity = chosen.identity()?;
    let folder = path.parent().ok_or(RESELECT)?;
    let _parents = directories(folder, false)?;
    let ext = path.extension().and_then(|v| v.to_str()).ok_or(RESELECT)?;
    let stem = clean(path.file_stem().and_then(|v| v.to_str()).ok_or(RESELECT)?, 160);
    let alias = folder.join(format!("{stem} (4MAT-{}).{ext}", uuid::Uuid::new_v4()));
    // The shell recycles by pathname. Give it a new hard link, never the
    // library's name. It retains all streams and the original file identity.
    // Only the verified original handle can remove the library's link below.
    fs::hard_link(path, &alias).map_err(|_| RECYCLE_ERROR.to_string())?;
    drop(chosen);
    let perform = || -> Result<(), String> {
        let witness = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&alias).map_err(|_| RECYCLE_ERROR)?;
        if file_identity(&witness).ok().as_deref() != Some(&identity) { return Err(RESELECT.into()); }
        trash::delete(&alias).map_err(|_| RECYCLE_ERROR.to_string())?;
        if !recycled_handle(&witness) { return Err(RECYCLE_ERROR.into()); }
        drop(witness);
        dispose_registered(path, entry)
    };
    let result = perform();
    if result.is_err() {
        // On unsupported volumes the original stays in place. Only clear our
        // alias if we can still bind it to the recorded object.
        let _ = dispose_registered(&alias, entry);
    }
    result
}

#[cfg(not(windows))]
pub(crate) fn recycle_media(_path: &Path, _entry: &Value) -> Result<(), String> {
    Err(RECYCLE_ERROR.into())
}

fn open_media(path: &Path, _for_disposition: bool) -> Result<MediaFile, String> {
    let missing = "Ce fichier a été déplacé ou supprimé.";
    let incompatible = "Type de fichier incompatible.";
    let parents = directories(path.parent().ok_or(missing)?, false)?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(incompatible)?;
    if name.contains(':') || name.trim_end_matches([' ', '.']) != name {
        return Err(incompatible.into());
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        options.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if _for_disposition {
            options.access_mode(windows_sys::Win32::Foundation::GENERIC_READ | DELETE);
        }
    }
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        return Err(missing.into());
    }
    let mut file = options.open(path).map_err(|_| missing)?;
    let meta = file.metadata().map_err(|_| missing)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(incompatible.into());
        }
    }
    if !meta.is_file() || meta.len() < 12 { return Err(incompatible.into()); }
    let mut h = [0; 12];
    file.read_exact(&mut h).map_err(|_| incompatible)?;
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or_default().to_ascii_lowercase();
    if h.starts_with(b"MZ") { return Err(incompatible.into()); }
    let matches = match ext.as_str() {
        "mp4" | "m4a" => &h[4..8] == b"ftyp" && u32::from_be_bytes(h[..4].try_into().unwrap()) >= 8,
        "mkv" | "webm" => h.starts_with(&[0x1a,0x45,0xdf,0xa3]),
        "mp3" => h.starts_with(b"ID3") || (h[0] == 0xff && h[1] & 0xe6 == 0xe2),
        "wav" => matches!(&h[..4], b"RIFF" | b"RF64" | b"BW64") && &h[8..] == b"WAVE",
        "flac" => h.starts_with(b"fLaC"),
        _ => false,
    };
    if !matches { return Err(incompatible.into()); }
    Ok(MediaFile { _directories: parents, file })
}

pub fn personal_folder(path: &Path, private: &Path) -> Result<(), String> {
    let path =
        fs::canonicalize(path).map_err(|e| format!("Dossier de destination inaccessible. {e}"))?;
    let private = fs::canonicalize(private).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let inside = path.ancestors().any(|ancestor| {
        ancestor.as_os_str().to_string_lossy().to_lowercase()
            == private.as_os_str().to_string_lossy().to_lowercase()
    });
    #[cfg(not(windows))]
    let inside = path.starts_with(private);
    if inside {
        return Err("Choisissez un dossier personnel en dehors des données de 4MAT.".into());
    }
    Ok(())
}

pub(crate) fn basename(spec: &Value) -> String {
    let media = &spec["media"];
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let index = spec["index"]
        .as_u64()
        .map(|i| format!("{i:03}"))
        .unwrap_or_default();
    let tokens = [
        ("{titre}", media["title"].as_str().unwrap_or("Média")),
        (
            "{auteur}",
            media["author"].as_str().unwrap_or("Auteur inconnu"),
        ),
        ("{source}", media["source"].as_str().unwrap_or("Source")),
        ("{date}", date.as_str()),
        ("{index}", index.as_str()),
    ];
    let template = spec["naming"].as_str().unwrap_or("{titre}");
    let mut out = String::new();
    if spec["numbered"] == true && !index.is_empty() && !template.contains("{index}") {
        out.push_str(&format!("{index} - "));
    }
    let mut rest = template;
    while !rest.is_empty() {
        if let Some((token, value)) = tokens.iter().find(|(t, _)| rest.starts_with(t)) {
            out.push_str(value);
            rest = &rest[token.len()..];
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    clean(&out, 145)
}

pub fn validate_space(path: &Path, estimate: u64) -> Result<(), String> {
    if fs2::available_space(path).is_ok_and(|bytes| bytes < estimate) {
        return Err("Espace disque insuffisant dans le dossier choisi.".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Receipt {
    stage: PathBuf,
    pub target: PathBuf,
    pub(crate) length: u64,
    sha256: String,
    pub(crate) identity: String,
}

#[cfg(windows)]
fn file_identity(file: &fs::File) -> io::Result<String> {
    use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::GetFileInformationByHandle;
    let mut info = MaybeUninit::uninit();
    // The kernel fills this fixed-size structure while the file handle is open.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let i = unsafe { info.assume_init() };
    Ok(format!(
        "{:x}:{:x}:{:x}:{:x}:{:x}",
        i.dwVolumeSerialNumber,
        i.nFileIndexHigh,
        i.nFileIndexLow,
        i.ftCreationTime.dwHighDateTime,
        i.ftCreationTime.dwLowDateTime
    ))
}

#[cfg(unix)]
fn file_identity(file: &fs::File) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata()?;
    Ok(format!("{}:{}", meta.dev(), meta.ino()))
}

fn extension(spec: &Value) -> Result<&str, String> {
    let ext = spec["format"].as_str().ok_or("Format manquant.")?;
    if !matches!(ext, "mp4" | "mkv" | "webm" | "mp3" | "m4a" | "wav" | "flac") {
        return Err("Format inconnu.".into());
    }
    Ok(ext)
}

#[cfg(test)]
pub(crate) fn identity_at(path: &Path) -> io::Result<String> {
    file_identity(&fs::File::open(path)?)
}

pub(crate) fn identity_of(file: &fs::File) -> io::Result<String> {
    file_identity(file)
}

pub struct Prepared {
    pub receipt: Receipt,
    pub temp: tempfile::TempPath,
    _directories: Vec<fs::File>,
}

pub fn prepare(src: &Path, spec: &Value, cancel: &CancellationToken) -> Result<Prepared, String> {
    let folder = destination(spec)?;
    let held = directories(&folder, false)?;
    let ext = extension(spec)?;
    let mut input =
        fs::File::open(src).map_err(|e| format!("Fichier de travail inaccessible. {e}"))?;
    let size = input.metadata().map_err(|e| e.to_string())?.len();
    if size == 0 {
        return Err("Le fichier produit est vide.".into());
    }
    validate_space(&folder, size)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".4mat-")
        .suffix(".part")
        .tempfile_in(&folder)
        .map_err(|e| format!("Impossible d’écrire dans le dossier choisi. {e}"))?;
    let mut buffer = vec![0; 1024 * 1024];
    let mut hash = Sha256::new();
    loop {
        if cancel.is_cancelled() {
            return Err("Opération interrompue.".into());
        }
        let count = input.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        temp.write_all(&buffer[..count])
            .map_err(|e| format!("Écriture du média impossible. {e}"))?;
        hash.update(&buffer[..count]);
    }
    temp.as_file().sync_all().map_err(|e| e.to_string())?;
    let receipt = Receipt {
        stage: temp.path().into(),
        target: folder.join(format!("{}.{ext}", basename(spec))),
        length: size,
        sha256: format!("{:x}", hash.finalize()),
        identity: file_identity(temp.as_file()).map_err(|e| e.to_string())?,
    };
    Ok(Prepared {
        receipt,
        temp: temp.into_temp_path(),
        _directories: held,
    })
}

pub fn publish(
    mut prepared: Prepared,
    spec: &Value,
    mut record: impl FnMut(&Receipt) -> Result<(), String>,
) -> Result<PathBuf, String> {
    let ext = extension(spec)?;
    let folder = prepared
        .receipt
        .target
        .parent()
        .ok_or("Destination manquante.")?
        .to_owned();
    let base = basename(spec);
    // tempfile calls MoveFileExW directly. Its two paths must support lengths
    // above MAX_PATH even on systems without the global long-path opt-in.
    #[cfg(windows)]
    let native_folder = fs::canonicalize(&folder).map_err(|e| e.to_string())?;
    for index in 1..=10000 {
        let path = if index == 1 {
            prepared.receipt.target.clone()
        } else {
            folder.join(format!("{base} ({index}).{ext}"))
        };
        if path.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        prepared.receipt.target = path.clone();
        record(&prepared.receipt)?;
        // From here the SQLite journal owns this completed temporary. In particular,
        // leave it in place after a failed move so recovery can retry it safely.
        prepared.temp.disable_cleanup(true);
        #[cfg(windows)]
        let move_target = {
            let stage_name = prepared
                .receipt
                .stage
                .file_name()
                .ok_or("Destination manquante.")?;
            let mut native_temp = tempfile::TempPath::try_from_path(native_folder.join(stage_name))
                .map_err(|e| e.to_string())?;
            native_temp.disable_cleanup(true);
            prepared.temp = native_temp;
            native_folder.join(path.file_name().ok_or("Destination manquante.")?)
        };
        #[cfg(not(windows))]
        let move_target = &path;
        match prepared.temp.persist_noclobber(move_target) {
            Ok(()) => return Ok(path),
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => prepared.temp = e.path,
            Err(e) => return Err(format!("Impossible de finaliser le fichier. {}", e.error)),
        }
    }
    Err("Trop de fichiers portent déjà ce nom.".into())
}

fn matches_receipt(path: &Path, receipt: &Receipt) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    if !metadata.file_type().is_file() || metadata.len() != receipt.length {
        return Ok(false);
    }
    let mut file = fs::File::open(path)?;
    if file_identity(&file)? != receipt.identity {
        return Ok(false);
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()) == receipt.sha256)
}

pub fn recover(
    receipt: Receipt,
    spec: &Value,
    record: impl FnMut(&Receipt) -> Result<(), String>,
) -> Result<Option<PathBuf>, String> {
    let folder = receipt
        .target
        .parent()
        .ok_or("Dossier de publication inconnu.")?;
    let safe_stage = receipt
        .stage
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.starts_with(".4mat-") && s.ends_with(".part"));
    if !folder.is_absolute() || receipt.stage.parent() != Some(folder) || !safe_stage {
        return Err("Journal de publication illisible.".into());
    }
    // An unavailable removable disk must keep its receipt for a later retry.
    fs::read_dir(folder).map_err(|e| {
        format!("Reconnectez le dossier de destination pour vérifier le fichier. {e}")
    })?;
    if matches_receipt(&receipt.target, &receipt).map_err(|e| e.to_string())? {
        return Ok(Some(receipt.target));
    }
    if !matches_receipt(&receipt.stage, &receipt).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let mut temp =
        tempfile::TempPath::try_from_path(receipt.stage.clone()).map_err(|e| e.to_string())?;
    temp.disable_cleanup(true);
    let held = directories(folder, false)?;
    publish(Prepared { receipt, temp, _directories: held }, spec, record).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[cfg(windows)]
    #[test]
    fn a_replacement_between_recycling_and_final_unlink_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.wav");
        let mut a = b"RIFF\x26\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x40\x1f\x00\x00\x40\x1f\x00\x00\x01\x00\x08\x00data\x02\x00\x00\x00ab".to_vec();
        fs::write(&path, &a).unwrap();
        let entry = json!({"size":a.len(),"fileIdentity":identity_at(&path).unwrap()});
        let guard = library_media(&path,&entry).unwrap();
        let alias = dir.path().join("selected.wav");
        fs::hard_link(&path,&alias).unwrap();
        drop(guard);
        fs::rename(&path,dir.path().join("moved.wav")).unwrap();
        *a.last_mut().unwrap() = b'c';
        fs::write(&path,&a).unwrap();
        assert!(dispose_registered(&path,&entry).is_err());
        assert_eq!(fs::read(path).unwrap(),a);
        assert_eq!(*fs::read(alias).unwrap().last().unwrap(),b'b');
    }

    #[test]
    fn windows_names() {
        assert_eq!(clean("con.mp4.", 90), "_con.mp4");
        assert_eq!(clean("..", 90), "Média");
        assert_eq!(clean("A/B:C", 90), "A_B_C");
        assert_eq!(clean("x🎞🎞", 3), "x🎞");
        assert_eq!(clean("LPT¹", 90), "_LPT¹");
    }

    #[test]
    fn media_opening_checks_container_and_plain_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.mp4");
        fs::write(&path, "a harmless text fixture").unwrap();
        assert!(checked_media(&path).is_err());
        fs::write(&path, b"\0\0\0\x18ftypisom\0\0\0\0isommp42").unwrap();
        assert!(checked_media(&path).is_ok());
        for name in ["sample.txt", "note.lnk", "note.url"] {
            let other = dir.path().join(name);
            fs::copy(&path, &other).unwrap();
            assert!(checked_media(&other).is_err());
        }
        assert!(directories(&dir.path().join("unused/../other"), true).is_err());
        assert!(!dir.path().join("unused").exists());
    }
    #[cfg(windows)]
    #[test]
    fn publication_directory_cannot_be_replaced_during_copy_and_rename() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("folder");
        fs::create_dir(&chosen).unwrap();
        let held = directories(&chosen, false).unwrap();
        assert!(fs::rename(&chosen, root.path().join("other")).is_err());
        drop(held);
        fs::rename(&chosen, root.path().join("other")).unwrap();
    }
    #[test]
    fn collision_and_template() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("input");
        fs::write(&input, b"new media").unwrap();
        let spec = json!({"destination":dir.path(),"media":{"title":"{auteur}","author":"Z"},"naming":"{titre}","format":"mp4"});
        fs::write(dir.path().join("{auteur}.mp4"), b"original").unwrap();
        let staged = prepare(&input, &spec, &CancellationToken::new()).unwrap();
        let file = publish(staged, &spec, |_| Ok(())).unwrap();
        assert_eq!(file.file_name().unwrap(), "{auteur} (2).mp4");
        assert_eq!(
            fs::read(dir.path().join("{auteur}.mp4")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn destination_inside_app_data_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let private = root.path().join("app.fourmat.desktop");
        fs::create_dir_all(private.join("travail")).unwrap();
        assert!(personal_folder(&private, &private).is_err());
        assert!(personal_folder(&private.join("travail/../travail"), &private).is_err());
        assert!(personal_folder(root.path(), &private).is_ok());
    }

    #[test]
    fn refuses_insufficient_space_and_publishes_to_long_accented_paths() {
        let root = tempfile::tempdir().unwrap();
        let free = fs2::available_space(root.path()).unwrap();
        assert!(
            validate_space(root.path(), free.saturating_add(128 * 1024 * 1024 * 1024)).is_err()
        );
        let folder = root
            .path()
            .join("répertoire".repeat(12))
            .join("épisode".repeat(17));
        fs::create_dir_all(&folder).unwrap();
        let input = root.path().join("source");
        fs::write(&input, b"test").unwrap();
        let spec = json!({"destination":folder,"media":{"title":"Épisode : démo"},"format":"mp4"});
        let stage = prepare(&input, &spec, &CancellationToken::new()).unwrap();
        let file = publish(stage, &spec, |_| Ok(())).unwrap();
        assert!(file.to_string_lossy().encode_utf16().count() > 260);
        assert_eq!(fs::read(file).unwrap(), b"test");
    }
}
