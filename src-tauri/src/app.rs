use crate::{
    media,
    queue::{self, Core, changed},
    store::{self, Result},
    tools,
};
use rusqlite::params;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .ok_or_else(|| format!("Paramètre manquant ({key}).").into())
}

#[cfg(windows)]
fn launch(value: &std::ffi::OsStr) -> Result<()> {
    use std::{os::windows::ffi::OsStrExt, ptr::null};
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide: Vec<_> = value.encode_wide().chain([0]).collect();
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    if rc as usize <= 32 {
        return Err(
            "Windows ne peut pas ouvrir cet élément. Vérifiez l’application associée.".into(),
        );
    }
    Ok(())
}
#[cfg(not(windows))]
fn launch(value: &std::ffi::OsStr) -> Result<()> {
    Ok(open::that(value)?)
}

fn media_path(path: &Path, entry: &Value) -> Result<crate::files::MediaFile> {
    Ok(crate::files::library_media(path, entry)?)
}

async fn external(app: &AppHandle, core: &Core, path: PathBuf, entry: Value) -> Result<()> {
    let playback = app.state::<Arc<crate::playback::Playback>>().inner().clone();
    let profile = core.data.clone();
    tokio::task::spawn_blocking(move || {
        let file = media_path(&path, &entry)?;
        playback.open_external(&profile, &path, file, |p| launch(p.as_os_str()))
    }).await?
}

async fn library(core: &Core, app: &AppHandle, p: &Value) -> Result<Value> {
    let id = field(p, "id")?;
    let op = field(p, "op")?;
    let mut entry = if op == "relocate" {
        // A user can remove a library entry and keep its completed task.
        // Relink the task in that case, without re-creating the removed entry.
        store::completed_item(&core.lock().db, id)?
    } else {
        store::item(&core.lock().db, id)?
    };
    let path = PathBuf::from(field(&entry, "path")?);
    match op {
        "open" => {
            external(app, core, path, entry).await?;
        }
        "folder" => {
            let _file = media_path(&path, &entry)?;
            #[cfg(windows)]
            tokio::task::spawn_blocking(move || crate::desktop::reveal(&path)).await??;
            #[cfg(not(windows))]
            launch(path.parent().ok_or("Dossier introuvable.")?.as_os_str())?;
        }
        "source" => {
            let entry = crate::private_links::restore(entry)?;
            let raw = field(&entry, "url")?;
            store::web(raw)?;
            launch(raw.as_ref())?;
        }
        "preview" => {
            let file = media_path(&path, &entry)?;
            return Ok(json!(app.state::<Arc<crate::playback::Playback>>().preview(file, &path)));
        }
        "remove" | "delete" => {
            if op == "delete" {
                if p["confirmed"] != true {
                    return Err("Confirmez la suppression du fichier.".into());
                }
                tokio::task::spawn_blocking(move || crate::files::recycle_media(&path, &entry)).await??;
            }
            core.lock()
                .db
                .execute("DELETE FROM library WHERE id=?", [id])?;
        }
        "relocate" => {
            let ext = field(&entry, "format")?.to_owned();
            let Some(selected) = rfd::AsyncFileDialog::new()
                .set_title(p["dialogTitle"].as_str().unwrap_or("Retrouver le média"))
                .add_filter(ext.to_uppercase(), &[ext.as_str()])
                .pick_file()
                .await
            else {
                return Ok(Value::Null);
            };
            let new = selected.path();
            let file = crate::files::checked_media(new)?;
            if !new
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(&ext))
                || Some(file.length()?) != entry["size"].as_u64()
            {
                return Err("Le format ou la taille diffère du fichier enregistré.".into());
            }
            entry["path"] = json!(new);
            entry["fileIdentity"] = json!(file.identity()?);
            let mut i = core.lock();
            let tx = i.db.transaction()?;
            tx.execute(
                "UPDATE library SET body=?1 WHERE id=?2",
                params![entry.to_string(), id],
            )?;
            tx.execute(
                "UPDATE tasks SET path=?1,progress=json_set(progress,'$.fileIdentity',?2) WHERE id=?3",
                params![new.to_string_lossy(), entry["fileIdentity"].as_str(), id],
            )?;
            tx.commit()?;
        }
        _ => return Err("Action de bibliothèque inconnue.".into()),
    }
    changed(app);
    Ok(Value::Null)
}

