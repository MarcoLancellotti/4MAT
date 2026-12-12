use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default = "previous_interface_language")]
    pub interface_language: String,
    pub destination: String,
    pub naming: String,
    pub concurrency: usize,
    pub processing: usize,
    pub rate_limit: u64,
    pub theme: String,
    pub video_profile: String,
    pub audio_format: String,
    pub close_behavior: String,
    #[serde(default)]
    pub notifications: bool,
}

fn previous_interface_language() -> String {
    "fr".into()
}

pub fn supported_language(language: &str) -> bool {
    matches!(language, "system" | "fr" | "en" | "nl" | "de" | "es" | "it")
}

impl Settings {
    pub fn new(folder: &Path) -> Self {
        Self {
            interface_language: "system".into(),
            destination: folder.to_string_lossy().into(),
            naming: "{titre}".into(),
            concurrency: 2,
            processing: 1,
            rate_limit: 0,
            theme: "system".into(),
            video_profile: "compatible".into(),
            audio_format: "mp3".into(),
            close_behavior: "ask".into(),
            notifications: false,
        }
    }
    pub fn validate(&self) -> Result<()> {
        if !(1..=8).contains(&self.concurrency)
            || !supported_language(&self.interface_language)
            || !(1..=4).contains(&self.processing)
            || self.rate_limit > 1_000_000
            || !matches!(self.theme.as_str(), "system" | "light" | "dark")
            || !matches!(
                self.close_behavior.as_str(),
                "ask" | "background" | "interrupt"
            )
            || !matches!(self.video_profile.as_str(), "compatible" | "source")
            || !matches!(self.audio_format.as_str(), "mp3" | "m4a" | "wav" | "flac")
            || self.naming.trim().is_empty()
            || self.naming.len() > 200
            || !Path::new(&self.destination).is_absolute()
        {
            return Err("Vérifiez les valeurs des réglages.".into());
        }
        Ok(())
    }
}

pub fn open(path: &Path, default_dir: &Path) -> Result<Connection> {
    let mut db = Connection::open(path)?;
    db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")?;
    let version: u32 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > 2 {
        return Err("La base a été créée avec une version plus récente de 4MAT.".into());
    }
    let tx = db.transaction()?;
    if version == 0 {
        tx.execute_batch(include_str!("../migrations/001.sql"))?;
    }
    if version < 2 {
        tx.execute_batch(include_str!("../migrations/002.sql"))?;
    }
    tx.execute(
        "INSERT OR IGNORE INTO settings VALUES(1,?1)",
        [serde_json::to_string(&Settings::new(default_dir))?],
    )?;
    tx.execute("UPDATE tasks SET state='interrupted',progress=json_object('detail','Session interrompue. Reprenez pour vérifier les fichiers partiels.') WHERE state IN ('downloading','processing','analyzing')",[])?;
    tx.commit()?;
    Ok(db)
}

pub fn settings(db: &Connection) -> Result<Settings> {
    let body: String = db.query_row("SELECT body FROM settings WHERE id=1", [], |r| r.get(0))?;
    Ok(serde_json::from_str(&body)?)
}

