//! External media tools run locally. Only structured metadata leaves this module.
mod html5;
pub(crate) mod network;
mod process;
mod proxy;
mod progress;
pub(crate) use progress::TransferRate;
mod render;
pub(crate) mod thumbnails;
#[cfg(test)]
mod tests;

use crate::tools::Tools;
use process::{command, run};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{process::Command, sync::Semaphore};
use tokio_util::sync::CancellationToken;
use url::Url;

type Progress = Arc<dyn Fn(Value) + Send + Sync>;
const PAGE_SIZE: usize = 40;
const UNKNOWN: &str = "unknown";
const UNAVAILABLE: &str =
    "Cette sélection n’est plus disponible. Relancez l’analyse ou choisissez un autre profil.";

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

fn web_url(raw: &str) -> Result<Url, String> {
    if raw.len() > 32768 || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Le lien contient des caractères interdits.".into());
    }
    let url = Url::parse(raw).map_err(|_| "Lien invalide. Saisissez une adresse HTTP ou HTTPS.")?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Seuls les liens HTTP ou HTTPS sans identifiants sont acceptés.".into());
    }
    Ok(url)
}

fn engine(tools: &Tools, proxy:&proxy::Proxy) -> Command {
    let mut cmd = command(tools, &tools.ytdlp);
    cmd.env("http_proxy",proxy.endpoint()).env("https_proxy",proxy.endpoint())
        .env("all_proxy",proxy.endpoint()).args(["--downloader","native"]).args([
        "--ignore-config",
        "--no-cache-dir",
        "--no-plugin-dirs",
        "--no-remote-components",
        "--no-js-runtimes",
        "--js-runtimes",
    ])
    .arg(format!("deno:{}", tools.deno.display()))
    .arg("--ffmpeg-location")
    .arg(&tools.ffmpeg)
    .args([
        "--no-color",
        "--encoding",
        "utf-8",
        "--socket-timeout",
        "18",
        "--retries",
        "2",
        "--fragment-retries",
        "2",
        "--extractor-retries",
        "1",
        "--abort-on-unavailable-fragments",
        "--xff",
        "never",
    ])
    .env_remove("PYTHONPATH")
    .env_remove("FFREPORT");
    cmd
}

async fn json_command(cmd: Command, cancel: &CancellationToken, op: &str) -> Result<Value, String> {
    json_input(cmd,cancel,op,None).await
}
async fn json_input(cmd: Command, cancel: &CancellationToken, op: &str, input:Option<&str>) -> Result<Value, String> {
    let mut data = Vec::new();
    let mut too_large = false;
    process::run_input(cmd, cancel, op, 32 << 20, input, |line| {
        if data.len() + line.len() + 1 <= 32 << 20 {
            data.extend_from_slice(line);
            data.push(b'\n');
        } else {
            too_large = true;
        }
    })
    .await?;
    if too_large {
        return Err("Les métadonnées dépassent la limite de lecture.".into());
    }
    serde_json::from_slice(&data).map_err(|_| format!("Réponse JSON de {op} illisible."))
}

fn image_url(v: &Value) -> Option<&str> {
    v["thumbnail"]
        .as_str()
        .filter(|s| web_url(s).is_ok())
        .or_else(|| {
            v["thumbnails"]
                .as_array()?
                .iter()
                .rev()
                .filter_map(|t| t["url"].as_str())
                .find(|url| web_url(url).is_ok())
        })
}

fn usable_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 150
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn media_format(v: &Value) -> Option<Value> {
    let ext = text(v, "ext");
    let id = text(v, "format_id");
    if !usable_id(id)
        || v["has_drm"] == true
        || matches!(ext, "mhtml" | "jpg" | "jpeg" | "png" | "webp" | "gif")
        || !matches!(text(v, "protocol"), "" | "http" | "https" | "m3u8" | "m3u8_native" | "http_dash_segments" | "http_dash_segments_generator")
    {
        return None;
    }
    if let Some(raw) = v["url"].as_str() {
        web_url(raw).ok()?;
    }
    let audio_only = matches!(
        ext,
        "mp3" | "m4a" | "aac" | "opus" | "ogg" | "flac" | "wav" | "weba"
    );
    let vcodec = v["vcodec"]
        .as_str()
        .unwrap_or(if audio_only { "none" } else { UNKNOWN });
    let acodec = v["acodec"].as_str().unwrap_or(UNKNOWN);
    if vcodec == "none" && acodec == "none" {
        return None;
    }
    Some(json!({
        "id":id, "ext":ext, "vcodec":vcodec, "acodec":acodec, "height":v["height"], "fps":v["fps"],
        "width":v["width"], "language":v["language"], "size":v.get("filesize").filter(|x| x.is_number()).unwrap_or(&v["filesize_approx"]),
        "estimated":!v["filesize"].is_number() && v["filesize_approx"].is_number(),
        "bitrate":v["tbr"], "audioBitrate":v["abr"],
        "audioTrack":(acodec!="none").then_some(id),
        "audioLabel":(acodec!="none").then(|| v["format_note"].as_str().filter(|s|!s.is_empty()).unwrap_or(id))
    }))
}