async fn exit_clean(core: Arc<Core>, app: AppHandle) {
    #[cfg(feature="light-engines")]
    crate::provision::cancel();
    core.shutdown();
    while core.busy() {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
    app.exit(0);
}

async fn dispatch(core: Arc<Core>, app: AppHandle, action: &str, p: Value) -> Result<Value> {
    #[cfg(not(feature="light-engines"))]
    if action=="engineSetupStatus" {return Ok(json!({"ready":true}))}
    #[cfg(feature="light-engines")] {
        use crate::provision;
        match action {
            "engineSetupStatus"=>return Ok(provision::status(&core.data)),
            "engineSetupCancel"=>{provision::cancel();return Ok(Value::Null)},
            "engineSetupLicense"=>{launch(provision::license(p["index"].as_u64().ok_or("index")?)?.as_ref())?;return Ok(Value::Null)},
            "engineSetupInstall"|"engineSetupImport"=>{
                provision::start(&core.data,action=="engineSetupImport").await?;
                core.wake.notify_one();
                return Ok(Value::Null)
            },
            _=>{}
        }
        if (matches!(action,"thumbnail"|"analyze"|"enqueue"|"update"|"rollback"|"diagnostics") ||
            (action=="control" && matches!(p["op"].as_str(),Some("resume"|"retry")))) && provision::active(&core.data).is_none(){
            if action=="thumbnail"{return Ok(Value::Null)}
            if action=="diagnostics"{return Ok(json!({"components":[],"log":store::logs(&core.lock().db)?}))}
            return Err("Outils indisponibles.".into())
        }
    }
    match action {
        "snapshot" => return core.snapshot(),
        "thumbnail" => {
            let tools = core.tools();
            let path = if let Some(id) = p["itemId"].as_str() {
                let item = store::completed_item(&core.lock().db, id).ok();
                if let Some(item) = item.and_then(|v| crate::private_links::restore(v).ok()) { core.thumbnails.finished(&tools,&item).await } else { None }
            } else if let Some(id) = p["taskId"].as_str() {
                let spec = store::task_spec(&core.lock().db, id).ok();
                if let Some(url) = spec.as_ref().and_then(|v| v["media"]["thumbnail"].as_str()) {
                    core.thumbnails.source(&tools, url, &core.thumbnails.stop).await
                } else { None }
            } else if let Some(url) = p["url"].as_str() {
                core.thumbnails.source(&tools, url, &core.thumbnails.stop).await
            } else { None };
            if let Some(path) = path {
                app.asset_protocol_scope().allow_file(&path)?;
                return Ok(json!(path));
            }
            return Ok(Value::Null);
        }
        "pasteText" => return Ok(json!(crate::clipboard::read_text()?)),
        "outputPreview" => return Ok(media::output_preview(&p["media"], &p["spec"])?),
        "namingPreview" => return Ok(json!(format!("{}.mp4", crate::files::basename(&p)))),
        "analyze" => {
            let url = field(&p, "url")?;
            let key = field(&p, "token")?.to_owned();
            store::web(url)?;
            let token = CancellationToken::new();
            {
                let mut i = core.lock();
                if i.closing || i.maintenance || i.analyses.len() >= 8 || key.len() > 128 {
                    return Err("Le moteur est temporairement occupé.".into());
                }
                if i.analyses.contains_key(&key) {
                    return Err("Cette analyse est déjà lancée.".into());
                }
                i.analyses.insert(key.clone(), token.clone());
            }
            let result = media::analyze(
                &core.tools(),
                url,
                p["page"].as_u64().unwrap_or(1).clamp(1, 100000) as u32,
                token,
            )
            .await;
            let mut i = core.lock();
            i.analyses.remove(&key);
            match &result {
                Ok(_) => store::log(&i.db, "Analyse terminée.")?,
                Err(message) => store::log(&i.db, &crate::diagnostic::summary(message))?,
            }
            return Ok(result?);
        }
        "cancelAnalysis" => {
            if let Some(token) = core.lock().analyses.get(field(&p, "token")?) {
                token.cancel();
            }
        }
        "enqueue" => {
            if let Some(path) = p["spec"]["destination"].as_str().filter(|s| !s.is_empty()) {
                core.require_destination(Path::new(path))?;
            }
            let res = store::enqueue(
                &mut core.lock().db,
                p["spec"].clone(),
                p["duplicate"] != "copy",
            )?;
            core.wake.notify_one();
            changed(&app);
            return Ok(res);
        }
        "control" => {
            let ids: Vec<String> = serde_json::from_value(p["ids"].clone())?;
            if ids.len() > 10_000 { return Err("Vérifiez les valeurs des réglages.".into()); }
            queue::control(&core, &ids, field(&p, "op")?)?;
        }
        "settings" => core.save_settings(serde_json::from_value(p["settings"].clone())?)?,
        "interfaceLanguage" => {
            let language = field(&p, "language")?;
            if !store::supported_language(language) {
                return Err("Langue non prise en charge.".into());
            }
            core.lock().db.execute(
                "UPDATE settings SET body=json_set(body,'$.interfaceLanguage',?1) WHERE id=1",
                [language],
            )?;
        }
        "chooseDir" => {
            let folder = rfd::AsyncFileDialog::new()
                .set_title(
                    p["dialogTitle"]
                        .as_str()
                        .unwrap_or("Choisir le dossier de destination"),
                )
                .pick_folder()
                .await;
            let selected = match folder {
                Some(folder) => Some(core.grant_directory(folder.path())?),
                None => None,
            };
            return Ok(json!(selected));
        }
        "library" => return library(&core, &app, &p).await,
        "closePreview" => {
            app.state::<Arc<crate::playback::Playback>>().close(field(&p, "token")?);
            return Ok(Value::Null);
        }
        "openTask" | "revealTask" => {
            let item = store::completed_item(&core.lock().db, field(&p, "id")?)?;
            let path = PathBuf::from(field(&item, "path")?);
            if action == "openTask" {
                external(&app, &core, path, item).await?;
            } else {
                let Ok(_file) = media_path(&path, &item) else { return Ok(json!("missing")); };
                #[cfg(windows)]
                tokio::task::spawn_blocking(move || crate::desktop::reveal(&path)).await??;
                #[cfg(not(windows))]
                launch(path.parent().ok_or("Dossier introuvable.")?.as_os_str())?;
            }
        }
        "taskbar" => {
            use tauri::window::{ProgressBarState, ProgressBarStatus};
            if let Some(window) = app.get_webview_window("main") {
                let progress = p["value"].as_u64().map(|n| n.min(100));
                let status = if progress.is_some() {
                    ProgressBarStatus::Normal
                } else if p["value"] == "busy" {
                    ProgressBarStatus::Indeterminate
                } else {
                    ProgressBarStatus::None
                };
                window.set_progress_bar(ProgressBarState {
                    status: Some(status),
                    progress,
                })?;
            }
            return Ok(Value::Null);
        }
        "completionNotice" => {
            #[cfg(windows)]
            if store::settings(&core.lock().db)?.notifications {
                let id = field(&p, "id")?.to_owned();
                let title: String = field(&p, "title")?.chars().take(180).collect();
                let body: String = field(&p, "body")?.chars().take(320).collect();
                tokio::task::spawn_blocking(move || crate::desktop::notify(app, id, &title, &body))
                    .await??;
            }
            return Ok(Value::Null);
        }
        "diagnostics" => {
            let list = tools::diagnostics(&core.tools()).await;
            return Ok(json!({"components":list,"log":store::logs(&core.lock().db)?}));
        }
        "appUpdateEnabled" => return Ok(json!(crate::app_update::enabled()?)),
        "checkAppUpdate" => return crate::app_update::check(&app).await,
        "installAppUpdate" => {
            let version = field(&p, "version")?;
            {
                let mut i = core.lock();
                if i.maintenance
                    || i.closing
                    || !i.running.is_empty()
                    || !i.analyses.is_empty()
                    || i.db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tasks WHERE state='waiting')",
                        [],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    return Err("Attendez la fin des opérations en cours.".into());
                }
                i.maintenance = true;
            }
            let result = crate::app_update::install(&app, version).await;
            core.lock().maintenance = false;
            core.wake.notify_one();
            result?;
        }
        "update" | "rollback" => {
            {
                let mut i = core.lock();
                if i.maintenance || i.closing || !i.running.is_empty() || !i.analyses.is_empty() {
                    return Err("Attendez la fin des opérations en cours.".into());
                }
                i.maintenance = true;
            }
            let result = if action == "update" {
                tools::update(&core.resources, &core.data).await
            } else {
                tools::rollback(&core.resources, &core.data).await
            };
            let mut i = core.lock();
            i.maintenance = false;
            core.wake.notify_one();
            store::log(
                &i.db,
                if result.is_ok() {
                    "Maintenance du moteur terminée."
                } else {
                    "Échec de la maintenance du moteur."
                },
            )?;
            result?;
        }
        "readLog" => return Ok(json!(store::logs(&core.lock().db)?)),
        "exportLog" => {
            let lines = store::logs(&core.lock().db)?;
            let selected = rfd::AsyncFileDialog::new()
                .set_title(
                    p["dialogTitle"]
                        .as_str()
                        .unwrap_or("Exporter le journal local"),
                )
                .set_file_name("4MAT-journal.txt")
                .add_filter("TXT", &["txt"])
                .save_file()
                .await;
            if let Some(file) = selected {
                std::fs::write(file.path(), lines.join("\r\n"))?;
                return Ok(json!(file.path()));
            }
            return Ok(Value::Null);
        }
        "close" => match field(&p, "op")? {
            "exit" => {
                tauri::async_runtime::spawn(exit_clean(core.clone(), app.clone()));
            }
            "hide" => {
                if let Some(w) = app.get_webview_window("main") {
                    w.minimize()?;
                }
            }
            _ => return Err("Comportement de fermeture inconnu.".into()),
        },
        _ => return Err("Commande inconnue.".into()),
    }
    changed(&app);
    Ok(Value::Null)
}

