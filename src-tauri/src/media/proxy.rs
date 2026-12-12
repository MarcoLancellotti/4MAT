//! Short-lived authenticated loopback proxy for native downloaders, scoped to one user URL.
use super::{network, web_url};
use std::{future::Future, io, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use url::Url;
use uuid::Uuid;

pub(super) struct Proxy {
    endpoint: String,
    task: JoinHandle<()>,
}

impl Proxy {
    pub(super) async fn start(source: Url) -> Result<Self, String> {
        Self::listen(source, |origin, url| async move {
            network::addresses(Some(&origin), &url).await
        })
        .await
    }

    async fn listen<F, R>(source: Url, resolve: F) -> Result<Self, String>
    where
        F: Fn(Url, Url) -> R + Copy + Send + Sync + 'static,
        R: Future<Output = Result<Vec<SocketAddr>, String>> + Send + 'static,
    {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|_| "Le filtrage réseau local est indisponible.")?;
        let addr = listener
            .local_addr()
            .map_err(|_| "Adresse de filtrage indisponible.")?;
        let secret = Uuid::new_v4().simple().to_string();
        let request = reqwest::Client::new()
            .get("http://127.0.0.1/")
            .basic_auth("4mat", Some(&secret))
            .build()
            .map_err(|_| "Impossible de préparer le filtrage.")?;
        let auth: Arc<str> = request.headers()[reqwest::header::AUTHORIZATION]
            .to_str()
            .map_err(|_| "Filtrage indisponible.")?
            .into();
        let endpoint = format!("http://4mat:{secret}@{addr}");
        let task = tokio::spawn(async move {
            let mut active = JoinSet::new();
            loop {
                tokio::select! {
                    biased;
                    Some(_) = active.join_next(), if !active.is_empty() => (),
                    accepted = listener.accept(), if active.len() < 32 => {
                        let Ok((socket,_))=accepted else {break};
                        let origin=source.clone();
                        let auth=auth.clone();
                        active.spawn(async move {let _=handle(socket,&origin,&auth,resolve).await;});
                    }
                }
            }
        });
        Ok(Self { endpoint, task })
    }

    pub(super) fn endpoint(&self) -> &str {
        &self.endpoint
    }
}
impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[cfg(test)]
#[path = "proxy_headers_tests.rs"]
mod headers_tests;

const REJECT: &[u8] = b"HTTP/1.1 403 Forbidden\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";
const AUTH:&[u8]=b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"4MAT\"\r\nConnection: close\r\nContent-Length: 0\r\n\r\n";

async fn request_head(client: &mut TcpStream) -> io::Result<(Vec<u8>, usize)> {
    let mut buffer = Vec::new();
    loop {
        let mut block = [0u8; 2048];
        let n = client.read(&mut block).await?;
        if n == 0 || buffer.len() + n > 32768 {
            return Err(io::Error::other("En-tête indisponible"));
        }
        let start = buffer.len().saturating_sub(3);
        buffer.extend_from_slice(&block[..n]);
        if let Some(pos) = buffer[start..].windows(4).position(|x| x == b"\r\n\r\n") {
            return Ok((buffer, start + pos + 4));
        }
    }
}

async fn connect(addresses: &[SocketAddr]) -> io::Result<TcpStream> {
    for address in addresses {
        if let Ok(Ok(stream)) = timeout(Duration::from_secs(3), TcpStream::connect(address)).await {
            return Ok(stream);
        }
    }
    Err(io::Error::other("Connexion impossible"))
}

// Chrome impersonation offers cleartext HTTP/2 to an HTTP/1.1 proxy. A proxy may
// decline that offer and finish the original media request using HTTP/1.1.
fn h2c_offer<'a>(method: &str, version: &str, fields: impl Iterator<Item = &'a str>) -> bool {
    if version != "HTTP/1.1" || !matches!(method, "GET" | "HEAD") {
        return false;
    }
    let (mut upgrade, mut settings, mut connection) = (false, false, false);
    for (name, value) in fields.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        if name.eq_ignore_ascii_case("upgrade") {
            if upgrade || !value.eq_ignore_ascii_case("h2c") {
                return false;
            }
            upgrade = true;
        } else if name.eq_ignore_ascii_case("http2-settings") {
            // Each HTTP/2 setting takes six bytes, or eight unpadded base64url characters.
            if settings
                || value.len() > 1024
                || value.len() % 8 != 0
                || !value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return false;
            }
            settings = true;
        } else if name.eq_ignore_ascii_case("connection") {
            let mut wants_upgrade = false;
            let mut names_settings = false;
            for token in value.split(',').map(str::trim) {
                if token.eq_ignore_ascii_case("upgrade") && !wants_upgrade {
                    wants_upgrade = true;
                } else if token.eq_ignore_ascii_case("http2-settings") && !names_settings {
                    names_settings = true;
                } else if !token.eq_ignore_ascii_case("keep-alive") {
                    return false;
                }
            }
            if connection || !wants_upgrade || !names_settings {
                return false;
            }
            connection = true;
        }
    }
    upgrade && settings && connection
}

