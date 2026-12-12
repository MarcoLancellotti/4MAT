use super::*;
use tokio::io::AsyncWriteExt;

const FILE_FORMATS: &str = "mov,matroska,webm,avi,mpeg,mpegts,mpegvideo,flv,ogg,wav,mp3,aac,flac,aiff,asf,ac3,eac3,h264,hevc,av1,amr,ape,mjpeg,loas,mpc,mpc8,au,wv,nut";
pub(super) const REMOTE_FORMATS: &str = "hls,dash,mov,matroska,webm,avi,mpeg,mpegts,mpegvideo,flv,ogg,wav,mp3,aac,flac,aiff,asf,ac3,eac3,h264,hevc,av1,amr,ape,mjpeg,loas,mpc,mpc8,au,wv,nut";

fn muxable(codec: &str, format: &str, video: bool) -> bool {
    let c = codec.split('.').next().unwrap_or(codec);
    if matches!(c, "none" | "unknown") {
        return true;
    }
    match (format, video) {
        ("mkv", _) => true,
        ("webm", true) => matches!(c, "vp8" | "vp9" | "vp08" | "vp09" | "av01" | "av1"),
        ("webm", false) => matches!(c, "opus" | "vorbis"),
        ("mp4", true) => matches!(
            c,
            "avc1"
                | "avc3"
                | "h264"
                | "h265"
                | "hevc"
                | "hev1"
                | "hvc1"
                | "mpeg4"
                | "mp4v"
                | "av1"
                | "av01"
                | "vp9"
                | "vp09"
        ),
        ("mp4", false) => matches!(
            c,
            "aac" | "mp4a" | "mp3" | "ac3" | "ac-3" | "eac3" | "ec-3" | "alac" | "opus" | "flac"
        ),
        _ => false,
    }
}

fn rank(f: &Value, audio: bool) -> (u64, u64, u64) {
    let n = |key: &str| (f[key].as_f64().unwrap_or(0.0) * 100.0) as u64;
    if audio {
        (
            u64::from(text(f, "vcodec") == "none"),
            n("audioBitrate"),
            n("bitrate"),
        )
    } else {
        (n("height"), n("fps"), n("bitrate"))
    }
}

pub(super) fn select<'a>(media: &'a Value, spec: &Value) -> Result<Vec<&'a Value>, String> {
    let ff = media["formats"].as_array().ok_or(UNAVAILABLE)?;
    let kind = text(spec, "kind");
    let format = text(spec, "format");
    let profile = text(spec, "profile");
    let language = spec["language"].as_str().filter(|s| !s.is_empty());
    let track = spec["audioTrack"].as_str().filter(|s| !s.is_empty());
    let audio_ok = |f: &&Value| {
        language.is_none_or(|lang| text(f, "language") == lang)
            && track.is_none_or(|key| f["audioTrack"].as_str().unwrap_or(text(f, "id")) == key)
    };
    if kind == "audio" && matches!(format, "mp3" | "m4a" | "wav" | "flac") {
        let best = ff
            .iter()
            .filter(|f| text(f, "acodec") != "none")
            .filter(audio_ok)
            .max_by_key(|f| {
                (
                    f["audioDefault"] == true,
                    rank(f, true),
                    std::cmp::Reverse(f["audioIndex"].as_u64()),
                )
            });
        return best
            .map(|a| vec![a])
            .ok_or_else(|| "Aucune piste audio disponible pour cette sélection.".into());
    }
    if kind != "video"
        || !matches!(format, "mp4" | "mkv" | "webm")
        || !matches!(profile, "compatible" | "source")
    {
        return Err("Profil de sortie inconnu.".into());
    }
    if profile == "compatible" && format != "mp4" {
        return Err("Le profil compatible nécessite une sortie MP4.".into());
    }
    let can_keep = |f: &Value, video: bool| {
        profile == "compatible"
            || muxable(
                text(f, if video { "vcodec" } else { "acodec" }),
                format,
                video,
            )
    };
    let mut videos: Vec<_> = ff
        .iter()
        .filter(|f| {
            text(f, "vcodec") != "none"
                && can_keep(f, true)
                && spec["height"]
                    .as_u64()
                    .is_none_or(|h| f["height"].as_u64() == Some(h))
        })
        .collect();
    videos.sort_by_key(|f| {
        (
            rank(f, false),
            f["audioDefault"] == true,
            std::cmp::Reverse(f["audioIndex"].as_u64()),
        )
    });
    let has_audio = ff.iter().any(|f| text(f, "acodec") != "none");
    let best_audio = ff
        .iter()
        .filter(|f| text(f, "acodec") != "none" && can_keep(f, false))
        .filter(audio_ok)
        .max_by_key(|f| rank(f, true));
    for v in videos.into_iter().rev() {
        if text(v, "acodec") != "none" && can_keep(v, false) && audio_ok(&v) {
            return Ok(vec![v]);
        }
        if let Some(a) = best_audio {
            if a["id"] == v["id"] {
                return Ok(vec![a]);
            }
            return Ok(vec![v, a]);
        }
        if !has_audio && language.is_none() && track.is_none() {
            return Ok(vec![v]);
        }
    }
    Err(format!(
        "{UNAVAILABLE} Le format MKV peut conserver davantage de codecs."
    ))
}