fn normalize(v: &Value, raw: &str, page: u32) -> Result<Value, String> {
    if v["is_live"] == true
        || matches!(
            text(v, "live_status"),
            "is_live" | "is_upcoming" | "post_live"
        )
    {
        return Err("Ce direct n’est pas disponible en vidéo à la demande.".into());
    }
    match text(v, "availability") {
        "private" => return Err("Ce contenu est privé.".into()),
        "needs_auth" | "subscriber_only" | "premium_only" => {
            return Err("Cette source demande une connexion.".into());
        }
        _ => {}
    }
    let url = web_url(raw)?;
    let generic = text(v, "extractor_key").eq_ignore_ascii_case("generic");
    let source = if generic {
        url.host_str().unwrap_or("HTTP")
    } else {
        v["extractor_key"].as_str().unwrap_or("HTTP")
    };
    let id = if generic {
        raw
    } else {
        v["id"].as_str().unwrap_or(raw)
    };
    let poster = |v:&Value| image_url(v).filter(|s|network::allowed_secondary(&url,s)).map(|s|{network::remember_image(&url,s);s.to_owned()});
    let mut media = json!({"url":raw,"id":id,"source":source,"title":v["title"].as_str().unwrap_or("Média sans titre"),
        "author":v["uploader"].as_str().or_else(|| v["artist"].as_str()).or_else(|| v["creator"].as_str()),
        "thumbnail":poster(v),"duration":v["duration"],"date":v["upload_date"],"formats":[]});
    if let Some(entries) = v["entries"].as_array() {
        let start = (page as usize - 1) * PAGE_SIZE;
        media["entries"] = Value::Array(entries.iter().take(PAGE_SIZE).enumerate().map(|(i,e)| {
            let link = ["webpage_url","url","original_url"].into_iter().filter_map(|k| e[k].as_str())
                .find(|s| *s!=raw && network::allowed_secondary(&url,s))
                .or_else(|| {
                    // Generic HTML5 collections can advertise each embedded video only through formats.
                    let ff=e["formats"].as_array()?;
                    if ff.len()!=1 {return None;}
                    ff[0]["url"].as_str().filter(|s| *s!=raw && network::allowed_secondary(&url,s))
                });
            json!({"id":e["id"], "url":link.unwrap_or(""),"title":e["title"].as_str().unwrap_or("Entrée indisponible"),
                "index":e["playlist_index"].as_u64().unwrap_or((start+i+1) as u64),"thumbnail":poster(e)})
        }).collect());
        media["count"] = v["playlist_count"].clone();
        media["hasMore"] = json!(entries.len() > PAGE_SIZE);
        media["page"] = json!(page);
        return Ok(media);
    }
    let formats = match v["formats"].as_array() {
        Some(ff) => ff.iter().filter_map(media_format).collect::<Vec<_>>(),
        None => media_format(v).into_iter().collect(),
    };
    if formats.is_empty() {
        let drm = v["has_drm"] == true
            || v["formats"]
                .as_array()
                .is_some_and(|fs| fs.iter().any(|f| f["has_drm"] == true));
        return Err(if drm {
            "Ce contenu est protégé par DRM."
        } else {
            "Aucune piste vidéo ou audio compatible n’a été trouvée."
        }
        .into());
    }
    media["formats"] = Value::Array(formats);
    if let Some(chapters) = v["chapters"].as_array() {
        media["chapters"] = chapters
            .iter()
            .take(2000)
            .filter(|c| c["start_time"].is_number() && c["end_time"].is_number())
            .map(|c| json!({"title":c["title"], "start":c["start_time"], "end":c["end_time"]}))
            .collect();
    }
    Ok(media)
}