pub fn log(db: &Connection, message: &str) -> Result<()> {
    db.execute("INSERT INTO log(message) VALUES(?1)", [crate::diagnostic::summary(message)])?;
    db.execute(
        "DELETE FROM log WHERE id <= (SELECT max(id)-250 FROM log)",
        [],
    )?;
    Ok(())
}
pub fn logs(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare("SELECT coalesce(strftime('%Y-%m-%d %H:%M:%S', stamp), ''), message FROM log ORDER BY id DESC")?;
    Ok(q.query_map([], |r| {
        let message: String = r.get(1)?;
        Ok(format!("{} UTC  {}", r.get::<_, String>(0)?, crate::diagnostic::summary(&message)))
    })?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn snapshot(db: &Connection, default_dir: &Path) -> Result<Value> {
    let mut q =
        db.prepare("SELECT id,state,position,spec,progress,path FROM tasks ORDER BY position")?;
    let mut rows = q.query([])?;
    let mut tasks = Vec::new();
    while let Some(r) = rows.next()? {
        let mut v: Value = serde_json::from_str(&r.get::<_, String>(4)?)?;
        if let Some(detail) = v["detail"].as_str() {
            v["detail"] = json!(crate::diagnostic::visible_detail(detail));
        }
        v["id"] = json!(r.get::<_, String>(0)?);
        v["state"] = json!(r.get::<_, String>(1)?);
        v["position"] = json!(r.get::<_, i64>(2)?);
        v["spec"] = serde_json::from_str(&r.get::<_, String>(3)?)?;
        crate::private_links::display(&mut v["spec"]);
        v["path"] = json!(r.get::<_, Option<String>>(5)?);
        if !v["bytes"].is_number() {
            v["bytes"] = json!(0);
        }
        tasks.push(v);
    }
    let mut q = db.prepare("SELECT body FROM library ORDER BY rowid DESC")?;
    let mut library = Vec::new();
    for row in q.query_map([], |r| r.get::<_, String>(0))? {
        let mut v: Value = serde_json::from_str(&row?)?;
        crate::private_links::display(&mut v);
        v["missing"] = json!(v["fileIdentity"].as_str().is_none()
            || !Path::new(v["path"].as_str().unwrap_or("")).is_file());
        library.push(v);
    }
    Ok(json!({"tasks":tasks,"library":library,"settings":settings(db)?,"defaultDir":default_dir}))
}

pub fn web(raw: &str) -> Result<()> {
    let u = url::Url::parse(raw).map_err(|_| "Lien invalide.")?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
        || raw.len() > 32768
        || raw.chars().any(|c| c.is_control())
    {
        return Err("Utilisez une adresse HTTP ou HTTPS sans identifiants.".into());
    }
    Ok(())
}

pub fn enqueue(db: &mut Connection, mut spec: Value, skip: bool) -> Result<Value> {
    if spec.to_string().len() > 4 * 1024 * 1024
        || spec["media"]["formats"].as_array().is_some_and(|f| f.len() > 4096)
        || spec["media"]["chapters"].as_array().is_some_and(|c| c.len() > 2000)
    { return Err("Les métadonnées dépassent la limite de lecture.".into()); }
    let media = &spec["media"];
    let raw = spec["url"].as_str().ok_or("Lien requis.")?;
    web(raw)?;
    if media["url"] != raw
        || media["entries"].is_array()
        || !media["id"].is_string()
        || media["formats"].as_array().is_none_or(|f| f.is_empty())
    {
        return Err("Analysez cette vidéo avant de l’ajouter.".into());
    }
    let format = spec["format"].as_str().unwrap_or("");
    if !matches!(
        (spec["kind"].as_str(), format),
        (Some("audio"), "mp3" | "m4a" | "wav" | "flac") | (Some("video"), "mp4" | "mkv" | "webm")
    ) || !matches!(spec["profile"].as_str(), Some("compatible" | "source"))
    {
        return Err("Sortie indisponible.".into());
    }
    let mut profile_key = json!([
        media["source"],
        media["id"],
        spec["kind"],
        format,
        if spec["kind"] == "audio" {
            Value::Null
        } else {
            spec["profile"].clone()
        },
        spec["height"],
        spec["language"],
        if matches!(format, "mp3" | "m4a") {
            spec["bitrate"].clone()
        } else {
            Value::Null
        }
    ]);
    // Keep the original key for defaults so existing libraries still match.
    let mut options = serde_json::Map::new();
    if let Some(track) = spec["audioTrack"].as_str().filter(|s| !s.is_empty()) {
        options.insert("audioTrack".into(), json!(track));
    }
    if format == "wav" && !spec["bitDepth"].is_null() {
        let depth = spec["bitDepth"]
            .as_u64()
            .ok_or("Profondeur WAV incorrecte.")?;
        if !matches!(depth, 16 | 24) {
            return Err("Choisissez une profondeur de 16 ou 24 bits.".into());
        }
        if depth != 16 {
            options.insert("bitDepth".into(), json!(depth));
        }
    }
    if format == "flac" && !spec["compression"].is_null() {
        let level = spec["compression"]
            .as_u64()
            .filter(|&n| n <= 12)
            .ok_or("Le niveau FLAC doit être compris entre 0 et 12.")?;
        if level != 5 {
            options.insert("compression".into(), json!(level));
        }
    }
    if !options.is_empty() {
        profile_key
            .as_array_mut()
            .expect("profile key is an array")
            .push(Value::Object(options));
    }
    use sha2::{Digest, Sha256};
    let legacy_identity = profile_key.to_string();
    let identity = format!("sha256:{:x}", Sha256::digest(legacy_identity.as_bytes()));
    let settings = settings(db)?;
    if spec["destination"].as_str().is_none_or(str::is_empty) {
        spec["destination"] = json!(settings.destination);
    }
    if !Path::new(spec["destination"].as_str().unwrap_or("")).is_absolute() {
        return Err("Choisissez un dossier de destination.".into());
    }
    spec["naming"] = json!(settings.naming);
    let tx = db.transaction()?;
    if skip {
        let active:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE identity IN (?1,?2) AND state IN ('waiting','analyzing','downloading','processing','paused','interrupted'))",[&identity,&legacy_identity],|r|r.get(0))?;
        let mut q =
            tx.prepare("SELECT json_extract(body,'$.path') FROM library WHERE identity IN (?1,?2)")?;
        let existing = q
            .query_map([&identity,&legacy_identity], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if active || existing.iter().any(|s| Path::new(s).is_file()) {
            return Ok(json!({"skipped":true}));
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    tx.execute("INSERT INTO tasks(id,identity,position,state,spec) SELECT ?1,?2,coalesce(max(position),0)+1,'waiting',?3 FROM tasks",params![id,identity,crate::private_links::stored(spec)?.to_string()])?;
    log(&tx, "Tâche ajoutée à la file.")?;
    tx.commit()?;
    Ok(json!({"skipped":false,"id":id}))
}

pub fn item(db: &Connection, id: &str) -> Result<Value> {
    let body: String = db
        .query_row("SELECT body FROM library WHERE id=?", [id], |r| r.get(0))
        .optional()?
        .ok_or("Cette entrée a été retirée.")?;
    Ok(serde_json::from_str(&body)?)
}

pub fn task_spec(db: &Connection, id: &str) -> Result<Value> {
    let body: String = db.query_row("SELECT spec FROM tasks WHERE id=?", [id], |r| r.get(0))?;
    crate::private_links::restore(serde_json::from_str(&body)?)
}

// Completed tasks remain visible in recent activity after removal from the library.
pub fn completed_item(db: &Connection, id: &str) -> Result<Value> {
    let body: String = db
        .query_row(
            "SELECT body FROM library WHERE id=?1
             UNION ALL
             SELECT json_object('id',id,'path',path,'format',json_extract(spec,'$.format'),
                    'kind',json_extract(spec,'$.kind'),'size',json_extract(progress,'$.bytes'),
                    'thumbnail',json_extract(spec,'$.media.thumbnail'),'fileIdentity',json_extract(progress,'$.fileIdentity'),
                    'duration',json_extract(spec,'$.media.duration'))
             FROM tasks WHERE id=?1 AND state='done' LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or("Cette entrée a été retirée.")?;
    Ok(serde_json::from_str(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_addresses_are_protected_at_rest_and_resume_with_original_values() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = open(&dir.path().join("db"), dir.path()).unwrap();
        let raw = "https://example.test/movie?access_token=SYNTHETIC_4MAT_107";
        let spec = json!({"url":raw,"media":{"url":raw,"id":raw,"thumbnail":raw,"title":format!("Film {raw}"),"source":"site","formats":[{"id":"a"}]},"kind":"video","format":"mp4","profile":"compatible"});
        let id = enqueue(&mut db, spec, true).unwrap()["id"].as_str().unwrap().to_owned();
        let row: String = db.query_row("SELECT identity || spec FROM tasks WHERE id=?", [&id], |r|r.get(0)).unwrap();
        assert!(!row.contains("SYNTHETIC_4MAT_107"));
        let restored = task_spec(&db, &id).unwrap();
        assert_eq!(restored["url"], raw);
        assert_eq!(restored["media"]["thumbnail"], raw);
        assert!(!restored["media"]["title"].as_str().unwrap().contains("access_token"));
        let view = snapshot(&db, dir.path()).unwrap().to_string();
        assert!(!view.contains("_protectedLinks") && !view.contains("SYNTHETIC_4MAT_107"));
        log(&db, raw).unwrap();
        assert!(!db.query_row("SELECT message FROM log ORDER BY id DESC LIMIT 1", [], |r| r.get::<_,String>(0)).unwrap().contains("SYNTHETIC_4MAT_107"));
    }

    #[test]
    fn historical_task_and_library_links_are_masked_only_in_the_view() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(&dir.path().join("db"), dir.path()).unwrap();
        let raw = "https://example.test/clip.mp4?token=LEGACY_SYNTHETIC_4MAT";
        let body = json!({"url":raw,"media":{"url":raw,"id":raw,"title":format!("Film ({raw})"),"thumbnail":raw,"chapters":[{"title":raw}]}});
        let item = json!({"id":"fixture","path":"missing.mp4","title":"Film","url":raw,"thumbnail":raw});
        let progress = json!({"detail":format!("Source {raw} (FFmpeg, code 7).")});
        db.execute("INSERT INTO tasks(id,identity,position,state,spec,progress) VALUES('fixture','legacy',1,'error',?1,?2)",params![body.to_string(),progress.to_string()]).unwrap();
        db.execute("INSERT INTO library(id,identity,body) VALUES('fixture','legacy',?1)",[item.to_string()]).unwrap();
        let visible = snapshot(&db, dir.path()).unwrap();
        assert!(!visible.to_string().contains("LEGACY_SYNTHETIC_4MAT"));
        assert_eq!(visible["tasks"][0]["spec"]["url"],"https://example.test/");
        assert_eq!(visible["tasks"][0]["detail"],"Échec de l’opération · FFmpeg, code 7.");
        assert_eq!(task_spec(&db,"fixture").unwrap(), body);
        assert_eq!(super::item(&db,"fixture").unwrap(), item);
    }
    #[test]
    fn existing_log_entries_are_safe_for_diagnostics_and_export() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE log (id INTEGER PRIMARY KEY, stamp TEXT, message TEXT)").unwrap();
        let sensitive = r"Destination C:\Users\Exemple\film.mp4 https://example.test/a?token=CONFIDENTIEL (FFmpeg, code 7).";
        for line in [sensitive, "Analyse terminée.", "Erreur transitoire · yt-dlp, code 1."] {
            db.execute("INSERT INTO log(stamp, message) VALUES('2026-12-11 12:34:56', ?1)", [line]).unwrap();
        }
        let exported = logs(&db).unwrap();
        assert_eq!(exported, [
            "2026-12-11 12:34:56 UTC  Erreur transitoire · yt-dlp, code 1.",
            "2026-12-11 12:34:56 UTC  Analyse terminée.",
            "2026-12-11 12:34:56 UTC  Échec de l’opération · FFmpeg, code 7.",
        ]);
        let original: String = db.query_row("SELECT message FROM log WHERE id=1", [], |row| row.get(0)).unwrap();
        assert_eq!(original, sensitive);
    }
    #[test]
    fn existing_profiles_keep_french_and_new_profiles_follow_windows() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("language.sqlite3");
        let db = open(&path, directory.path()).unwrap();
        assert_eq!(settings(&db).unwrap().interface_language, "system");
        db.execute("UPDATE settings SET body=json_remove(body,'$.interfaceLanguage')", []).unwrap();
        assert_eq!(settings(&db).unwrap().interface_language, "fr");
        db.execute("UPDATE settings SET body=json_set(body,'$.interfaceLanguage','nl')", []).unwrap();
        drop(db);
        assert_eq!(settings(&open(&path, directory.path()).unwrap()).unwrap().interface_language, "nl");
    }

    #[test]
    fn audio_output_choices_participate_in_duplicate_identity() {
        let d = tempfile::tempdir().unwrap();
        let mut db = open(&d.path().join("db"), d.path()).unwrap();
        let raw = "https://example.org/two";
        let mut spec = json!({"url":raw,"media":{"url":raw,"id":"two","source":"site","formats":[{"id":"a"}]},"kind":"audio","format":"wav","profile":"source"});
        assert_eq!(
            enqueue(&mut db, spec.clone(), true).unwrap()["skipped"],
            false
        );
        spec["bitDepth"] = json!(16);
        assert_eq!(
            enqueue(&mut db, spec.clone(), true).unwrap()["skipped"],
            true
        );
        spec["bitDepth"] = json!(24);
        assert_eq!(
            enqueue(&mut db, spec.clone(), true).unwrap()["skipped"],
            false
        );
        spec["audioTrack"] = json!("a:2");
        assert_eq!(enqueue(&mut db, spec, true).unwrap()["skipped"], false);
    }
    #[test]
    fn migration_adds_publication_journal_to_existing_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("../migrations/001.sql"))
            .unwrap();
        db.execute("INSERT INTO tasks(id,identity,position,state,spec) VALUES('t','source',1,'analyzing','{}')",[]).unwrap();
        db.execute(
            "INSERT INTO library(id,identity,body) VALUES('kept','source','{}')",
            [],
        )
        .unwrap();
        drop(db);
        let db = open(&path, dir.path()).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            db.query_row("SELECT state FROM tasks WHERE id='t'", [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "interrupted"
        );
        assert!(item(&db, "kept").is_ok());
        assert_eq!(
            db.query_row("SELECT count(*) FROM publications", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn interrupted_and_user_preferences_survive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let mut db = open(&path, dir.path()).unwrap();
        let spec = json!({"url":"https://example.org/a?x=1","media":{"id":"a","source":"site","url":"https://example.org/a?x=1","formats":[{"id":"a"}]},"kind":"video","format":"mp4","profile":"compatible"});
        assert_eq!(
            enqueue(&mut db, spec.clone(), true).unwrap()["skipped"],
            false
        );
        assert_eq!(enqueue(&mut db, spec, true).unwrap()["skipped"], true);
        db.execute("UPDATE tasks SET state='processing'", [])
            .unwrap();
        db.execute(
            "UPDATE settings SET body=json_set(body,'$.theme','light')",
            [],
        )
        .unwrap();
        drop(db);
        let db = open(&path, dir.path()).unwrap();
        let snap = snapshot(&db, dir.path()).unwrap();
        assert_eq!(snap["tasks"][0]["state"], "interrupted");
        assert_eq!(snap["settings"]["theme"], "light");
    }
}
