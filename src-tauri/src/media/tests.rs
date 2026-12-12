use super::*;
async fn download(tools: &Tools, spec: &Value, dir: &Path, cancel: CancellationToken, progress: Progress, processing: Arc<Semaphore>) -> Result<PathBuf,String> {
    let cache = thumbnails::Cache::new(dir);
    super::download(tools,spec,dir,cancel,progress,processing,&cache).await
}
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

#[test]
fn urls_preserve_queries_and_exclude_other_schemes() {
    let signed = "https://example.test/video?asset=12%2F9&token=x+y";
    let media = normalize(
        &json!({"extractor_key":"Generic","formats":[{"format_id":"http","ext":"mp4"}]}),
        signed,
        1,
    )
    .unwrap();
    assert_eq!(media["url"], signed);
    assert_eq!(media["id"], signed);
    for bad in [
        "file:///C:/sample.mp4",
        "javascript:alert(1)",
        "https://name:pw@example.com",
        "https://example.com/\n-o",
    ] {
        assert!(web_url(bad).is_err());
    }
}

#[test]
fn format_selection_keeps_height_language_and_container() {
    let media = json!({"formats":[
        {"id":"v","height":1080,"vcodec":"avc1.4d001f","acodec":"none"},
        {"id":"web","height":720,"vcodec":"vp9","acodec":"none"},
        {"id":"a","language":"fr","vcodec":"none","acodec":"mp4a.40.2"},
        {"id":"b","language":"en","vcodec":"none","acodec":"opus"}
    ]});
    let mut spec = json!({"kind":"video","profile":"source","format":"webm","language":"en"});
    let selected = render::select(&media, &spec).unwrap();
    assert_eq!(selected[0]["id"], "web");
    assert_eq!(selected[1]["id"], "b");
    spec["height"] = json!(1080);
    assert!(render::select(&media, &spec).is_err());
    spec["format"] = json!("mkv");
    spec["language"] = json!("fr");
    assert_eq!(render::select(&media, &spec).unwrap()[1]["id"], "a");
    spec["language"] = json!("es");
    assert!(render::select(&media, &spec).is_err());
}

#[test]
fn playlists_live_drm_and_missing_metadata() {
    let entries: Vec<_> = (41..=81)
        .map(|i| json!({"url":format!("https://example.org/v/{i}"),"title":format!("Clip {i}")}))
        .collect();
    let media = normalize(
        &json!({"entries":entries,"playlist_count":82}),
        "https://example.org/p",
        2,
    )
    .unwrap();
    assert_eq!(media["entries"].as_array().unwrap().len(), 40);
    assert_eq!(media["entries"][0]["index"], 41);
    assert_eq!(media["hasMore"], true);
    assert_eq!(media["count"], 82);
    for input in [
        json!({"is_live":true}),
        json!({"availability":"private"}),
        json!({"formats":[{"has_drm":true}]}),
    ] {
        assert!(normalize(&input, "https://sample.test/v", 1).is_err());
    }
    let format =
        media_format(&json!({"format_id":"v","ext":"mp4","filesize_approx":8217})).unwrap();
    assert_eq!(format["estimated"], true);
    assert!(media_format(&json!({"format_id":"0+best","ext":"mp4"})).is_none());
}

#[test]
fn piste_precise_prime_sur_le_debit_et_la_piste_combinee() {
    let media = json!({"formats":[
        {"id":"combined","vcodec":"h264","acodec":"aac","language":"fr","audioTrack":"combined","height":1080},
        {"id":"main","vcodec":"none","acodec":"aac","language":"fr","audioTrack":"main","audioBitrate":192},
        {"id":"notes","vcodec":"none","acodec":"aac","language":"fr","audioTrack":"notes","audioBitrate":64}
    ]});
    let mut spec = json!({"kind":"video","format":"mp4","profile":"compatible","language":"fr","audioTrack":"notes"});
    let selection = render::select(&media, &spec).unwrap();
    assert_eq!(selection.len(), 2);
    assert_eq!(selection[0]["id"], "combined");
    assert_eq!(selection[1]["id"], "notes");
    spec["kind"] = json!("audio");
    spec["format"] = json!("wav");
    assert_eq!(render::select(&media, &spec).unwrap()[0]["id"], "notes");
    spec["audioTrack"] = json!("removed");
    assert!(render::select(&media, &spec).is_err());
}