#[tauri::command]
async fn request(
    state: State<'_, Arc<Core>>,
    app: AppHandle,
    action: String,
    payload: Value,
) -> std::result::Result<Value, String> {
    dispatch(state.inner().clone(), app, &action, payload)
        .await
        .map_err(|e| e.to_string())
}

pub fn run() {
    let app = tauri::Builder::default()
        .manage(Arc::new(crate::playback::Playback::default()))
        .register_asynchronous_uri_scheme_protocol("fourmat-media", crate::playback::protocol)
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(crate::app_update::Pending::default())
        .setup(|app| {
            // Match the AppUserModelID used by NSIS shortcuts and toast notifications.
            #[cfg(windows)]
            unsafe {
                windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
                    &windows::core::HSTRING::from(app.config().identifier.as_str()),
                )?;
            }
            let profile = std::env::var("FOURMAT_TEST_PROFILE")
                .ok()
                .and_then(|id| uuid::Uuid::parse_str(&id).ok())
                .map(|id| {
                    std::env::temp_dir()
                        .join("4mat-validation")
                        .join(id.to_string())
                });
            let data = profile.clone().unwrap_or(app.path().app_local_data_dir()?);
            let downloads = match &profile {
                Some(dir) => std::env::temp_dir().join("4mat-validation-downloads")
                    .join(dir.file_name().expect("UUID du profil de recette")),
                None => app.path().download_dir()?,
            }.join(app.config().product_name.as_deref().unwrap_or("4MAT"));
            let resources = app.path().resource_dir()?;
            let core = Core::new(data, resources, downloads)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            app.manage(core.clone());
            tauri::WebviewWindowBuilder::from_config(app.handle(), &app.config().app.windows[0])?
                .on_navigation(local_document)
                .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
                .build()?;
            tauri::async_runtime::spawn(queue::scheduler(core, app.handle().clone()));
            Ok(())
        })
        .on_window_event(|w, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let core = w.state::<Arc<Core>>().inner().clone();
                if core.lock().closing {
                    api.prevent_close();
                    return;
                }
                let busy = core.busy()
                    || core
                        .lock()
                        .db
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM tasks WHERE state='waiting')",
                            [],
                            |r| r.get::<_, bool>(0),
                        )
                        .unwrap_or(false);
                if busy {
                    api.prevent_close();
                    let behavior = store::settings(&core.lock().db)
                        .map(|s| s.close_behavior)
                        .unwrap_or_default();
                    match behavior.as_str() {
                        "background" => {
                            let _ = w.minimize();
                        }
                        "interrupt" => {
                            tauri::async_runtime::spawn(exit_clean(core, w.app_handle().clone()));
                        }
                        _ => {
                            let _ = w.emit("closing", ());
                        }
                    }
                } else {
                    core.shutdown();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!());
    if let Err(e) = app {
        rfd::MessageDialog::new()
            .set_title("4MAT")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Impossible d’ouvrir 4MAT.\n{e}"))
            .show();
    }
}

