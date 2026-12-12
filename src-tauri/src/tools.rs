use pgp::composed::{Deserializable, DetachedSignature, SignedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::process::Command;

const RELEASE_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const DOWNLOADS: &str = "https://github.com/yt-dlp/yt-dlp/releases/download";
const TRUSTED_KEY: &str = include_str!("../resources/yt-dlp-public.asc");
const BUNDLED: &str = "bundled";
static VERIFIED_BUNDLE:Mutex<Option<(PathBuf,Vec<fs::File>)>>=Mutex::new(None);

pub(crate) fn verify_bundle(dir:&Path) -> Result<(),String> {
    let names=["yt-dlp.exe","ffmpeg.exe","ffprobe.exe","deno.exe"];
    let mut held=crate::files::directories(dir,false)?;
    #[cfg(feature="light-engines")]
    if fs::read_dir(dir).map_err(|_|"Dossier des outils absent.")?.any(|e| !e.is_ok_and(|v|v.file_name().to_str().is_some_and(|s|names.contains(&s)))) { return Err("Contenu inattendu.".into()) }
    let mut cached=VERIFIED_BUNDLE.lock().unwrap_or_else(|e|e.into_inner());
    if cached.as_ref().is_some_and(|(path,_)|path==dir) {return Ok(())}
    let versions:Value=serde_json::from_str(include_str!("../resources/versions.json"))
        .map_err(|_|"Manifeste des composants illisible.")?;
    for name in names {
        let mut options=fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)] {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT); // FILE_SHARE_READ; prevent changes while the tools are in use.
        }
        let mut file=options.open(dir.join(name)).map_err(|_|format!("Composant indisponible ({name})."))?;
        #[cfg(windows)] {
            use std::os::windows::fs::MetadataExt;
            if !file.metadata().is_ok_and(|m|m.is_file() && m.file_attributes()&0x400==0){return Err("Fichier refusé.".into())}
        }
        let mut hash=Sha256::new();
        io::copy(&mut file,&mut hash).map_err(|_|format!("Lecture impossible ({name})."))?;
        if versions["sha256"][name].as_str()!=Some(format!("{:x}",hash.finalize()).as_str()){
            return Err(format!("Composant modifié ({name}). Réinstallez les composants vérifiés."));
        }
        held.push(file);
    }
    #[cfg(windows)] { *cached=Some((dir.into(),held)); }
    Ok(())
}

