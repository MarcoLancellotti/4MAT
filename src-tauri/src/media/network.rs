//! Destination checks run on the addresses used to connect, including each new hop.
use super::web_url;
use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Mutex,
    time::Duration,
};
use tokio::{net::lookup_host, time::timeout};
use url::{Host, Url};

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(matches!(a, 0 | 10 | 127 | 224..=255)
        || a == 100 && (64..128).contains(&b)
        || a == 169 && b == 254
        || a == 172 && (16..32).contains(&b)
        || a == 192 && (b == 168 || b == 0 || (b, c) == (88, 99))
        || a == 198 && (matches!(b, 18 | 19) || (b, c) == (51, 100))
        || (a, b, c) == (203, 0, 113))
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            // Admit global unicast; exclude transition, documentation and protocol assignments.
            a & 0xe000 == 0x2000
                && a != 0x2002
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
                && !(a == 0x3fff && b < 0x1000)
        }
    }
}

fn literal(url: &Url) -> Option<IpAddr> {
    match url.host()? {
        Host::Ipv4(v) => Some(v.into()),
        Host::Ipv6(v) => Some(v.into()),
        _ => None,
    }
}

fn local_origin(url: &Url) -> bool {
    literal(url).is_some_and(|v| {
        v.is_loopback()
            || match v {
                IpAddr::V4(v) => v.is_private(),
                IpAddr::V6(v) => v.is_unique_local(),
            }
    }) || url.host_str() == Some("localhost")
}

pub(super) fn same_private_origin(source: &Url, target: &Url) -> bool {
    local_origin(source) && source.origin() == target.origin()
}

fn denied() -> String {
    "Cette adresse réseau ne fait pas partie des destinations autorisées.".into()
}

pub(super) fn allowed_secondary(source: &Url, raw: &str) -> bool {
    let Ok(target) = web_url(raw) else {
        return false;
    };
    if local_origin(&target) || literal(&target).is_some_and(|ip| !public(ip)) {
        return same_private_origin(source, &target);
    }
    true
}

// Remote thumbnails have no authority over the LAN. Remember only exact local images
// returned by an analysis of an explicitly local source, with bounded in-memory retention.
static LOCAL_IMAGES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
pub(super) fn remember_image(source: &Url, raw: &str) {
    if web_url(raw).is_ok_and(|target| same_private_origin(source, &target)) {
        let mut images = LOCAL_IMAGES.lock().unwrap_or_else(|e| e.into_inner());
        images.retain(|v| v != raw);
        if images.len() >= 256 {
            images.pop_front();
        }
        images.push_back(raw.into());
    }
}
pub(super) fn known_local_image(raw: &str) -> bool {
    LOCAL_IMAGES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|u| u == raw)
}

/// A literal LAN or loopback address explicitly selected by the user grants just that origin.
pub(super) async fn addresses(
    source: Option<&Url>,
    target: &Url,
) -> Result<Vec<SocketAddr>, String> {
    web_url(target.as_str())?;
    let port = target.port_or_known_default().ok_or_else(denied)?;
    #[cfg(feature="light-engines")]
    if std::env::var_os("FOURMAT_TEST_OFFLINE").is_some() && std::env::var_os("FOURMAT_TEST_PROFILE").is_some(){
        return Err(denied());
    }
    let explicit = source.is_some_and(|s| same_private_origin(s, target));
    if let Some(ip) = literal(target) {
        return (public(ip) || explicit)
            .then(|| vec![SocketAddr::new(ip, port)])
            .ok_or_else(denied);
    }
    let host = target.host_str().ok_or_else(denied)?;
    if explicit && host == "localhost" {
        return Ok(vec![
            SocketAddr::from(([127, 0, 0, 1], port)),
            SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
        ]);
    }
    let dns = host.trim_end_matches('.');
    if !dns.contains('.')
        || [
            ".local",
            ".localhost",
            ".internal",
            ".home.arpa",
            ".onion",
            ".invalid",
            ".test",
        ]
        .iter()
        .any(|suffix| dns.ends_with(suffix))
    {
        return Err(denied());
    }
    // The final dot avoids Windows applying LAN search suffixes.
    let absolute = format!("{dns}.");
    let ips: Vec<_> = timeout(
        Duration::from_secs(8),
        lookup_host((absolute.as_str(), port)),
    )
    .await
    .map_err(|_| denied())?
    .map_err(|_| denied())?
    .collect();
    if ips.is_empty() || ips.iter().any(|a| !public(a.ip())) {
        return Err(denied());
    }
    Ok(ips)
}

pub(crate) async fn client_for(
    source: Option<&Url>,
    target: &Url,
) -> Result<reqwest::ClientBuilder, String> {
    let mut addrs = addresses(source, target).await?;
    // Pin only the IP. reqwest then uses the explicit URL port or the default for its scheme,
    // including port 443 after an allowed HTTP-to-HTTPS upgrade on the same public host.
    for addr in &mut addrs {
        addr.set_port(0);
    }
    Ok(reqwest::Client::builder()
        .no_proxy()
        .referer(false)
        .resolve_to_addrs(target.host_str().ok_or_else(denied)?, &addrs))
}

pub(super) async fn cover_response(
    source: Option<&Url>,
    mut url: Url,
) -> Option<reqwest::Response> {
    for _ in 0..=4 {
        let response = client_for(source, &url)
            .await
            .ok()?
            .timeout(Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?
            .get(url.clone())
            .send()
            .await
            .ok()?;
        if !response.status().is_redirection() {
            return response.error_for_status().ok();
        }
        let next = url
            .join(
                response
                    .headers()
                    .get(reqwest::header::LOCATION)?
                    .to_str()
                    .ok()?,
            )
            .ok()?;
        if url.scheme() == "https" && next.scheme() != "https" {
            return None;
        }
        url = web_url(next.as_str()).ok()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn private_targets_require_the_exact_explicit_origin() {
        let user = Url::parse("http://127.0.0.1:8082/movie").unwrap();
        let page = Url::parse("https://media.example/video").unwrap();
        for value in [
            "http://127.0.0.1:8082/image",
            "http://[::1]:8082/image",
            "http://[::ffff:127.0.0.1]/image",
            "http://192.168.10.2/image",
            "http://169.254.1.1/image",
            "http://100.64.0.1/image",
            "http://gateway.local/image",
        ] {
            let target = Url::parse(value).unwrap();
            assert!(addresses(Some(&page), &target).await.is_err());
            assert!(addresses(None, &target).await.is_err());
        }
        assert!(
            addresses(Some(&user), &user.join("/poster").unwrap())
                .await
                .is_ok()
        );
        assert!(
            addresses(Some(&user), &Url::parse("http://127.0.0.1:8083/").unwrap())
                .await
                .is_err()
        );
    }
}