#[test]
fn progress_uses_real_bytes_and_never_promotes_a_task_to_finished() {
    let mut tracks = [
        progress::Track::new(&json!({"size":100})),
        progress::Track::new(&json!({"size":900})),
    ];
    assert!(!tracks[0].update(b"unstructured", 0));
    assert!(tracks[0].update(br#"4MAT:{"downloaded_bytes":50,"speed":5}"#, 0));
    let event = progress::event(&tracks);
    assert_eq!(event["bytes"], 50);
    assert_eq!(event["percent"], 5.0);
    assert_eq!(event["eta"], 190.0);
    tracks[0].finish(100);
    assert!(tracks[1].update(br#"4MAT:{"downloaded_bytes":450}"#, 0));
    assert_eq!(progress::event(&tracks)["percent"], 55.0);
    tracks[1].finish(900);
    assert_eq!(progress::event(&tracks)["state"], "downloading");
    assert_eq!(progress::event(&tracks)["percent"], 100.0);
    let mut unknown = [progress::Track::default(), progress::Track::default()];
    unknown[1].update(br#"4MAT:{"downloaded_bytes":51}"#, 0);
    assert!(progress::event(&unknown)["percent"].is_null());
    unknown[1].update(
        br#"4MAT:{"downloaded_bytes":51,"fragment_index":1,"fragment_count":4}"#,
        0,
    );
    let partial = progress::event(&unknown);
    assert!(partial["percent"].is_null());
    assert_eq!(partial["track"], 1);
    assert!(partial["total"].is_null());
}

fn tools(profile:&Path) -> Tools {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("full-bin");
    Tools {
        profile: profile.to_owned(),
        ytdlp: base.join("yt-dlp.exe"),
        deno: base.join("deno.exe"),
        ffmpeg: base.join("ffmpeg.exe"),
        ffprobe: base.join("ffprobe.exe"),
    }
}

fn fixture_command(tools: &Tools) -> std::process::Command {
    let mut command = std::process::Command::new(&tools.ffmpeg);
    command.stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // A console closing in a concurrent UI test must not interrupt fixture generation.
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
}

fn fixture_ffmpeg(tools: &Tools, dir: &Path, args: &[&str]) {
    let output = fixture_command(tools)
        .current_dir(dir)
        .args(["-nostdin", "-y", "-v", "error"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "FFmpeg fixture {args:?}, état {} : {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Server {
    stop: Arc<AtomicBool>,
    addr: String,
    ranges: Arc<Mutex<Vec<usize>>>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(&self.addr);
    }
}

fn respond(mut socket: TcpStream, dir: &Path, ranges: &Mutex<Vec<usize>>) {
    let _ = socket.set_read_timeout(Some(Duration::from_secs(8)));
    let mut line = String::new();
    let mut reader = BufReader::new(&socket);
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut words = line.split_whitespace();
    let head = words.next() == Some("HEAD");
    let target = words
        .next()
        .unwrap_or("")
        .trim_start_matches('/')
        .to_string();
    let file = target.split('?').next().unwrap_or("").to_string();
    if file == "clip.IRZXSOY" && target != "clip.IRZXSOY?signature=a%2Fb&part=1" {
        let _ = socket
            .write_all(b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        return;
    }
    if file.contains(['/', '\\', ':']) || file.contains("..") {
        return;
    }
    let mut range = None;
    loop {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(span) = line.to_lowercase().strip_prefix("range: bytes=") {
            range = span.split('-').next().and_then(|s| s.parse::<usize>().ok());
        }
    }
    if let Some(offset) = range.filter(|n| *n > 0) {
        ranges.lock().unwrap().push(offset);
    }
    if file == "redirect.IRZXSOY" {
        let port = socket.local_addr().unwrap().port();
        let _ = write!(
            socket,
            "HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/clip.IRZXSOY?signature=a%2Fb&part=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        return;
    }
    let path = dir.join(&file);
    let Ok(mut data) = std::fs::read(path) else {
        let _ = socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        return;
    };
    if file == "change.IRZXSOY" && range.is_none() {
        data = b"<html>Resource changed</html>".to_vec();
    }
    let mime = match file.rsplit('.').next() {
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("ts") => "video/mp2t",
        Some("mp4" | "IRZXSOY") => "video/mp4",
        Some("webm") => "video/webm",
        Some("html") => "text/html",
        _ => "application/octet-stream",
    };
    let start = range.unwrap_or(0).min(data.len());
    let status = if range.is_some() {
        "206 Partial Content"
    } else {
        "200 OK"
    };
    let content_range = if range.is_some() {
        format!(
            "Content-Range: bytes {start}-{}/{}\r\n",
            data.len() - 1,
            data.len()
        )
    } else {
        String::new()
    };
    let _ = write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{content_range}Connection: close\r\n\r\n",
        data.len() - start
    );
    if !head {
        let _ = socket.write_all(&data[start..]);
    }
}

fn serve(dir: &Path) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let requests = ranges.clone();
    let root = dir.to_owned();
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            if stopping.load(Ordering::Relaxed) {
                break;
            }
            let path = root.clone();
            let requests = requests.clone();
            thread::spawn(move || respond(socket, &path, &requests));
        }
    });
    Server { stop, addr, ranges }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "Runs the authenticated Windows engine against a loopback media fixture."]
async fn curl_cffi_download_does_not_inherit_the_parent_qlog_directory() {
    const TEST: &str = "media::tests::curl_cffi_download_does_not_inherit_the_parent_qlog_directory";
    const CHILD: &str = "FOURMAT_QLOG_FIXTURE_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let trace = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--ignored", "--nocapture"])
            .env(CHILD, "1")
            .env("QLOGDIR", trace.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        assert_eq!(std::fs::read_dir(trace.path()).unwrap().count(), 0);
        return;
    }

    assert!(std::env::var_os("QLOGDIR").is_some());
    let profile = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let tools = tools(profile.path());
    fixture_ffmpeg(&tools, work.path(), &["-f","lavfi","-i","color=s=32x32:d=0.1",
        "-frames:v","1","-c:v","libx264","synthetic.mp4"]);
    let server = serve(work.path());
    let url = Url::parse(&format!("http://{}/synthetic.mp4", server.addr)).unwrap();
    let proxy = proxy::Proxy::start(url.clone()).await.unwrap();
    let mut command = engine(&tools, &proxy);
    let target = work.path().join("received.mp4");
    // Impersonation requires yt-dlp's CurlCFFI request handler.
    command.args(["--impersonate","chrome","--quiet","--no-simulate","--print-json",
        "--no-playlist","--fixup","never","--output"]).arg(&target).args(["--batch-file","-"]);
    let result = json_input(command, &CancellationToken::new(), "yt-dlp", Some(url.as_str())).await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(std::fs::read(target).unwrap(), std::fs::read(work.path().join("synthetic.mp4")).unwrap());
}

#[tokio::test]
#[ignore = "Utilise les moteurs distribués et un serveur HTTP en boucle locale."]
async fn vignettes_et_cache_hors_ligne() {
    let dir = tempfile::tempdir().unwrap();
    let tools = tools(dir.path());
    let root = dir.path();
    fixture_ffmpeg(&tools, root, &["-f","lavfi","-i","testsrc2=s=320x180:r=1:d=1","-frames:v","1","poster.jpg"]);
    fixture_ffmpeg(&tools, root, &["-f","lavfi","-i","color=c=black:s=180x320:r=10:d=2,drawbox=color=yellow:t=fill:enable='gte(t,1)'","-c:v","libx264","-pix_fmt","yuv420p","vertical.mp4"]);
    fixture_ffmpeg(&tools, root, &["-f","lavfi","-i","color=c=green:s=160x90:r=25:d=0.04","-c:v","libx264","short.mp4"]);
    let server = serve(root);
    let url = format!("http://{}/poster.jpg",server.addr);
    let movie = format!("http://{}/vertical.mp4",server.addr);
    std::fs::write(root.join("page.html"),format!(r#"<html><head><title>Étude</title></head><body><video poster="{url}" src="{movie}"></video></body></html>"#)).unwrap();
    let token = CancellationToken::new();
    let media = analyze(&tools, &format!("http://{}/page.html",server.addr),1,token.clone()).await.unwrap();
    assert_eq!(media["thumbnail"], url);
    let without = analyze(&tools,&movie,1,token.clone()).await.unwrap();
    assert!(without["thumbnail"].is_null());
    let cache = thumbnails::Cache::new(root);
    let poster = cache.source(&tools, &url, &token).await.unwrap();
    let entry = |id: &str, name: &str, duration: f64| {
        let path = root.join(name);
        json!({"id":id,"kind":"video","path":path,"duration":duration,
               "size":std::fs::metadata(&path).unwrap().len(),"fileIdentity":crate::files::identity_at(&path).unwrap()})
    };
    let portrait = entry("portrait", "vertical.mp4", 2.0);
    let frame = cache.finished(&tools,&portrait).await.unwrap();
    let get_image = |path:&Path|{
        let output = fixture_command(&tools).args(["-v","error","-i"]).arg(path).args(["-frames:v","1","-pix_fmt","rgb24","-f","rawvideo","pipe:1"]).output().unwrap();
        assert!(output.status.success());
        output.stdout
    };
    let pixels = get_image(&frame);
    assert_eq!(pixels.len(),180*320*3);
    assert!(pixels[0] > 170 && pixels[1] > 170 && pixels[2] < 60, "le second instant doit remplacer l’image noire");
    let wide = get_image(&poster);
    assert_eq!(wide.len(),320*180*3);
    let short = entry("court", "short.mp4", 0.04);
    assert!(cache.finished(&tools,&short).await.is_some());
    let sound = json!({"id":"son","kind":"audio"});
    assert!(cache.finished(&tools,&sound).await.is_none());
    drop(server);
    drop(cache);
    std::fs::rename(root.join("vertical.mp4"),root.join("nouveau.mp4")).unwrap();
    let cache = thumbnails::Cache::new(root);
    assert_eq!(cache.source(&tools,&url,&token).await.as_deref(),Some(poster.as_path()));
    assert_eq!(cache.finished(&tools,&portrait).await.as_deref(),Some(frame.as_path()));
    let mut moved=portrait.clone();
    moved["id"]=json!("newentry");
    assert!(cache.finished(&tools,&moved).await.is_none());
    moved["path"]=json!(root.join("nouveau.mp4"));
    assert!(cache.finished(&tools,&moved).await.is_some());
    assert!(cache.source(&tools,"file:///C:/Windows/win.ini",&token).await.is_none());
}

#[tokio::test]
#[ignore = "Teste les représentations HTML5 à extension opaque avec serveur HTTP, transcodage et annulation."]
async fn recette_html5_opaque() {
    let temp = tempfile::tempdir().unwrap();
    let tools = tools(temp.path());
    let dir = temp.path();
    // Keep moov at the end so identification must follow the end of mdat with a second range.
    fixture_ffmpeg(
        &tools,
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=480x270:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330",
            "-t",
            "4",
            "-c:v",
            "libx264",
            "-threads:v",
            "2",
            "-preset",
            "ultrafast",
            "-crf",
            "13",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "probe.mp4",
        ],
    );
    assert!(dir.join("probe.mp4").metadata().unwrap().len() > 256 * 1024);
    for (page, source) in [
        ("good", "clip.IRZXSOY?signature=a%2Fb&amp;part=1"),
        ("bad", "invalid.IRZXSOY"),
        ("change", "change.IRZXSOY"),
    ] {
        std::fs::write(
            dir.join(format!("{page}.html")),
            format!("<!doctype html><title>Vidéo {page}</title><video src='{source}'></video>"),
        )
        .unwrap();
    }
    for name in ["clip.IRZXSOY", "change.IRZXSOY"] {
        std::fs::copy(dir.join("probe.mp4"), dir.join(name)).unwrap();
    }
    std::fs::write(
        dir.join("invalid.IRZXSOY"),
        "<html>Page de connexion</html>",
    )
    .unwrap();
    let server = serve(dir);
    let cancel = CancellationToken::new();
    let url = format!("http://{}/good.html", server.addr);
    let (media, verified) = resolve(&tools, &url, 1, cancel.clone()).await.unwrap();
    assert_eq!(media["url"], url);
    assert!(media.get("entries").is_none());
    assert!(!media.to_string().contains("signature="));
    assert_eq!(media["formats"][0]["height"], 270);
    assert_eq!(media["formats"][0]["acodec"], "aac");
    assert_eq!(media["formats"][0]["vcodec"], "h264");
    assert_eq!(
        media["formats"][0]["size"],
        dir.join("probe.mp4").metadata().unwrap().len()
    );
    let native =
        verified.expect("HTML5MediaEmbed + extension opaque doit activer le transfert vérifié");
    let job = dir.join("work");
    std::fs::create_dir(&job).unwrap();
    let pause = CancellationToken::new();
    let signal = pause.clone();
    let began = std::time::Instant::now();
    let progress: Progress = Arc::new(move |p| {
        if p["bytes"].as_u64().unwrap_or(0) >= 16 * 1024 {
            signal.cancel()
        }
    });
    assert!(
        native
            .download(&tools, &job, &pause, &progress, 16)
            .await
            .unwrap_err()
            .contains("annulée")
    );
    assert!(began.elapsed() >= Duration::from_secs(1));
    assert!(job.join("track-html5.media.part").metadata().unwrap().len() > 0);
    assert!(!job.join("result.json").exists());
    let events = Arc::new(Mutex::new(Vec::new()));
    let history = events.clone();
    let spec =
        json!({"media":media,"url":url,"kind":"video","profile":"compatible","format":"mp4"});
    let result = download(
        &tools,
        &spec,
        &job,
        cancel.clone(),
        Arc::new(move |p| history.lock().unwrap().push(p)),
        Arc::new(Semaphore::new(1)),
    )
    .await
    .unwrap();
    assert!(result.metadata().unwrap().len() > 256 * 1024);
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| text(e, "detail").contains("depuis le début"))
    );
    assert!(events.lock().unwrap().iter().any(|e| e["bytes"].as_u64()
        == media["formats"][0]["size"].as_u64()
        && e["state"] == "downloading"));
    let err = analyze(
        &tools,
        &format!("http://{}/bad.html", server.addr),
        1,
        cancel.clone(),
    )
    .await
    .unwrap_err();
    assert!(err.contains("MP4 vérifiable"), "{err}");
    let mut changed = spec.clone();
    changed["url"] = json!(format!("http://{}/change.html", server.addr));
    changed["media"] = Value::Null;
    let scratch = dir.join("bad-work");
    assert!(
        download(
            &tools,
            &changed,
            &scratch,
            cancel,
            Arc::new(|_| {}),
            Arc::new(Semaphore::new(1))
        )
        .await
        .is_err()
    );
    assert!(!scratch.join("result.json").exists());
    let foreign = json!({"url":format!("http://{}/redirect.IRZXSOY",server.addr)});
    let redirected = html5::inspect(&tools, &foreign, &web_url(&url).unwrap(), &CancellationToken::new()).await;
    assert!(matches!(redirected,Err(ref message) if message.contains("redirection")));
}