async fn handle<F, R>(mut client: TcpStream, source: &Url, auth: &str, resolve: F) -> io::Result<()>
where
    F: Fn(Url, Url) -> R,
    R: Future<Output = Result<Vec<SocketAddr>, String>>,
{
    let (buffer, end) = timeout(Duration::from_secs(5), request_head(&mut client)).await??;
    let header = std::str::from_utf8(&buffer[..end - 4]).map_err(io::Error::other)?;
    let mut lines = header.split("\r\n");
    let words: Vec<_> = lines.next().unwrap_or("").split(' ').collect();
    let [method, target, version] = words.as_slice() else {
        return client.write_all(REJECT).await;
    };
    if !matches!(*version, "HTTP/1.0" | "HTTP/1.1")
        || !matches!(*method, "CONNECT" | "GET" | "HEAD" | "POST" | "OPTIONS")
    {
        return client.write_all(REJECT).await;
    }
    let tunnel = *method == "CONNECT";
    let uri = if tunnel {
        format!("https://{target}/")
    } else {
        target.to_string()
    };
    let Ok(url) = web_url(&uri) else {
        return client.write_all(REJECT).await;
    };
    if url.fragment().is_some()
        || tunnel && (url.path() != "/" || url.query().is_some())
        || !tunnel && url.scheme() != "http"
    {
        return client.write_all(REJECT).await;
    }
    let cross_origin = url.origin() != source.origin();
    if !tunnel && cross_origin && !matches!(*method, "GET" | "HEAD") {
        return client.write_all(REJECT).await;
    }
    let mut authorized = false;
    let mut fields = Vec::new();
    let mut length = None;
    let decline_h2c = h2c_offer(method, version, lines.clone());
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return client.write_all(REJECT).await;
        };
        if name.is_empty()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || value.bytes().any(|c| c.is_ascii_control() && c != b'\t')
        {
            return client.write_all(REJECT).await;
        }
        let field = name.to_ascii_lowercase();
        let trimmed = value.trim();
        match field.as_str() {
            "proxy-authorization" => authorized = value.trim() == auth,
            "connection" | "upgrade" | "http2-settings" if decline_h2c => (),
            "proxy-connection" | "connection"
                if !trimmed.split(',').all(|v| {
                    v.trim().eq_ignore_ascii_case("close")
                        || v.trim().eq_ignore_ascii_case("keep-alive")
                }) =>
            {
                return client.write_all(REJECT).await;
            }
            "proxy-connection" | "connection" | "host" | "keep-alive" => (),
            "expect" | "transfer-encoding" | "upgrade" | "http2-settings" | "trailer" => {
                return client.write_all(REJECT).await;
            }
            "content-length" => {
                let Ok(n) = trimmed.parse::<usize>() else {
                    return client.write_all(REJECT).await;
                };
                if length.replace(n).is_some()
                    || !trimmed.bytes().all(|v| v.is_ascii_digit())
                    || n > 16 * 1024 * 1024
                    || n > 0 && *method != "POST"
                {
                    return client.write_all(REJECT).await;
                }
            }
            _ if !cross_origin => fields.push(line),
            // Rebuild a media request on an unrelated plain-HTTP origin. Do not copy
            // cookies, authorization, full referrers or arbitrary extractor headers.
            "range"
                if trimmed.strip_prefix("bytes=").is_some_and(|v| {
                    !v.is_empty()
                        && v.bytes()
                            .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b','))
                }) =>
            {
                fields.push(line)
            }
            _ => (),
        }
    }
    if !authorized {
        return client.write_all(AUTH).await;
    }
    let Ok(addresses) = resolve(source.clone(), url.clone()).await else {
        return client.write_all(REJECT).await;
    };
    let Ok(Ok(mut remote)) = timeout(Duration::from_secs(9), connect(&addresses)).await else {
        return client
            .write_all(
                b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            )
            .await;
    };
    if tunnel {
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        remote.write_all(&buffer[end..]).await?;
        tokio::io::copy_bidirectional(&mut client, &mut remote).await?;
    } else {
        let mut head = format!(
            "{method} {} {version}\r\nHost: {}\r\nConnection: close\r\n",
            &url[url::Position::BeforePath..],
            &url[url::Position::BeforeHost..url::Position::AfterPort]
        );
        for field in fields {
            head.push_str(field);
            head.push_str("\r\n");
        }
        if cross_origin {
            head.push_str("User-Agent: 4MAT\r\nAccept: */*\r\nAccept-Encoding: identity\r\n");
        }
        if let Some(size) = length {
            head.push_str(&format!("Content-Length: {size}\r\n"));
        }
        // Exactly one framed HTTP request per connection. Never splice unchecked
        // trailing client bytes into an authorized request on the origin socket.
        let body = &buffer[end..];
        let size = length.unwrap_or(0);
        if body.len() > size {
            return client.write_all(REJECT).await;
        }
        head.push_str("\r\n");
        remote.write_all(head.as_bytes()).await?;
        remote.write_all(body).await?;
        let remaining = (size - body.len()) as u64;
        if remaining > 0 {
            let copied = timeout(
                Duration::from_secs(30),
                tokio::io::copy(&mut (&mut client).take(remaining), &mut remote),
            )
            .await??;
            if copied != remaining {
                return Err(io::Error::other("Requête incomplète"));
            }
        }
        tokio::io::copy(&mut remote, &mut client).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "Fait fonctionner les deux moteurs Windows avec deux serveurs HTTP de recette isolés."]
    async fn native_engines_respect_the_origin_bound_to_a_local_fixture() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio_util::sync::CancellationToken;
        let project = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let profile = tempfile::tempdir().unwrap();
        let tools = crate::tools::fixture(project, profile.path());
        let allowed = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let separate = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let separate_count = Arc::new(AtomicUsize::new(0));
        let source_count = Arc::new(AtomicUsize::new(0));
        let separate_url = format!("http://{}/clip.mp4", separate.local_addr().unwrap());
        let user_url = Url::parse(&format!(
            "http://{}/clip.mp4",
            allowed.local_addr().unwrap()
        ))
        .unwrap();
        let redirects = source_count.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut stream, _)) = allowed.accept().await {
                if request_head(&mut stream).await.is_ok() {
                    redirects.fetch_add(1, Ordering::Relaxed);
                    let reply = format!(
                        "HTTP/1.1 302 Found\r\nLocation: {separate_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(reply.as_bytes()).await;
                }
            }
        });
        let count = separate_count.clone();
        let second = tokio::spawn(async move {
            while let Ok((mut stream, _)) = separate.accept().await {
                count.fetch_add(1, Ordering::Relaxed);
                let _ = request_head(&mut stream).await;
                let _ = stream.write_all(REJECT).await;
            }
        });
        let proxy = Proxy::start(user_url.clone()).await.unwrap();
        let cancel = CancellationToken::new();
        let mut engine = super::super::engine(&tools, &proxy);
        engine.args(["--skip-download", "--dump-single-json", "--batch-file", "-"]);
        let result =
            super::super::json_input(engine, &cancel, "yt-dlp", Some(user_url.as_str())).await;
        assert!(result.is_err());
        let first = source_count.load(Ordering::Relaxed);
        assert!(first > 0);
        assert_eq!(separate_count.load(Ordering::Relaxed), 0, "yt-dlp");
        let mut probe = super::super::command(&tools, &tools.ffprobe);
        probe
            .env("http_proxy", proxy.endpoint())
            .env("https_proxy", proxy.endpoint())
            .args([
                "-tls_verify",
                "1",
                "-v",
                "error",
                "-rw_timeout",
                "3000000",
                "-protocol_whitelist",
                "http,https,tcp,tls,crypto,httpproxy",
                "-show_format",
                "-of",
                "json",
                "-/i",
                "pipe:0",
            ]);
        let result =
            super::super::json_input(probe, &cancel, "ffprobe", Some(user_url.as_str())).await;
        assert!(result.is_err());
        assert!(source_count.load(Ordering::Relaxed) > first);
        assert_eq!(separate_count.load(Ordering::Relaxed), 0, "ffprobe");
        server.abort();
        second.abort();
    }

    #[tokio::test]
    async fn relay_requires_its_credential_and_uses_only_the_selected_loopback_port() {
        let origin = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = Url::parse(&format!("http://{}/clip", origin.local_addr().unwrap())).unwrap();
        let proxy = Proxy::start(url.clone()).await.unwrap();
        let endpoint = Url::parse(proxy.endpoint()).unwrap();
        let mut bare = endpoint.clone();
        bare.set_password(None).unwrap();
        bare.set_username("").unwrap();
        let make_client = |p: reqwest::Proxy| {
            reqwest::Client::builder()
                .proxy(p)
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap()
        };
        let anonymous = make_client(reqwest::Proxy::all(bare.as_str()).unwrap());
        assert_eq!(
            anonymous.get(url.clone()).send().await.unwrap().status(),
            407
        );
        let client = make_client(
            reqwest::Proxy::all(bare.as_str())
                .unwrap()
                .basic_auth("4mat", endpoint.password().unwrap()),
        );
        let other = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let denied = format!("http://{}/unrelated", other.local_addr().unwrap());
        assert_eq!(client.get(denied).send().await.unwrap().status(), 403);
        assert!(
            timeout(Duration::from_millis(60), other.accept())
                .await
                .is_err()
        );
        let server = tokio::spawn(async move {
            let (mut socket, _) = origin.accept().await.unwrap();
            let (head, _) = request_head(&mut socket).await.unwrap();
            let text = String::from_utf8(head).unwrap().to_ascii_lowercase();
            assert!(text.starts_with("get /clip http/1.1"));
            assert!(!text.contains("proxy-authorization"));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await
                .unwrap();
        });
        assert_eq!(
            client.get(url).send().await.unwrap().text().await.unwrap(),
            "ok"
        );
        server.await.unwrap();
    }
}
