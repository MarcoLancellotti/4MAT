use std::{io, path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
};
use tokio_util::sync::CancellationToken;

pub(super) fn command(tools: &crate::tools::Tools, exe: &Path) -> Command {
    let mut cmd = crate::tools::engine_command(exe,&tools.profile);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(
        windows_sys::Win32::System::Threading::CREATE_SUSPENDED
            | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    cmd
}

#[cfg(windows)]
mod windows_job {
    use std::{
        io,
        mem::{size_of, zeroed},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr,
    };
    use tokio::process::Child;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First,
                Thread32Next,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME},
        },
    };

    // The suspended child cannot start a downloader or runtime before it belongs to our job.
    // Dropping the last job handle terminates the whole tree, even if the application crashes.
    pub(super) fn attach(child: &Child) -> io::Result<OwnedHandle> {
        let process = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("Processus introuvable"))?;
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("Identifiant de processus absent"))?;
        unsafe {
            let raw = CreateJobObjectW(ptr::null(), ptr::null());
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
                || AssignProcessToJobObject(job.as_raw_handle(), process) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let raw = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if raw == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let snapshot = OwnedHandle::from_raw_handle(raw);
            let mut entry: THREADENTRY32 = zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut more = Thread32First(snapshot.as_raw_handle(), &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == pid {
                    let raw = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if raw.is_null() {
                        return Err(io::Error::last_os_error());
                    }
                    let thread = OwnedHandle::from_raw_handle(raw);
                    if ResumeThread(thread.as_raw_handle()) == u32::MAX {
                        return Err(io::Error::last_os_error());
                    }
                    return Ok(job);
                }
                more = Thread32Next(snapshot.as_raw_handle(), &mut entry);
            }
            Err(io::Error::other("Thread du composant introuvable"))
        }
    }
}

async fn stderr_tail(mut reader: impl AsyncRead + Unpin) -> io::Result<String> {
    let mut tail = Vec::new();
    let mut buf = [0; 4096];
    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > 16384 {
            tail.drain(..tail.len() - 16384);
        }
    }
    Ok(String::from_utf8_lossy(&tail).into_owned())
}

// Each line is bounded before allocation. JSON analysis and progress share the same process lifecycle.
async fn read_lines(
    mut reader: BufReader<impl AsyncRead + Unpin>,
    mut line: impl FnMut(&[u8]),
    limit: usize,
) -> io::Result<()> {
    let mut buf = Vec::new();
    loop {
        let block = reader.fill_buf().await?;
        if block.is_empty() {
            break;
        }
        let end = block.iter().position(|&b| b == b'\n');
        let len = end.unwrap_or(block.len());
        if buf.len() + len > limit {
            return Err(io::Error::other("Réponse trop volumineuse"));
        }
        buf.extend_from_slice(&block[..len]);
        if end.is_some() {
            line(&buf);
            buf.clear();
        }
        reader.consume(len + usize::from(end.is_some()));
    }
    if !buf.is_empty() {
        line(&buf);
    }
    Ok(())
}

pub(super) async fn run(
    cmd: Command,
    cancel: &CancellationToken,
    op: &str,
    limit: usize,
    line: impl FnMut(&[u8]),
) -> Result<(), String> {
    run_input(cmd,cancel,op,limit,None,line).await
}

