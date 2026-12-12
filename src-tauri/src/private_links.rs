use crate::store::Result;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const LINKS: &str = "_protectedLinks";

fn endpoint(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() { return None; }
    Some(format!("{}/", url.origin().ascii_serialization()))
}

pub(crate) fn public_text(text: &str) -> String {
    if !text.contains("://") { return text.to_owned(); }
    let mut out = String::new();
    for token in text.split_inclusive(char::is_whitespace) {
        let word = token.trim_end();
        let lower = word.to_ascii_lowercase();
        let offset = [lower.find("https://"), lower.find("http://")].into_iter().flatten().min();
        if let Some((start,origin)) = offset.and_then(|start| endpoint(&word[start..]).map(|origin| (start,origin))) {
            out.push_str(&word[..start]);
            out.push_str(&origin);
            out.push_str(&token[word.len()..]);
        } else { out.push_str(token); }
    }
    out
}

#[cfg(windows)]
fn protect(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use std::{ptr::{null, null_mut}, slice};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    }};
    let input = CRYPT_INTEGER_BLOB { cbData: bytes.len().try_into()?, pbData: bytes.as_ptr().cast_mut() };
    let mut output = CRYPT_INTEGER_BLOB { cbData: 0, pbData: null_mut() };
    // Both calls allocate the result with LocalAlloc, owned by this invocation.
    let ok = unsafe { if encrypt {
        CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
    } else {
        CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
    }};
    if ok == 0 { return Err("Windows ne peut pas protéger ou relire le lien de cette tâche.".into()); }
    let result = unsafe { slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe { LocalFree(output.pbData.cast()); }
    Ok(result)
}

#[cfg(not(windows))]
fn protect(_: &[u8], _: bool) -> Result<Vec<u8>> {
    Err("Cette version de 4MAT nécessite Windows.".into())
}

// Keep the display fields needed by SQLite and the UI readable. Only Windows
// running as this user can recover the original addresses for a transfer.
pub(crate) fn stored(mut value: Value) -> Result<Value> {
    if let Some(map) = value.as_object_mut() { map.remove(LINKS); }
    let mut links = BTreeMap::new();
    for key in ["/url", "/thumbnail", "/media/url", "/media/id", "/media/thumbnail"] {
        if let Some(field) = value.pointer_mut(key)
            && let Some(raw) = field.as_str()
            && let Some(origin) = endpoint(raw)
        {
            links.insert(key, raw.to_owned());
            *field = json!(origin);
        }
    }
    for key in ["/title", "/groupTitle", "/media/title", "/media/author"] {
        if let Some(field) = value.pointer_mut(key) && let Some(raw) = field.as_str() {
            *field = json!(public_text(raw));
        }
    }
    if !links.is_empty() {
        value[LINKS] = json!(protect(&serde_json::to_vec(&links)?, true)?);
    }
    Ok(value)
}

pub(crate) fn restore(mut value: Value) -> Result<Value> {
    if let Some(blob) = value.as_object_mut().and_then(|map| map.remove(LINKS)) {
        let bytes: Vec<u8> = serde_json::from_value(blob)?;
        let links: BTreeMap<String, String> = serde_json::from_slice(&protect(&bytes, false)?)?;
        for (key, raw) in links {
            if let Some(field) = value.pointer_mut(&key) { *field = json!(raw); }
        }
    }
    Ok(value)
}

pub(crate) fn display(value: &mut Value) {
    // Historical records remain intact in SQLite. Restrict only the copy
    // returned to the frontend, including any nested chapter/format labels.
    match value {
        Value::Object(map) => {
            map.remove(LINKS);
            for entry in map.values_mut() { display(entry); }
        }
        Value::Array(list) => { for entry in list { display(entry); } }
        Value::String(text) if text.contains("://") => *text = public_text(text),
        _ => {}
    }
}