pub(crate) fn guard_program(path:&Path)->Result<(),String> {
    if !path.is_absolute(){return Err("Chemin de composant non autorisé.".into())}
    if let Some(dir)=path.parent().filter(|d| d.ends_with("resources/bin")){
        verify_bundle(dir)?;
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct Tools {
    pub profile: PathBuf,
    pub ytdlp: PathBuf,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub deno: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Versions {
    current: String,
    previous: Option<String>,
}

impl Default for Versions {
    fn default() -> Self {
        Self {
            current: BUNDLED.to_owned(),
            previous: None,
        }
    }
}

fn digest_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn chosen(id: &str, data: &Path) -> Option<PathBuf> {
    if !digest_id(id) {
        return None;
    }
    let version = data.join("engine").join(id);
    let exe = version.join("yt-dlp.exe");
    // The local selection file is only a preference. Authenticate a persisted
    // download again before executing it, also after a restart or rollback.
    let signed = match (
        read_small(&version.join("SHA2-256SUMS"),128_000),
        read_small(&version.join("SHA2-256SUMS.sig"),16_384)
    ) {
        (Some(sums),Some(sig)) => verify_checksum_list(&sums,&sig).ok()?,
        (None,None) => verify_checksum_list(include_bytes!("../resources/licenses/SHA2-256SUMS"),
            include_bytes!("../resources/licenses/SHA2-256SUMS.sig")).ok()?,
        _ => return None,
    };
    (signed == id && digest_file(&exe).as_deref()==Some(id)).then_some(exe)
}

fn read_small(path:&Path, limit:u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data=Vec::new();
    fs::File::open(path).ok()?.take(limit+1).read_to_end(&mut data).ok()?;
    ((data.len() as u64)<=limit).then_some(data)
}

fn versions(data: &Path) -> Versions {
    read_small(&data.join("engine/active.json"),4096)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn bundle(_resources:&Path,_data:&Path)->PathBuf {
    #[cfg(feature="light-engines")]
    {crate::provision::active(_data).unwrap_or_default()}
    #[cfg(not(feature="light-engines"))]
    {_resources.join("resources/bin")}
}
pub fn resolve(resources: &Path, data: &Path) -> Tools {
    let bin = bundle(resources,data);
    Tools {
        profile: data.to_owned(),
        ytdlp: chosen(&versions(data).current, data).unwrap_or_else(|| bin.join("yt-dlp.exe")),
        deno: bin.join("deno.exe"),
        ffmpeg: bin.join("ffmpeg.exe"),
        ffprobe: bin.join("ffprobe.exe"),
    }
}

// Do not delegate shell credentials, proxy bypasses, debug tracing or plugin search paths
// to media tools. Children (including Deno and FFmpeg launched by yt-dlp) inherit this set.
pub(crate) fn engine_command(path: &Path, profile: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.env_clear();
    for key in ["SystemRoot","WINDIR","ProgramData","LANG","LC_ALL"] {
        if let Some(value) = std::env::var_os(key) {cmd.env(key,value);}
    }
    #[cfg(windows)]
    if let Some(root)=std::env::var_os("SystemRoot") {
        let windows=PathBuf::from(root);
        if let Ok(path)=std::env::join_paths([windows.join("System32"),windows]) {cmd.env("PATH",path);}
    }
    // The profile already exists when Core opens its database. Caches are created lazily
    // under it; the self-extracting engine also receives a private temporary directory.
    for key in ["APPDATA","LOCALAPPDATA","USERPROFILE","HOME","TMP","TEMP","TMPDIR"] {
        cmd.env(key,profile);
    }
    let cache=profile.join("engine-cache");
    cmd.env("DENO_DIR",cache.join("deno")).env("NPM_CONFIG_CACHE",cache.join("npm"))
        .env("NPM_CONFIG_USERCONFIG",profile.join("engine-config").join("npmrc"))
        .env("PYTHONUSERBASE",cache.join("python")).env("NoDefaultCurrentDirectoryInExePath","1")
        .env("XDG_CACHE_HOME",&cache).env("XDG_CONFIG_HOME",profile.join("engine-config"))
        .env("YTDLP_NO_PLUGINS","1").env("DENO_NO_UPDATE_CHECK","1").env("DENO_NO_PROMPT","1")
        .env("NO_COLOR","1").env("PYTHONNOUSERSITE","1");
    if let Some(parent)=path.parent() {cmd.current_dir(parent);}
    cmd
}

pub(crate) fn isolated_temp(cmd:&mut Command)->Result<tempfile::TempDir,String>{
    // Each command has its own extraction area, including its whole Windows job tree.
    // The starter has already set HOME from the selected 4MAT profile.
    let profile=cmd.as_std().get_envs().find(|(key,_)|*key=="HOME")
        .and_then(|(_,value)|value).ok_or("Profil du composant indisponible.")?;
    let dir=tempfile::Builder::new().prefix("4mat-engine-").tempdir_in(profile)
        .map_err(|_|"Impossible de créer le répertoire temporaire privé du composant.")?;
    for key in ["TMP","TEMP","TMPDIR"] {cmd.env(key,dir.path());}
    Ok(dir)
}

async fn run(tools: &Tools, path: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    guard_program(path)?;
    let mut cmd = engine_command(path,&tools.profile);
    let _temp=isolated_temp(&mut cmd)?;
    cmd.args(args).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let result = tokio::time::timeout(Duration::from_secs(45), cmd.output())
        .await
        .map_err(|_| "Le composant dépasse le délai du diagnostic.".to_owned())?
        .map_err(|e| format!("Impossible de démarrer le composant : {e}"))?;
    if result.status.success() {
        Ok(result)
    } else {
        Err("Le composant a signalé un échec.".into())
    }
}

fn component(name: &str, version: Result<String, String>) -> Value {
    match version {
        Ok(version) => json!({"name":name,"version":version,"ok":true}),
        Err(error) => json!({"name":name,"version":error,"ok":false}),
    }
}

async fn executable_version(tools:&Tools, path: &Path, flag: &str) -> Result<String, String> {
    let result = run(tools, path, &[flag]).await?;
    String::from_utf8_lossy(&result.stdout)
        .lines()
        .next()
        .map(str::to_owned)
        .ok_or_else(|| "Version indisponible.".into())
}

async fn engine_versions(tools: &Tools) -> Result<(String, String), String> {
    guard_program(&tools.ffmpeg)?;
    // This offline inventory initializes the real extractor runtime and exits.
    let deno = format!("deno:{}", tools.deno.display());
    let ffdir = tools
        .ffmpeg
        .parent()
        .ok_or("Chemin FFmpeg invalide.")?
        .to_string_lossy();
    let result = run(
        tools,
        &tools.ytdlp,
        &[
            "--ignore-config",
            "--no-plugin-dirs",
            "--no-remote-components",
            "--no-js-runtimes",
            "--js-runtimes",
            &deno,
            "--ffmpeg-location",
            &ffdir,
            "--verbose",
            "--list-impersonate-targets",
        ],
    )
    .await?;
    let report = String::from_utf8_lossy(&result.stderr);
    let engine = report
        .lines()
        .find_map(|s| s.strip_prefix("[debug] yt-dlp version "))
        .and_then(|s| s.split_whitespace().next())
        .ok_or("Version yt-dlp illisible.")?;
    let ejs = report
        .lines()
        .find_map(|s| s.strip_prefix("[debug] Optional libraries: "))
        .and_then(|s| {
            s.split(", ")
                .find_map(|name| name.strip_prefix("yt_dlp_ejs-"))
        })
        .ok_or("Le composant EJS manque au moteur.")?;
    if !report
        .lines()
        .any(|s| s.starts_with("[debug] JS runtimes: ") && s.contains("deno-"))
    {
        return Err("Le moteur ne détecte pas Deno.".into());
    }
    Ok((engine.into(), ejs.into()))
}

pub async fn diagnostics(tools: &Tools) -> Value {
    let (engine, ffmpeg, ffprobe, deno) = tokio::join!(
        engine_versions(tools),
        executable_version(tools,&tools.ffmpeg, "-version"),
        executable_version(tools,&tools.ffprobe, "-version"),
        executable_version(tools,&tools.deno, "--version")
    );
    let (yt, ejs) = match engine {
        Ok((yt, ejs)) => (Ok(yt), Ok(ejs)),
        Err(e) => (Err(e.clone()), Err(e)),
    };
    json!([
        component("yt-dlp", yt),
        component("yt-dlp-ejs", ejs),
        component("Deno", deno),
        component("FFmpeg", ffmpeg),
        component("ffprobe", ffprobe)
    ])
}

pub(crate) fn verify_checksum_list(sums: &[u8], signature: &[u8]) -> Result<String, String> {
    let (key, _) =
        SignedPublicKey::from_string(TRUSTED_KEY).map_err(|_| "Clé publique intégrée invalide.")?;
    let sig =
        DetachedSignature::from_bytes(signature).map_err(|_| "Signature OpenPGP illisible.")?;
    sig.verify(&key.primary_key, sums)
        .map_err(|_| "La signature de la publication est incorrecte.")?;
    let text = std::str::from_utf8(sums).map_err(|_| "Manifeste illisible.")?;
    let mut candidates = text.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        let digest = fields.next()?;
        let file = fields.next()?.trim_start_matches('*');
        (file == "yt-dlp.exe" && fields.next().is_none() && digest_id(digest)).then_some(digest)
    });
    match (candidates.next(), candidates.next()) {
        (Some(digest), None) => Ok(digest.into()),
        _ => Err("Empreinte du moteur Windows introuvable ou ambiguë.".into()),
    }
}

fn network_error(_: reqwest::Error) -> String {
    "Impossible de joindre la publication officielle. Vérifiez la connexion puis réessayez.".into()
}

async fn fetch(client: &reqwest::Client, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    #[cfg(feature="light-engines")]
    let mut response = {let _=client;crate::provision::official(url).await.map_err(|_|"Publication officielle inaccessible.")?};
    #[cfg(not(feature="light-engines"))]
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(network_error)?
        .error_for_status()
        .map_err(network_error)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes.len().saturating_add(chunk.len()) > max_bytes {
            return Err("La publication dépasse la taille maximale prévue.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn storage_error(e: io::Error) -> String {
    format!("Impossible d’enregistrer la version du moteur : {e}")
}

fn activate(engine_dir: &Path, choice: Versions) -> Result<(), String> {
    let mut file = NamedTempFile::new_in(engine_dir).map_err(storage_error)?;
    serde_json::to_writer(&mut file, &choice).map_err(|e| e.to_string())?;
    file.flush().map_err(storage_error)?;
    file.as_file().sync_all().map_err(storage_error)?;
    file.persist(engine_dir.join("active.json"))
        .map_err(|e| storage_error(e.error))?;
    Ok(())
}

pub async fn update(resources: &Path, data: &Path) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .user_agent("4MAT/1.0")
        .https_only(true)
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(network_error)?;
    let release: Value = serde_json::from_slice(&fetch(&client, RELEASE_API, 2_000_000).await?)
        .map_err(|_| "Publication GitHub illisible.")?;
    let tag = release["tag_name"]
        .as_str()
        .filter(|v| valid_tag(v))
        .ok_or("Version stable inconnue.")?;
    let base = format!("{DOWNLOADS}/{tag}");
    let sums = fetch(&client, &format!("{base}/SHA2-256SUMS"), 128_000).await?;
    let signature = fetch(&client, &format!("{base}/SHA2-256SUMS.sig"), 16_384).await?;
    let id = verify_checksum_list(&sums, &signature)?;
    let tools = resolve(resources, data);
    if digest_file(&tools.ytdlp).as_deref() == Some(id.as_str()) {
        return engine_versions(&tools).await.map(|_| ());
    }

    let bytes = fetch(&client, &format!("{base}/yt-dlp.exe"), 96 * 1024 * 1024).await?;
    install_engine(data, tools, tag, &sums, &signature, bytes).await
}

async fn install_engine(
    data: &Path,
    tools: Tools,
    tag: &str,
    sums: &[u8],
    signature: &[u8],
    bytes: Vec<u8>,
) -> Result<(), String> {
    let id=verify_checksum_list(sums,signature)?;
    if format!("{:x}", Sha256::digest(&bytes)) != id {
        return Err("Empreinte incorrecte. Le moteur actuel reste actif.".into());
    }
    let state = versions(data);
    let engine_dir = data.join("engine");
    fs::create_dir_all(&engine_dir).map_err(storage_error)?;
    let stage = tempfile::tempdir_in(&engine_dir).map_err(storage_error)?;
    let staged_exe = stage.path().join("yt-dlp.exe");
    fs::write(&staged_exe, &bytes).map_err(storage_error)?;
    drop(bytes);
    let checked = Tools {
        ytdlp: staged_exe,
        ..tools
    };
    let (version, _) = engine_versions(&checked).await?;
    if version.strip_prefix("stable@") != Some(tag) {
        return Err("La version exécutée ne correspond pas à la publication.".into());
    }
    let target_dir = engine_dir.join(&id);
    fs::write(stage.path().join("SHA2-256SUMS"),sums).map_err(storage_error)?;
    fs::write(stage.path().join("SHA2-256SUMS.sig"),signature).map_err(storage_error)?;
    if target_dir.exists() {
        // Repair an interrupted or old install in place, keeping active.json untouched until complete.
        for name in ["SHA2-256SUMS","SHA2-256SUMS.sig","yt-dlp.exe"] {
            fs::rename(stage.path().join(name),target_dir.join(name)).map_err(storage_error)?;
        }
    } else {
        fs::rename(stage.path(),&target_dir).map_err(storage_error)?;
    }
    let previous = if state.current != id && chosen(&state.current,data).is_some() {
        state.current
    } else {
        BUNDLED.into()
    };
    activate(
        &engine_dir,
        Versions {
            current: id,
            previous: Some(previous),
        },
    )
}

fn digest_file(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).ok()?;
    Some(format!("{:x}", hash.finalize()))
}

fn valid_tag(tag: &str) -> bool {
    let parts: Vec<_> = tag.split('.').collect();
    (3..=4).contains(&parts.len())
        && parts[0].len() == 4
        && parts.iter().all(|part| {
            !part.is_empty() && part.len() <= 4 && part.bytes().all(|b| b.is_ascii_digit())
        })
}

pub async fn rollback(resources: &Path, data: &Path) -> Result<(), String> {
    let old = versions(data);
    let previous = old
        .previous
        .ok_or("Aucune version précédente à restaurer.")?;
    let mut tools = resolve(resources, data);
    tools.ytdlp = if previous == BUNDLED {
        bundle(resources,data).join("yt-dlp.exe")
    } else {
        let path = chosen(&previous, data).ok_or("Version précédente introuvable.")?;
        path
    };
    engine_versions(&tools).await?;
    activate(
        &data.join("engine"),
        Versions {
            current: previous,
            previous: None,
        },
    )
}

#[cfg(test)]
pub(crate) fn fixture(project:&Path,profile:&Path)->Tools{
    #[cfg(feature="light-engines")] {
        let root=profile.join("engine-kit");
        let id=uuid::Uuid::new_v4().to_string();
        let dir=root.join(&id).join("resources/bin");
        fs::create_dir_all(&dir).unwrap();
        for name in ["yt-dlp.exe","deno.exe","ffmpeg.exe","ffprobe.exe"] {
            fs::copy(project.join("full-bin").join(name),dir.join(name)).unwrap();
        }
        fs::write(root.join("active"),format!("{}\n{}",uuid::Uuid::new_v4(),id)).unwrap();
        assert_eq!(crate::provision::active(profile),Some(dir));
        resolve(project,profile)
    }
    #[cfg(not(feature="light-engines"))] {
        let mut t=resolve(project,profile);
        t.ytdlp=project.join("full-bin/yt-dlp.exe");
        t.ffmpeg=project.join("full-bin/ffmpeg.exe");
        t.ffprobe=project.join("full-bin/ffprobe.exe");
        t.deno=project.join("full-bin/deno.exe");
        t
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trace_variables_do_not_reach_a_real_child_or_its_descendant() {
        const MARKER:&str="4MAT_ENVIRONMENT_TEST_STAGE";
        if std::env::var_os(MARKER).is_none(){
            let external=tempfile::tempdir().unwrap();
            fs::write(external.path().join("marker"),b"fixture").unwrap();
            let result=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","tools::tests::trace_variables_do_not_reach_a_real_child_or_its_descendant"])
                .env(MARKER,"fixture").env("QLOGDIR","fixture").env("SSLKEYLOGFILE","fixture")
                .env("DENO_AUTH_TOKENS","fixture").env("DENO_DIR",external.path())
                .env("NPM_CONFIG_USERCONFIG",external.path().join("marker")).output().unwrap();
            assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stdout));
            assert_eq!(fs::read_dir(external.path()).unwrap().count(),1);
            assert_eq!(fs::read(external.path().join("marker")).unwrap(),b"fixture");
            return;
        }
        assert_eq!(std::env::var("QLOGDIR").as_deref(),Ok("fixture"));
        let deno=Path::new(env!("CARGO_MANIFEST_DIR")).join("full-bin/deno.exe");
        let scratch=tempfile::tempdir().unwrap();
        let script=r#"const check=()=>{const home=Deno.env.get("HOME"); if(!home||["QLOGDIR","SSLKEYLOGFILE","DENO_AUTH_TOKENS"].some(k=>Deno.env.has(k))||["DENO_DIR","NPM_CONFIG_CACHE","NPM_CONFIG_USERCONFIG","TMP","APPDATA","LOCALAPPDATA"].some(k=>!Deno.env.get(k)?.startsWith(home))) Deno.exit(2);}; check(); const result=await new Deno.Command(Deno.execPath(),{args:["eval","("+check.toString()+")()"]}).output(); Deno.exit(result.code);"#;
        let mut command=engine_command(&deno,scratch.path());
        let temp=isolated_temp(&mut command).unwrap();
        let temp_path=temp.path().to_owned();
        let result=command.into_std()
            .args(["eval","--no-config","--no-npm",script]).output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
        drop(temp);
        assert!(!temp_path.exists());
    }
    #[test]
    fn packaged_programs_require_the_recorded_content() {
        let tmp=tempfile::tempdir().unwrap();
        let bin=tmp.path().join("resources/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("yt-dlp.exe"),b"fixture").unwrap();
        assert!(guard_program(&bin.join("yt-dlp.exe")).is_err());
        assert!(guard_program(Path::new("yt-dlp.exe")).is_err());
    }
    #[test]
    fn children_get_an_explicit_environment_without_debug_or_secret_settings() {
        let profile=tempfile::tempdir().unwrap();
        let cmd=engine_command(Path::new("C:/moteur/outil.exe"),profile.path());
        let keys:Vec<_>=cmd.as_std().get_envs().filter(|(_,v)|v.is_some()).map(|(k,_)|k.to_string_lossy().to_ascii_uppercase()).collect();
        for key in ["QLOGDIR","SSLKEYLOGFILE","DENO_AUTH_TOKENS","PYTHONPATH","FFREPORT","NO_PROXY","HTTPS_PROXY","CURL_CA_BUNDLE"] {
            assert!(!keys.iter().any(|k|k==key));
        }
        assert!(keys.iter().any(|k|k=="DENO_NO_UPDATE_CHECK"));
        let vars:std::collections::BTreeMap<_,_>=cmd.as_std().get_envs().filter_map(|(k,v)|v.map(|v|(k.to_string_lossy().to_ascii_uppercase(), Path::new(v)))).collect();
        for key in ["DENO_DIR","NPM_CONFIG_CACHE","NPM_CONFIG_USERCONFIG","APPDATA","HOME","TEMP","XDG_CONFIG_HOME","PYTHONUSERBASE"] {
            assert!(vars[key].starts_with(profile.path()));
        }
    }
    #[test]
    fn published_signature_matches_and_rejects_modified_list() {
        let sums = include_bytes!("../resources/licenses/SHA2-256SUMS");
        let signature = include_bytes!("../resources/licenses/SHA2-256SUMS.sig");
        let expected = "ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5";
        assert_eq!(verify_checksum_list(sums, signature).unwrap(), expected);
        let mut modified_sums = sums.to_vec();
        let index = sums.windows(expected.len()).position(|field| field == expected.as_bytes()).unwrap();
        modified_sums[index] = b'b';
        assert!(verify_checksum_list(&modified_sums, signature).is_err());
        let mut modified_signature = signature.to_vec();
        *modified_signature.last_mut().unwrap() ^= 1;
        assert!(verify_checksum_list(sums, &modified_signature).is_err());
    }
    #[test]
    fn malformed_versions_do_not_select_external_files() {
        assert!(!digest_id("../../bin/program.exe"));
        assert!(!valid_tag("../x"));
        assert!(valid_tag("2026.12.06"));
    }
    #[test]
    fn unsigned_or_changed_engine_is_never_selected_after_restart() {
        let folder = tempfile::tempdir().unwrap();
        let engine = folder.path().join("engine");
        fs::create_dir(&engine).unwrap();
        let version = format!("{:x}",Sha256::digest([]));
        fs::create_dir(engine.join(&version)).unwrap();
        fs::write(engine.join(&version).join("yt-dlp.exe"), []).unwrap();
        activate(
            &engine,
            Versions {
                current: version.clone(),
                previous: Some(BUNDLED.into()),
            },
        )
        .unwrap();
        assert_eq!(
            resolve(folder.path(), folder.path()).ytdlp,
            bundle(folder.path(),folder.path()).join("yt-dlp.exe")
        );
        let genuine=include_bytes!("../resources/licenses/SHA2-256SUMS");
        let sig=include_bytes!("../resources/licenses/SHA2-256SUMS.sig");
        let signed=verify_checksum_list(genuine,sig).unwrap();
        let dir=engine.join(&signed);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("SHA2-256SUMS"),genuine).unwrap();
        fs::write(dir.join("SHA2-256SUMS.sig"),sig).unwrap();
        fs::write(dir.join("yt-dlp.exe"),b"fixture").unwrap();
        assert!(chosen(&signed,folder.path()).is_none());
    }

    #[tokio::test]
    #[ignore = "Lance les cinq diagnostics réels du moteur Windows après un échec de mise à jour."]
    async fn damaged_engine_update_preserves_working_copy() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let data = tempfile::tempdir().unwrap();
        let initial = fixture(project, data.path());
        assert!(
            install_engine(
                data.path(),
                initial.clone(),
                "2026.12.06",
                include_bytes!("../resources/licenses/SHA2-256SUMS"),
                include_bytes!("../resources/licenses/SHA2-256SUMS.sig"),
                b"damaged".to_vec()
            )
            .await
            .is_err()
        );
        let selected = resolve(project, data.path());
        assert_eq!(selected.ytdlp, initial.ytdlp);
        assert!(!data.path().join("engine/active.json").exists());
        assert!(
            diagnostics(&selected)
                .await
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["ok"] == true)
        );
    }

    #[tokio::test]
    #[ignore = "Accède à la publication officielle et lance les binaires Windows"]
    async fn online_update_and_restore() {
        let project = Path::new(env!("CARGO_MANIFEST_DIR"));
        let data = tempfile::tempdir().unwrap();
        let initial = fixture(project, data.path());
        let state_directory = data.path().join("engine");
        fs::create_dir_all(&state_directory).unwrap();
        // Exercise promotion even when the latest upstream release is already bundled.
        let sums=include_bytes!("../resources/licenses/SHA2-256SUMS");
        let sig=include_bytes!("../resources/licenses/SHA2-256SUMS.sig");
        install_engine(data.path(),initial.clone(),"2026.12.06",sums,sig,fs::read(&initial.ytdlp).unwrap()).await.unwrap();
        update(project, data.path()).await.unwrap();
        let updated = resolve(project, data.path());
        assert_ne!(initial.ytdlp, updated.ytdlp);
        assert!(
            diagnostics(&updated)
                .await
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["ok"] == true)
        );
        // The modified initial copy was discarded in favor of the original bundled release.
        rollback(project, data.path()).await.unwrap();
        assert_eq!(resolve(project, data.path()).ytdlp, initial.ytdlp);
    }
}
