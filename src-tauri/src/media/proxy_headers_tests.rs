use super::*;
use std::sync::Mutex;
use tokio_util::sync::CancellationToken;

const MARKER: &str = "fixture-header-4mat";
type Requests = Arc<Mutex<Vec<String>>>;

#[test]
fn only_declines_a_complete_http2_offer_on_a_media_read() {
    let upgrade = "Upgrade: h2c";
    let settings = "HTTP2-Settings: AAEAAQAA";
    let connection = "Connection: Upgrade, HTTP2-Settings";
    let valid = [upgrade, settings, connection];
    assert!(h2c_offer("GET", "HTTP/1.1", valid.into_iter()));
    assert!(h2c_offer("HEAD", "HTTP/1.1", valid.into_iter()));
    assert!(!h2c_offer("POST", "HTTP/1.1", valid.into_iter()));
    assert!(!h2c_offer("CONNECT", "HTTP/1.1", valid.into_iter()));
    assert!(!h2c_offer("GET", "HTTP/1.0", valid.into_iter()));
    for fields in [
        vec![upgrade, connection],
        vec!["Upgrade: websocket", settings, connection],
        vec![
            upgrade,
            settings,
            "Connection: Upgrade, HTTP2-Settings, X-Extra",
        ],
        vec![upgrade, settings, settings, connection],
        vec![upgrade, "HTTP2-Settings: !", connection],
    ] {
        assert!(!h2c_offer("GET", "HTTP/1.1", fields.into_iter()));
    }
}

#[tokio::test]
async fn production_engine_does_not_set_global_credentials_or_headers() {
    let profile = tempfile::tempdir().unwrap();
    let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let tools = crate::tools::resolve(project, profile.path());
    let proxy = Proxy::start(Url::parse("https://media.example/").unwrap())
        .await
        .unwrap();
    let engine = super::super::engine(&tools, &proxy);
    let args: Vec<_> = engine
        .as_std()
        .get_args()
        .filter_map(|s| s.to_str())
        .collect();
    assert!(args.contains(&"--ignore-config") && args.contains(&"--no-plugin-dirs"));
    for arg in args {
        let name = arg.split('=').next().unwrap();
        assert!(
            !matches!(
                name,
                "--add-headers"
                    | "--add-header"
                    | "--cookies"
                    | "--cookies-from-browser"
                    | "--username"
                    | "--password"
                    | "--netrc"
                    | "--netrc-cmd"
                    | "--netrc-location"
                    | "--config-locations"
                    | "--referer"
            ),
            "Unexpected global option: {name}"
        );
    }
}

fn received_headers(log: &Requests, names: &[&str]) {
    let received = log.lock().unwrap();
    for wanted in names {
        assert!(
            received.iter().any(|head| head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .any(|(name, value)| name.eq_ignore_ascii_case(wanted) && value.contains(MARKER))),
            "Origine de test : champ {wanted} absent"
        );
    }
}

async fn fixture(listener: TcpListener, cdn: bool, media: Vec<u8>, log: Requests) {
    while let Ok((mut stream, _)) = listener.accept().await {
        let Ok((head, end)) = request_head(&mut stream).await else {
            continue;
        };
        let head = String::from_utf8_lossy(&head[..end]).into_owned();
        let request = head.lines().next().unwrap_or("").to_string();
        log.lock().unwrap().push(head);
        let result = if cdn {
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                media.len()
            );
            [
                header.as_bytes(),
                if request.starts_with("HEAD ") {
                    &[][..]
                } else {
                    &media
                },
            ]
            .concat()
        } else if request.contains("/index.m3u8 ") {
            let body = b"#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:1\n#EXTINF:1.0,\nhttp://cdn.example/clip.ts\n#EXT-X-ENDLIST\n";
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            [header.as_bytes(), body].concat()
        } else {
            b"HTTP/1.1 302 Found\r\nLocation: http://cdn.example/clip.ts\r\nSet-Cookie: fixture=fixture-header-4mat; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
        };
        let _ = stream.write_all(&result).await;
    }
}

