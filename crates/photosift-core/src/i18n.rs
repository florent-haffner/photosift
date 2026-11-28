//! User-facing strings produced by the backend (reasons, progress, activity log), keyed by their English text.

use std::collections::HashMap;
use std::sync::LazyLock;

static FR: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    [
        ("file name says screenshot", "le nom du fichier indique une capture d'écran"),
        ("metadata marks it as a screenshot", "les métadonnées la marquent comme capture d'écran"),
        ("exact screen size {w}×{h}, no camera data", "taille d'écran exacte {w}×{h}, sans données d'appareil photo"),
        ("PNG without camera metadata", "PNG sans métadonnées d'appareil photo"),
        (
            "almost uniform frame (black, white or covered)",
            "image presque uniforme (noire, blanche ou objectif masqué)",
        ),
        ("very low sharpness ({s})", "netteté très faible ({s})"),
        ("low sharpness ({s})", "netteté faible ({s})"),
        ("camera photo, sharp", "photo d'appareil, nette"),
        ("no strong signal", "pas d'indice particulier"),
        ("video clip", "séquence vidéo"),
        ("no preview available (ffmpeg missing)", "pas d'aperçu (ffmpeg absent)"),
        ("RAW file, kept as is", "fichier RAW, gardé tel quel"),
        ("exact copy of {name}", "copie exacte de {name}"),
        ("near-identical to a sharper shot: {name}", "presque identique à une photo plus nette : {name}"),
        ("Listing files…", "Inventaire des fichiers…"),
        ("Listing files… {n}", "Inventaire des fichiers… {n}"),
        ("Verifying the archive…", "Vérification de l'archive…"),
        ("Exploring the folder structure…", "Exploration des dossiers…"),
        ("Reading photos…", "Lecture des photos…"),
        ("Reading photos… {done}/{total}", "Lecture des photos… {done}/{total}"),
        ("Looking for duplicates…", "Recherche des doublons…"),
        ("Claude is looking at the photos…", "Claude regarde les photos…"),
        ("Claude is looking at the photos… {done}/{total}", "Claude regarde les photos… {done}/{total}"),
        ("Sorting by date…", "Classement par date…"),
        ("Waiting for your review", "En attente de votre revue"),
        ("Applying… {done}/{total}", "Application… {done}/{total}"),
        ("Done", "Terminé"),
        ("Finished", "Terminé"),
        ("Found {n} files ({size}) in {src}", "{n} fichiers trouvés ({size}) dans {src}"),
        ("Backup skipped (disabled in the settings)", "Sauvegarde ignorée (désactivée dans les réglages)"),
        ("Backing up {n} files to {dest} ({fmt})", "Sauvegarde de {n} fichiers dans {dest} ({fmt})"),
        (
            "Backup written and verified: {path} ({size}, {s} s)",
            "Sauvegarde écrite et vérifiée : {path} ({size}, {s} s)",
        ),
        (
            "Library layout: {patterns}; {img} images, {vid} videos, {raw} RAW, {other} other files",
            "Organisation : {patterns} ; {img} photos, {vid} vidéos, {raw} RAW, {other} autres fichiers",
        ),
        ("no particular pattern", "pas de schéma particulier"),
        (
            "{n} files could not be read; they are kept untouched",
            "{n} fichiers illisibles : ils sont gardés sans modification",
        ),
        ("Duplicates: {n} extra copies in {g} groups", "Doublons : {n} copies en trop dans {g} groupes"),
        ("Claude: nothing left to look at", "Claude : plus rien à regarder"),
        (
            "Claude unavailable ({reason}): using local analysis only",
            "Claude indisponible ({reason}) : analyse locale uniquement",
        ),
        (
            "Claude looks at {n} images in batches of {size} ({how})",
            "Claude regarde {n} images par lots de {size} ({how})",
        ),
        ("subscription", "abonnement"),
        (
            "Claude batch failed ({err}); those photos keep the local verdict",
            "Un lot Claude a échoué ({err}) ; ces photos gardent le verdict local",
        ),
        (
            "Claude done: {calls} requests on the subscription, {failed} failed",
            "Claude a terminé : {calls} requêtes sur l'abonnement, {failed} en échec",
        ),
        (
            "Proposal: keep {keep}, delete {delete}, check {review} (frees {size})",
            "Proposition : garder {keep}, supprimer {delete}, vérifier {review} (libère {size})",
        ),
        (
            "Applied: {moved} moved to {trash}, {deleted} deleted, {filed} filed by date, {size} freed",
            "Appliqué : {moved} déplacés dans {trash}, {deleted} supprimés, {filed} rangés par date, {size} libérés",
        ),
        (
            "Undo: {restored} files restored, {failed} could not be moved back",
            "Annulation : {restored} fichiers remis en place, {failed} n'ont pas pu l'être",
        ),
        (
            "Stopped. You can resume this job later; nothing was changed in your library.",
            "Arrêté. Vous pourrez reprendre plus tard ; rien n'a été modifié dans votre photothèque.",
        ),
        ("Error: {err}", "Erreur : {err}"),
        ("year folders", "dossiers par année"),
        ("dated folders", "dossiers datés"),
        ("camera roll", "pellicule d'appareil"),
        ("WhatsApp media", "médias WhatsApp"),
        ("screenshots mixed in", "captures mélangées aux photos"),
        ("flat folder", "dossier à plat"),
        ("photo", "photo ordinaire"),
        ("screenshot", "capture d'écran"),
        ("screen_photo", "photo d'écran"),
        ("document", "document"),
        ("ephemeral", "note éphémère"),
        ("meme", "mème ou image reçue"),
        ("Local vision model on doubtful photos…", "Modèle de vision local sur les photos douteuses…"),
        ("Local pre-sorting: {cat} ({p})", "Pré-tri local : {cat} ({p})"),
        ("Local pre-sorting: SigLIP and {m} agree ({cat})", "Pré-tri local : SigLIP et {m} concordent ({cat})"),
        ("Local pre-sorting retrained on {n} Claude verdicts", "Pré-tri local réentraîné sur {n} verdicts de Claude"),
        (
            "Local pre-sorting unavailable ({why}): Claude looks at everything",
            "Pré-tri local indisponible ({why}) : Claude regarde tout",
        ),
        ("Local vision model {m} not found in Ollama: skipped", "Modèle de vision local {m} absent d'Ollama : ignoré"),
        (
            "Local pre-sorting ({how}): {l1} decided by SigLIP, {l2} by {vlm}, {rest} left for Claude",
            "Pré-tri local ({how}) : {l1} décidées par SigLIP, {l2} par {vlm}, {rest} restent pour Claude",
        ),
        ("learnt on your verdicts", "appris sur vos verdicts"),
        (
            "Local pre-sorting ({how}): {l1} decided by SigLIP, {rest} left for Claude",
            "Pré-tri local ({how}) : {l1} décidées par SigLIP, {rest} restent pour Claude",
        ),
        ("without training yet", "sans apprentissage pour l'instant"),
        (
            "tiny image ({w}×{h}): icon, sticker or leftover thumbnail",
            "image minuscule ({w}×{h}) : icône, sticker ou vignette oubliée",
        ),
        ("empty file (0 bytes)", "fichier vide (0 octet)"),
        ("video that opens on a black or covered frame", "vidéo qui commence sur une image noire ou masquée"),
        ("very short video ({s} s), often started by mistake", "vidéo très courte ({s} s), souvent lancée par erreur"),
        ("motion part of a Live Photo", "partie animée d'une Live Photo"),
        ("rejected in {tool}", "rejetée dans {tool}"),
        ("rated {n} ★ in {tool}", "notée {n} ★ dans {tool}"),
        ("edited in {tool}", "retouchée dans {tool}"),
        ("your photo editor", "votre logiciel photo"),
        (
            "{n} photos already rated, rejected or edited in {tool}: your choice is kept, Claude skips them",
            "{n} photos déjà notées, rejetées ou retouchées dans {tool} : votre choix est repris, Claude les saute",
        ),
        ("{n} Live Photos: their video follows the photo", "{n} Live Photos : leur vidéo suit le sort de la photo"),
        (
            "{n} photos already known from an earlier cleanup: not read again",
            "{n} photos déjà connues d'un tri précédent : pas relues",
        ),
        ("{n} Claude verdicts reused from earlier cleanups", "{n} verdicts de Claude repris des tris précédents"),
        (
            "{n} photos you kept last time are kept again",
            "{n} photos que vous aviez gardées la dernière fois sont gardées à nouveau",
        ),
        (
            "Targeted backup: the files about to change will be archived right before applying",
            "Sauvegarde ciblée : les fichiers qui vont changer seront archivés juste avant l'application",
        ),
        ("Backing up the {n} files about to change", "Sauvegarde des {n} fichiers qui vont changer"),
        (
            "{n} RAW files are paired with their JPEG: they will be judged together",
            "{n} fichiers RAW sont associés à leur JPEG : ils seront jugés ensemble",
        ),
        ("Claude Code CLI not found", "CLI Claude Code introuvable"),
        ("API key", "clé API"),
        (
            "Choose in the settings how PhotoSift reaches Claude",
            "Choisissez dans les réglages comment PhotoSift accède à Claude",
        ),
        ("No API key saved", "Aucune clé API enregistrée"),
        ("The API key was refused", "La clé API a été refusée"),
        (
            "This does not look like an Anthropic API key (sk-ant-…)",
            "Ceci ne ressemble pas à une clé API Anthropic (sk-ant-…)",
        ),
        (
            "Not signed in. Run `claude` in a terminal and sign in.",
            "Non connecté. Lancez `claude` dans un terminal et connectez-vous.",
        ),
        ("the local model is not downloaded yet", "le modèle local n'est pas encore téléchargé"),
        ("this build has no local model support", "cette version n'inclut pas le pré-tri local"),
        ("Local pre-sorting on {dev}…", "Pré-tri local sur {dev}…"),
    ]
    .into_iter()
    .collect()
});