pub(super) async fn run_input(
    mut cmd: Command,
    cancel: &CancellationToken,
    op: &str,
    limit: usize,
    input: Option<&str>,
    line: impl FnMut(&[u8]),
) -> Result<(), String> {
    if cancel.is_cancelled() {
        return Err("Opération annulée.".into());
    }
    crate::tools::guard_program(Path::new(cmd.as_std().get_program()))?;
    let _temp=crate::tools::isolated_temp(&mut cmd)?;
    if input.is_some() {cmd.stdin(Stdio::piped());}
    let mut child = cmd.spawn().map_err(|e| {
        format!("{op} impossible à démarrer ({e}). Vérifiez les composants dans les réglages.")
    })?;
    #[cfg(windows)]
    let job =
        windows_job::attach(&child).map_err(|e| format!("Impossible de superviser {op} ({e})."))?;
    let out = child
        .stdout
        .take()
        .ok_or("Sortie du composant indisponible.")?;
    let err = child
        .stderr
        .take()
        .ok_or("Diagnostic du composant indisponible.")?;
    let stdin=child.stdin.take();
    let send=async {
        if let (Some(mut pipe),Some(input))=(stdin,input) {
            pipe.write_all(input.as_bytes()).await?;
            pipe.shutdown().await?;
        }
        io::Result::Ok(())
    };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        output = async { tokio::try_join!(read_lines(BufReader::new(out), line, limit), stderr_tail(err), child.wait(),send) } => Some(output),
    };
    #[cfg(windows)]
    drop(job);
    match result {
        None => {
            let _ = child.kill().await;
            Err("Opération annulée.".into())
        }
        Some(Err(e)) => Err(format!("{op} interrompu ({e}).")),
        Some(Ok(((), _, status,()))) if status.success() => Ok(()),
        Some(Ok(((), stderr, status,()))) => Err(format!(
            "{} ({op}, code {}).",
            classify(&stderr),
            status.code().unwrap_or(-1)
        )),
    }
}

pub(super) fn classify(error: &str) -> &'static str {
    let s = error.to_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| s.contains(part));
    if has(&[
        "no space left",
        "not enough space",
        "disk full",
        "errno 28",
        "winerror 112",
    ]) {
        "Espace disque insuffisant"
    } else if has(&["permission denied", "access is denied", "winerror 5"]) {
        "Écriture refusée dans le dossier de travail"
    } else if has(&[
        "private video",
        "video is private",
        "private account",
        "private content",
    ]) {
        "Ce contenu est privé"
    } else if has(&["drm", "encrypted media"]) {
        "Ce contenu est protégé par DRM"
    } else if has(&[
        "not available in your country",
        "not available from your location",
        "geo-restricted",
        "geographic",
        "geo restricted",
        "blocked in your country",
    ]) {
        "Ce contenu est indisponible dans votre région"
    } else if has(&["your ip address is blocked", "this ip address is blocked"]) {
        "La plateforme refuse l’accès à cette publication depuis cette adresse IP"
    } else if has(&[
        "sign in",
        "login",
        "log in",
        "members-only",
        "authentication",
        "confirm your age",
        "registered users",
    ]) {
        "Cette source demande une connexion"
    } else if has(&[
        "404",
        "410 gone",
        "been removed",
        "been deleted",
        "does not exist",
    ]) {
        "Ce contenu a été supprimé ou déplacé"
    } else if has(&["requested format is not available", "no compatible formats"]) {
        "La piste choisie a changé. Relancez l’analyse pour choisir un format disponible"
    } else if has(&[
        "unsupported url",
        "no video formats",
        "does not contain any",
        "no video could be found",
    ]) {
        "Cette source ou ce type de média est incompatible"
    } else if has(&["unusual extension"]) || (has(&["extracted extension"]) && has(&["unusual"])) {
        "Le moteur a refusé une extension de fichier inhabituelle"
    } else if has(&[
        "403",
        "429",
        "timeout",
        "timed out",
        "connection",
        "temporarily",
        "unable to download",
        "network",
        "http error 5",
    ]) {
        "TEMPORAIRE: Source temporairement inaccessible. Réessayez plus tard"
    } else if has(&["unknown encoder", "encoder not found"]) {
        "Encodeur absent. Vérifiez la distribution de FFmpeg dans les réglages"
    } else if has(&[
        "invalid data",
        "moov atom",
        "corrupt",
        "error while decoding",
    ]) {
        "Les données média reçues sont illisibles ou incomplètes"
    } else {
        "Le composant n’a pas pu traiter ce média"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_errors_identify_specific_refusals() {
        assert_eq!(
            classify("ERROR: [TikTok] Your IP address is blocked from accessing this post"),
            "La plateforme refuse l’accès à cette publication depuis cette adresse IP"
        );
        assert_eq!(
            classify("ERROR: The extracted extension ('IRZXSOY') is unusual and will be skipped"),
            "Le moteur a refusé une extension de fichier inhabituelle"
        );
    }
}