fn pcm_samples(tools: &Tools, file: &Path) -> Vec<i16> {
    let output = fixture_command(tools)
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(file)
        .args([
            "-map",
            "0:a:0",
            "-t",
            "1",
            "-ac",
            "1",
            "-ar",
            "8000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
        .stdout
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect()
}

#[tokio::test]
#[ignore = "Contrôle le contenu de deux pistes audio de même langue, la profondeur PCM et les réglages FLAC."]
async fn recette_pistes_audio() {
    let temp = tempfile::tempdir().unwrap();
    let tools = tools(temp.path());
    let dir = temp.path();
    fixture_ffmpeg(
        &tools,
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=128x72:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=880",
            "-t",
            "2",
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-c:v",
            "libx264",
            "-threads:v",
            "2",
            "-c:a",
            "aac",
            "-b:a:0",
            "192k",
            "-b:a:1",
            "64k",
            "-metadata:s:a:0",
            "language=fra",
            "-metadata:s:a:1",
            "language=fra",
            "-metadata:s:a:0",
            "handler_name=Voix principale",
            "-metadata:s:a:1",
            "handler_name=Commentaire",
            "-movflags",
            "+faststart",
            "deux.mp4",
        ],
    );
    let server = serve(dir);
    let url = format!("http://{}/deux.mp4", server.addr);
    let cancel = CancellationToken::new();
    let sem = Arc::new(Semaphore::new(1));
    let progress: Progress = Arc::new(|_| {});
    let media = analyze(&tools, &url, 1, cancel.clone()).await.unwrap();
    let formats = media["formats"].as_array().unwrap();
    assert_eq!(formats.len(), 2);
    assert_eq!(formats[0]["language"], formats[1]["language"]);
    assert_eq!(formats[0]["id"], formats[1]["id"]);
    assert_ne!(formats[0]["audioTrack"], formats[1]["audioTrack"]);
    let commentary = formats
        .iter()
        .find(|f| text(f, "audioLabel").contains("Commentaire"))
        .unwrap();
    let mut spec = json!({"url":url,"media":media,"audioTrack":commentary["audioTrack"],"language":"fra","kind":"video","profile":"compatible","format":"mp4"});
    assert_eq!(render::select(&media, &spec).unwrap().len(), 1);
    let mut flac = Vec::new();
    for (i, (ext, setting)) in [
        ("mp4", None),
        ("wav", Some(24)),
        ("flac", Some(0)),
        ("flac", Some(12)),
    ]
    .into_iter()
    .enumerate()
    {
        spec["format"] = json!(ext);
        if ext != "mp4" {
            spec["kind"] = json!("audio");
        }
        if ext == "wav" {
            spec["bitDepth"] = json!(setting);
        }
        if ext == "flac" {
            spec["compression"] = json!(setting);
        }
        let out = download(
            &tools,
            &spec,
            &dir.join(format!("piste-{i}")),
            cancel.clone(),
            progress.clone(),
            sem.clone(),
        )
        .await
        .unwrap();
        let samples = pcm_samples(&tools, &out);
        let crossings = samples.windows(2).filter(|p| p[0] <= 0 && p[1] > 0).count();
        assert!(
            (865..=895).contains(&crossings),
            "{ext}: {crossings} Hz, 880 Hz attendus pour le commentaire"
        );
        if ext == "wav" {
            let mut probe = command(&tools, &tools.ffprobe);
            probe
                .args(["-v", "error", "-show_streams", "-of", "json", "-i"])
                .arg(&out);
            let info = json_command(probe, &cancel, "ffprobe").await.unwrap();
            assert_eq!(info["streams"][0]["bits_per_sample"], 24);
            assert_eq!(info["streams"][0]["codec_name"], "pcm_s24le");
        }
        if ext == "flac" {
            flac.push((samples, std::fs::read(out).unwrap()));
        }
    }
    assert_eq!(
        flac[0].0, flac[1].0,
        "Les deux réglages doivent décoder exactement le même signal"
    );
    assert_ne!(
        flac[0].1.len(),
        flac[1].1.len(),
        "Les deux compressions doivent modifier la taille de cette fixture"
    );
    eprintln!(
        "Piste de commentaire 880 Hz confirmée en MP4, WAV PCM 24 et FLAC. FLAC niveau 0 : {} octets, niveau 12 : {} octets.",
        flac[0].1.len(),
        flac[1].1.len()
    );
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "Vérifie l’arrêt d’un processus enfant de Deno avec les exécutables distribués."]
async fn recette_arret_descendants() {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    let profile=tempfile::tempdir().unwrap();
    let tools = tools(profile.path());
    let mut cmd = command(&tools, &tools.deno);
    // This local fixture emits its child's PID before waiting indefinitely.
    cmd.args(["eval","--no-config",r#"const child = new Deno.Command(Deno.args[0], {
        args: ["-nostdin", "-v", "error", "-re", "-f", "lavfi", "-i", "anullsrc", "-f", "null", "-"],
        stdout: "null", stderr: "null"
    }).spawn(); console.log(child.pid); await child.status;"#]).arg(&tools.ffmpeg);
    let stop = CancellationToken::new();
    let mut descendant = None;
    let run = tokio::time::timeout(
        Duration::from_secs(15),
        run(cmd, &stop, "Deno", 1024, |b| {
            if let Some(pid) = std::str::from_utf8(b)
                .ok()
                .and_then(|s| s.trim().parse::<u32>().ok())
            {
                // Hold the original handle so PID reuse cannot turn a stopped process into a false result.
                unsafe {
                    let raw = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
                    assert!(!raw.is_null());
                    descendant = Some(OwnedHandle::from_raw_handle(raw));
                }
                stop.cancel();
            }
        }),
    )
    .await
    .unwrap();
    assert!(run.unwrap_err().contains("annulée"));
    let child = descendant.unwrap();
    assert_eq!(
        unsafe { WaitForSingleObject(child.as_raw_handle(), 5000) },
        WAIT_OBJECT_0
    );
}

#[tokio::test]
#[ignore = "Teste la reprise HTTP et le transcodage sur des médias synthétisés localement."]
async fn recette_reprise_et_profils() {
    let temp = tempfile::tempdir().unwrap();
    let tools = tools(temp.path());
    let root = temp.path();
    fixture_ffmpeg(
        &tools,
        root,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=640x360:rate=24",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=600",
            "-t",
            "8",
            "-c:v",
            "libvpx-vp9",
            "-b:v",
            "2M",
            "-threads:v",
            "2",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-c:a",
            "libopus",
            "sample.webm",
        ],
    );
    let server = serve(root);
    let url = format!("http://{}/sample.webm", server.addr);
    let scratch = root.join("paused-task");
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let processing = Arc::new(Semaphore::new(1));
    let mut spec =
        json!({"url":url,"kind":"video","profile":"compatible","format":"mp4","rateLimit":96});
    let pause = download(
        &tools,
        &spec,
        &scratch,
        cancel,
        Arc::new(move |p| {
            if p["bytes"].as_u64().unwrap_or(0) >= 262_144 {
                stop.cancel();
            }
        }),
        processing.clone(),
    )
    .await;
    assert!(pause.unwrap_err().contains("annulée"));
    let part = std::fs::read_dir(&scratch)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "part"))
        .unwrap();
    let size = part.metadata().unwrap().len();
    assert!(size > 0);
    assert!(!scratch.join("result.json").exists());
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(size, part.metadata().unwrap().len());
    spec["rateLimit"] = json!(0);
    server.ranges.lock().unwrap().clear();
    let cancel = CancellationToken::new();
    let progress: Progress = Arc::new(|_| {});
    let converted = download(
        &tools,
        &spec,
        &scratch,
        cancel.clone(),
        progress.clone(),
        processing.clone(),
    )
    .await
    .unwrap();
    assert!(converted.metadata().unwrap().len() > size);
    assert!(
        server.ranges.lock().unwrap().contains(&(size as usize)),
        "Requête HTTP absente au décalage {size}"
    );
    eprintln!("Reprise du partiel à {size} octets. VP9 + Opus → H.264 + AAC.");
    for ext in ["mkv", "webm"] {
        spec["format"] = json!(ext);
        spec["profile"] = json!("source");
        let out = download(
            &tools,
            &spec,
            &root.join(ext),
            cancel.clone(),
            progress.clone(),
            processing.clone(),
        )
        .await
        .unwrap();
        let mut cmd = command(&tools, &tools.ffprobe);
        cmd.args(["-v", "error", "-show_streams", "-of", "json", "-i"])
            .arg(out);
        let data = json_command(cmd, &cancel, "ffprobe").await.unwrap();
        let streams = data["streams"].as_array().unwrap();
        assert!(streams.iter().any(|s| s["codec_name"] == "vp9"));
        assert!(streams.iter().any(|s| s["codec_name"] == "opus"));
    }
    std::fs::write(root.join("collection.html"),"<!doctype html><title>Clips de test</title><video src='sample.webm'></video><video src='absent.webm'></video><video src='sample.webm?second=1'></video>").unwrap();
    let collection = analyze(
        &tools,
        &format!("http://{}/collection.html", server.addr),
        1,
        cancel.clone(),
    )
    .await
    .unwrap();
    let items = collection["entries"].as_array().expect("Collection HTML5");
    assert_eq!(items.len(), 3);
    for (i, e) in items.iter().enumerate() {
        let result = analyze(&tools, text(e, "url"), 1, cancel.clone()).await;
        if i == 1 {
            assert!(result.unwrap_err().contains("supprimé"));
        } else {
            assert!(result.unwrap()["formats"].is_array());
        }
    }
}