/// Translate `text` (English) into `lang`, then fill `{name}` placeholders.
pub fn tr(lang: &str, text: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let template = match lang {
        "fr" => FR.get(text).copied().unwrap_or(text),
        _ => text,
    };
    let mut out = template.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), &v.to_string());
    }
    out
}

/// Thousands separators the way each language writes them (1,234 / 1 234).
pub fn num(lang: &str, n: impl Into<i128>) -> String {
    let n = n.into();
    let digits = n.unsigned_abs().to_string();
    let sep = if lang == "fr" { '\u{202f}' } else { ',' };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// `v` with `places` decimals and the language's decimal mark.
pub fn decimal(lang: &str, v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    if lang == "fr" { s.replace('.', ",") } else { s }
}

/// A file size in decimal units: "1,2 Go" / "1.2 GB".
pub fn bytes(lang: &str, b: i64) -> String {
    let units = if lang == "fr" { ["o", "Ko", "Mo", "Go", "To"] } else { ["B", "KB", "MB", "GB", "TB"] };
    if b <= 0 {
        return format!("0 {}", units[0]);
    }
    let i = ((b as f64).log(1000.0).floor() as usize).min(4);
    let v = b as f64 / 1000f64.powi(i as i32);
    format!("{} {}", decimal(lang, v, if i > 1 { 1 } else { 0 }), units[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_and_fills() {
        assert_eq!(tr("fr", "low sharpness ({s})", &[("s", &12)]), "netteté faible (12)");
        assert_eq!(tr("en", "low sharpness ({s})", &[("s", &12)]), "low sharpness (12)");
        assert_eq!(num("en", 1234567u64), "1,234,567");
        assert_eq!(num("fr", -1234i64), "-1\u{202f}234");
        assert_eq!(bytes("fr", 1_234_000_000), "1,2 Go");
        assert_eq!(bytes("en", 999), "999 B");
    }
}
