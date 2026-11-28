"""User-facing strings produced by the backend (reasons, progress, activity log), keyed by their English text."""

from __future__ import annotations

FR = {
    # reasons
    "file name says screenshot": "le nom du fichier indique une capture d'écran",
    "metadata marks it as a screenshot": "les métadonnées la marquent comme capture d'écran",
    "exact screen size {w}×{h}, no camera data": "taille d'écran exacte {w}×{h}, sans données d'appareil photo",
    "PNG without camera metadata": "PNG sans métadonnées d'appareil photo",
    "almost uniform frame (black, white or covered)": "image presque uniforme (noire, blanche ou objectif masqué)",
    "very low sharpness ({s})": "netteté très faible ({s})",
    "low sharpness ({s})": "netteté faible ({s})",
    "camera photo, sharp": "photo d'appareil, nette",
    "no strong signal": "pas d'indice particulier",
    "video clip": "séquence vidéo",
    "no preview available (ffmpeg missing)": "pas d'aperçu (ffmpeg absent)",
    "RAW file, kept as is": "fichier RAW, gardé tel quel",
    "exact copy of {name}": "copie exacte de {name}",
    "near-identical to a sharper shot: {name}": "presque identique à une photo plus nette : {name}",
    # progress
    "Listing files…": "Inventaire des fichiers…",
    "Listing files… {n}": "Inventaire des fichiers… {n}",
    "Verifying the archive…": "Vérification de l'archive…",
    "Exploring the folder structure…": "Exploration des dossiers…",
    "Reading photos…": "Lecture des photos…",
    "Reading photos… {done}/{total}": "Lecture des photos… {done}/{total}",
    "Looking for duplicates…": "Recherche des doublons…",
    "Claude is looking at the photos…": "Claude regarde les photos…",
    "Claude is looking at the photos… {done}/{total}": "Claude regarde les photos… {done}/{total}",
    "Sorting by date…": "Classement par date…",
    "Waiting for your review": "En attente de votre revue",
    "Applying… {done}/{total}": "Application… {done}/{total}",
    "Done": "Terminé",
    "Finished": "Terminé",
    # log
    "Found {n} files ({gb} GB) in {src}": "{n} fichiers trouvés ({gb} Go) dans {src}",
    "Backup skipped (disabled in the settings)": "Sauvegarde ignorée (désactivée dans les réglages)",
    "Backing up {n} files to {dest} ({fmt})": "Sauvegarde de {n} fichiers dans {dest} ({fmt})",
    "Backup written and verified: {path} ({gb} GB, {s} s)": "Sauvegarde écrite et vérifiée : {path} ({gb} Go, {s} s)",
    "Library layout: {patterns}; {img} images, {vid} videos, {raw} RAW, {other} other files": "Organisation : {patterns} ; {img} photos, {vid} vidéos, {raw} RAW, {other} autres fichiers",
    "no particular pattern": "pas de schéma particulier",
    "{n} files could not be read; they are kept untouched": "{n} fichiers illisibles : ils sont gardés sans modification",
    "Duplicates: {n} extra copies in {g} groups": "Doublons : {n} copies en trop dans {g} groupes",
    "Claude: nothing left to look at": "Claude : plus rien à regarder",
    "Claude unavailable ({reason}): using local analysis only": "Claude indisponible ({reason}) : analyse locale uniquement",
    "Claude looks at {n} images in batches of {size} ({how})": "Claude regarde {n} images par lots de {size} ({how})",
    "subscription": "abonnement",
    "Claude batch failed ({err}); those photos keep the local verdict": "Un lot Claude a échoué ({err}) ; ces photos gardent le verdict local",
    "Claude done: {calls} requests on the subscription, {failed} failed": "Claude a terminé : {calls} requêtes sur l'abonnement, {failed} en échec",
    "Proposal: keep {keep}, delete {delete}, check {review} (frees {gb} GB)": "Proposition : garder {keep}, supprimer {delete}, vérifier {review} (libère {gb} Go)",
    "Applied: {moved} moved to {trash}, {deleted} deleted, {filed} filed by date, {gb} GB freed": "Appliqué : {moved} déplacés dans {trash}, {deleted} supprimés, {filed} rangés par date, {gb} Go libérés",
    "Undo: {restored} files restored, {failed} could not be moved back": "Annulation : {restored} fichiers remis en place, {failed} n'ont pas pu l'être",
    "Stopped. You can resume this job later; nothing was changed in your library.": "Arrêté. Vous pourrez reprendre plus tard ; rien n'a été modifié dans votre photothèque.",
    "Error: {err}": "Erreur : {err}",
    "year folders": "dossiers par année",
    "dated folders": "dossiers datés",
    "camera roll": "pellicule d'appareil",
    "WhatsApp media": "médias WhatsApp",
    "screenshots mixed in": "captures mélangées aux photos",
    "flat folder": "dossier à plat",
    "tiny image ({w}×{h}): icon, sticker or leftover thumbnail": "image minuscule ({w}×{h}) : icône, sticker ou vignette oubliée",
    "empty file (0 bytes)": "fichier vide (0 octet)",
    "video that opens on a black or covered frame": "vidéo qui commence sur une image noire ou masquée",
    "very short video ({s} s), often started by mistake": "vidéo très courte ({s} s), souvent lancée par erreur",
    "motion part of a Live Photo": "partie animée d'une Live Photo",
    "{n} Live Photos: their video follows the photo": "{n} Live Photos : leur vidéo suit le sort de la photo",
    "{n} photos already known from an earlier cleanup: not read again": "{n} photos déjà connues d'un tri précédent : pas relues",
    "{n} Claude verdicts reused from earlier cleanups": "{n} verdicts de Claude repris des tris précédents",
    "{n} photos you kept last time are kept again": "{n} photos que vous aviez gardées la dernière fois sont gardées à nouveau",
    "Targeted backup: the files about to change will be archived right before applying": "Sauvegarde ciblée : les fichiers qui vont changer seront archivés juste avant l'application",
    "Backing up the {n} files about to change": "Sauvegarde des {n} fichiers qui vont changer",
    "{n} RAW files are paired with their JPEG: they will be judged together": "{n} fichiers RAW sont associés à leur JPEG : ils seront jugés ensemble",
}

TABLES = {"fr": FR}


def tr(lang: str, text: str, **kw) -> str:
    template = TABLES.get(lang, {}).get(text, text)
    return template.format(**kw) if kw else template