#[tokio::test]
#[ignore = "Utilise les quatre exécutables Windows distribués avec le logiciel."]
async fn recette_moteur_http() {
    let temp = tempfile::tempdir().unwrap();
    let tools = tools(temp.path());
    let dir = temp.path();
    fixture_ffmpeg(
        &tools,
        dir,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x90:rate=15",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=330",
            "-t",
            "2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
            "-metadata",
            "comment=4MAT_SYNTHETIC_CONTAINER_TAG",
            "sample.mp4",
        ],
    );
    fixture_ffmpeg(
        &tools,
        dir,
        &[
            "-i",
            "sample.mp4",
            "-map",
            "0:v",
            "-c",
            "copy",
            "-f",
            "hls",
            "-hls_time",
            "1",
            "-hls_playlist_type",
            "vod",
            "v.m3u8",
        ],
    );
    fixture_ffmpeg(
        &tools,
        dir,
        &[
            "-i",
            "sample.mp4",
            "-map",
            "0:a",
            "-c",
            "copy",
            "-f",
            "hls",
            "-hls_time",
            "1",
            "-hls_playlist_type",
            "vod",
            "a.m3u8",
        ],
    );
    std::fs::write(dir.join("master.m3u8"),"#EXTM3U\n#EXT-X-VERSION:4\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",NAME=\"Français\",LANGUAGE=\"fr\",DEFAULT=YES,AUTOSELECT=YES,URI=\"a.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=200000,RESOLUTION=160x90,CODECS=\"avc1.42e01e,mp4a.40.2\",AUDIO=\"s\"\nv.m3u8\n").unwrap();
    let server = serve(dir);
    let cancel = CancellationToken::new();
    let processing = Arc::new(Semaphore::new(1));
    for (i, (source, kind, ext)) in [
        ("sample.mp4?token=fixture%2F1", "video", "mp4"),
        ("master.m3u8", "video", "mp4"),
        ("sample.mp4", "audio", "mp3"),
        ("sample.mp4", "audio", "m4a"),
        ("sample.mp4", "audio", "flac"),
        ("sample.mp4", "audio", "wav"),
    ]
    .iter()
    .enumerate()
    {
        let url = format!("http://{}/{source}", server.addr);
        let media = analyze(&tools, &url, 1, cancel.clone()).await.unwrap();
        let spec = json!({"media":media,"url":url,"kind":kind,"format":ext,"profile":"compatible","bitrate":128});
        if *source == "master.m3u8" {
            assert_eq!(
                render::select(&media, &spec).unwrap().len(),
                2,
                "Formats HLS: {}",
                media["formats"]
            );
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let events = seen.clone();
        let scratch = dir.join(format!("job-{i}"));
        let result = download(
            &tools,
            &spec,
            &scratch,
            cancel.clone(),
            Arc::new(move |e| events.lock().unwrap().push(e)),
            processing.clone(),
        )
        .await
        .unwrap();
        let measured: Value =
            serde_json::from_slice(&std::fs::read(scratch.join("result.json")).unwrap()).unwrap();
        let reanalysis = seen.lock().unwrap().iter().any(|e| e["state"] == "analyzing");
        assert_eq!(reanalysis, *source != "sample.mp4", "revalidation attendue des URL signées et HLS");
        assert!(result.metadata().unwrap().len() > 300);
        assert!(crate::files::checked_media(&result).is_ok(), "Type du fichier {ext}");
        let mut inspect = command(&tools, &tools.ffprobe);
        inspect.args(["-v","error","-show_format","-show_streams","-show_chapters","-of","json","-i"]).arg(&result);
        let tags = json_command(inspect,&cancel,"ffprobe").await.unwrap();
        assert!(!tags.to_string().contains("4MAT_SYNTHETIC_CONTAINER_TAG"));
        assert!(measured["duration"].as_f64().unwrap() > 1.75);
        if *kind == "video" {
            assert_eq!(measured["height"], 90);
        } else {
            assert!(measured["height"].is_null());
        }
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .any(|e| e["bytes"].as_u64().unwrap_or(0) > 0)
        );
        eprintln!(
            "{source} → {ext}, {} octets, propriétés {}",
            result.metadata().unwrap().len(),
            measured
        );
    }
    let missing = format!("http://{}/deleted.mp4", server.addr);
    assert!(
        analyze(&tools, &missing, 1, cancel)
            .await
            .unwrap_err()
            .contains("supprimé")
    );
}
#[test]
fn fresh_metadata_and_output_forecast() {
    let url = "https://example.test/clip.mp4";
    let mut media = json!({"url":url,"id":url,"formats":[
        {"id":"v1","height":360,"width":640,"vcodec":"avc1","acodec":"none","size":1000},
        {"id":"v2","height":720,"width":1280,"vcodec":"vp9","acodec":"none","size":3000},
        {"id":"a","vcodec":"none","acodec":"aac","size":100,"estimated":true}
    ]});
    let mut spec = json!({"url":url,"media":media,"kind":"video","profile":"compatible","format":"mp4"});
    let result = output_preview(&media, &spec).unwrap();
    assert_eq!(result, json!({"height":720,"width":1280,"size":3100,"estimated":true,"conversion":true}));
    spec["height"] = json!(360);
    assert_eq!(output_preview(&media, &spec).unwrap()["size"], 1100);
    assert!(reusable(&media));
    let engine = Path::new("x-test-engine");
    RECENT.lock().unwrap().push_back((Instant::now(), engine.into(), media.clone()));
    assert_eq!(take_recent(engine, &spec), Some(media.clone()));
    assert!(take_recent(engine, &spec).is_none());
    media["url"] = json!(format!("{url}?token=sample"));
    media["id"] = media["url"].clone();
    assert!(!reusable(&media));
    media["url"] = json!("https://example.test/index.m3u8");
    media["id"] = media["url"].clone();
    assert!(!reusable(&media));
    media["source"] = json!("Youtube");
    media["id"] = json!("YE7VzlLtp-4");
    for (url,expected) in [
        ("https://www.youtube.com/watch?v=YE7VzlLtp-4",true),
        ("https://youtu.be/YE7VzlLtp-4",true),
        ("https://www.youtube.com/watch?v=YE7VzlLtp-4&list=PLx",false),
        ("https://youtu.be/YE7VzlLtp-4?signature=temporary",false),
        ("https://youtu.be/YE7VzlLtp-4#t=60",false),
        ("https://youtube.com/watch?v=AAAAAAAAAAA",false),
        ("https://www.youtube.com.other.test/watch?v=YE7VzlLtp-4",false),
    ] {
        media["url"] = json!(url);
        assert_eq!(reusable(&media),expected,"{url}");
    }
}