pub async fn analyze(
    tools: &Tools,
    url: &str,
    page: u32,
    cancel: CancellationToken,
) -> Result<Value, String> {
    let (media, direct) = resolve(tools, url, page, cancel).await?;
    if page == 1 && direct.is_none() && reusable(&media) {
        let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        recent.retain(|(when, _, entry)| when.elapsed() < FRESH && entry["url"] != url);
        if recent.len() >= 16 { recent.pop_front(); }
        recent.push_back((Instant::now(), tools.ytdlp.clone(), media.clone()));
    }
    Ok(media)
}

// Keep only normalized metadata. yt-dlp resolves the transfer URL again for each track.
static RECENT: Mutex<VecDeque<(Instant, PathBuf, Value)>> = Mutex::new(VecDeque::new());
const FRESH: Duration = Duration::from_secs(90);

fn youtube_permalink(media: &Value, url: &Url) -> bool {
    let id = text(media, "id");
    if !text(media, "source").eq_ignore_ascii_case("youtube")
        || id.len() != 11 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c,b'-'|b'_'))
        || url.scheme() != "https" || url.port().is_some() || url.fragment().is_some() {
        return false;
    }
    match url.host_str() {
        Some("youtube.com" | "www.youtube.com" | "m.youtube.com") => {
            url.path() == "/watch" && url.query().is_some_and(|q| q.strip_prefix("v=") == Some(id))
        }
        Some("youtu.be") => url.query().is_none() && url.path().strip_prefix('/') == Some(id),
        _ => false,
    }
}

fn reusable(media: &Value) -> bool {
    let Ok(url) = web_url(text(media, "url")) else { return false; };
    if url.fragment().is_some() || media.get("entries").is_some() {
        return false;
    }
    let file = url.path().rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(ext.to_ascii_lowercase().as_str(), "mp4"|"webm"|"mkv"|"mov"|"mp3"|"aac"|"m4a"|"flac"|"wav"|"ogg"|"opus")
    });
    // Generic playlists, changing manifests and embedded/signed streams need full revalidation.
    let direct = file && url.query().is_none() && media["id"] == media["url"];
    (direct || youtube_permalink(media, &url)) && media.to_string().len() <= 512 * 1024
}

fn take_recent(engine: &Path, spec: &Value) -> Option<Value> {
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    recent.retain(|(when, _, _)| when.elapsed() < FRESH);
    let index = recent.iter().position(|(_, tool, media)| tool == engine && media["url"] == spec["url"] && media["id"] == spec["media"]["id"])?;
    recent.remove(index).map(|(_, _, media)| media)
}

pub fn output_preview(media: &Value, spec: &Value) -> Result<Value, String> {
    let tracks = render::select(media, spec)?;
    let video = (spec["kind"] == "video").then_some(tracks[0]);
    let audio = tracks.last().filter(|a| text(a, "acodec") != "none");
    let size = tracks.iter().try_fold(0u64, |sum, t| sum.checked_add(t["size"].as_u64().filter(|n| *n > 0)?));
    let conversion = video.is_none() || (spec["profile"] == "compatible" && (
        video.is_some_and(|v| {
            let codec = text(v, "vcodec").split('.').next().unwrap_or("");
            !matches!(codec, ""|"unknown"|"h264"|"avc1"|"avc3")
                || v["pixelFormat"].as_str().is_some_and(|p| !matches!(p, "yuv420p"|"yuvj420p"))
        }) || audio.is_some_and(|a| !matches!(text(a,"acodec").split('.').next().unwrap_or(""), ""|"unknown"|"aac"|"mp4a"))
    ));
    Ok(json!({"height":video.map(|v| &v["height"]), "width":video.map(|v| &v["width"]),
        "size":size,"estimated":tracks.iter().any(|t| t["estimated"] == true),"conversion":conversion}))
}