async fn probe(tools: &Tools, path: &Path, cancel: &CancellationToken) -> Result<Value, String> {
    let mut cmd = command(tools, &tools.ffprobe);
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FILE_FORMATS,
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        "-i",
    ])
    .arg(path);
    json_command(cmd, cancel, "ffprobe").await
}

fn stream<'a>(probe: &'a Value, kind: &str) -> Option<&'a Value> {
    probe["streams"]
        .as_array()?
        .iter()
        .find(|s| text(s, "codec_type") == kind && s["disposition"]["attached_pic"] != 1)
}

fn audio_stream<'a>(
    probe: &'a Value,
    language: Option<&str>,
    index: Option<u64>,
) -> Result<Option<&'a Value>, String> {
    let streams = probe["streams"]
        .as_array()
        .ok_or("En-tête de piste illisible.")?;
    let audio: Vec<_> = streams
        .iter()
        .filter(|s| text(s, "codec_type") == "audio")
        .collect();
    if let Some(index) = index {
        return audio
            .iter()
            .find(|s| s["index"].as_u64() == Some(index))
            .copied()
            .map(Some)
            .ok_or_else(|| "La piste audio sélectionnée a changé. Relancez l’analyse.".into());
    }
    if let Some(lang) = language {
        if let Some(s) = audio.iter().find(|s| s["tags"]["language"] == lang) {
            return Ok(Some(*s));
        }
        // A dedicated language track can have no container language or an ISO-639-2 code.
        if audio.len() > 1 {
            return Err("La langue demandée ne figure plus dans ce fichier.".into());
        }
    }
    Ok(audio.first().copied())
}

fn clean(s: &str) -> String {
    crate::private_links::public_text(s).chars().filter(|c| !c.is_control()).take(2000).collect()
}
fn escaped_metadata(text: &str) -> String {
    clean(text)
        .chars()
        .flat_map(|c| {
            let prefix = matches!(c, '\\' | '=' | ';' | '#').then_some('\\');
            prefix.into_iter().chain(std::iter::once(c))
        })
        .collect()
}

async fn chapters(media: &Value, dir: &Path) -> Option<PathBuf> {
    let list = media["chapters"].as_array()?;
    let mut lines = String::from(";FFMETADATA1\n");
    for c in list {
        let (Some(a), Some(b)) = (c["start"].as_f64(), c["end"].as_f64()) else {
            continue;
        };
        if a < 0.0 || b <= a {
            continue;
        }
        lines.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            (a * 1000.0).round() as u64,
            (b * 1000.0).round() as u64,
            escaped_metadata(text(c, "title"))
        ));
    }
    if lines == ";FFMETADATA1\n" {
        return None;
    }
    let path = dir.join("chapters.ffmeta");
    tokio::fs::write(&path, lines).await.ok()?;
    Some(path)
}

