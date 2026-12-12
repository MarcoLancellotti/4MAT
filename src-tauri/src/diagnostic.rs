/// Export only a category and recognized subprocess status. Remote metadata,
/// local paths, query strings and raw stderr never enter the diagnostic log.
pub(crate) fn visible_detail(message: &str) -> String {
    let lower = message.to_ascii_lowercase();
    if ["://", ":\\", "\\\\", "bearer ", "token=", "cookie:", "authorization:"].iter().any(|s| lower.contains(s)) {
        summary(message)
    } else {
        message.to_owned()
    }
}

pub fn summary(message: &str) -> String {
    if matches!(message,
        "Tâche ajoutée à la file." | "Analyse terminée." | "Média vérifié et ajouté à la bibliothèque." |
        "Maintenance du moteur terminée." | "Échec de la maintenance du moteur." |
        "Fin d’opération (paused)." | "Fin d’opération (cancelled)." |
        "Fin d’opération (interrupted)." | "Fin d’opération (waiting)." | "Fin d’opération (error)."
    ) {
        return message.to_owned();
    }
    let text = message.to_lowercase();
    let saved_category = message.split_once(" · ").map_or_else(
        || message.strip_suffix('.').unwrap_or(""),
        |(category, _)| category,
    );
    let category = [
        ("drm", "Protection DRM"),
        ("supprimé", "Contenu absent"),
        ("privé", "Accès privé"),
        ("connexion", "Accès ou connexion requis"),
        ("adresse ip", "Accès refusé par la plateforme"),
        ("extension de fichier", "Extension de fichier refusée"),
        ("région", "Restriction géographique"),
        ("direct", "Direct ou durée indéterminée"),
        ("disque", "Stockage"),
        ("dossier", "Destination"),
        ("temporaire:", "Erreur transitoire"),
        ("annul", "Annulation"),
        ("codec", "Compatibilité des codecs"),
        ("piste", "Sélection des pistes"),
        ("format", "Compatibilité du format"),
        ("lien", "Adresse ou disponibilité de la source"),
    ]
    .into_iter()
    .find(|(needle, label)| saved_category == *label || text.contains(needle))
    .map_or("Échec de l’opération", |(_, label)| label);
    for tool in ["yt-dlp", "FFmpeg", "ffprobe", "Vérification FFmpeg"] {
        let reported = message.rsplit_once(&format!("({tool}, code "))
            .and_then(|(_, tail)| tail.strip_suffix(")."));
        let saved = message.rsplit_once(&format!(" · {tool}, code "))
            .and_then(|(_, tail)| tail.strip_suffix('.'));
        if let Some(code) = reported.or(saved).and_then(|code| code.parse::<i32>().ok()) {
            return format!("{category} · {tool}, code {code}.");
        }
    }
    format!("{category}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_urls_are_absent_from_export() {
        let line = summary("TEMPORAIRE: https://example.test/a?token=PRIVATE (yt-dlp, code 1).");
        assert_eq!(line, "Erreur transitoire · yt-dlp, code 1.");
    }
}