async fn resolve(
    tools: &Tools,
    url: &str,
    page: u32,
    cancel: CancellationToken,
) -> Result<(Value, Option<html5::Verified>), String> {
    let source = web_url(url)?;
    crate::tools::guard_program(&tools.ffmpeg)?;
    network::addresses(Some(&source), &source).await?;
    let proxy=proxy::Proxy::start(source.clone()).await?;
    let page = page.max(1);
    let start = (u64::from(page) - 1) * PAGE_SIZE as u64 + 1;
    let mut cmd = engine(tools,&proxy);
    cmd.args([
        "--dump-single-json",
        "--skip-download",
        "--flat-playlist",
        "--lazy-playlist",
        "--playlist-items",
    ])
    .arg(format!("{start}:{}", start + PAGE_SIZE as u64))
    .args(["--batch-file", "-"]);
    let analysis = async {
        let raw = json_input(cmd, &cancel, "yt-dlp", Some(url)).await?;
        let mut media = normalize(&raw, url, page)?;
        let single_format = media["formats"]
            .as_array()
            .filter(|f| f.len() == 1)
            .and_then(|f| {
                let id = text(&f[0], "id");
                raw["formats"]
                    .as_array()
                    .and_then(|available| available.iter().find(|r| text(r, "format_id") == id))
                    .or_else(|| (text(&raw, "format_id") == id).then_some(&raw))
            });
        if text(&raw, "extractor_key").eq_ignore_ascii_case("HTML5MediaEmbed") {
            if let Some(format) = single_format.filter(|f| {
                matches!(text(f, "protocol"), "" | "http" | "https")
                    && f["fragments"].is_null()
                    && f["manifest_url"].is_null()
            }) {
                let opaque = html5::opaque_extension(text(format, "ext"));
                if opaque || text(format, "ext").eq_ignore_ascii_case("mp4") {
                    match html5::inspect(tools, format, &source, &cancel).await {
                        Ok((direct, data)) => {
                            media["duration"] =
                                json!(text(&data["format"], "duration").parse::<f64>().ok());
                            media["formats"][0]["ext"] = json!("mp4");
                            apply_probe(&mut media, &data);
                            return Ok((media, opaque.then_some(direct)));
                        }
                        Err(e) if opaque || cancel.is_cancelled() => return Err(e),
                        Err(_) => {} // A named MP4 can still use the ordinary extractor pipeline.
                    }
                }
            }
        }
        if media.get("entries").is_none()
            && text(&raw, "extractor_key").eq_ignore_ascii_case("generic")
        {
            let is_manifest = raw["formats"].as_array().is_some_and(|fs| {
                fs.iter().any(|f| {
                    text(f, "protocol").starts_with("m3u8") || text(f, "protocol").contains("dash")
                })
            });
            let single_file =
                media["formats"].as_array().is_some_and(|fs| fs.len() == 1) && !is_manifest;
            if single_file || (is_manifest && !media["duration"].is_number()) {
                let mut probe = command(tools, &tools.ffprobe);
                let address=if single_file {
                    single_format.and_then(|f| f["url"].as_str()).unwrap_or(url)
                }else{url};
                network::addresses(Some(&source), &web_url(address)?).await?;
                probe.env("http_proxy",proxy.endpoint()).env("https_proxy",proxy.endpoint())
                    .args(["-tls_verify","1"]);
                probe.args([
                    "-v",
                    "error",
                    "-rw_timeout",
                    "8000000",
                    "-protocol_whitelist",
                    "http,https,tcp,tls,crypto,httpproxy",
                    "-format_whitelist",
                    render::REMOTE_FORMATS,
                    "-show_streams",
                    "-show_format",
                    "-of",
                    "json",
                    "-/i",
                    "pipe:0",
                ]);
                let scan = tokio::time::timeout(
                    Duration::from_secs(18),
                    json_input(probe, &cancel, "ffprobe",Some(address)),
                )
                .await;
                let data = scan.ok().and_then(Result::ok).unwrap_or(Value::Null);
                if cancel.is_cancelled() {
                    return Err("Opération annulée.".into());
                }
                if let Some(seconds) = text(&data["format"], "duration")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && *v > 0.0)
                {
                    media["duration"] = json!(seconds);
                }
                if is_manifest && !media["duration"].is_number() {
                    return Err("La durée à la demande de ce flux ne peut pas être confirmée. Les directs sont exclus.".into());
                }
                if single_file {
                    apply_probe(&mut media, &data);
                }
            }
        }
        Ok((media, None))
    };
    tokio::time::timeout(Duration::from_secs(100), analysis)
        .await
        .map_err(|_| "TEMPORAIRE: Le délai maximal d’analyse est dépassé.".to_string())?
}