pub(super) async fn cover(
    tools: &Tools,
    image: &str,
    dir: &Path,
    cancel: &CancellationToken,
) -> Option<PathBuf> {
    let url = web_url(image).ok()?;
    let source = super::network::known_local_image(image).then(||url.clone());
    let mut response = super::network::cover_response(source.as_ref(),url).await?;
    if response.content_length().is_some_and(|n| n > 4 << 20) {
        return None;
    }
    let original = dir.join("picture.input");
    let mut file = tokio::fs::File::create(&original).await.ok()?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.ok()? {
        size += chunk.len();
        if size > 4 << 20 {
            return None;
        }
        file.write_all(&chunk).await.ok()?;
    }
    file.flush().await.ok()?;
    drop(file);
    let pic = dir.join("cover.jpg");
    let mut cmd = command(tools, &tools.ffmpeg);
    cmd.args([
        "-nostdin",
        "-y",
        "-v",
        "error",
        "-max_pixels",
        "16777216",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "jpeg_pipe,png_pipe,webp_pipe,gif,mjpeg",
        "-i",
    ])
    .arg(original)
    .args([
        "-frames:v",
        "1",
        "-vf",
        "scale=w='min(iw,800)':h='min(ih,800)':force_original_aspect_ratio=decrease",
        "-c:v",
        "mjpeg",
    ])
    .arg(&pic);
    run(cmd, cancel, "FFmpeg", 8192, |_| {}).await.ok()?;
    Some(pic)
}

