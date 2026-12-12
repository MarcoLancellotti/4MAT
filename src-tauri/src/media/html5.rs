//! Some HTML5 players publish a single MP4 whose CDN path ends in an opaque token.
//! Inspect the bytes independently of that name. Source URLs and headers stay in this process.
use super::*;
use reqwest::{Client, Response, StatusCode, header, redirect};
use tokio::io::AsyncWriteExt;
use tokio::time::Instant;

const PREFIX: usize = 256 * 1024;
const MAX_INDEX: usize = 2 * 1024 * 1024;
const INVALID: &str = "La ressource HTML5 ne contient pas une vidéo MP4 vérifiable.";

pub(super) fn opaque_extension(ext: &str) -> bool {
    matches!(ext, "" | "unknown_video")
        || (ext.len() >= 6
            && ext.len() <= 128
            && ext
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && ext
                .bytes()
                .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
}

fn redirect_allowed(from: &Url, to: &Url) -> bool {
    web_url(to.as_str()).is_ok()
        && from.host_str() == to.host_str()
        && (from.scheme() == to.scheme()
            && from.port_or_known_default() == to.port_or_known_default()
            || from.scheme() == "http"
                && to.scheme() == "https"
                && !super::network::same_private_origin(from,from)
                && to.port_or_known_default() == Some(443))
}

pub(super) struct Verified {
    client: Client,
    url: Url,
    prefix: Vec<u8>,
    size: Option<u64>,
}

fn request_error(error: reqwest::Error) -> String {
    if error.is_redirect() {
        return "La redirection du média HTML5 sort du domaine autorisé.".into();
    }
    "TEMPORAIRE: La connexion au média HTML5 a été interrompue.".into()
}

fn valid_status(status: StatusCode) -> Result<(), String> {
    match status.as_u16() {
        200 | 206 => Ok(()),
        401 | 403 => Err("Le serveur refuse l’accès à cette vidéo HTML5.".into()),
        404 | 410 => Err("Ce média HTML5 a été supprimé ou déplacé.".into()),
        429 | 500..=599 => {
            Err("TEMPORAIRE: Le serveur du média HTML5 est temporairement indisponible.".into())
        }
        _ => Err(format!(
            "Le serveur du média HTML5 a répondu HTTP {}.",
            status.as_u16()
        )),
    }
}

fn validate_mime(response: &Response) -> Result<(), String> {
    if let Some(value) = response.headers().get(header::CONTENT_TYPE) {
        let mime = value
            .to_str()
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if !matches!(
            mime.as_str(),
            "video/mp4"
                | "application/mp4"
                | "video/quicktime"
                | "application/octet-stream"
                | "binary/octet-stream"
        ) {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

impl Verified {
    async fn get(&self, range: Option<(u64, usize)>) -> Result<Response, String> {
        let mut req = self
            .client
            .get(self.url.clone())
            .header(header::ACCEPT_ENCODING, "identity");
        if let Some((start, len)) = range {
            let end = start.checked_add(len as u64 - 1).ok_or(INVALID)?;
            req = req.header(header::RANGE, format!("bytes={start}-{end}"));
        }
        let resp = req.send().await.map_err(request_error)?;
        valid_status(resp.status())?;
        validate_mime(&resp)?;
        Ok(resp)
    }

    async fn sample(&self, start: u64, cap: usize) -> Result<(Vec<u8>, Option<u64>), String> {
        let mut response = self.get(Some((start, cap))).await?;
        let size = if response.status() == StatusCode::PARTIAL_CONTENT {
            let (span, total) = response
                .headers()
                .get(header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("bytes "))
                .and_then(|s| s.split_once('/'))
                .ok_or(INVALID)?;
            let (first, last) = span.split_once('-').ok_or(INVALID)?;
            let last = last.parse::<u64>().map_err(|_| INVALID)?;
            let total = total.parse::<u64>().map_err(|_| INVALID)?;
            if first.parse::<u64>() != Ok(start) || last < start || last >= total {
                return Err(INVALID.into());
            }
            Some(total)
        } else if start == 0 {
            response.content_length()
        } else {
            return Err("Le serveur ne permet pas de lire l’index de ce MP4.".into());
        };
        let mut out = Vec::new();
        while out.len() < cap {
            let Some(chunk) = response.chunk().await.map_err(request_error)? else {
                break;
            };
            out.extend_from_slice(&chunk[..chunk.len().min(cap - out.len())]);
        }
        Ok((out, size))
    }

    pub(super) async fn download(
        &self,
        tools: &Tools,
        dir: &Path,
        cancel: &CancellationToken,
        progress: &Progress,
        limit: u64,
    ) -> Result<PathBuf, String> {
        let work = async {
            let path = dir.join("track-html5.media.part");
            let restarting = tokio::fs::metadata(&path).await.is_ok_and(|m| m.len() > 0);
            let detail = if restarting {
                "Reprise depuis le début de la vidéo HTML5."
            } else {
                "Téléchargement de la vidéo HTML5…"
            };
            progress(json!({"state":"downloading","bytes":0,"total":self.size,"detail":detail}));
            let mut response = self.get(None).await?;
            if response.status() != StatusCode::OK {
                return Err("Le serveur a renvoyé un fichier partiel.".into());
            }
            if self
                .size
                .zip(response.content_length())
                .is_some_and(|(before, now)| before != now)
            {
                return Err(UNAVAILABLE.into());
            }
            let total = response.content_length().or(self.size);
            let mut file = tokio::fs::File::create(&path)
                .await
                .map_err(|e| format!("Écriture du média temporaire impossible ({e})."))?;
            let began = Instant::now();
            let mut bytes = 0u64;
            let mut posted = began;
            while let Some(chunk) = response.chunk().await.map_err(request_error)? {
                let block_size = if limit == 0 {
                    chunk.len().max(1)
                } else {
                    16 * 1024
                };
                for block in chunk.chunks(block_size) {
                    let first = bytes == 0;
                    if bytes < self.prefix.len() as u64 {
                        let start = bytes as usize;
                        let count = block.len().min(self.prefix.len() - start);
                        if self.prefix[start..start + count] != block[..count] {
                            return Err(UNAVAILABLE.into());
                        }
                    }
                    bytes = bytes.checked_add(block.len() as u64).ok_or(INVALID)?;
                    if total.is_some_and(|t| bytes > t) {
                        return Err(UNAVAILABLE.into());
                    }
                    if limit > 0 {
                        let goal = Duration::from_secs_f64(bytes as f64 / (limit as f64 * 1024.0));
                        tokio::time::sleep_until(began + goal).await;
                    }
                    file.write_all(block)
                        .await
                        .map_err(|e| format!("Écriture du média temporaire impossible ({e})."))?;
                    if first
                        || posted.elapsed() >= Duration::from_millis(200)
                        || total == Some(bytes)
                    {
                        let speed = bytes as f64 / began.elapsed().as_secs_f64().max(0.001);
                        progress(
                            json!({"state":"downloading","bytes":bytes,"total":total,"speed":speed,"eta":total.map(|t|(t-bytes)as f64/speed),"detail":detail}),
                        );
                        posted = Instant::now();
                    }
                }
            }
            if bytes < self.prefix.len() as u64 || total.is_some_and(|t| t != bytes) {
                return Err("Le fichier HTML5 reçu est incomplet.".into());
            }
            file.flush().await.map_err(|e| e.to_string())?;
            drop(file);
            let data = probe_mp4(tools, &path, cancel).await?;
            check_video(&data)?;
            // This verified staging file is published only after the normal render and decode checks.
            Ok(path)
        };
        tokio::select! {biased;_=cancel.cancelled()=>Err("Opération annulée.".into()),done=work=>done}
    }
}

fn check_video(probe: &Value) -> Result<(), String> {
    let timed = text(&probe["format"], "duration")
        .parse::<f64>()
        .is_ok_and(|v| v.is_finite() && v > 0.0);
    let video = probe["streams"].as_array().is_some_and(|ss| {
        ss.iter().any(|s| {
            text(s, "codec_type") == "video"
                && s["disposition"]["attached_pic"] != 1
                && !matches!(text(s, "codec_name"), "" | "unknown" | "mjpeg" | "png")
                && s["width"].as_u64().unwrap_or(0) > 0
                && s["height"].as_u64().unwrap_or(0) > 0
        })
    });
    if !timed
        || !video
        || !text(&probe["format"], "format_name")
            .split(',')
            .any(|s| s == "mp4")
    {
        return Err(INVALID.into());
    }
    Ok(())
}

async fn probe_mp4(
    tools: &Tools,
    path: &Path,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    let mut cmd = command(tools, &tools.ffprobe);
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        "-i",
    ])
    .arg(path);
    json_command(cmd, cancel, "ffprobe").await
}

// Walk the top-level ISO BMFF boxes. A trailing movie index can be fetched with a second
// bounded range, without allocating a sparse file the size of the video.
fn box_at(bytes: &[u8], at: usize) -> Option<(&[u8], u64)> {
    let b = bytes.get(at..)?;
    let mut size = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as u64;
    let kind = b.get(4..8)?;
    if size == 1 {
        size = u64::from_be_bytes(b.get(8..16)?.try_into().ok()?);
        if size < 16 {
            return None;
        }
    }
    if size < 8 {
        return None;
    }
    Some((kind, size))
}

pub(super) async fn inspect(
    tools: &Tools,
    format: &Value,
    source: &Url,
    cancel: &CancellationToken,
) -> Result<(Verified, Value), String> {
    let url = web_url(text(format, "url"))?;
    let mut headers = header::HeaderMap::new();
    for (name, key) in [
        (header::USER_AGENT, "User-Agent"),
        (header::REFERER, "Referer"),
    ] {
        if let Some(value) = format["http_headers"][key]
            .as_str()
            .filter(|s| s.len() <= 2048 && !s.chars().any(char::is_control))
        {
            let origin;
            let value = if key == "Referer" {
                let Ok(referer)=web_url(value) else {continue};
                if referer.origin()!=source.origin() {continue}
                origin=format!("{}/",referer.origin().ascii_serialization());
                &origin
            } else {value};
            if let Ok(value) = header::HeaderValue::from_str(value) {
                headers.insert(name, value);
            }
        }
    }
    let policy = redirect::Policy::custom(|hop| {
        if hop.previous().len() <= 4
            && hop
                .previous()
                .last()
                .is_some_and(|from| redirect_allowed(from, hop.url()))
        {
            hop.follow()
        } else {
            hop.error("Redirection refusée")
        }
    });
    // Redirects are restricted to the same host; its connection addresses remain pinned.
    let client = super::network::client_for(Some(source), &url).await?
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(18))
        .referer(false)
        .redirect(policy)
        .default_headers(headers)
        .build()
        .map_err(request_error)?;
    let mut direct = Verified {
        client,
        url,
        prefix: Vec::new(),
        size: None,
    };
    let read = async {
        let (prefix, total) = direct.sample(0, PREFIX).await?;
        let (kind, ftyp_size) = box_at(&prefix, 0).ok_or(INVALID)?;
        if kind != b"ftyp" || ftyp_size < 16 || ftyp_size > prefix.len() as u64 {
            return Err(INVALID.into());
        }
        let mut offset = ftyp_size;
        let mut sample = prefix.clone();
        loop {
            let index = usize::try_from(offset).map_err(|_| INVALID)?;
            let Some((kind, size)) = box_at(&prefix, index) else {
                break;
            };
            let end = offset.checked_add(size).ok_or(INVALID)?;
            if kind == b"moov" && end <= prefix.len() as u64 {
                break;
            }
            if end > prefix.len() as u64 {
                let next = if kind == b"moov" { offset } else { end };
                if total.is_some_and(|n| next >= n) {
                    return Err(INVALID.into());
                }
                let (tail, tail_total) = direct.sample(next, MAX_INDEX).await?;
                if total.zip(tail_total).is_some_and(|(a, b)| a != b) {
                    return Err(UNAVAILABLE.into());
                }
                sample.truncate(ftyp_size as usize);
                sample.extend_from_slice(&tail);
                break;
            }
            offset = end;
        }
        let tmp = tempfile::NamedTempFile::new().map_err(|e| e.to_string())?;
        tokio::fs::write(tmp.path(), sample)
            .await
            .map_err(|e| e.to_string())?;
        let mut data = probe_mp4(tools, tmp.path(), cancel)
            .await
            .map_err(|_| INVALID)?;
        check_video(&data)?;
        // ffprobe saw a bounded sample. Only the server knows the full object's byte count.
        data["format"]["size"] = json!(total.map(|n| n.to_string()));
        direct.prefix = prefix.into_iter().take(4096).collect();
        direct.size = total;
        Ok((direct, data))
    };
    tokio::select! {biased;_=cancel.cancelled()=>Err("Opération annulée.".into()),done=tokio::time::timeout(Duration::from_secs(25),read)=>done.map_err(|_|"TEMPORAIRE: Délai de lecture de l’index HTML5 dépassé.".to_string())?}
}