fn apply_probe(media: &mut Value, data: &Value) {
    let Some(streams) = data["streams"].as_array() else {
        return;
    };
    let video = streams
        .iter()
        .find(|s| text(s, "codec_type") == "video" && s["disposition"]["attached_pic"] != 1);
    let audio = streams.iter().find(|s| text(s, "codec_type") == "audio");
    let format = &mut media["formats"][0];
    format["vcodec"] = json!(
        video
            .and_then(|s| s["codec_name"].as_str())
            .unwrap_or("none")
    );
    format["acodec"] = json!(
        audio
            .and_then(|s| s["codec_name"].as_str())
            .unwrap_or("none")
    );
    if let Some(v) = video {
        format["height"] = v["height"].clone();
        format["width"] = v["width"].clone();
        format["pixelFormat"] = v["pix_fmt"].clone();
        if let Some((n, d)) = text(v, "avg_frame_rate").split_once('/') {
            if let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>()) {
                if d > 0.0 {
                    format["fps"] = json!(n / d);
                }
            }
        }
    }
    if let Ok(size) = text(&data["format"], "size").parse::<u64>() {
        format["size"] = json!(size);
        format["estimated"] = json!(false);
    }
    // Audio alternatives inside a file share its download id. Their stream indices select
    // the exact track, including commentary tracks in the same language.
    let variants: Vec<_> = streams
        .iter()
        .filter(|s| text(s, "codec_type") == "audio")
        .filter_map(|s| {
            let index = s["index"].as_u64()?;
            let mut item = format.clone();
            item["language"] = json!(s["tags"]["language"].as_str().filter(|l| *l != "und"));
            item["acodec"] = s["codec_name"].clone();
            item["audioTrack"] = json!(format!("{}:{index}", text(format, "id")));
            item["audioIndex"] = json!(index);
            item["audioDefault"] = json!(s["disposition"]["default"] == 1);
            let name = ["title", "handler_name"]
                .iter()
                .filter_map(|k| s["tags"][*k].as_str())
                .find(|name| !name.is_empty() && *name != "SoundHandler");
            item["audioLabel"] = json!(
                name.map(|name| format!("Piste {index} · {name}"))
                    .unwrap_or_else(|| format!("Piste {index}"))
            );
            item["audioBitrate"] =
                json!(text(s, "bit_rate").parse::<f64>().ok().map(|n| n / 1000.0));
            Some(item)
        })
        .collect();
    if !variants.is_empty() {
        media["formats"] = Value::Array(variants);
    } else {
        format["audioTrack"] = Value::Null;
        format["audioLabel"] = Value::Null;
    }
}