fn input(cmd: &mut Command, path: &Path) {
    cmd.args([
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        FILE_FORMATS,
        "-noautorotate",
        "-i",
    ])
    .arg(path);
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn finish(
    tools: &Tools,
    spec: &Value,
    media: &Value,
    tracks: &[&Value],
    files: &[PathBuf],
    dir: &Path,
    cancel: &CancellationToken,
    progress: &Progress,
    covers: &thumbnails::Cache,
) -> Result<PathBuf, String> {
    let mut scans = Vec::new();
    for f in files {
        scans.push(probe(tools, f, cancel).await?);
    }
    let ext = text(spec, "format");
    let want_video = text(spec, "kind") == "video";
    let compatible = want_video && ext == "mp4" && text(spec, "profile") == "compatible";
    let video = if want_video {
        Some(stream(&scans[0], "video").ok_or("La piste vidéo attendue est absente.")?)
    } else {
        None
    };
    let ai = files.len() - 1;
    let audio = audio_stream(
        &scans[ai],
        spec["language"].as_str().filter(|s| !s.is_empty()),
        tracks[ai]["audioIndex"].as_u64(),
    )?;
    let expected_audio = !want_video
        || tracks.len() > 1
        || !matches!(text(tracks[ai], "acodec"), "unknown" | "none");
    if audio.is_none() && expected_audio {
        return Err("La piste audio attendue est absente. Relancez l’analyse.".into());
    }
    if let Some(height) = spec["height"].as_u64().filter(|_| want_video) {
        if video.and_then(|v| v["height"].as_u64()) != Some(height) {
            return Err(UNAVAILABLE.into());
        }
    }
    let vc = video.map(|v| text(v, "codec_name")).unwrap_or("none");
    let ac = audio.map(|v| text(v, "codec_name")).unwrap_or("none");
    if want_video && !compatible && (!muxable(vc, ext, true) || !muxable(ac, ext, false)) {
        return Err("Ces codecs ne peuvent pas être conservés dans le conteneur demandé. Choisissez MKV ou MP4 compatible.".into());
    }
    let recode_video = compatible
        && (vc != "h264"
            || video.is_some_and(|v| !matches!(text(v, "pix_fmt"), "yuv420p" | "yuvj420p")));
    let audio_encoder = match ext {
        "mp3" => "libmp3lame",
        "m4a" => "aac",
        "wav" => match &spec["bitDepth"] {
            v if v.is_null() || v.as_u64() == Some(16) => "pcm_s16le",
            v if v.as_u64() == Some(24) => "pcm_s24le",
            _ => return Err("Choisissez une profondeur WAV de 16 ou 24 bits.".into()),
        },
        "flac" => "flac",
        "mp4" if compatible && ac != "aac" => "aac",
        _ => "copy",
    };
    let converting = recode_video || (audio.is_some() && audio_encoder != "copy");
    let detail = if converting {
        "Conversion des pistes…"
    } else {
        "Assemblage des pistes…"
    };
    progress(json!({"state":"processing","detail":detail}));
    let output = dir.join(format!("result.{ext}"));
    let mut cmd = command(tools, &tools.ffmpeg);
    cmd.args([
        "-y",
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-abort_on",
        "empty_output_stream",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    for path in files {
        input(&mut cmd, path);
    }
    let meta = if matches!(ext, "mp4" | "m4a" | "mkv" | "webm" | "mp3") {
        chapters(media, dir).await
    } else {
        None
    };
    if let Some(path) = &meta {
        cmd.args(["-f", "ffmetadata", "-protocol_whitelist", "file", "-i"])
            .arg(path);
    }
    if let Some(v) = video {
        cmd.arg("-map").arg(format!(
            "0:{}",
            v["index"].as_u64().ok_or("Indice vidéo absent.")?
        ));
        if recode_video {
            cmd.args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p",
            ]);
        } else {
            cmd.args(["-c:v", "copy"]);
        }
    }
    if let Some(a) = audio {
        cmd.arg("-map").arg(format!(
            "{ai}:{}",
            a["index"].as_u64().ok_or("Indice audio absent.")?
        ));
        cmd.args(["-c:a", audio_encoder]);
        if ext == "flac" {
            let level = match &spec["compression"] {
                v if v.is_null() => 5,
                v => v
                    .as_u64()
                    .filter(|n| *n <= 12)
                    .ok_or("Choisissez un niveau de compression FLAC de 0 à 12.")?,
            };
            cmd.arg("-compression_level").arg(level.to_string());
        }
        if matches!(audio_encoder, "libmp3lame" | "aac") {
            let bitrate = if want_video {
                192
            } else {
                spec["bitrate"].as_u64().unwrap_or(192)
            };
            if !(32..=320).contains(&bitrate) {
                return Err("Le débit audio doit être compris entre 32 et 320 kbit/s.".into());
            }
            cmd.arg("-b:a").arg(format!("{bitrate}k"));
        }
    }
    cmd.args(["-map_metadata", "-1", "-map_metadata:s", "-1", "-map_chapters"])
        .arg(if meta.is_some() {
            files.len().to_string()
        } else {
            "-1".into()
        });
    for (field, key) in [("title", "title"), ("artist", "author"), ("date", "date")] {
        let value = clean(text(media, key));
        if !value.is_empty() {
            cmd.arg("-metadata").arg(format!("{field}={value}"));
        }
    }
    if let Some(lang) = audio.and_then(|s| s["tags"]["language"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 15 && s.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-')) {
        cmd.arg("-metadata:s:a:0").arg(format!("language={lang}"));
    }
    if matches!(ext, "m4a" | "mp4") {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.arg(&output);
    let duration = text(
        &scans[if want_video { 0 } else { ai }]["format"],
        "duration",
    )
    .parse::<f64>()
    .ok()
    .or_else(|| media["duration"].as_f64())
    .filter(|seconds| seconds.is_finite() && *seconds > 0.0);
    run(cmd,cancel,"FFmpeg",8192,|line|{
        if let Some(us)=line.strip_prefix(b"out_time_us=").and_then(|b|std::str::from_utf8(b).ok()).and_then(|s|s.trim().parse::<i64>().ok()) {
            let percent = duration.map(|seconds| (us.max(0) as f64 / seconds / 10_000.0).min(99.0));
            progress(json!({"state":"processing","detail":detail,"percent":percent,"estimated":percent.is_some()}));
        }
    }).await?;
    let mut result = output.clone();
    if matches!(ext, "mp4" | "m4a" | "mp3" | "flac")
        && (media["thumbnail"].is_string() || spec["media"]["thumbnail"].is_string())
    {
        let image = spec["media"]["thumbnail"].as_str().unwrap_or_else(|| text(media, "thumbnail"));
        let mut picture = covers.source(tools, image, cancel).await;
        if picture.is_none() && image != text(media,"thumbnail") {
            picture = covers.source(tools, text(media,"thumbnail"), cancel).await;
        }
        if let Some(pic) = picture {
            let with_cover = dir.join(format!("result-cover.{ext}"));
            let mut add = command(tools, &tools.ffmpeg);
            add.args(["-nostdin", "-v", "error", "-y"]);
            input(&mut add, &output);
            add.args([
                "-protocol_whitelist",
                "file",
                "-format_whitelist",
                "jpeg_pipe,mjpeg",
                "-i",
            ])
            .arg(pic)
            .args([
                "-map",
                "0",
                "-map",
                "1:v:0",
                "-c",
                "copy",
                "-map_metadata",
                "0",
                "-map_chapters",
                "0",
            ])
            .arg(format!("-disposition:v:{}", usize::from(want_video)))
            .arg("attached_pic");
            if matches!(ext, "mp4" | "m4a") {
                add.args(["-movflags", "+faststart"]);
            }
            add.arg(&with_cover);
            if run(add, cancel, "FFmpeg", 8192, |_| {}).await.is_ok() {
                result = with_cover;
            }
        }
    }
    progress(json!({"state":"processing","detail":"Vérification du fichier…"}));
    let checked = verify(
        tools,
        &result,
        ext,
        video,
        audio,
        recode_video,
        audio_encoder,
        cancel,
    )
    .await;
    let measured = match checked {
        Err(_) if result != output && !cancel.is_cancelled() => {
            result = output;
            verify(
                tools,
                &result,
                ext,
                video,
                audio,
                recode_video,
                audio_encoder,
                cancel,
            )
            .await?
        }
        result => result?,
    };
    tokio::fs::write(dir.join("result.json"), measured.to_string())
        .await
        .map_err(|e| format!("Écriture des propriétés finales impossible ({e})."))?;
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
async fn verify(
    tools: &Tools,
    path: &Path,
    ext: &str,
    video: Option<&Value>,
    audio: Option<&Value>,
    recode: bool,
    audio_encoder: &str,
    cancel: &CancellationToken,
) -> Result<Value, String> {
    let probe = probe(tools, path, cancel).await?;
    let container = text(&probe["format"], "format_name");
    let expected = match ext {
        "mp4" | "m4a" => "mov",
        "mkv" | "webm" => "matroska",
        other => other,
    };
    if !container.split(',').any(|s| s == expected)
        || text(&probe["format"], "size").parse::<u64>().unwrap_or(0) == 0
    {
        return Err("Le fichier produit ne correspond pas au conteneur demandé.".into());
    }
    let actual_v = stream(&probe, "video");
    let actual_a = stream(&probe, "audio");
    let wanted_v = video.map(|v| {
        if recode {
            "h264"
        } else {
            text(v, "codec_name")
        }
    });
    let wanted_a = audio.map(|a| match audio_encoder {
        "copy" => text(a, "codec_name"),
        "libmp3lame" => "mp3",
        codec => codec,
    });
    if actual_v.map(|v| text(v, "codec_name")) != wanted_v
        || actual_a.map(|a| text(a, "codec_name")) != wanted_a
        || actual_v.map(|v| (&v["width"], &v["height"]))
            != video.map(|v| (&v["width"], &v["height"]))
    {
        return Err("Les pistes du fichier produit ne correspondent pas au profil demandé.".into());
    }
    let mut read = command(tools, &tools.ffmpeg);
    read.args(["-nostdin", "-v", "error", "-xerror"]);
    input(&mut read, path);
    if let Some(v) = actual_v {
        read.arg("-map").arg(format!("0:{}", v["index"]));
    }
    if actual_a.is_some() {
        read.args(["-map", "0:a:0"]);
    }
    read.args(["-t", "0.25", "-f", "null", "-"]);
    run(read, cancel, "Vérification FFmpeg", 8192, |_| {}).await?;
    Ok(json!({"height":actual_v.and_then(|v|v["height"].as_u64()),
        "duration":text(&probe["format"],"duration").parse::<f64>().ok().filter(|v|v.is_finite() && *v>0.0)}))
}