#[tokio::test]
#[ignore = "Utilise les moteurs Windows avec une mire et deux origines HTTP isolées."]
async fn native_cross_origin_media_requests_keep_credentials_at_the_source() {
    let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let profile = tempfile::tempdir().unwrap();
    let tools = crate::tools::fixture(project, profile.path());
    let segment = std::process::Command::new(&tools.ffmpeg)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=160x90:r=15",
            "-t",
            "1",
            "-c:v",
            "mpeg2video",
            "-f",
            "mpegts",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(segment.status.success() && !segment.stdout.is_empty());
    let origin = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let cdn = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let origin_addr = origin.local_addr().unwrap();
    let cdn_addr = cdn.local_addr().unwrap();
    let source_logs: Requests = Default::default();
    let cdn_logs: Requests = Default::default();
    let first = tokio::spawn(fixture(origin, false, vec![], source_logs.clone()));
    let second = tokio::spawn(fixture(cdn, true, segment.stdout, cdn_logs.clone()));
    let source = Url::parse("http://origin.example/clip.ts").unwrap();
    // Test DNS maps exactly two fixture origins to the two ephemeral loopback ports.
    // All real application calls use network::addresses via Proxy::start.
    let relay = Proxy::listen(source.clone(), move |_, url| async move {
        match url.origin().ascii_serialization().as_str() {
            "http://origin.example" => Ok(vec![origin_addr]),
            "http://cdn.example" => Ok(vec![cdn_addr]),
            _ => Err("fixture".into()),
        }
    })
    .await
    .unwrap();
    let cancel = CancellationToken::new();
    let mut yt = super::super::engine(&tools, &relay);
    yt.args([
        "--add-headers",
        "X-Example-Private:fixture-header-4mat",
        "--add-headers",
        "Authorization:Bearer fixture-header-4mat",
        "--referer",
        "http://origin.example/fixture-header-4mat",
        "--skip-download",
        "--dump-single-json",
        "--batch-file",
        "-",
    ]);
    // Generic extraction of a .ts container may stop before describing streams.
    // Prove both the original and the follow-up requests regardless of the extractor's choice.
    let _ = super::super::json_input(yt, &cancel, "yt-dlp", Some(source.as_str())).await;
    received_headers(
        &source_logs,
        &["X-Example-Private", "Authorization", "Referer"],
    );
    assert!(!cdn_logs.lock().unwrap().is_empty(), "yt-dlp CDN");
    assert!(
        cdn_logs.lock().unwrap().iter().all(|r| !r.contains(MARKER)),
        "yt-dlp headers"
    );
    for path in ["/clip.ts", "/index.m3u8"] {
        source_logs.lock().unwrap().clear();
        cdn_logs.lock().unwrap().clear();
        let mut probe = super::super::command(&tools, &tools.ffprobe);
        probe.env("http_proxy",relay.endpoint()).env("https_proxy",relay.endpoint())
            .args(["-v","error","-rw_timeout","3000000","-headers",
                "Cookie: fixture=fixture-header-4mat\r\nX-Example-Private: fixture-header-4mat\r\nAuthorization: Bearer fixture-header-4mat\r\n",
                "-protocol_whitelist","http,https,tcp,tls,crypto,httpproxy","-show_streams","-of","json","-/i","pipe:0"]);
        let input = source.join(path).unwrap();
        let details = super::super::json_input(probe, &cancel, "ffprobe", Some(input.as_str()))
            .await
            .unwrap();
        assert_eq!(details["streams"][0]["codec_type"], "video");
        received_headers(
            &source_logs,
            &["Cookie", "X-Example-Private", "Authorization"],
        );
        let logs = cdn_logs.lock().unwrap();
        assert!(
            !logs.is_empty() && logs.iter().all(|r| !r.contains(MARKER)),
            "ffprobe CDN {path}"
        );
    }
    first.abort();
    second.abort();
}

#[tokio::test]
async fn cover_redirect_cannot_authorize_a_second_loopback_origin() {
    let first = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let second = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = Url::parse(&format!("http://{}/image", first.local_addr().unwrap())).unwrap();
    let location = format!("http://{}/image", second.local_addr().unwrap());
    let origin = tokio::spawn(async move {
        let (mut client, _) = first.accept().await.unwrap();
        request_head(&mut client).await.unwrap();
        let reply = format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        client.write_all(reply.as_bytes()).await.unwrap();
    });
    assert!(
        network::cover_response(Some(&url), url.clone())
            .await
            .is_none()
    );
    origin.await.unwrap();
    assert!(
        timeout(Duration::from_millis(100), second.accept())
            .await
            .is_err()
    );
}