async fn fetch_track(
    tools: &Tools,
    media: &Value,
    track: &Value,
    slot: usize,
    dir: &Path,
    cancel: &CancellationToken,
    rate: u64,
    tracks: &Mutex<Vec<progress::Track>>,
    progress: &Progress,
) -> Result<PathBuf, String> {
    let id = text(track, "id");
    if !usable_id(id) {
        return Err(UNAVAILABLE.into());
    }
    use sha2::{Digest, Sha256};
    let fingerprint = format!("{:x}", Sha256::digest(id.as_bytes()));
    let name = format!("track-{slot}-{}.media", &fingerprint[..24]);
    let track_count = tracks.lock().unwrap_or_else(|e| e.into_inner()).len();
    let fragments = if rate == 0 { 8 / track_count } else { 1 };
    let filter = if web_url(text(media, "url")).is_ok_and(|url| youtube_permalink(media, &url)) {
        format!("!is_live & id = {}", text(media, "id"))
    } else {
        "!is_live".to_string()
    };
    let proxy=proxy::Proxy::start(web_url(text(media,"url"))?).await?;
    let mut cmd = engine(tools,&proxy);
    cmd.current_dir(dir).args(["--no-playlist","--match-filter",&filter,"--no-simulate","--quiet","--progress","--newline",
        "--progress-delta","0.2","--progress-template","download:4MAT:%(progress.{downloaded_bytes,total_bytes,total_bytes_estimate,fragment_index,fragment_count,speed})j",
        "--print","after_move:4MATFILE:%(filepath)j","--fixup","never","--continue","--part","--no-overwrites",
        "--concurrent-fragments"]).arg(fragments.to_string()).arg("-f").arg(id).arg("-o").arg(&name);
    if rate > 0 {
        cmd.arg("--limit-rate").arg(format!("{rate}K"));
    } else {
        cmd.args(["--buffer-size", "64K", "--no-resize-buffer"]);
    }
    cmd.args(["--batch-file", "-"]);
    let previous = tokio::fs::metadata(dir.join(format!("{name}.part")))
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    if previous > 0 {
        let mut tracks = tracks.lock().unwrap_or_else(|e| e.into_inner());
        tracks[slot].resuming();
        progress(progress::event(&tracks));
    }
    let mut produced = false;
    process::run_input(cmd, cancel, "yt-dlp", 65536, Some(text(media,"url")), |line| {
        if let Some(payload) = line.strip_prefix(b"4MATFILE:") {
            produced = serde_json::from_slice::<String>(payload)
                .ok()
                .is_some_and(|p| Path::new(&p).file_name() == Path::new(&name).file_name());
        }
        let mut tracks = tracks.lock().unwrap_or_else(|e| e.into_inner());
        if tracks[slot].update(line, previous) {
            progress(progress::event(&tracks));
        }
    })
    .await?;
    if !produced {
        return Err("La source a changé ou est devenue un direct. Relancez l’analyse.".into());
    }
    let path = dir.join(name);
    let size = tokio::fs::metadata(&path)
        .await
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)
        .ok_or("Le transfert n’a produit aucune piste lisible.")?
        .len();
    let mut tracks = tracks.lock().unwrap_or_else(|e| e.into_inner());
    tracks[slot].finish(size);
    progress(progress::event(&tracks));
    Ok(path)
}

pub async fn download(
    tools: &Tools,
    spec: &Value,
    dir: &Path,
    cancel: CancellationToken,
    progress: Progress,
    processing: Arc<Semaphore>,
    covers: &thumbnails::Cache,
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("Dossier temporaire inaccessible ({e})."))?;
    let mut contents = tokio::fs::read_dir(dir).await.map_err(|e| e.to_string())?;
    let fresh_job = contents.next_entry().await.map_err(|e| e.to_string())?.is_none();
    let cached = fresh_job.then(|| take_recent(&tools.ytdlp, spec)).flatten();
    let (media, direct) = if let Some(media) = cached {
        (media, None)
    } else {
        progress(json!({"state":"analyzing","detail":"Vérification de la source…"}));
        resolve(tools, text(spec, "url"), 1, cancel.clone()).await?
    };
    if media.get("entries").is_some() {
        return Err("Sélectionnez des vidéos de la collection avant le téléchargement.".into());
    }
    if let Some(old) = spec["media"]["id"].as_str() {
        if !old.is_empty() && old != text(&media, "id") {
            return Err("L’identité de cette source a changé. Relancez l’analyse.".into());
        }
    }
    let tracks = render::select(&media, spec)?;
    let rate = spec["rateLimit"].as_u64().unwrap_or(0);
    progress(json!({"state":"downloading","detail":"Récupération des pistes…"}));
    let files = if let Some(direct) = &direct {
        vec![
            direct
                .download(tools, dir, &cancel, &progress, rate)
                .await?,
        ]
    } else {
        let stats = Mutex::new(tracks.iter().map(|t| progress::Track::new(t)).collect());
        let fetch = |slot: usize| {
            fetch_track(
                tools,
                &media,
                tracks[slot],
                slot,
                dir,
                &cancel,
                rate,
                &stats,
                &progress,
            )
        };
        if rate == 0 && tracks.len() == 2 {
            // Both futures own their child process and its job, which stop on drop.
            let (video, audio) = tokio::try_join!(fetch(0), fetch(1))?;
            vec![video, audio]
        } else {
            let mut files = Vec::new();
            for slot in 0..tracks.len() {
                files.push(fetch(slot).await?);
            }
            files
        }
    };
    progress(json!({"state":"processing","detail":"En attente du traitement média…"}));
    let _permit = tokio::select! {
        _=cancel.cancelled()=>return Err("Opération annulée.".into()),
        permit=processing.acquire()=>permit.map_err(|_|"Traitement arrêté.")?,
    };
    render::finish(
        tools, spec, &media, &tracks, &files, dir, &cancel, &progress, covers,
    )
    .await
}
