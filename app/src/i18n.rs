//! Interface strings, French and English (the backend translates its own messages in photosift_core::i18n).

use std::sync::atomic::{AtomicBool, Ordering};

static FRENCH: AtomicBool = AtomicBool::new(true);

pub fn set_french(on: bool) {
    FRENCH.store(on, Ordering::Relaxed);
}

pub fn is_french() -> bool {
    FRENCH.load(Ordering::Relaxed)
}

pub fn lang() -> &'static str {
    if is_french() { "fr" } else { "en" }
}

/// The text for `key` in the current language, with `{name}` placeholders filled.
pub fn t(key: &str) -> String {
    let (en, fr) = text(key);
    if is_french() { fr } else { en }.to_string()
}

pub fn tf(key: &str, vars: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut s = t(key);
    for (k, v) in vars {
        s = s.replace(&format!("{{{k}}}"), &v.to_string());
    }
    s
}

fn text(key: &str) -> (&'static str, &'static str) {
    match key {
        "tagline" => ("Tidy up years of photos in minutes.", "Rangez des années de photos en quelques minutes."),
        "lead" => (
            "PhotoSift backs up your library, sorts it by date and asks Claude to set aside screenshots, photos of screens, blurry and accidental shots. You review everything before anything moves.",
            "PhotoSift sauvegarde votre photothèque, la trie par date et demande à Claude de mettre de côté les captures d'écran, les photos d'écran, les photos floues ou ratées. Vous validez tout avant que quoi que ce soit ne bouge.",
        ),
        "start" => ("Start a cleanup", "Commencer un tri"),
        "recent" => ("Recent cleanups", "Tris récents"),
        "none_yet" => (
            "No cleanup yet. Your first one takes a couple of minutes to set up.",
            "Aucun tri pour l'instant. Le premier se prépare en deux minutes.",
        ),
        "how1" => ("Back up", "Sauvegarder"),
        "how1d" => {
            ("A verified .zip or .7z of the whole folder, first.", "D'abord un .zip ou .7z vérifié de tout le dossier.")
        }
        "how2" => ("Understand", "Comprendre"),
        "how2d" => {
            ("Dates from the photos themselves, folders, duplicates.", "Dates tirées des photos, dossiers, doublons.")
        }
        "how3" => ("Sort", "Trier"),
        "how3d" => (
            "Claude looks at each photo and explains its choice.",
            "Claude regarde chaque photo et explique son choix.",
        ),
        "how4" => ("You decide", "Vous décidez"),
        "how4d" => {
            ("Month by month, then move rejects to a trash you can undo.", "Mois par mois, puis corbeille annulable.")
        }
        "theme_light" => ("Light", "Clair"),
        "theme_dark" => ("Dark", "Sombre"),
        "theme_system" => ("Auto", "Auto"),
        "claude_ok" => ("Claude connected", "Claude connecté"),
        "claude_off" => ("Claude not connected", "Claude non connecté"),
        "claude_help" => (
            "Connect Claude in the settings: your Claude subscription or an API key. Without it, PhotoSift still sorts with local analysis.",
            "Connectez Claude dans les réglages : votre abonnement Claude ou une clé API. Sans lui, PhotoSift trie quand même avec l'analyse locale.",
        ),
        "settings" => ("Settings", "Réglages"),
        "set_claude" => ("Claude", "Claude"),
        "set_updates" => ("Updates", "Mises à jour"),
        "set_about" => ("About", "À propos"),
        "claude_how" => ("How PhotoSift reaches Claude", "Comment PhotoSift accède à Claude"),
        "claude_how_d" => (
            "Claude looks at the photos the local analysis is unsure of. Choose who pays for it.",
            "Claude regarde les photos dont l'analyse locale n'est pas sûre. Choisissez qui paie.",
        ),
        "mode_sub" => ("Claude subscription", "Abonnement Claude"),
        "mode_sub_d" => (
            "Through Claude Code, signed in with your Claude account (Pro, Max…). Included in your plan's usage.",
            "Via Claude Code, connecté à votre compte Claude (Pro, Max…). Compris dans l'usage de votre forfait.",
        ),
        "mode_api" => ("Anthropic API key", "Clé API Anthropic"),
        "mode_api_d" => (
            "Billed per use on your Anthropic Console account, outside any subscription. No Claude Code needed.",
            "Facturée à l'usage sur votre compte Console Anthropic, hors abonnement. Sans Claude Code.",
        ),
        "mode_unset" => (
            "Pick one: until then, PhotoSift sorts with local analysis only.",
            "Choisissez une option : d'ici là, PhotoSift trie avec l'analyse locale uniquement.",
        ),
        "checking" => ("Checking…", "Vérification…"),
        "state" => ("State", "État"),
        "recheck" => ("Check again", "Vérifier à nouveau"),
        "key_in_use" => ("Key {key}", "Clé {key}"),
        "cli_help" => (
            "Install Claude Code, run `claude` in a terminal and sign in with your Claude account, then check again.",
            "Installez Claude Code, lancez `claude` dans un terminal et connectez-vous avec votre compte Claude, puis vérifiez à nouveau.",
        ),
        "api_key" => ("API key", "Clé API"),
        "key_input" => ("API key to save", "Clé API à enregistrer"),
        "key_saved" => ("Saved: {key}", "Enregistrée : {key}"),
        "key_none" => ("No key saved yet. Paste it below.", "Aucune clé enregistrée. Collez-la ci-dessous."),
        "key_replace" => ("Paste a new key to replace it", "Collez une nouvelle clé pour la remplacer"),
        "key_save" => ("Save", "Enregistrer"),
        "key_delete" => ("Delete the key", "Supprimer la clé"),
        "key_deleted" => ("API key deleted", "Clé API supprimée"),
        "key_saved_toast" => ("API key saved", "Clé API enregistrée"),
        "key_where" => (
            "Kept in {file}, readable by you only. It is never shown again in full.",
            "Conservée dans {file}, lisible par vous seul. Elle n'est plus jamais affichée en entier.",
        ),
        "key_model" => (
            "Model: {model} unless the cleanup names another one.",
            "Modèle : {model}, sauf si le nettoyage en indique un autre.",
        ),
        "key_console" => ("Create a key in the Anthropic Console", "Créer une clé dans la Console Anthropic"),
        "upd_auto" => ("Look for updates at launch", "Rechercher les mises à jour au lancement"),
        "upd_auto_d" => (
            "PhotoSift asks GitHub whether a newer version exists. Nothing else is sent.",
            "PhotoSift demande à GitHub s'il existe une version plus récente. Rien d'autre n'est envoyé.",
        ),
        "upd_installed" => ("Installed version: {v}", "Version installée : {v}"),
        "upd_available" => ("PhotoSift {v} is available", "PhotoSift {v} est disponible"),
        "upd_replace" => {
            ("{v} · it replaces this one, at the same place", "{v} · elle remplacera celle-ci, au même endroit")
        }
        "upd_manual" => (
            "{v} · this copy is updated by hand: download the new one from the release page",
            "{v} · cette copie se met à jour à la main : téléchargez la nouvelle sur la page de la version",
        ),
        "upd_ready" => ("PhotoSift {v} is installed", "PhotoSift {v} est installé"),
        "upd_ready_d" => ("Restart PhotoSift to use it.", "Redémarrez PhotoSift pour l'utiliser."),
        "upd_dev" => ("Development version", "Version de développement"),
        "upd_dev_d" => (
            "{v} · built on this machine: it updates with git pull, not from GitHub releases.",
            "{v} · compilée sur cette machine : elle se met à jour avec git pull, pas depuis les versions GitHub.",
        ),
        "upd_latest" => ("PhotoSift is up to date", "PhotoSift est à jour"),
        "upd_unknown" => ("Updates not checked yet", "Mises à jour pas encore vérifiées"),
        "upd_check" => ("Check now", "Vérifier maintenant"),
        "upd_install" => ("Install", "Installer"),
        "upd_notes" => ("What's new", "Nouveautés"),
        "upd_downloading" => ("Downloading… {pct} %", "Téléchargement… {pct} %"),
        "upd_installing" => ("Installing…", "Installation…"),
        "upd_restart" => ("Restart", "Redémarrer"),
        "upd_failed" => ("Last try: {e}", "Dernier essai : {e}"),
        "upd_chip" => ("A newer PhotoSift is available", "Une nouvelle version de PhotoSift est disponible"),
        "about_d" => (
            "Tidy up years of photos: backup, local sorting, Claude, review, undoable apply.",
            "Ranger des années de photos : sauvegarde, tri local, Claude, revue, application annulable.",
        ),
        "data_dir" => ("Data folder", "Dossier des données"),
        "open" => ("Open", "Ouvrir"),
        "license" => ("Free software, MIT licence.", "Logiciel libre, licence MIT."),
        "step_source" => ("Library", "Photothèque"),
        "step_backup" => ("Backup", "Sauvegarde"),
        "step_analysis" => ("Analysis", "Analyse"),
        "where" => ("Where are the photos?", "Où sont les photos ?"),
        "where_d" => (
            "A folder on this computer, an external drive, or a network share.",
            "Un dossier de cet ordinateur, un disque externe ou un partage réseau.",
        ),
        "this_computer" => ("This computer or mounted share", "Cet ordinateur ou partage monté"),
        "network" => ("Network share (SMB)", "Partage réseau (SMB)"),
        "places" => ("Places", "Emplacements"),
        "network_places" => ("Network & drives", "Réseau et disques"),
        "up" => ("Up", "Remonter"),
        "choose_this" => ("Use this folder", "Choisir ce dossier"),
        "media_here" => ("{n} photos or videos directly here", "{n} photos ou vidéos directement ici"),
        "selected" => ("Selected", "Sélection"),
        "smb_host" => ("Server (name or address)", "Serveur (nom ou adresse)"),
        "smb_share" => ("Share", "Partage"),
        "connect" => ("Connect", "Se connecter"),
        "connecting" => (
            "Connecting… your system may ask for the share's password.",
            "Connexion… votre système peut demander le mot de passe du partage.",
        ),
        "connect_d" => (
            "PhotoSift asks your system to mount the share (your password stays in its keychain), then opens it here.",
            "PhotoSift demande à votre système de monter le partage (le mot de passe reste dans son trousseau), puis l'ouvre ici.",
        ),
        "nfs_hint" => (
            "NFS, AFP or an SMB share already mounted? Pick it under “Network & drives”. On Windows you can type a UNC path like \\\\nas\\photos.",
            "NFS, AFP ou partage SMB déjà monté ? Choisissez-le dans « Réseau et disques ». Sous Windows, un chemin UNC comme \\\\nas\\photos fonctionne.",
        ),
        "backup_t" => ("Back it up first", "D'abord, une sauvegarde"),
        "backup_d" => (
            "Nothing is changed before a full, verified copy exists.",
            "Rien n'est modifié tant qu'une copie complète et vérifiée n'existe pas.",
        ),
        "zip_d" => ("Fast, opens on every system.", "Rapide, s'ouvre partout."),
        "sevenz_d" => (
            "Smaller for mixed folders, needs 7-Zip to open.",
            "Plus compact pour les dossiers variés, nécessite 7-Zip.",
        ),
        "none_t" => ("No backup", "Pas de sauvegarde"),
        "none_d" => ("Only if you already have one.", "Seulement si vous en avez déjà une."),
        "backup_dest" => ("Save the archive in", "Enregistrer l'archive dans"),
        "change" => ("Change", "Changer"),
        "no_backup_warn" => (
            "Without a backup, only the reversible trash mode is safe.",
            "Sans sauvegarde, seul le mode corbeille (réversible) est sûr.",
        ),
        "analysis_t" => ("How should Claude help?", "Comment Claude doit-il aider ?"),
        "vision_all" => ("Look at every photo", "Regarder chaque photo"),
        "vision_all_d" => {
            ("Best results. Uses your Claude subscription.", "Meilleur résultat. Utilise votre abonnement Claude.")
        }
        "vision_unc" => ("Only doubtful ones", "Seulement les douteuses"),
        "vision_unc_d" => {
            ("Faster: clear camera photos skip Claude.", "Plus rapide : les photos d'appareil nettes sautent Claude.")
        }
        "vision_off" => ("Local only", "Local uniquement"),
        "vision_off_d" => ("No Claude: file names, metadata and pixels.", "Sans Claude : noms, métadonnées et pixels."),
        "group" => ("Group the review by", "Regrouper la revue par"),
        "year" => ("Year", "Année"),
        "month" => ("Month", "Mois"),
        "day" => ("Day", "Jour"),
        "videos" => ("Include videos", "Inclure les vidéos"),
        "advanced" => ("Advanced settings", "Réglages avancés"),
        "model" => ("Claude model (empty = subscription default)", "Modèle Claude (vide = celui de l'abonnement)"),
        "batch" => ("Photos per request", "Photos par requête"),
        "conc" => ("Parallel requests", "Requêtes en parallèle"),
        "blur" => ("Blur sensitivity", "Sensibilité au flou"),
        "policy" => ("What to do with each kind", "Que faire de chaque type"),
        "back" => ("Back", "Retour"),
        "next" => ("Next", "Suivant"),
        "launch" => ("Start the cleanup", "Lancer le tri"),
        "keep" => ("Keep", "Garder"),
        "delete" => ("Delete", "Supprimer"),
        "review" => ("Check", "À vérifier"),
        "keep_s" => ("Keep", "À garder"),
        "delete_s" => ("Delete", "À supprimer"),
        "review_s" => ("To check", "À vérifier"),
        "st_backup" => ("Backup", "Sauvegarde"),
        "st_explore" => ("Explore", "Exploration"),
        "st_analyse" => ("Analyse", "Analyse"),
        "st_duplicates" => ("Duplicates", "Doublons"),
        "st_prefilter" => ("Local sort", "Pré-tri local"),
        "st_vision" => ("Claude", "Claude"),
        "st_organise" => ("Organise", "Classement"),
        "st_review" => ("Review", "Revue"),
        "st_apply" => ("Apply", "Application"),
        "status_running" => ("Working", "En cours"),
        "status_review" => ("Ready for review", "Prêt pour la revue"),
        "status_done" => ("Done", "Terminé"),
        "status_error" => ("Error", "Erreur"),
        "status_cancelled" => ("Stopped", "Arrêté"),
        "status_interrupted" => ("Interrupted", "Interrompu"),
        "status_applying" => ("Applying", "Application"),
        "status_undone" => ("Undone", "Annulé"),
        "status_closed" => ("Closed", "Fermé"),
        "stop" => ("Stop", "Arrêter"),
        "resume" => ("Resume", "Reprendre"),
        "remove" => ("Remove", "Retirer"),
        "eta" => ("about {t} left", "encore {t} environ"),
        "structure" => ("What's in this library", "Contenu de la photothèque"),
        "files" => ("files", "fichiers"),
        "images" => ("photos", "photos"),
        "videos_n" => ("videos", "vidéos"),
        "folders" => ("Main folders", "Dossiers principaux"),
        "log" => ("Activity", "Activité"),
        "total" => ("Items", "Éléments"),
        "to_free" => ("Space freed", "Espace libéré"),
        "all_periods" => ("All dates", "Toutes les dates"),
        "unknown" => ("Unknown date", "Date inconnue"),
        "keep_all" => ("Keep all", "Tout garder"),
        "delete_all" => ("Delete all", "Tout supprimer"),
        "nothing_here" => ("Nothing here.", "Rien ici."),
        "apply" => ("Apply…", "Appliquer…"),
        "shortcuts" => (
            "Viewer: ← → move, K keep, D delete, Esc close",
            "Visionneuse : ← → naviguer, K garder, D supprimer, Échap fermer",
        ),
        "ai_says" => ("Claude", "Claude"),
        "local_says" => ("Local analysis", "Analyse locale"),
        "taken" => ("Taken", "Prise le"),
        "date_from" => ("Date from", "Date issue de"),
        "size" => ("Size", "Taille"),
        "camera" => ("Camera", "Appareil"),
        "file" => ("File", "Fichier"),
        "sharp" => ("Sharpness", "Netteté"),
        "editor" => ("Photo editor", "Logiciel photo"),
        "xmp_rejected" => ("rejected", "rejetée"),
        "xmp_edited" => ("edited", "retouchée"),
        "xmp_label" => ("{label} label", "libellé {label}"),
        "reset" => ("Use suggestion", "Revenir à la suggestion"),
        "apply_t" => ("Apply your choices", "Appliquer vos choix"),
        "apply_trash" => ("Move to a trash folder", "Déplacer dans une corbeille"),
        "apply_trash_d" => (
            "Rejected files go to _PhotoSift_Trash inside the library. One click undoes it.",
            "Les fichiers écartés vont dans _PhotoSift_Trash, dans la photothèque. Annulable en un clic.",
        ),
        "apply_delete" => ("Delete permanently", "Supprimer définitivement"),
        "apply_delete_d" => (
            "Frees the space now. Only the backup can bring them back.",
            "Libère l'espace tout de suite. Seule la sauvegarde permet de les retrouver.",
        ),
        "reorg" => (
            "Also file the kept photos into Year/Year-Month folders",
            "Ranger aussi les photos gardées dans des dossiers Année/Année-Mois",
        ),
        "review_left" => (
            "{n} items are still “to check”. Treat them as:",
            "{n} éléments sont encore « à vérifier ». Les traiter comme :",
        ),
        "confirm_apply" => ("Apply", "Appliquer"),
        "cancel" => ("Cancel", "Annuler"),
        "confirm_delete" => (
            "I understand these files will be deleted permanently.",
            "J'ai compris que ces fichiers seront supprimés définitivement.",
        ),
        "done_t" => ("All tidy", "C'est rangé"),
        "done_d" => ("{n} files set aside, {s} freed.", "{n} fichiers mis de côté, {s} libérés."),
        "undo" => ("Undo", "Annuler le tri"),
        "undo_done" => ("{n} files restored to their place.", "{n} fichiers remis à leur place."),
        "backup_at" => ("Backup", "Sauvegarde"),
        "trash_at" => ("Trash folder", "Corbeille"),
        "new_cleanup" => ("New cleanup", "Nouveau tri"),
        "removed" => (
            "Cleanup removed (the library and backups are untouched).",
            "Tri retiré (photothèque et sauvegardes intactes).",
        ),
        "confirm_remove" => (
            "Remove this cleanup from the list? Your photos and backups are not touched.",
            "Retirer ce tri de la liste ? Vos photos et sauvegardes ne sont pas touchées.",
        ),
        "err" => ("Something went wrong", "Un problème est survenu"),
        "ffmpeg_missing" => (
            "ffmpeg is not installed: videos are kept without preview.",
            "ffmpeg n'est pas installé : les vidéos sont gardées sans aperçu.",
        ),
        "changes_t" => ("Targeted .zip", ".zip ciblé"),
        "changes_d" => (
            "Only the files about to move, right before applying. Best for large NAS libraries.",
            "Seulement les fichiers qui vont bouger, juste avant l'application. Idéal pour une grosse photothèque sur NAS.",
        ),
        "reuse" => {
            ("Remember earlier cleanups of this library", "Se souvenir des tris précédents de cette photothèque")
        }
        "reuse_d" => (
            "Photos already analysed are not read or sent to Claude again; photos you kept stay kept.",
            "Les photos déjà analysées ne sont ni relues ni renvoyées à Claude ; celles que vous avez gardées le restent.",
        ),
        "prefilter_t" => ("Local pre-sorting", "Pré-tri local"),
        "pf_off" => ("Off", "Désactivé"),
        "pf_off_d" => ("Claude looks at every photo.", "Claude regarde chaque photo."),
        "pf_emb" => ("Local image model", "Modèle d'images local"),
        "pf_emb_d" => (
            "SigLIP settles ordinary photos and obvious screenshots; it learns from Claude's verdicts.",
            "SigLIP tranche les photos ordinaires et les captures évidentes ; il apprend des verdicts de Claude.",
        ),
        "pf_vlm" => ("+ local vision model", "+ modèle de vision local"),
        "pf_vlm_d" => (
            "Doubtful photos go to your Ollama model first; accepted only when both local models agree.",
            "Les photos douteuses passent d'abord par votre modèle Ollama ; accepté seulement si les deux modèles locaux concordent.",
        ),
        "pf_model" => ("Local vision model (Ollama)", "Modèle de vision local (Ollama)"),
        "local_sort" => ("Local pre-sorting", "Pré-tri local"),
        "pf_get" => ("Download the local model", "Télécharger le modèle local"),
        "pf_get_d" => (
            "SigLIP, about {size}, once. It runs on {dev} and settles ordinary photos without asking Claude.",
            "SigLIP, environ {size}, une seule fois. Il tourne sur {dev} et tranche les photos ordinaires sans demander à Claude.",
        ),
        "pf_getting" => ("Downloading the local model… {p}", "Téléchargement du modèle local… {p}"),
        "pf_failed" => ("Download failed: {e}", "Échec du téléchargement : {e}"),
        "open_file" => ("Open the file", "Ouvrir le fichier"),
        "load_more" => ("Show more ({n} left)", "Afficher plus ({n} restants)"),
        "raw_pair" => (
            "RAW and JPEG of the same shot: kept or removed together",
            "RAW et JPEG de la même prise : gardés ou écartés ensemble",
        ),
        "live_pair" => {
            ("Live Photo: its short video follows the photo", "Live Photo : sa courte vidéo suit le sort de la photo")
        }
        "pairs" => ("{n} with JPEG", "{n} avec JPEG"),
        "kept_copy" => ("Copy that stays", "Copie conservée"),
        "kept_copy_d" => ("The best shot of this group is kept.", "La meilleure photo de ce groupe est gardée."),
        "cat.photo" => ("Photo", "Photo"),
        "cat.screenshot" => ("Screenshot", "Capture d'écran"),
        "cat.screen_photo" => ("Photo of a screen", "Photo d'écran"),
        "cat.blurry" => ("Blurry", "Floue"),
        "cat.accidental" => ("Accidental", "Ratée"),
        "cat.duplicate" => ("Duplicate", "Doublon"),
        "cat.document" => ("Document", "Document"),
        "cat.ephemeral" => ("Throw-away note", "Note éphémère"),
        "cat.meme" => ("Meme / received", "Mème / reçue"),
        "cat.video" => ("Video", "Vidéo"),
        "cat.live_motion" => ("Live Photo video", "Vidéo de Live Photo"),
        "cat.junk" => ("Junk file", "Fichier inutile"),
        "cat.pending" => ("Pending", "En attente"),
        "date_src.exif" => ("photo metadata", "métadonnées de la photo"),
        "date_src.video" => ("video metadata", "métadonnées de la vidéo"),
        "date_src.name" => ("file name", "nom du fichier"),
        "date_src.mtime" => ("file date", "date du fichier"),
        "patterns.year folders" => ("year folders", "dossiers par année"),
        "patterns.dated folders" => ("dated folders", "dossiers datés"),
        "patterns.camera roll" => ("camera roll", "pellicule d'appareil"),
        "patterns.WhatsApp media" => ("WhatsApp media", "médias WhatsApp"),
        "patterns.screenshots mixed in" => ("screenshots mixed in", "captures mélangées"),
        "patterns.flat folder" => ("flat folder", "dossier à plat"),
        "lang" => ("Language", "Langue"),
        "choose_folder" => ("Choose a folder…", "Choisir un dossier…"),
        _ => ("?", "?"),
    }
}