fn local_document(url: &url::Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() { return false; }
    match (url.scheme(), url.host_str(), url.port()) {
        ("http" | "https", Some("tauri.localhost"), None) | ("tauri", Some("localhost"), None) => true,
        ("http", Some("localhost"), Some(1420)) => cfg!(debug_assertions),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_navigation_uses_only_the_packaged_origin() {
        for (address, allowed) in [
            ("http://tauri.localhost/", true), ("https://tauri.localhost/", true),
            ("https://example.test/", false), ("http://tauri.localhost:1421/", false),
            ("https://tauri.localhost.example.test/", false), ("file:///sample.html", false),
        ] {
            assert_eq!(local_document(&url::Url::parse(address).unwrap()), allowed);
        }
    }
    #[test]
    fn a_replacement_with_the_same_length_is_not_the_library_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clip.mp4");
        let header = b"\0\0\0\x18ftypisom\0\0\0\0isommp42";
        std::fs::write(&path, header).unwrap();
        let entry = json!({"fileIdentity":crate::files::identity_at(&path).unwrap(),"size":header.len()});
        assert!(media_path(&path, &entry).is_ok());
        std::fs::rename(&path, dir.path().join("original.mp4")).unwrap();
        std::fs::write(&path, header).unwrap();
        assert!(media_path(&path, &entry).is_err());
    }
}
