use crate::{
    files, media,
    store::{self, Result, Settings},
    tools,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::{Notify, Semaphore};
use tokio_util::sync::CancellationToken;

pub struct Active {
    pub token: CancellationToken,
    target: Option<String>,
    latest: Value,
    checkpoint: Instant,
    rate: media::TransferRate,
}
pub struct Inner {
    pub db: Connection,
    pub running: HashMap<String, Active>,
    pub analyses: HashMap<String, CancellationToken>,
    selected_dirs: HashSet<PathBuf>,
    pub maintenance: bool,
    pub closing: bool,
    processing: Arc<Semaphore>,
    permits: usize,
}
pub struct Core {
    pub thumbnails: media::thumbnails::Cache,
    inner: Mutex<Inner>,
    pub data: PathBuf,
    pub resources: PathBuf,
    pub default_dir: PathBuf,
    pub wake: Notify,
    _instance: fs::File,
}
impl Core {
    pub fn new(data: PathBuf, resources: PathBuf, default_dir: PathBuf) -> Result<Arc<Self>> {
        fs::create_dir_all(&data)?;
        let instance = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(data.join("session.lock"))?;
        instance
            .try_lock()
            .map_err(|_| "Une autre fenêtre 4MAT utilise déjà cette bibliothèque.")?;
        #[cfg(feature="light-engines")]
        crate::provision::recover(&data);
        let db = store::open(&data.join("4mat.sqlite3"), &default_dir)?;
        let permits = store::settings(&db)?.processing;
        let core = Arc::new(Self {
            thumbnails: media::thumbnails::Cache::new(&data),
            inner: Mutex::new(Inner {
                db,
                running: HashMap::new(),
                analyses: HashMap::new(),
                selected_dirs: HashSet::new(),
                maintenance: false,
                closing: false,
                processing: Arc::new(Semaphore::new(permits)),
                permits,
            }),
            data,
            resources,
            default_dir,
            wake: Notify::new(),
            _instance: instance,
        });
        recover_publications(&core)?;
        Ok(core)
    }
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn tools(&self) -> tools::Tools {
        tools::resolve(&self.resources, &self.data)
    }
    pub fn busy(&self) -> bool {
        let i = self.lock();
        !i.running.is_empty() || !i.analyses.is_empty() || i.maintenance
    }
    pub fn shutdown(&self) {
        self.thumbnails.stop.cancel();
        let mut i = self.lock();
        i.closing = true;
        for job in i.running.values_mut() {
            job.target = Some("interrupted".into());
            job.token.cancel();
        }
        for token in i.analyses.values() {
            token.cancel();
        }
    }
    pub fn save_settings(&self, s: Settings) -> Result<()> {
        s.validate()?;
        self.require_destination(Path::new(&s.destination))?;
        let i = self.lock();
        let old = store::settings(&i.db)?;
        if !i.running.is_empty()
            && (old.rate_limit != s.rate_limit || old.concurrency != s.concurrency)
        {
            return Err("Mettez les transferts en pause pour modifier la vitesse ou le nombre de téléchargements simultanés.".into());
        }
        i.db.execute(
            "UPDATE settings SET body=? WHERE id=1",
            [serde_json::to_string(&s)?],
        )?;
        self.wake.notify_one();
        Ok(())
    }
    pub fn scratch(&self, id: &str) -> PathBuf {
        self.data.join("travail").join(id)
    }
    pub fn require_destination(&self, path: &Path) -> Result<()> {
        let inner = self.lock();
        if path == self.default_dir || path == Path::new(&store::settings(&inner.db)?.destination) || inner.selected_dirs.contains(path) {
            Ok(())
        } else {
            Err("Choisissez un dossier de destination.".into())
        }
    }
    pub fn grant_directory(&self, chosen: &Path) -> Result<PathBuf> {
        // Preserve the ordinary path spelling when it already identifies a
        // stable directory. Resolve a deliberately selected junction once.
        let path = if files::directories(chosen, false).is_ok() { chosen.to_owned() } else {
            let real = fs::canonicalize(chosen)?;
            files::directories(&real, false)?;
            real
        };
        files::personal_folder(&path, &self.data)?;
        self.lock().selected_dirs.insert(path.clone());
        Ok(path)
    }
    pub fn snapshot(&self) -> Result<Value> {
        let inner = self.lock();
        let mut view = store::snapshot(&inner.db, &self.default_dir)?;
        for task in view["tasks"].as_array_mut().into_iter().flatten() {
            if let Some(fields) = task["id"]
                .as_str()
                .and_then(|id| inner.running.get(id))
                .and_then(|job| job.latest.as_object())
            {
                task.as_object_mut().unwrap().extend(fields.clone());
            }
        }
        Ok(view)
    }
}

pub fn changed(app: &AppHandle) {
    let _ = app.emit("changed", ());
}

type Job = (String, Value, CancellationToken, Arc<Semaphore>);
fn next(core: &Core) -> Result<Option<Job>> {
    #[cfg(all(feature="light-engines",not(test)))]
    if crate::provision::active(&core.data).is_none(){return Ok(None)}
    let mut i = core.lock();
    if i.closing || i.maintenance {
        return Ok(None);
    }
    let s = store::settings(&i.db)?;
    if s.processing > i.permits {
        i.processing.add_permits(s.processing - i.permits);
        i.permits = s.processing;
    } else if s.processing < i.permits {
        i.permits -= i.processing.forget_permits(i.permits - s.processing);
    }
    // At very low caps every active slot must still receive at least 1 KiB/s.
    let slots = if s.rate_limit == 0 {
        s.concurrency
    } else {
        s.concurrency.min(s.rate_limit as usize)
    };
    if i.running.len() >= slots {
        return Ok(None);
    }
    let row:Option<(String,String)>=i.db.query_row("SELECT id,spec FROM tasks WHERE state='waiting' AND retry_after<=unixepoch() ORDER BY position LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
    let Some((id, body)) = row else {
        return Ok(None);
    };
    if uuid::Uuid::parse_str(&id).is_err() {
        i.db.execute("UPDATE tasks SET state='error' WHERE id=?", [&id])?;
        return Ok(None);
    }
    let mut spec = match crate::private_links::restore(serde_json::from_str(&body)?) {
        Ok(spec) => spec,
        Err(_) => {
            i.db.execute("UPDATE tasks SET state='error',progress=json_object('detail','Windows ne peut pas protéger ou relire le lien de cette tâche.') WHERE id=?", [&id])?;
            return Ok(None);
        }
    };
    spec["rateLimit"] = json!(s.rate_limit / (slots as u64));
    i.db.execute(
        "UPDATE tasks SET state='analyzing',progress='{}' WHERE id=?",
        [&id],
    )?;
    let token = CancellationToken::new();
    i.running.insert(
        id.clone(),
        Active {
            token: token.clone(),
            target: None,
            latest: Value::Null,
            checkpoint: Instant::now(),
            rate: media::TransferRate::default(),
        },
    );
    Ok(Some((id, spec, token, i.processing.clone())))
}

pub async fn scheduler(core: Arc<Core>, app: AppHandle) {
    loop {
        while let Ok(Some(job)) = next(&core) {
            changed(&app);
            tauri::async_runtime::spawn(worker(core.clone(), app.clone(), job));
        }
        if core.lock().closing {
            break;
        }
        tokio::select! { _=core.wake.notified()=>(),_=tokio::time::sleep(Duration::from_secs(2))=>() }
    }
}

async fn worker(core: Arc<Core>, app: AppHandle, (id, spec, token, semaphore): Job) {
    let dir = core.scratch(&id);
    let callback = {
        let core = core.clone();
        let id = id.clone();
        let app = app.clone();
        let last = Mutex::new(None::<(Instant, &str, Value)>);
        let attempt = uuid::Uuid::new_v4().to_string();
        Arc::new(move |mut data: Value| {
            let state = match data["state"].as_str() {
                Some("analyzing") => "analyzing",
                Some("downloading") => "downloading",
                Some("processing") => "processing",
                _ => return,
            };
            let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((posted, prior_state, prior)) = &*last {
                let first_bytes = prior["bytes"].as_u64().unwrap_or(0) == 0
                    && data["bytes"].as_u64().unwrap_or(0) > 0;
                let first_percent = prior["percent"].is_null() && data["percent"].is_number();
                if state == *prior_state
                    && prior["detail"] == data["detail"]
                    && !first_bytes
                    && !first_percent
                    && posted.elapsed() < Duration::from_millis(180)
                {
                    return;
                }
            }
            let mut i = core.lock();
            let Some(job) = i
                .running
                .get_mut(&id)
                .filter(|job| !job.token.is_cancelled())
            else {
                return;
            };
            if state == "downloading" {
                job.rate.measure(&mut data);
            }
            data["attempt"] = json!(attempt);
            data["id"] = json!(id);
            data["revision"] = json!(job.latest["revision"].as_u64().unwrap_or(0) + 1);
            let transition = job.latest["state"] != state;
            job.latest = data.clone();
            if transition || job.checkpoint.elapsed() >= Duration::from_secs(3) {
                job.checkpoint = Instant::now();
                let _ = i.db.execute(
                    "UPDATE tasks SET state=?1,progress=?2 WHERE id=?3",
                    params![state, data.to_string(), id],
                );
            }
            let _ = app.emit("transfer-progress", &data);
            *last = Some((Instant::now(), state, data));
            if transition {
                changed(&app);
            }
        })
    };
    let outcome: Result<PathBuf> = async {
        let recovery_core = core.clone();
        let recovery_id = id.clone();
        let recovery_spec = spec.clone();
        if let Some(path) = tokio::task::spawn_blocking(move || {
            recover_task(&recovery_core, &recovery_id, &recovery_spec)
        })
        .await??
        {
            return Ok(path);
        }
        let _work = files::directories(&dir, true)?;
        let folder = files::destination(&spec)?;
        files::personal_folder(&folder, &core.data)?;
        tempfile::NamedTempFile::new_in(&folder)
            .map_err(|e| format!("Destination inaccessible en écriture. {e}"))?;
        let estimate = spec["media"]["formats"]
            .as_array()
            .and_then(|f| f.iter().filter_map(|v| v["size"].as_u64()).min())
            .unwrap_or(0);
        files::validate_space(&dir, estimate)?;
        files::validate_space(&folder, estimate)?;
        let engines = core.tools();
        let download = media::download(
            &engines,
            &spec,
            &dir,
            token.clone(),
            callback,
            semaphore,
            &core.thumbnails,
        );
        tokio::pin!(download);
        let mut clock = tokio::time::interval(Duration::from_millis(200));
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let src = loop {
            tokio::select! {
                result = &mut download => break result?,
                _ = clock.tick() => {
                    let mut inner = core.lock();
                    if let Some(job) = inner.running.get_mut(&id)
                        && job.latest["state"] == "downloading" && !job.token.is_cancelled()
                        && job.rate.expire(&mut job.latest, Instant::now())
                    {
                        job.latest["revision"] = json!(job.latest["revision"].as_u64().unwrap_or(0) + 1);
                        let _ = app.emit("transfer-progress", &job.latest);
                    }
                }
            }
        };
        let spec = spec.clone();
        let cancel = token.clone();
        let publisher = core.clone();
        let task = id.clone();
        Ok(tokio::task::spawn_blocking(move || {
            files::personal_folder(&folder, &publisher.data)?;
            let staged = files::prepare(&src, &spec, &cancel)?;
            files::publish(staged, &spec, |receipt| {
                if cancel.is_cancelled() {
                    return Err("Opération interrompue.".into());
                }
                checkpoint(&publisher, &task, receipt)
            })
        })
        .await??)
    }
    .await;
    let published = outcome.is_ok();
    let clean;
    {
        let mut i = core.lock();
        let job = i.running.remove(&id);
        if let Some(active) = &job
            && active.latest.is_object()
        {
            let _ = i.db.execute(
                "UPDATE tasks SET progress=?1 WHERE id=?2",
                params![active.latest.to_string(), id],
            );
        }
        let target = job.and_then(|job| job.target);
        // A successful no-clobber publication wins a cancellation racing the last rename.
        let result = finish(&mut i.db, &id, &spec, &dir, outcome, target.as_deref());
        clean = matches!(result, Ok(true));
        if let Err(e) = result {
            let _ = i.db.execute(
                "UPDATE tasks SET state='error',progress=?1 WHERE id=?2",
                params![
                    json!({"detail":format!("Impossible d’enregistrer le résultat. {e}")})
                        .to_string(),
                    id
                ],
            );
        }
    }
    if clean {
        let _ = fs::remove_dir_all(&dir);
    }
    changed(&app);
    core.wake.notify_one();
    if published {
        let item = store::item(&core.lock().db, &id).ok();
        if let Some(item) = item.and_then(|v| crate::private_links::restore(v).ok()) {
            core.thumbnails.finished(&core.tools(), &item).await;
        }
    }
}

fn checkpoint(core: &Core, id: &str, receipt: &files::Receipt) -> std::result::Result<(), String> {
    files::personal_folder(
        receipt.target.parent().ok_or("Destination manquante.")?,
        &core.data,
    )?;
    let body = serde_json::to_string(receipt).map_err(|e| e.to_string())?;
    core.lock()
        .db
        .execute(
            "INSERT INTO publications(task_id,receipt) VALUES(?1,?2)
        ON CONFLICT(task_id) DO UPDATE SET receipt=excluded.receipt",
            params![id, body],
        )
        .map_err(|e| format!("Impossible de journaliser la publication. {e}"))?;
    Ok(())
}

fn recover_task(core: &Core, id: &str, spec: &Value) -> Result<Option<PathBuf>> {
    let body: Option<String> = core
        .lock()
        .db
        .query_row(
            "SELECT receipt FROM publications WHERE task_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(body) = body else { return Ok(None) };
    let receipt: files::Receipt = serde_json::from_str(&body)?;
    files::personal_folder(
        receipt.target.parent().ok_or("Destination manquante.")?,
        &core.data,
    )?;
    let found = files::recover(receipt, spec, |receipt| checkpoint(core, id, receipt))?;
    if found.is_none() {
        // The destination is online and contains neither the exact final file nor our stage.
        // Keep all user files, including a replacement that happens to have the same title.
        core.lock()
            .db
            .execute("DELETE FROM publications WHERE task_id=?", [id])?;
    }
    Ok(found)
}

fn recover_publications(core: &Core) -> Result<()> {
    let pending = {
        let i = core.lock();
        let mut q =
            i.db.prepare("SELECT t.id,t.spec FROM publications p JOIN tasks t ON t.id=p.task_id")?;
        q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    for (id, body) in pending {
        let spec: Value = serde_json::from_str(&body)?;
        if uuid::Uuid::parse_str(&id).is_err() { continue; }
        let Ok(spec) = crate::private_links::restore(spec) else { continue; };
        let dir = core.scratch(&id);
        match recover_task(core, &id, &spec) {
            Ok(Some(path)) => {
                finish(&mut core.lock().db, &id, &spec, &dir, Ok(path), None)?;
                if uuid::Uuid::parse_str(&id).is_ok() {
                    let _ = fs::remove_dir_all(&dir);
                }
            }
            Ok(None) => {}
            Err(error) => {
                core.lock().db.execute("UPDATE tasks SET state='interrupted',progress=json_object('detail',?1) WHERE id=?2",
                    params![error.to_string(),id])?;
            }
        }
    }
    Ok(())
}

fn finish(
    db: &mut Connection,
    id: &str,
    spec: &Value,
    dir: &Path,
    result: Result<PathBuf>,
    target: Option<&str>,
) -> Result<bool> {
    let tx = db.transaction()?;
    let mut cleanup = false;
    match result {
        Ok(path) => {
            let stats: Value = fs::read(dir.join("result.json"))
                .ok()
                .and_then(|s| serde_json::from_slice(&s).ok())
                .unwrap_or(Value::Null);
            // The journal was committed before publication. A second lookup of
            // the destination name must never enroll an unrelated replacement.
            let body: String = tx.query_row("SELECT receipt FROM publications WHERE task_id=?", [id], |r| r.get(0))?;
            let receipt: files::Receipt = serde_json::from_str(&body)?;
            if receipt.target != path { return Err(files::RESELECT.into()); }
            let size = receipt.length;
            let identity = receipt.identity;
            let m = &spec["media"];
            let item = json!({"id":id,"title":m["title"],"source":m["source"],"url":spec["url"],"thumbnail":m["thumbnail"],
                "kind":spec["kind"],"format":spec["format"],"height":stats["height"],"duration":stats.get("duration").unwrap_or(&m["duration"]),
                "size":size,"fileIdentity":identity,"path":path,"date":chrono::Utc::now().to_rfc3339()});
            tx.execute("INSERT INTO library(id,identity,body) SELECT id,identity,?1 FROM tasks WHERE id=?2",params![crate::private_links::stored(item)?.to_string(),id])?;
            tx.execute(
                "UPDATE tasks SET state='done',path=?1,progress=?2 WHERE id=?3",
                params![
                    path.to_string_lossy(),
                    json!({"bytes":size,"total":size,"fileIdentity":identity}).to_string(),
                    id
                ],
            )?;
            store::log(&tx, "Média vérifié et ajouté à la bibliothèque.")?;
            tx.execute("DELETE FROM publications WHERE task_id=?", [id])?;
            cleanup = true;
        }
        Err(e) => {
            let attempts: u32 =
                tx.query_row("SELECT attempts FROM tasks WHERE id=?", [id], |r| r.get(0))?;
            let msg = e.to_string();
            if target.is_none() {
                store::log(&tx, &crate::diagnostic::summary(&msg))?;
            }
            let retry = target.is_none() && msg.starts_with("TEMPORAIRE:") && attempts < 2;
            let (state, detail) = match target {
                Some("paused") => (
                    "paused",
                    "Transfert arrêté. La reprise dépend des fichiers partiels et de la source."
                        .into(),
                ),
                Some("cancelled") => {
                    cleanup = true;
                    tx.execute("DELETE FROM publications WHERE task_id=?", [id])?;
                    ("cancelled", "Téléchargement annulé.".into())
                }
                Some("interrupted") => (
                    "interrupted",
                    "Session interrompue. Vous pouvez reprendre cette tâche.".into(),
                ),
                _ if retry => (
                    "waiting",
                    format!(
                        "Source temporairement indisponible. Nouvel essai dans {} s.",
                        4_u32.pow(attempts + 1)
                    ),
                ),
                _ => (
                    "error",
                    crate::diagnostic::visible_detail(msg.trim_start_matches("TEMPORAIRE:").trim()),
                ),
            };
            tx.execute("UPDATE tasks SET state=?1,progress=json_set(progress,'$.detail',?2,'$.speed',NULL,'$.eta',NULL),attempts=attempts+?3,retry_after=unixepoch()+?4 WHERE id=?5",
                params![state,detail,i32::from(retry),if retry {4_u32.pow(attempts+1)} else {0},id])?;
            store::log(&tx, &format!("Fin d’opération ({state})."))?;
        }
    }
    tx.commit()?;
    Ok(cleanup)
}

pub fn control(core: &Core, ids: &[String], op: &str) -> Result<()> {
    let mut i = core.lock();
    let Inner { db, running, .. } = &mut *i;
    let tx = db.transaction()?;
    let mut stop = Vec::new();
    let mut clean = Vec::new();
    for id in ids {
        if uuid::Uuid::parse_str(id).is_err() { continue; }
        let row: Option<(String, i64)> = tx
            .query_row("SELECT state,position FROM tasks WHERE id=?", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((state, pos)) = row else { continue };
        if running.contains_key(id) {
            if op == "cancel" || (op == "pause" && state == "downloading") {
                stop.push(id.clone());
            }
            continue;
        }
        let next = match (op, state.as_str()) {
            ("pause", "waiting") => "paused",
            ("resume", "paused" | "interrupted") => "waiting",
            ("retry", "error" | "cancelled" | "interrupted") => "waiting",
            ("cancel", "waiting" | "paused" | "interrupted" | "error") => {
                tx.execute("DELETE FROM publications WHERE task_id=?", [id])?;
                clean.push(id.clone());
                "cancelled"
            }
            ("remove", _) => {
                tx.execute("DELETE FROM tasks WHERE id=?", [id])?;
                clean.push(id.clone());
                continue;
            }
            ("up" | "down", "waiting") => {
                let sql = if op == "up" {
                    "SELECT id,position FROM tasks WHERE state='waiting' AND position<? ORDER BY position DESC LIMIT 1"
                } else {
                    "SELECT id,position FROM tasks WHERE state='waiting' AND position>? ORDER BY position LIMIT 1"
                };
                let other: Option<(String, i64)> = tx
                    .query_row(sql, [pos], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                if let Some((oid, opos)) = other {
                    tx.execute(
                        "UPDATE tasks SET position=?1 WHERE id=?2",
                        params![pos, oid],
                    )?;
                    tx.execute(
                        "UPDATE tasks SET position=?1 WHERE id=?2",
                        params![opos, id],
                    )?;
                }
                continue;
            }
            _ => continue,
        };
        tx.execute("UPDATE tasks SET state=?1,attempts=0,retry_after=0,progress=json_remove(progress,'$.detail','$.eta','$.speed') WHERE id=?2",params![next,id])?;
    }
    tx.commit()?;
    for id in clean {
        let _ = fs::remove_dir_all(core.scratch(&id));
    }
    for id in stop {
        if let Some(job) = running.get_mut(&id) {
            job.target = Some(if op == "pause" { "paused" } else { "cancelled" }.into());
            job.token.cancel();
        }
    }
    core.wake.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, Arc<Core>) {
        let d = tempfile::tempdir().unwrap();
        let core = Core::new(d.path().join("data"), d.path().into(), d.path().join("out")).unwrap();
        (d, core)
    }
    fn add(core: &Core, n: u32) -> String {
        let url = format!("https://example.org/media?entity={n}");
        let spec = json!({"url":url,"media":{"url":url,"source":"example","id":n.to_string(),"formats":[{"id":"17"}]},
            "kind":"video","format":"mp4","profile":"compatible"});
        store::enqueue(&mut core.lock().db, spec, true).unwrap()["id"]
            .as_str()
            .unwrap()
            .into()
    }
    #[test]
    fn reorder_pause_and_cancel() {
        let (_d, core) = setup();
        let first = add(&core, 1);
        let second = add(&core, 2);
        control(&core, std::slice::from_ref(&second), "up").unwrap();
        control(&core, std::slice::from_ref(&first), "pause").unwrap();
        let (id, _, token, _) = next(&core).unwrap().unwrap();
        assert_eq!(id, second);
        assert!(next(&core).unwrap().is_none());
        control(&core, std::slice::from_ref(&second), "cancel").unwrap();
        assert!(token.is_cancelled());
        assert_eq!(
            core.lock().running[&second].target.as_deref(),
            Some("cancelled")
        );
        let snap = store::snapshot(&core.lock().db, &core.default_dir).unwrap();
        assert_eq!(snap["tasks"][0]["state"], "analyzing"); // Only the worker acknowledges process exit.
        control(&core, std::slice::from_ref(&first), "resume").unwrap();
        assert_eq!(next(&core).unwrap().unwrap().0, first);
    }

    #[test]
    fn writes_only_to_default_saved_or_selected_directories() {
        let (root, core) = setup();
        let other = root.path().join("selected");
        fs::create_dir(&other).unwrap();
        assert!(core.require_destination(&other).is_err());
        let mut prefs = store::settings(&core.lock().db).unwrap();
        prefs.destination = other.to_string_lossy().into();
        assert!(core.save_settings(prefs.clone()).is_err());
        assert!(core.grant_directory(&core.data).is_err());
        assert_eq!(core.grant_directory(&other).unwrap(), other);
        core.save_settings(prefs).unwrap();
        assert!(core.require_destination(&core.default_dir).is_ok());
        assert!(core.require_destination(&other).is_ok());
    }
    #[test]
    fn transient_failures_stop_after_two_retries() {
        let (d, core) = setup();
        let id = add(&core, 1);
        for expected in ["waiting", "waiting", "error"] {
            let mut i = core.lock();
            finish(
                &mut i.db,
                &id,
                &Value::Null,
                d.path(),
                Err("TEMPORAIRE: interruption réseau".into()),
                None,
            )
            .unwrap();
            assert_eq!(
                store::snapshot(&i.db, &core.default_dir).unwrap()["tasks"][0]["state"],
                expected
            );
        }
    }
    #[test]
    fn missing_file_allows_new_download() {
        let (d, core) = setup();
        let id = add(&core, 1);
        let src = d.path().join("input");
        fs::write(&src, b"bytes").unwrap();
        let (_, spec, token, _) = next(&core).unwrap().unwrap();
        let staged = files::prepare(&src, &spec, &token).unwrap();
        let file = files::publish(staged, &spec, |receipt| checkpoint(&core, &id, receipt)).unwrap();
        let mut i = core.lock();
        finish(&mut i.db, &id, &spec, d.path(), Ok(file.clone()), None).unwrap();
        assert_eq!(
            store::enqueue(&mut i.db, spec.clone(), true).unwrap()["skipped"],
            true
        );
        fs::remove_file(file).unwrap();
        assert_eq!(
            store::snapshot(&i.db, &core.default_dir).unwrap()["library"][0]["missing"],
            true
        );
        assert_eq!(
            store::enqueue(&mut i.db, spec, true).unwrap()["skipped"],
            false
        );
    }

    #[test]
    fn restart_finishes_verified_stage_without_claiming_identical_user_file() {
        let (root, core) = setup();
        let id = add(&core, 1);
        let (_, spec, token, _) = next(&core).unwrap().unwrap();
        let src = root.path().join("source");
        fs::write(&src, b"verified media").unwrap();
        let mut staged = files::prepare(&src, &spec, &token).unwrap();
        let other = staged.receipt.target.clone();
        checkpoint(&core, &id, &staged.receipt).unwrap();
        // Simulate process loss after journal commit but before no-clobber publication.
        staged.temp.disable_cleanup(true);
        drop(staged);
        fs::write(&other, b"verified media").unwrap();
        drop(core);
        let recovered = Core::new(
            root.path().join("data"),
            root.path().into(),
            root.path().join("out"),
        )
        .unwrap();
        let i = recovered.lock();
        let item = store::item(&i.db, &id).unwrap();
        let ours = PathBuf::from(item["path"].as_str().unwrap());
        assert_ne!(ours, other);
        assert_eq!(fs::read(&other).unwrap(), fs::read(&ours).unwrap());
        assert_eq!(
            store::snapshot(&i.db, &recovered.default_dir).unwrap()["tasks"][0]["state"],
            "done"
        );
        assert_eq!(
            i.db.query_row("SELECT count(*) FROM publications", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn restart_adopts_published_file_once_and_keeps_replacements() {
        for replace in [false, true] {
            let (root, core) = setup();
            let id = add(&core, 1);
            let (_, spec, token, _) = next(&core).unwrap().unwrap();
            let src = root.path().join("source");
            fs::write(&src, b"finished media").unwrap();
            let staged = files::prepare(&src, &spec, &token).unwrap();
            let path =
                files::publish(staged, &spec, |receipt| checkpoint(&core, &id, receipt)).unwrap();
            // Simulate process loss after the rename, while library and task are still uncommitted.
            drop(core);
            if replace {
                fs::rename(&path, root.path().join("moved")).unwrap();
                fs::write(&path, b"finished media").unwrap();
            }
            for _ in 0..2 {
                let recovered = Core::new(
                    root.path().join("data"),
                    root.path().into(),
                    root.path().join("out"),
                )
                .unwrap();
                let snap = store::snapshot(&recovered.lock().db, &recovered.default_dir).unwrap();
                assert_eq!(
                    snap["library"].as_array().unwrap().len(),
                    if replace { 0 } else { 1 }
                );
                assert_eq!(
                    snap["tasks"][0]["state"],
                    if replace { "interrupted" } else { "done" }
                );
                if !replace {
                    assert_eq!(snap["library"][0]["path"], json!(path));
                }
                assert_eq!(fs::read(&path).unwrap(), b"finished media");
                assert_eq!(fs::read_dir(root.path().join("out")).unwrap().count(), 1);
            }
        }
    }
}
