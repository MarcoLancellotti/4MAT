use crate::store::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};
use url::Url;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Source {
    source: String,
    owner: String,
    repository: String,
    manifest_url: String,
    public_key: String,
}

impl Source {
    fn bundled() -> Result<Self> {
        Ok(serde_json::from_str(include_str!("../update-source.json"))?)
    }

    fn endpoint(&self) -> Result<Option<Url>> {
        if self.public_key.trim().is_empty() {
            return Ok(None);
        }
        let valid_name = |name: &str| {
            !name.is_empty()
                && !matches!(name, "." | "..")
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        };
        let endpoint = match self.source.as_str() {
            "github" if valid_name(&self.owner) && valid_name(&self.repository) => {
                Url::parse(&format!(
                    "https://github.com/{}/{}/releases/latest/download/latest.json",
                    self.owner, self.repository
                ))?
            }
            "manifest" => Url::parse(&self.manifest_url)?,
            _ => return Err("Source de mise à jour non configurée.".into()),
        };
        if endpoint.scheme() != "https"
            || !endpoint.has_host()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
        {
            return Err("Adresse de mise à jour invalide.".into());
        }
        Ok(Some(endpoint))
    }
}

#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

pub fn enabled() -> Result<bool> {
    Ok(Source::bundled()?.endpoint()?.is_some())
}

fn updater<R: Runtime>(app: &AppHandle<R>, endpoint: Url, key: &str) -> Result<Updater> {
    Ok(app
        .updater_builder()
        .endpoints(vec![endpoint])?
        .pubkey(key.trim())
        .target("windows-x86_64")
        .version_comparator(|current, release| {
            release.version.pre.is_empty() && release.version > current
        })
        .timeout(Duration::from_secs(60))
        .build()?)
}

pub async fn check(app: &AppHandle) -> Result<Value> {
    let source = Source::bundled()?;
    let endpoint = source
        .endpoint()?
        .ok_or("Source de mise à jour non configurée.")?;
    let update = updater(app, endpoint, &source.public_key)?
        .check()
        .await
        .map_err(|_| "Impossible de vérifier la mise à jour de 4MAT.")?;
    if let Some(item) = &update {
        let name = format!("4MAT_{}_x64-setup.exe", item.version);
        if item
            .download_url
            .path_segments()
            .and_then(|mut segments| segments.next_back())
            != Some(name.as_str())
            || item.download_url.scheme() != "https"
            || item.signature.trim().is_empty()
        {
            return Err("Fichier de mise à jour Windows invalide.".into());
        }
    }
    let info = update
        .as_ref()
        .map(|u| json!({"version":u.version,"notes":u.body}));
    *app.state::<Pending>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = update;
    Ok(json!(info))
}

pub async fn install(app: &AppHandle, version: &str) -> Result<()> {
    let update = app
        .state::<Pending>()
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|u| u.version == version)
        .ok_or("Vérifiez de nouveau la mise à jour.")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|_| {
            "Échec de la mise à jour. Vérifiez la connexion et la signature du paquet.".into()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: &str = include_str!("../../tests/fixtures/update/test.pub");
    const SIGNATURE: &str = include_str!("../../tests/fixtures/update/sample.sig");

    #[tokio::test]
    async fn local_manifest_and_signature() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = Url::parse(&format!(
            "https://{}/latest.json",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        drop(listener);
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.config_mut().plugins.0.insert(
            "updater".into(),
            json!({"pubkey":"","requireSignedVersion":true}),
        );
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let updater = updater(app.handle(), endpoint, KEY).unwrap();
        let mut manifest = json!({"version":"0.1.0","notes":"Local","platforms":{"windows-x86_64":{
            "signature":SIGNATURE.trim(), "url":"https://127.0.0.1/4MAT_1.10.0_x64-setup.exe"}}});
        assert!(updater.restore_update(manifest.clone()).unwrap().is_none());
        manifest["version"] = json!("2.0.0-rc.1");
        assert!(updater.restore_update(manifest.clone()).unwrap().is_none());
        manifest["version"] = json!("1.10.0");
        let update = updater.restore_update(manifest.clone()).unwrap().unwrap();
        assert_eq!(update.body.as_deref(), Some("Local"));
        assert!(update.verify(b"4MAT signed update fixture").is_ok());
        assert!(update.install(b"altered, never launched").is_err());
        manifest["version"] = json!("2.0.0");
        assert!(
            updater
                .restore_update(manifest.clone())
                .unwrap()
                .unwrap()
                .verify(b"4MAT signed update fixture")
                .is_err()
        );
        manifest["platforms"] = json!({});
        assert!(updater.restore_update(manifest).is_err());
        assert!(
            updater
                .restore_update(json!({"version":"invalid"}))
                .is_err()
        );
        assert!(updater.check().await.is_err());
    }
}
