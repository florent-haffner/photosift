// PhotoSift web app — vanilla JS, no build step.

// ---------------------------------------------------------------------------------------------------------
// i18n
// ---------------------------------------------------------------------------------------------------------
const T = {
  en: {
    tagline: "Tidy up years of photos in minutes.",
    lead: "PhotoSift backs up your library, sorts it by date and asks Claude to set aside screenshots, photos of screens, blurry and accidental shots. You review everything before anything moves.",
    start: "Start a cleanup", recent: "Recent cleanups", none_yet: "No cleanup yet. Your first one takes a couple of minutes to set up.",
    how1: "Back up", how1d: "A verified .zip or .7z of the whole folder, first.", how2: "Understand", how2d: "Dates from the photos themselves, folders, duplicates.",
    how3: "Sort", how3d: "Claude looks at each photo and explains its choice.", how4: "You decide", how4d: "Month by month, then move rejects to a trash you can undo.",
    theme_light: "Light", theme_dark: "Dark", theme_system: "Auto",
    claude_ok: "Claude connected", claude_off: "Claude not connected", claude_help: "Install Claude Code, run `claude` in a terminal and sign in with your Claude account. Without it, PhotoSift still sorts with local analysis.",
    step_source: "Library", step_backup: "Backup", step_analysis: "Analysis",
    where: "Where are the photos?", where_d: "A folder on this computer, an external drive, or a network share.",
    this_computer: "This computer or mounted share", network: "Network share (SMB)", places: "Places", network_places: "Network & drives",
    up: "Up", choose_this: "Use this folder", media_here: "{n} photos or videos directly here", selected: "Selected",
    smb_host: "Server (name or address)", smb_share: "Share", connect: "Connect", connecting: "Connecting… your system may ask for the share's password.", connect_d: "PhotoSift asks your system to mount the share (your password stays in its keychain), then opens it here.",
    nfs_hint: "NFS, AFP or an SMB share already mounted? Pick it under “Network & drives”. On Windows you can type a UNC path like \\\\nas\\photos.",
    backup_t: "Back it up first", backup_d: "Nothing is changed before a full, verified copy exists.",
    zip_d: "Fast, opens on every system.", sevenz_d: "Smaller for mixed folders, needs 7-Zip to open.", none_t: "No backup", none_d: "Only if you already have one.",
    backup_dest: "Save the archive in", change: "Change", no_backup_warn: "Without a backup, only the reversible trash mode is safe.",
    analysis_t: "How should Claude help?", vision_all: "Look at every photo", vision_all_d: "Best results. Uses your Claude subscription.",
    vision_unc: "Only doubtful ones", vision_unc_d: "Faster: clear camera photos skip Claude.", vision_off: "Local only", vision_off_d: "No Claude: file names, metadata and pixels.",
    group: "Group the review by", year: "Year", month: "Month", day: "Day", videos: "Include videos", advanced: "Advanced settings",
    model: "Claude model (empty = subscription default)", batch: "Photos per request", conc: "Parallel requests", blur: "Blur sensitivity",
    policy: "What to do with each kind", back: "Back", next: "Next", launch: "Start the cleanup",
    keep: "Keep", delete: "Delete", review: "Check", keep_s: "Keep", delete_s: "Delete", review_s: "To check",
    st_backup: "Backup", st_explore: "Explore", st_analyse: "Analyse", st_duplicates: "Duplicates", st_prefilter: "Local sort", st_vision: "Claude", st_organise: "Organise", st_review: "Review", st_apply: "Apply",
    status_running: "Working", status_review: "Ready for review", status_done: "Done", status_error: "Error", status_cancelled: "Stopped", status_interrupted: "Interrupted",
    status_applying: "Applying", status_undone: "Undone", status_closed: "Closed",
    stop: "Stop", resume: "Resume", remove: "Remove", eta: "about {t} left", structure: "What's in this library",
    files: "files", images: "photos", videos_n: "videos", other: "other files", folders: "Main folders", log: "Activity",
    total: "Items", to_free: "Space freed", all_periods: "All dates", unknown: "Unknown date",
    keep_all: "Keep all", delete_all: "Delete all", nothing_here: "Nothing here.", apply: "Apply…",
    shortcuts: "Shortcuts: ←/→ move, K keep, D delete, Space open", ai_says: "Claude", local_says: "Local analysis",
    taken: "Taken", date_from: "Date from", size: "Size", camera: "Camera", file: "File", sharp: "Sharpness", reset: "Use suggestion",
    apply_t: "Apply your choices", apply_trash: "Move to a trash folder", apply_trash_d: "Rejected files go to _PhotoSift_Trash inside the library. One click undoes it.",
    apply_delete: "Delete permanently", apply_delete_d: "Frees the space now. Only the backup can bring them back.",
    reorg: "Also file the kept photos into Year/Year-Month folders", review_left: "{n} items are still “to check”. Treat them as:",
    confirm_apply: "Apply", cancel: "Cancel", confirm_delete: "I understand these files will be deleted permanently.",
    done_t: "All tidy", done_d: "{n} files set aside, {s} freed.", undo: "Undo", undo_done: "{n} files restored to their place.",
    backup_at: "Backup", trash_at: "Trash folder", new_cleanup: "New cleanup", open_review: "Review", date_src: { exif: "photo metadata", video: "video metadata", name: "file name", mtime: "file date" },
    need_pass: "This network share needs its password again.", unlock: "Unlock", removed: "Cleanup removed (the library and backups are untouched).",
    confirm_remove: "Remove this cleanup from the list? Your photos and backups are not touched.", err: "Something went wrong",
    cat: { photo: "Photo", screenshot: "Screenshot", screen_photo: "Photo of a screen", blurry: "Blurry", accidental: "Accidental", duplicate: "Duplicate", document: "Document", ephemeral: "Throw-away note", meme: "Meme / received", video: "Video", live_motion: "Live Photo video", junk: "Junk file", pending: "Pending" },
    ffmpeg_missing: "ffmpeg is not installed: videos are kept without preview.",
    changes_t: "Targeted .zip", changes_d: "Only the files about to move, right before applying. Best for large NAS libraries.",
    reuse: "Remember earlier cleanups of this library", reuse_d: "Photos already analysed are not read or sent to Claude again; photos you kept stay kept.",
    prefilter_t: "Local pre-sorting", pf_off: "Off", pf_off_d: "Claude looks at every photo.",
    pf_emb: "Local image model", pf_emb_d: "SigLIP settles ordinary photos and obvious screenshots; it learns from Claude's verdicts.",
    pf_vlm: "+ local vision model", pf_vlm_d: "Doubtful photos go to your Ollama model first; accepted only when both local models agree.",
    pf_model: "Local vision model (Ollama)", local_sort: "Local pre-sorting",
    pf_get: "Download the local model", pf_get_d: "SigLIP, about {size}, once. It runs on {dev} and settles ordinary photos without asking Claude.", pf_getting: "Downloading the local model… {p}", pf_failed: "Download failed: {e}",
    open_file: "Open the file", version: "Version",
    load_more: "Show more ({n} left)", raw_pair: "RAW and JPEG of the same shot: kept or removed together", live_pair: "Live Photo: its short video follows the photo", pairs: "{n} with JPEG",
    kept_copy: "Copy that stays", kept_copy_d: "The best shot of this group is kept.",
  },
  fr: {
    tagline: "Rangez des années de photos en quelques minutes.",
    lead: "PhotoSift sauvegarde votre photothèque, la trie par date et demande à Claude de mettre de côté les captures d'écran, les photos d'écran, les photos floues ou ratées. Vous validez tout avant que quoi que ce soit ne bouge.",
    start: "Commencer un tri", recent: "Tris récents", none_yet: "Aucun tri pour l'instant. Le premier se prépare en deux minutes.",
    how1: "Sauvegarder", how1d: "D'abord un .zip ou .7z vérifié de tout le dossier.", how2: "Comprendre", how2d: "Dates tirées des photos, dossiers, doublons.",
    how3: "Trier", how3d: "Claude regarde chaque photo et explique son choix.", how4: "Vous décidez", how4d: "Mois par mois, puis corbeille annulable.",
    theme_light: "Clair", theme_dark: "Sombre", theme_system: "Auto",
    claude_ok: "Claude connecté", claude_off: "Claude non connecté", claude_help: "Installez Claude Code, lancez `claude` dans un terminal et connectez-vous avec votre compte Claude. Sans lui, PhotoSift trie quand même avec l'analyse locale.",
    step_source: "Photothèque", step_backup: "Sauvegarde", step_analysis: "Analyse",
    where: "Où sont les photos ?", where_d: "Un dossier de cet ordinateur, un disque externe ou un partage réseau.",
    this_computer: "Cet ordinateur ou partage monté", network: "Partage réseau (SMB)", places: "Emplacements", network_places: "Réseau et disques",
    up: "Remonter", choose_this: "Choisir ce dossier", media_here: "{n} photos ou vidéos directement ici", selected: "Sélection",
    smb_host: "Serveur (nom ou adresse)", smb_share: "Partage", connect: "Se connecter", connecting: "Connexion… votre système peut demander le mot de passe du partage.", connect_d: "PhotoSift demande à votre système de monter le partage (le mot de passe reste dans son trousseau), puis l'ouvre ici.",
    nfs_hint: "NFS, AFP ou partage SMB déjà monté ? Choisissez-le dans « Réseau et disques ». Sous Windows, un chemin UNC comme \\\\nas\\photos fonctionne.",
    backup_t: "D'abord, une sauvegarde", backup_d: "Rien n'est modifié tant qu'une copie complète et vérifiée n'existe pas.",
    zip_d: "Rapide, s'ouvre partout.", sevenz_d: "Plus compact pour les dossiers variés, nécessite 7-Zip.", none_t: "Pas de sauvegarde", none_d: "Seulement si vous en avez déjà une.",
    backup_dest: "Enregistrer l'archive dans", change: "Changer", no_backup_warn: "Sans sauvegarde, seul le mode corbeille (réversible) est sûr.",
    analysis_t: "Comment Claude doit-il aider ?", vision_all: "Regarder chaque photo", vision_all_d: "Meilleur résultat. Utilise votre abonnement Claude.",
    vision_unc: "Seulement les douteuses", vision_unc_d: "Plus rapide : les photos d'appareil nettes sautent Claude.", vision_off: "Local uniquement", vision_off_d: "Sans Claude : noms, métadonnées et pixels.",
    group: "Regrouper la revue par", year: "Année", month: "Mois", day: "Jour", videos: "Inclure les vidéos", advanced: "Réglages avancés",
    model: "Modèle Claude (vide = celui de l'abonnement)", batch: "Photos par requête", conc: "Requêtes en parallèle", blur: "Sensibilité au flou",
    policy: "Que faire de chaque type", back: "Retour", next: "Suivant", launch: "Lancer le tri",
    keep: "Garder", delete: "Supprimer", review: "À vérifier", keep_s: "À garder", delete_s: "À supprimer", review_s: "À vérifier",
    st_backup: "Sauvegarde", st_explore: "Exploration", st_analyse: "Analyse", st_duplicates: "Doublons", st_prefilter: "Pré-tri local", st_vision: "Claude", st_organise: "Classement", st_review: "Revue", st_apply: "Application",
    status_running: "En cours", status_review: "Prêt pour la revue", status_done: "Terminé", status_error: "Erreur", status_cancelled: "Arrêté", status_interrupted: "Interrompu",
    status_applying: "Application", status_undone: "Annulé", status_closed: "Fermé",
    stop: "Arrêter", resume: "Reprendre", remove: "Retirer", eta: "encore {t} environ", structure: "Contenu de la photothèque",
    files: "fichiers", images: "photos", videos_n: "vidéos", other: "autres fichiers", folders: "Dossiers principaux", log: "Activité",
    total: "Éléments", to_free: "Espace libéré", all_periods: "Toutes les dates", unknown: "Date inconnue",
    keep_all: "Tout garder", delete_all: "Tout supprimer", nothing_here: "Rien ici.", apply: "Appliquer…",
    shortcuts: "Raccourcis : ←/→ naviguer, K garder, D supprimer, Espace ouvrir", ai_says: "Claude", local_says: "Analyse locale",
    taken: "Prise le", date_from: "Date issue de", size: "Taille", camera: "Appareil", file: "Fichier", sharp: "Netteté", reset: "Revenir à la suggestion",
    apply_t: "Appliquer vos choix", apply_trash: "Déplacer dans une corbeille", apply_trash_d: "Les fichiers écartés vont dans _PhotoSift_Trash, dans la photothèque. Annulable en un clic.",
    apply_delete: "Supprimer définitivement", apply_delete_d: "Libère l'espace tout de suite. Seule la sauvegarde permet de les retrouver.",
    reorg: "Ranger aussi les photos gardées dans des dossiers Année/Année-Mois", review_left: "{n} éléments sont encore « à vérifier ». Les traiter comme :",
    confirm_apply: "Appliquer", cancel: "Annuler", confirm_delete: "J'ai compris que ces fichiers seront supprimés définitivement.",
    done_t: "C'est rangé", done_d: "{n} fichiers mis de côté, {s} libérés.", undo: "Annuler le tri", undo_done: "{n} fichiers remis à leur place.",
    backup_at: "Sauvegarde", trash_at: "Corbeille", new_cleanup: "Nouveau tri", open_review: "Revue", date_src: { exif: "métadonnées de la photo", video: "métadonnées de la vidéo", name: "nom du fichier", mtime: "date du fichier" },
    need_pass: "Ce partage réseau a besoin de son mot de passe.", unlock: "Déverrouiller", removed: "Tri retiré (photothèque et sauvegardes intactes).",
    confirm_remove: "Retirer ce tri de la liste ? Vos photos et sauvegardes ne sont pas touchées.", err: "Un problème est survenu",
    cat: { photo: "Photo", screenshot: "Capture d'écran", screen_photo: "Photo d'écran", blurry: "Floue", accidental: "Ratée", duplicate: "Doublon", document: "Document", ephemeral: "Note éphémère", meme: "Mème / reçue", video: "Vidéo", live_motion: "Vidéo de Live Photo", junk: "Fichier inutile", pending: "En attente" },
    ffmpeg_missing: "ffmpeg n'est pas installé : les vidéos sont gardées sans aperçu.",
    patterns: { "year folders": "dossiers par année", "dated folders": "dossiers datés", "camera roll": "pellicule d'appareil", "WhatsApp media": "médias WhatsApp", "screenshots mixed in": "captures mélangées", "flat folder": "dossier à plat" },
    changes_t: ".zip ciblé", changes_d: "Seulement les fichiers qui vont bouger, juste avant l'application. Idéal pour une grosse photothèque sur NAS.",
    reuse: "Se souvenir des tris précédents de cette photothèque", reuse_d: "Les photos déjà analysées ne sont ni relues ni renvoyées à Claude ; celles que vous avez gardées le restent.",
    prefilter_t: "Pré-tri local", pf_off: "Désactivé", pf_off_d: "Claude regarde chaque photo.",
    pf_emb: "Modèle d'images local", pf_emb_d: "SigLIP tranche les photos ordinaires et les captures évidentes ; il apprend des verdicts de Claude.",
    pf_vlm: "+ modèle de vision local", pf_vlm_d: "Les photos douteuses passent d'abord par votre modèle Ollama ; accepté seulement si les deux modèles locaux concordent.",
    pf_model: "Modèle de vision local (Ollama)", local_sort: "Pré-tri local",
    pf_get: "Télécharger le modèle local", pf_get_d: "SigLIP, environ {size}, une seule fois. Il tourne sur {dev} et tranche les photos ordinaires sans demander à Claude.", pf_getting: "Téléchargement du modèle local… {p}", pf_failed: "Échec du téléchargement : {e}",
    open_file: "Ouvrir le fichier", version: "Version",
    load_more: "Afficher plus ({n} restants)", raw_pair: "RAW et JPEG de la même prise : gardés ou écartés ensemble", live_pair: "Live Photo : sa courte vidéo suit le sort de la photo", pairs: "{n} avec JPEG",
    kept_copy: "Copie conservée", kept_copy_d: "La meilleure photo de ce groupe est gardée.",
  },
};
let lang = (() => { try { return localStorage.getItem("ps-lang"); } catch { return null; } })() || (navigator.language || "en").slice(0, 2);
if (!T[lang]) lang = "en";
const t = (key, vars = {}) => {
  let s = T[lang][key] ?? T.en[key] ?? key;
  if (typeof s === "string") for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, v);
  return s;
};
const catLabel = (c) => (T[lang].cat[c] || c);

// ---------------------------------------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------------------------------------
const $ = (sel, root = document) => root.querySelector(sel);
function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === false || v == null) continue;
    if (k === "class") el.className = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2).toLowerCase(), v);
    else if (k === "html") el.innerHTML = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children.flat(Infinity)) if (c != null && c !== false) el.append(c.nodeType ? c : document.createTextNode(String(c)));
  return el;
}
async function api(path, opts = {}) {
  const init = { method: opts.method || "GET", headers: { "X-PhotoSift": "1" } };
  if (opts.body !== undefined) { init.headers["Content-Type"] = "application/json"; init.body = JSON.stringify(opts.body); }
  const res = await fetch(path, init);
  const data = await res.json().catch(() => ({}));
  if (!res.ok) { const e = new Error(data.detail || res.statusText); e.status = res.status; throw e; }
  return data;
}
const fmtBytes = (b) => {
  const u = lang === "fr" ? ["o", "Ko", "Mo", "Go", "To"] : ["B", "KB", "MB", "GB", "TB"];
  if (!b) return `0 ${u[0]}`;
  const i = Math.min(4, Math.floor(Math.log(b) / Math.log(1000)));
  return `${new Intl.NumberFormat(lang, { maximumFractionDigits: i > 1 ? 1 : 0 }).format(b / 1000 ** i)} ${u[i]}`;
};
const fmtNum = (n) => new Intl.NumberFormat(lang).format(n || 0);
const fmtDur = (s) => s < 60 ? `${Math.max(1, Math.round(s))} s` : s < 3600 ? `${Math.round(s / 60)} min` : `${(s / 3600).toFixed(1)} h`;
const fmtDate = (iso) => iso ? new Intl.DateTimeFormat(lang, { dateStyle: "medium", timeStyle: "short" }).format(new Date(iso)) : "—";
function periodLabel(p) {
  if (!p || p === "unknown") return t("unknown");
  const [y, m, d] = p.split("-");
  if (d) return new Intl.DateTimeFormat(lang, { day: "numeric", month: "long", year: "numeric" }).format(new Date(+y, +m - 1, +d));
  if (m) { const s = new Intl.DateTimeFormat(lang, { month: "long" }).format(new Date(+y, +m - 1, 1)); return s[0].toUpperCase() + s.slice(1); }
  return y;
}
let toastTimer;
function toast(msg, err = false) {
  const el = $("#toast"); el.textContent = msg; el.className = "toast glass" + (err ? " err" : ""); el.hidden = false;
  clearTimeout(toastTimer); toastTimer = setTimeout(() => (el.hidden = true), 4200);
}
const store = {
  get(k, d) { try { const v = localStorage.getItem(k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem(k, JSON.stringify(v)); } catch {} },
};
const ICONS = {
  sun: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>',
  moon: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
  auto: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor"/></svg>',
};

// ---------------------------------------------------------------------------------------------------------
// chrome: theme, language, Claude status
// ---------------------------------------------------------------------------------------------------------
let system = null;
function renderChrome() {
  document.documentElement.lang = lang;
  const seg = $("#theme-seg"); seg.innerHTML = "";
  const current = document.documentElement.dataset.theme || "system";
  for (const [key, icon] of [["light", "sun"], ["dark", "moon"], ["system", "auto"]]) {
    seg.append(h("button", { role: "radio", "aria-checked": String(current === key), title: t("theme_" + key), "aria-label": t("theme_" + key),
      html: ICONS[icon], onclick: () => { document.documentElement.dataset.theme = key; try { localStorage.setItem("ps-theme", key); } catch {} renderChrome(); } }));
  }
  $("#lang-btn").textContent = lang === "fr" ? "EN" : "FR";
  const chip = $("#claude-chip");
  if (system) {
    chip.hidden = false;
    const ok = system.claude.ok;
    chip.className = "chip " + (ok ? "ok" : "warn");
    chip.innerHTML = ""; chip.append(h("span", { class: "dot" }), h("span", { class: "lbl" }, ok ? t("claude_ok") : t("claude_off")));
    chip.title = ok ? (system.claude.account || "") : t("claude_help");
  }
}
$("#lang-btn").addEventListener("click", () => { lang = lang === "fr" ? "en" : "fr"; try { localStorage.setItem("ps-lang", lang); } catch {} renderChrome(); route(); });

// ---------------------------------------------------------------------------------------------------------
// router
// ---------------------------------------------------------------------------------------------------------
let cleanup = () => {};
function route() {
  cleanup(); cleanup = () => {};
  const app = $("#app"); app.innerHTML = "";
  const [, view, id] = location.hash.split("/");
  if (view === "new") viewNew(app);
  else if (view === "job" && id) viewJob(app, id);
  else viewHome(app);
  app.focus({ preventScroll: true });
}
window.addEventListener("hashchange", route);

// ---------------------------------------------------------------------------------------------------------
// home
// ---------------------------------------------------------------------------------------------------------
async function viewHome(app) {
  const art = h("div", { class: "hero-art", "aria-hidden": "true" },
    h("div", { class: "ph", style: "left:12%;top:40px;transform:rotate(-8deg);background:linear-gradient(160deg,#ffc58a,#ff5f6d)" }, h("i", { class: "chip delete" }, catLabel("screenshot"))),
    h("div", { class: "ph", style: "left:34%;top:10px;z-index:2;background:linear-gradient(160deg,#ff9a5a,#9a52ff)" }, h("i", { class: "chip keep" }, catLabel("photo"))),
    h("div", { class: "ph", style: "left:56%;top:46px;transform:rotate(8deg);background:linear-gradient(160deg,#ffb3c7,#b46cff);filter:blur(.6px)" }, h("i", { class: "chip review" }, catLabel("blurry"))));
  app.append(
    h("section", { class: "hero fade-in" },
      h("div", { class: "stack" },
        h("h1", {}, h("span", { class: "gradient-text" }, "PhotoSift"), h("br"), t("tagline")),
        h("p", { class: "lead" }, t("lead")),
        h("div", { class: "row", style: "margin-top:8px" }, h("a", { class: "btn primary big", href: "#/new" }, t("start"), " →")),
        system && !system.claude.ok ? h("div", { class: "banner warn" }, "⚠︎", h("div", {}, t("claude_help"))) : null),
      art),
    h("section", { class: "grid-3 fade-in", style: "margin-bottom:26px" },
      [1, 2, 3, 4].map((i) => h("div", { class: "card glass" }, h("div", { class: "faint" }, `0${i}`), h("h3", {}, t("how" + i)), h("div", { class: "muted", style: "font-size:13.5px" }, t(`how${i}d`))))),
  );
  const list = h("div", { class: "card glass stack fade-in" }, h("h2", {}, t("recent")), h("div", { class: "faint" }, h("span", { class: "spinner" })));
  app.append(list);
  try {
    const jobs = await api("/api/jobs");
    list.lastChild.remove();
    if (!jobs.length) list.append(h("div", { class: "muted" }, t("none_yet")));
    for (const j of jobs) {
      list.append(h("a", { class: "job-row", href: `#/job/${j.id}` },
        h("div", { style: "min-width:0" }, h("div", { class: "label" }, folderName(j.label)),
          h("div", { class: "faint row-meta" }, h("span", { class: "when" }, fmtDate(j.created)), h("span", { class: "path", title: j.label }, h("bdi", {}, j.label)))),
        statusChip(j.status), h("span", { class: "muted" }, "›")));
    }
  } catch (e) { list.append(h("div", { class: "banner err" }, e.message)); }
}

function folderName(label) {
  const parts = String(label).replace(/[\\/]+$/, "").split(/[\\/]/);
  return parts[parts.length - 1] || label;
}

function statusChip(status) {
  const cls = { review: "review", done: "keep", error: "delete", running: "", applying: "", cancelled: "warn", interrupted: "warn" }[status] ?? "";
  return h("span", { class: "chip " + cls }, h("span", { class: "dot" }), t("status_" + status));
}

// ---------------------------------------------------------------------------------------------------------
// new cleanup wizard
// ---------------------------------------------------------------------------------------------------------
function viewNew(app) {
  const saved = store.get("ps-last-settings", {});
  const s = {
    source: { kind: "local", path: "", host: "", share: "", ...(saved.source || {}) },
    backup: saved.backup || "zip", backup_dir: saved.backup_dir || system?.backup_dir || "",
    group_by: saved.group_by || "month", include_videos: saved.include_videos ?? true,
    vision: saved.vision || (system?.claude.ok ? "all" : "off"), model: saved.model || "", batch_size: saved.batch_size || 8,
    concurrency: saved.concurrency || 3, blur_sensitivity: saved.blur_sensitivity || 1, reuse: saved.reuse ?? true,
    prefilter: saved.prefilter || (system?.prefilter?.available ? "embeddings" : "off"),
    local_vlm: saved.local_vlm || (system?.prefilter?.ollama || []).find((m) => /qwen|gemma|llava|vl/i.test(m)) || "", policy: { ...(system?.policy || {}), ...(saved.policy || {}) },
  };
  let step = 0;
  const wrap = h("div", { class: "stack fade-in" });
  app.append(wrap);

  function render() {
    wrap.innerHTML = "";
    const names = [t("step_source"), t("step_backup"), t("step_analysis")];
    wrap.append(h("div", { class: "steps" }, names.map((n, i) => h("div", { class: "s" + (i === step ? " on" : i < step ? " done" : "") }, h("span", { class: "n" }, i < step ? "✓" : i + 1), n))));
    const body = h("div", { class: "card glass stack" });
    wrap.append(body);
    [stepSource, stepBackup, stepAnalysis][step](body);
    const canNext = step !== 0 || (s.source.kind === "local" && !!s.source.path);
    wrap.append(h("div", { class: "spread" },
      step ? h("button", { class: "btn ghost", onclick: () => { step--; render(); } }, "← ", t("back")) : h("a", { class: "btn ghost", href: "#/" }, "← ", t("back")),
      step < 2 ? h("button", { class: "btn primary", disabled: !canNext, onclick: () => { step++; render(); } }, t("next"), " →")
        : h("button", { class: "btn primary big", onclick: launch }, t("launch"), " ✦")));
  }

  function stepSource(body) {
    body.append(h("div", {}, h("h2", {}, t("where")), h("div", { class: "muted" }, t("where_d"))));
    body.append(h("div", { class: "seg", role: "radiogroup" },
      [["local", t("this_computer")], ["smb", t("network")]].map(([k, label]) => h("button", { role: "radio", "aria-checked": String(s.source.kind === k), onclick: () => { s.source.kind = k; render(); } }, label))));
    if (s.source.kind === "local") {
      body.append(folderPicker(s.source.path || system?.home, (p) => { s.source.path = p; render(); }, true));
      if (s.source.path) body.append(h("div", { class: "row" }, h("span", { class: "faint" }, t("selected")), h("div", { class: "selected-path", style: "flex:1" }, s.source.path)));
    } else {
      const bind = (key) => h("input", { type: "text", value: s.source[key], autocomplete: "off", spellcheck: "false", oninput: (e) => { s.source[key] = e.target.value.trim(); } });
      const note = h("div", { class: "faint" }, t("connect_d"));
      const connect = h("button", { class: "btn primary", onclick: async () => {
        connect.disabled = true; note.textContent = t("connecting");
        try {
          const m = await api("/api/mount", { method: "POST", body: { host: s.source.host, share: s.source.share } });
          for (let i = 0; i < 90 && !m.mounted; i++) {  // the system mounts it in the background (it may ask a password)
            await new Promise((r) => setTimeout(r, 1000));
            try { await api(`/api/browse?path=${encodeURIComponent(m.path)}`); m.mounted = true; } catch {}
          }
          if (!m.mounted) throw new Error(m.path);
          s.source.kind = "local"; s.source.path = m.path; render();
        } catch (e) { toast(e.message, true); connect.disabled = false; note.textContent = t("connect_d"); }
      } }, t("connect"));
      body.append(h("div", { class: "grid-2" }, h("label", { class: "field" }, t("smb_host"), bind("host")), h("label", { class: "field" }, t("smb_share"), bind("share"))),
        h("div", { class: "row" }, connect, note));
    }
    body.append(h("div", { class: "faint" }, t("nfs_hint")));
  }
  function stepBackup(body) {
    body.append(h("div", {}, h("h2", {}, t("backup_t")), h("div", { class: "muted" }, t("backup_d"))));
    body.append(h("div", { class: "choice-grid" },
      [["zip", ".zip", t("zip_d")], ["7z", ".7z", t("sevenz_d")], ["changes", t("changes_t"), t("changes_d")], ["none", t("none_t"), t("none_d")]].map(([k, title, d]) => h("button", { class: "choice" + (s.backup === k ? " on" : ""), onclick: () => { s.backup = k; render(); } }, h("b", {}, title), h("small", {}, d)))));
    if (s.backup === "none") body.append(h("div", { class: "banner warn" }, "⚠︎ ", t("no_backup_warn")));
    else {
      let open = false;
      const holder = h("div");
      const renderDest = () => {
        holder.innerHTML = "";
        holder.append(h("label", { class: "field" }, t("backup_dest"),
          h("div", { class: "row" }, h("input", { type: "text", value: s.backup_dir, style: "flex:1;font-family:var(--mono);font-size:13px", oninput: (e) => (s.backup_dir = e.target.value) }),
            h("button", { class: "btn", onclick: () => { open = !open; renderDest(); } }, t("change")))));
        if (open) holder.append(h("div", { style: "margin-top:10px" }, folderPicker(s.backup_dir || system?.home, (p) => { s.backup_dir = p; open = false; renderDest(); }, false)));
      };
      renderDest();
      body.append(holder);
    }
  }

  function stepAnalysis(body) {
    body.append(h("div", {}, h("h2", {}, t("analysis_t")), system && !system.claude.ok ? h("div", { class: "banner warn", style: "margin-top:8px" }, "⚠︎ ", t("claude_help")) : null));
    body.append(h("div", { class: "choice-grid" },
      [["all", t("vision_all"), t("vision_all_d")], ["uncertain", t("vision_unc"), t("vision_unc_d")], ["off", t("vision_off"), t("vision_off_d")]].map(([k, title, d]) =>
        h("button", { class: "choice" + (s.vision === k ? " on" : ""), disabled: k !== "off" && system && !system.claude.ok, onclick: () => { s.vision = k; render(); } }, h("b", {}, title), h("small", {}, d)))));
    const pf = system?.prefilter;
    if (pf?.built && !pf.available && s.vision !== "off") body.append(modelCard(pf, render));
    if (pf?.available && s.vision !== "off") {
      const models = pf.ollama || [];
      body.append(h("div", { class: "stack", style: "gap:8px" },
        h("h3", { style: "margin:4px 0 0" }, t("prefilter_t"), " ", h("span", { class: "chip" }, (pf.device || "").toUpperCase())),
        h("div", { class: "choice-grid" }, [["off", t("pf_off"), t("pf_off_d")], ["embeddings", t("pf_emb"), t("pf_emb_d")], ["embeddings+vlm", t("pf_vlm"), t("pf_vlm_d")]].map(([k, title, d]) =>
          h("button", { class: "choice" + (s.prefilter === k ? " on" : ""), disabled: k === "embeddings+vlm" && !models.length, onclick: () => { s.prefilter = k; render(); } }, h("b", {}, title), h("small", {}, d)))),
        s.prefilter === "embeddings+vlm" ? h("label", { class: "field", style: "max-width:360px" }, t("pf_model"),
          h("select", { onchange: (e) => (s.local_vlm = e.target.value) }, models.map((m) => h("option", { value: m, selected: m === s.local_vlm }, m)))) : null));
    }
    body.append(h("div", { class: "row", style: "gap:18px" },
      h("div", { class: "row" }, h("span", { class: "muted" }, t("group")),
        h("div", { class: "seg" }, ["year", "month", "day"].map((k) => h("button", { class: s.group_by === k ? "on" : "", onclick: () => { s.group_by = k; render(); } }, t(k))))),
      h("label", { class: "check" }, h("input", { type: "checkbox", checked: s.include_videos, onchange: (e) => (s.include_videos = e.target.checked) }), t("videos"))));
    const adv = h("details", { class: "adv" }, h("summary", {}, t("advanced")));
    const num = (key, label, min, max, step = 1) => h("label", { class: "field" }, label, h("input", { type: "number", min, max, step, value: s[key], oninput: (e) => (s[key] = +e.target.value) }));
    adv.append(h("div", { class: "grid-2", style: "margin-top:12px" },
      h("label", { class: "field" }, t("model"), h("input", { type: "text", value: s.model, placeholder: "claude-opus-5-5", oninput: (e) => (s.model = e.target.value.trim()) })),
      num("batch_size", t("batch"), 1, 20), num("concurrency", t("conc"), 1, 8),
      h("label", { class: "field" }, `${t("blur")} (${s.blur_sensitivity}×)`, h("input", { type: "range", min: 0.5, max: 2, step: 0.1, value: s.blur_sensitivity, oninput: (e) => { s.blur_sensitivity = +e.target.value; e.target.previousSibling.textContent = `${t("blur")} (${s.blur_sensitivity}×)`; } }))));
    adv.append(h("label", { class: "check", style: "margin-top:14px" }, h("input", { type: "checkbox", checked: s.reuse, onchange: (e) => (s.reuse = e.target.checked) }),
      h("span", {}, t("reuse"), h("br"), h("span", { class: "faint" }, t("reuse_d")))));
    const pol = h("div", { class: "stack", style: "gap:0;margin-top:14px" }, h("h3", {}, t("policy")));
    for (const c of Object.keys(s.policy)) {
      pol.append(h("div", { class: "policy-row" }, h("span", {}, catLabel(c)),
        h("div", { class: "seg" }, ["keep", "review", "delete"].map((d) => h("button", { class: s.policy[c] === d ? "on" : "", onclick: (e) => { s.policy[c] = d; [...e.target.parentNode.children].forEach((b) => b.classList.toggle("on", b === e.target)); } }, t(d))))));
    }
    adv.append(pol);
    body.append(adv);
  }

  async function launch(e) {
    e.target.disabled = true;
    store.set("ps-last-settings", s);
    try {
      const { source, ...rest } = s;
      const { id } = await api("/api/jobs", { method: "POST", body: { settings: { ...rest, path: source.path }, lang } });
      location.hash = `#/job/${id}`;
    } catch (err) { toast(err.message, true); e.target.disabled = false; }
  }
  render();
}

function modelCard(pf, done) {
  const card = h("div", { class: "banner model-card" });
  const show = (st) => {
    card.innerHTML = "";
    const d = st.download || {};
    if (d.running) {
      const pct = d.total ? Math.round((100 * d.done) / d.total) : 0;
      card.append(h("div", { class: "stack", style: "gap:8px;flex:1" }, h("b", {}, t("pf_getting", { p: `${pct} %` })),
        h("div", { class: "big-progress" }, h("i", { style: `width:${pct}%` }))));
      setTimeout(() => api("/api/models/siglip").then((n) => { if (n.available) { system.prefilter = n; done(); } else show(n); }), 700);
      return;
    }
    card.append(h("div", { style: "flex:1" }, h("b", {}, t("pf_get")), h("div", { class: "faint" }, t("pf_get_d", { size: fmtBytes(st.size), dev: st.device })),
      d.error ? h("div", { class: "faint", style: "color:var(--del)" }, t("pf_failed", { e: d.error })) : null),
      h("button", { class: "btn primary", onclick: async () => show(await api("/api/models/siglip", { method: "POST" })) }, "↓ ", t("pf_get")));
  };
  show(pf);
  return card;
}

function folderPicker(start, onChoose, showCount) {
  const root = h("div", { class: "picker" });
  let current = start;
  const pathInput = h("input", { type: "text", value: current, onkeydown: (e) => { if (e.key === "Enter") load(e.target.value); } });
  const dirs = h("div", { class: "dirs" });
  const places = h("div", { class: "places" });
  const foot = h("div", { class: "picker-foot" });
  root.append(h("div", { class: "picker-head" }, h("button", { class: "icon-btn", title: t("up"), "aria-label": t("up"), onclick: () => up() }, "↑"), pathInput),
    h("div", { class: "picker-body" }, places, dirs), foot);
  let parent = null;
  const up = () => parent && load(parent);
  async function load(path) {
    dirs.innerHTML = ""; dirs.append(h("div", { class: "faint", style: "padding:10px" }, h("span", { class: "spinner" })));
    try {
      const d = await api(`/api/browse?path=${encodeURIComponent(path)}`);
      current = d.path; parent = d.parent; pathInput.value = d.path;
      dirs.innerHTML = "";
      for (const sub of d.dirs) dirs.append(h("button", { ondblclick: () => onChoose(sub.path), onclick: () => load(sub.path) }, h("span", { class: "ic" }, "📁"), sub.name));
      if (!d.dirs.length) dirs.append(h("div", { class: "faint", style: "padding:10px" }, "—"));
      foot.innerHTML = "";
      foot.append(h("span", { class: "faint" }, showCount ? t("media_here", { n: fmtNum(d.media_here) }) : ""), h("button", { class: "btn primary small", onclick: () => onChoose(current) }, t("choose_this")));
    } catch (e) { dirs.innerHTML = ""; dirs.append(h("div", { class: "banner err" }, e.message)); }
  }
  api("/api/places").then((list) => {
    const local = list.filter((p) => p.kind === "home" || p.kind === "folder");
    const net = list.filter((p) => p.kind === "network" || p.kind === "drive");
    places.append(h("div", { class: "sec" }, t("places")));
    for (const p of local) places.append(h("button", { onclick: () => load(p.path) }, h("span", { class: "ic" }, p.kind === "home" ? "🏠" : "📂"), p.label));
    if (net.length) {
      places.append(h("div", { class: "sec" }, t("network_places")));
      for (const p of net) places.append(h("button", { onclick: () => load(p.path), title: p.device || p.path }, h("span", { class: "ic" }, p.kind === "network" ? "🌐" : "💽"), p.label));
    }
  });
  load(current || "");
  return root;
}

// ---------------------------------------------------------------------------------------------------------
// job: progress → review → done
// ---------------------------------------------------------------------------------------------------------
const STEPS = ["backup", "explore", "analyse", "duplicates", "prefilter", "vision", "organise", "apply"];

function viewJob(app, id) {
  let timer = null;
  let mode = null;
  let alive = true;
  cleanup = () => { alive = false; clearTimeout(timer); document.onkeydown = null; };
  const head = h("div", { class: "spread fade-in", style: "margin-bottom:16px" });
  const body = h("div");
  app.append(head, body);

  async function poll() {
    if (!alive) return;
    let job;
    try { job = await api(`/api/jobs/${id}`); } catch (e) { body.innerHTML = ""; body.append(h("div", { class: "banner err" }, e.message)); return; }
    if (!alive) return;
    renderHead(job);
    const next = job.status === "review" ? "review" : (job.status === "done" || job.status === "undone") ? "done" : "progress";
    if (next !== mode || next === "progress") { mode = next; body.innerHTML = ""; ({ review: renderReview, done: renderDone, progress: renderProgress })[next](job); }
    if (["running", "applying"].includes(job.status)) timer = setTimeout(poll, 900);
  }

  function renderHead(job) {
    head.innerHTML = "";
    const actions = h("div", { class: "row" });
    if (["running", "applying"].includes(job.status)) actions.append(h("button", { class: "btn", onclick: async () => { await api(`/api/jobs/${id}/cancel`, { method: "POST" }); toast("…"); } }, "■ ", t("stop")));
    if (["cancelled", "interrupted", "error"].includes(job.status)) actions.append(h("button", { class: "btn primary", onclick: async () => {
      try { await api(`/api/jobs/${id}/resume`, { method: "POST", body: {} }); mode = null; poll(); } catch (e) { toast(e.message, true); } } }, "↻ ", t("resume")));
    if (!["running", "applying"].includes(job.status)) actions.append(h("button", { class: "btn ghost", onclick: async () => {
      if (!confirm(t("confirm_remove"))) return; await api(`/api/jobs/${id}`, { method: "DELETE" }); toast(t("removed")); location.hash = "#/"; } }, t("remove")));
    head.append(h("div", { style: "min-width:0;flex:1" },
      h("div", { class: "row" }, h("a", { href: "#/", class: "btn ghost small", "aria-label": t("back") }, "←"), h("h2", {}, folderName(job.label)), statusChip(job.status)),
      h("div", { class: "faint", style: "overflow-wrap:anywhere;margin-left:44px" }, job.label, " · ", fmtDate(job.created))), actions);
  }

  function renderProgress(job) {
    const p = job.progress || {};
    const finished = new Set(job.finished_steps || []);
    const stepIdx = STEPS.indexOf(p.step);
    const pct = p.total ? Math.min(100, (100 * p.done) / p.total) : 0;
    const card = h("div", { class: "card glass stack" },
      h("div", { class: "timeline" }, STEPS.map((st, i) => h("div", { class: "tl" + (finished.has(st) ? " done" : i === stepIdx ? " on" : "") },
        h("div", { class: "bar" }, h("i", { style: i === stepIdx && !finished.has(st) ? `width:${Math.max(pct, 6)}%` : "" })), t("st_" + st)))),
      h("div", { class: "spread" }, h("div", { style: "font-weight:600" }, p.message || "…"),
        h("div", { class: "faint" }, p.total ? `${fmtNum(p.done)} / ${fmtNum(p.total)}` : "", p.eta_s ? ` · ${t("eta", { t: fmtDur(p.eta_s) })}` : "")),
      h("div", { class: "big-progress" + (p.total ? "" : job.status === "running" || job.status === "applying" ? " indeterminate" : "") }, h("i", { style: `width:${pct}%` })));
    if (job.error) card.append(h("div", { class: "banner err" }, "✕ ", job.error));
    if (job.vision_error) card.append(h("div", { class: "banner warn" }, "⚠︎ ", job.vision_error));
    body.append(card);
    const row = h("div", { class: "grid-2", style: "margin-top:16px" });
    if (job.structure) row.append(structureCard(job));
    row.append(h("div", { class: "card glass stack" }, h("h3", {}, t("log")), h("div", { class: "log" }, [...(job.logs || [])].reverse().map((l) => h("div", {}, h("span", { class: "faint" }, l.t.slice(11)), h("span", {}, l.msg))))));
    body.append(row);
  }

  function structureCard(job) {
    const st = job.structure, inv = job.inventory || {};
    const max = Math.max(1, ...st.folders.map((f) => f.media));
    return h("div", { class: "card glass stack" }, h("h3", {}, t("structure")),
      h("div", { class: "grid-3", style: "grid-template-columns:repeat(auto-fit,minmax(100px,1fr));gap:10px" },
        h("div", { class: "stat" }, h("div", { class: "v" }, fmtNum(st.kinds.image || 0)), h("div", { class: "k" }, t("images"))),
        h("div", { class: "stat" }, h("div", { class: "v" }, fmtNum(st.kinds.video || 0)), h("div", { class: "k" }, t("videos_n"))),
        st.kinds.raw ? h("div", { class: "stat" }, h("div", { class: "v" }, fmtNum(st.kinds.raw)), h("div", { class: "k" }, "RAW", st.raw_pairs ? ` · ${t("pairs", { n: fmtNum(st.raw_pairs) })}` : "")) : null,
        h("div", { class: "stat" }, h("div", { class: "v" }, fmtBytes(inv.bytes)), h("div", { class: "k" }, `${fmtNum(inv.files)} ${t("files")}`))),
      st.patterns?.length ? h("div", { class: "row" }, st.patterns.map((p) => h("span", { class: "chip" }, (T[lang].patterns || {})[p] || p))) : null,
      h("div", {}, h("div", { class: "faint", style: "margin-bottom:4px" }, t("folders")),
        st.folders.slice(0, 8).map((f) => h("div", { class: "hbar" }, h("span", { class: "t", title: f.name }, f.name === "." ? "/" : f.name), h("span", { class: "track" }, h("i", { style: `width:${(100 * f.media) / max}%` })), h("span", { class: "n" }, fmtNum(f.media))))));
  }

  // --- review -------------------------------------------------------------------------------------------
  function renderReview(job) {
    const state = { period: store.get(`ps-period-${id}`, null), tab: "delete", items: [], periods: [], totals: job.totals, focus: 0 };
    const side = h("aside", { class: "periods glass" });
    const main = h("section", { class: "stack", style: "gap:0;min-width:0" });
    const stats = h("div", { class: "grid-3", style: "grid-template-columns:repeat(auto-fit,minmax(150px,1fr));margin-bottom:16px" });
    const bar = h("div", { class: "applybar glass" });
    body.append(stats, h("div", { class: "review-layout" }, side, main), bar);
    if (job.vision_error) body.prepend(h("div", { class: "banner warn", style: "margin-bottom:12px" }, "⚠︎ ", job.vision_error));
    if (system && !system.ffmpeg) body.prepend(h("div", { class: "banner warn", style: "margin-bottom:12px" }, "ℹ︎ ", t("ffmpeg_missing")));

    function renderStats() {
      const tt = state.totals;
      stats.innerHTML = "";
      stats.append(
        h("div", { class: "stat glass" }, h("div", { class: "v" }, fmtNum(tt.total)), h("div", { class: "k" }, t("total"))),
        h("div", { class: "stat glass keep" }, h("div", { class: "v" }, fmtNum(tt.keep)), h("div", { class: "k" }, t("keep_s"))),
        h("div", { class: "stat glass review" }, h("div", { class: "v" }, fmtNum(tt.review)), h("div", { class: "k" }, t("review_s"))),
        h("div", { class: "stat glass delete" }, h("div", { class: "v" }, fmtNum(tt.del)), h("div", { class: "k" }, t("delete_s"))),
        h("div", { class: "stat glass" }, h("div", { class: "v" }, fmtBytes(tt.delete_bytes)), h("div", { class: "k" }, t("to_free"))));
      bar.innerHTML = "";
      bar.append(h("div", { class: "sum" }, h("span", {}, "✓ ", h("b", {}, fmtNum(tt.keep))), h("span", { style: "color:var(--rev)" }, "? ", h("b", {}, fmtNum(tt.review))), h("span", { style: "color:var(--del)" }, "✕ ", h("b", {}, fmtNum(tt.del))),
        h("span", { class: "faint", style: "display:none" }, t("shortcuts"))), h("button", { class: "btn primary", onclick: () => applyDialog(state.totals) }, t("apply")));
    }
    function renderSide() {
      side.innerHTML = "";
      const years = new Map();
      for (const p of state.periods) { const y = p.period.slice(0, 4); if (!years.has(y)) years.set(y, []); years.get(y).push(p); }
      const allTotal = state.periods.reduce((a, p) => a + p.total, 0);
      side.append(periodBtn({ period: null, total: allTotal, keep: state.totals.keep, review: state.totals.review, del: state.totals.del }, t("all_periods")));
      const collapsed = store.get(`ps-collapsed-${id}`, {});
      for (const [y, ps] of years) {
        const single = ps.length === 1 && ps[0].period === y;
        if (single || y === "unkn") { side.append(periodBtn(ps[0], periodLabel(ps[0].period))); continue; }
        const sum = ps.reduce((a, p) => a + p.total, 0);
        const box = h("div", { class: "year" });
        const list = h("div", { hidden: !!collapsed[y] });
        box.append(h("button", { onclick: () => { collapsed[y] = !collapsed[y]; store.set(`ps-collapsed-${id}`, collapsed); list.hidden = collapsed[y]; } }, h("span", {}, y), h("span", { class: "faint" }, fmtNum(sum))), list);
        for (const p of ps) list.append(periodBtn(p, periodLabel(p.period)));
        side.append(box);
      }
    }
    function periodBtn(p, label) {
      const tot = Math.max(1, p.total);
      return h("button", { class: "period" + (state.period === p.period ? " on" : ""), onclick: () => { state.period = p.period; store.set(`ps-period-${id}`, p.period); renderSide(); loadItems(); } },
        h("span", {}, label), h("span", { class: "cnt" }, p.del ? `${fmtNum(p.del)} ✕ · ` : "", fmtNum(p.total)),
        h("span", { class: "mini" }, h("i", { style: `width:${(100 * p.keep) / tot}%` }), h("i", { style: `width:${(100 * p.review) / tot}%` }), h("i", { style: `width:${(100 * p.del) / tot}%` })));
    }
    const PAGE = 240;
    function counts() {
      if (!state.period) return { delete: state.totals.del, review: state.totals.review, keep: state.totals.keep };
      const p = state.periods.find((x) => x.period === state.period) || {};
      return { delete: p.del || 0, review: p.review || 0, keep: p.keep || 0 };
    }
    async function loadItems(more = false) {
      if (!more) {
        const c = counts();
        if (!c[state.tab]) state.tab = ["delete", "review", "keep"].find((d) => c[d]) || "delete";
        state.items = []; state.focus = 0;
      }
      const params = new URLSearchParams({ decision: state.tab, limit: PAGE, offset: visible().length });
      if (state.period) params.set("period", state.period);
      const batch = await api(`/api/jobs/${id}/items?${params}`);
      const known = new Set(state.items.map((i) => i.id));
      state.items = state.items.concat(batch.filter((i) => !known.has(i.id)));
      renderMain();
    }
    function visible() { return state.items.filter((i) => i.decision === state.tab); }
    async function refreshCounts() {
      const d = await api(`/api/jobs/${id}/periods`);
      state.periods = d.periods; state.totals = d.totals;
      renderStats(); renderSide();
    }
    function renderMain() {
      main.innerHTML = "";
      const c = counts();
      const title = state.period ? periodLabel(state.period) + (state.period.length === 7 ? ` ${state.period.slice(0, 4)}` : "") : t("all_periods");
      main.append(h("div", { class: "spread", style: "margin-bottom:6px" }, h("h2", {}, title),
        h("div", { class: "row" },
          state.tab !== "keep" && c[state.tab] ? h("button", { class: "btn small", onclick: () => bulk("keep") }, "✓ ", t("keep_all"), ` (${fmtNum(c[state.tab])})`) : null,
          state.tab !== "delete" && c[state.tab] ? h("button", { class: "btn small", onclick: () => bulk("delete") }, "✕ ", t("delete_all"), ` (${fmtNum(c[state.tab])})`) : null)));
      main.append(h("div", { class: "tabs", role: "tablist" }, [["delete", t("delete_s")], ["review", t("review_s")], ["keep", t("keep_s")]].map(([k, label]) =>
        h("button", { class: `tab ${k}` + (state.tab === k ? " on" : ""), role: "tab", "aria-selected": String(state.tab === k), onclick: () => { state.tab = k; loadItems(); } }, label, h("span", { class: "num" }, fmtNum(c[k]))))));
      const items = visible();
      if (!items.length) { main.append(h("div", { class: "empty" }, h("div", { class: "big" }, "✓"), t("nothing_here"))); return; }
      const grid = h("div", { class: "gallery" });
      items.forEach((it, idx) => grid.append(tile(it, idx)));
      main.append(grid);
      if (items.length < c[state.tab]) main.append(h("div", { class: "row", style: "justify-content:center;margin-top:16px" },
        h("button", { class: "btn", onclick: (e) => { e.target.disabled = true; loadItems(true); } }, t("load_more", { n: fmtNum(c[state.tab] - items.length) }))));
      main.append(h("div", { class: "faint", style: "margin-top:14px" }, t("shortcuts")));
    }
    function tile(it, idx) {
      const reason = it.ai_reason || it.heur_reason || "";
      const el = h("div", { class: "tile" + (idx === state.focus ? " focus" : ""), "data-id": it.id },
        h("button", { class: "img", onclick: () => { state.focus = idx; lightbox(idx); }, "aria-label": it.rel },
          it.thumb ? h("img", { src: `/api/jobs/${id}/thumb/${it.id}`, loading: "lazy", alt: it.ai_caption || "" }) : h("div", { style: "display:grid;place-items:center;height:100%;font-size:36px" }, it.kind === "video" ? "🎬" : "🖼")),
        h("span", { class: "chip badge" }, catLabel(it.category)),
        it.kind === "video" ? h("span", { class: "chip vid" }, "▶ ", it.duration ? `${Math.round(it.duration)}s` : "") : null,
        it.kind === "raw" || it.has_raw ? h("span", { class: "chip vid", title: it.companion_of || it.has_raw ? t("raw_pair") : "" }, it.kind === "raw" ? (it.companion_of ? "RAW ⇄" : "RAW") : "+RAW") : null,
        it.has_live && !it.has_raw ? h("span", { class: "chip vid", title: t("live_pair") }, "◉ Live") : null,
        h("div", { class: "meta" }, h("div", { class: "reason", title: reason }, reason || "—")),
        h("div", { class: "acts" },
          h("button", { class: "k" + (it.decision === "keep" ? " on" : ""), onclick: () => decide([it], "keep") }, "✓ ", t("keep")),
          h("button", { class: "d" + (it.decision === "delete" ? " on" : ""), onclick: () => decide([it], "delete") }, "✕ ", t("delete"))));
      return el;
    }
    async function decide(items, decision) {
      const ids = items.map((i) => i.id);
      for (const i of items) { i.user_decision = decision === "auto" ? null : decision; i.decision = decision === "auto" ? i.auto_decision : decision; }
      for (const tid of ids) { const el = main.querySelector(`.tile[data-id="${tid}"]`); if (el && items[0].decision !== state.tab) el.classList.add("leaving"); }
      try {
        await api(`/api/jobs/${id}/decisions`, { method: "POST", body: { ids, decision } });
        await refreshCounts();
      } catch (e) { toast(e.message, true); }
      setTimeout(() => { state.focus = Math.min(state.focus, Math.max(0, visible().length - 1)); renderMain(); }, 120);
    }
    async function bulk(decision) {
      // Whole tab of the current period (or of everything), done server side so unloaded pages are included.
      try {
        await api(`/api/jobs/${id}/decisions`, { method: "POST", body: { period: state.period ?? "*", from_decision: state.tab, decision } });
        await refreshCounts();
        await loadItems();
      } catch (e) { toast(e.message, true); }
    }

    function lightbox(idx) {
      const items = visible();
      let i = idx;
      const ov = h("div", { class: "overlay", onclick: (e) => { if (e.target === ov) close(); } });
      const close = () => { ov.remove(); document.onkeydown = gridKeys; renderMain(); };
      function draw() {
        const it = items[i]; if (!it) return close();
        ov.innerHTML = "";
        ov.append(h("div", { class: "lightbox glass", role: "dialog", "aria-modal": "true" },
          h("div", { class: "pic" }, it.thumb ? h("img", { src: `/api/jobs/${id}/thumb/${it.id}?size=l`, alt: it.ai_caption || it.rel }) : h("div", { style: "color:#fff;font-size:60px" }, "🎬"),
            i > 0 ? h("button", { class: "nav prev", onclick: () => { i--; draw(); }, "aria-label": "Previous" }, "‹") : null,
            i < items.length - 1 ? h("button", { class: "nav next", onclick: () => { i++; draw(); }, "aria-label": "Next" }, "›") : null),
          h("div", { class: "side" },
            h("div", { class: "spread" }, h("span", { class: `chip ${it.decision}` }, h("span", { class: "dot" }), t(it.decision + "_s")), h("button", { class: "icon-btn", onclick: close, "aria-label": "Close" }, "✕")),
            h("h2", {}, catLabel(it.category)), it.ai_caption ? h("div", { class: "muted" }, it.ai_caption) : null,
            it.ai_reason ? h("div", { class: "banner ok", style: "background:var(--accent-soft)" }, h("div", {}, h("b", {}, (it.verdict_source || "").startsWith("local") ? t("local_sort") : t("ai_says"), " · "), it.ai_reason)) : null,
            it.heur_reason && it.heur_reason !== it.ai_reason ? h("div", { class: "faint" }, t("local_says"), " · ", it.heur_reason) : null,
            it.dup_best_id ? h("div", { class: "compare" }, h("img", { src: `/api/jobs/${id}/thumb/${it.dup_best_id}`, alt: "" }), h("div", {}, h("b", {}, t("kept_copy")), h("div", { class: "faint" }, t("kept_copy_d")))) : null,
            h("dl", { class: "kv" }, h("dt", {}, t("file")), h("dd", { class: "mono" }, it.rel), h("dt", {}, t("taken")), h("dd", {}, fmtDate(it.taken_at)),
              h("dt", {}, t("date_from")), h("dd", {}, T[lang].date_src[it.date_source] || it.date_source), h("dt", {}, t("size")), h("dd", {}, `${it.width || "?"}×${it.height || "?"} · ${fmtBytes(it.size)}`),
              it.camera ? [h("dt", {}, t("camera")), h("dd", {}, it.camera)] : null, it.sharpness != null ? [h("dt", {}, t("sharp")), h("dd", {}, Math.round(it.sharpness))] : null),
            h("div", { class: "row", style: "margin-top:auto" },
              h("button", { class: "btn" + (it.decision === "keep" ? " primary" : ""), onclick: () => act("keep") }, "✓ ", t("keep"), " ", h("span", { class: "kbd" }, "K")),
              h("button", { class: "btn" + (it.decision === "delete" ? " danger" : ""), onclick: () => act("delete") }, "✕ ", t("delete"), " ", h("span", { class: "kbd" }, "D")),
              it.user_decision ? h("button", { class: "btn ghost small", onclick: () => act("auto") }, t("reset")) : null),
            h("button", { class: "link faint", onclick: () => api(`/api/jobs/${id}/open/${it.id}`, { method: "POST" }).catch((e) => toast(e.message, true)) }, "↗ ", t("open_file")))));
      }
      async function act(d) {
        const it = items[i];
        await decide([it], d);
        if (i < items.length - 1) i++;
        draw();
      }
      document.onkeydown = (e) => {
        if (e.key === "Escape") close();
        else if (e.key === "ArrowRight" && i < items.length - 1) { i++; draw(); }
        else if (e.key === "ArrowLeft" && i > 0) { i--; draw(); }
        else if (e.key.toLowerCase() === "k") act("keep");
        else if (e.key.toLowerCase() === "d") act("delete");
      };
      document.body.append(ov);
      draw();
    }

    function gridKeys(e) {
      if (e.target.matches("input, textarea, select") || $(".overlay")) return;
      const items = visible();
      if (!items.length) return;
      if (e.key === "ArrowRight") state.focus = Math.min(items.length - 1, state.focus + 1);
      else if (e.key === "ArrowLeft") state.focus = Math.max(0, state.focus - 1);
      else if (e.key.toLowerCase() === "k") return decide([items[state.focus]], "keep");
      else if (e.key.toLowerCase() === "d") return decide([items[state.focus]], "delete");
      else if (e.key === " " || e.key === "Enter") { e.preventDefault(); return lightbox(state.focus); }
      else return;
      e.preventDefault();
      main.querySelectorAll(".tile").forEach((el, n) => el.classList.toggle("focus", n === state.focus));
      main.querySelectorAll(".tile")[state.focus]?.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
    document.onkeydown = gridKeys;

    function applyDialog(tt) {
      const backupSkipped = job.backup?.skipped;
      const c = { mode: "trash", reorganise: false, review_as: "keep", confirm_no_backup: false };
      const ov = h("div", { class: "overlay", onclick: (e) => { if (e.target === ov) ov.remove(); } });
      const draw = () => {
        ov.innerHTML = "";
        const canGo = c.mode === "trash" || c.confirm_no_backup;
        ov.append(h("div", { class: "modal glass", role: "dialog", "aria-modal": "true" },
          h("h2", {}, t("apply_t")),
          h("div", { class: "choice-grid" }, [["trash", t("apply_trash"), t("apply_trash_d")], ["delete", t("apply_delete"), t("apply_delete_d")]].map(([k, title, d]) =>
            h("button", { class: "choice" + (c.mode === k ? " on" : ""), onclick: () => { c.mode = k; c.confirm_no_backup = false; draw(); } }, h("b", {}, title), h("small", {}, d)))),
          tt.review ? h("div", { class: "stack", style: "gap:8px" }, h("div", { class: "muted" }, t("review_left", { n: fmtNum(tt.review) })),
            h("div", { class: "seg" }, ["keep", "delete"].map((k) => h("button", { class: c.review_as === k ? "on" : "", onclick: () => { c.review_as = k; draw(); } }, t(k))))) : null,
          h("label", { class: "check" }, h("input", { type: "checkbox", checked: c.reorganise, onchange: (e) => (c.reorganise = e.target.checked) }), t("reorg")),
          c.mode === "delete" ? h("label", { class: "check banner err" }, h("input", { type: "checkbox", checked: c.confirm_no_backup, onchange: (e) => { c.confirm_no_backup = e.target.checked; draw(); } }),
            t("confirm_delete"), backupSkipped ? "" : ` (${t("backup_at")} ✓)`) : null,
          h("div", { class: "spread" }, h("button", { class: "btn ghost", onclick: () => ov.remove() }, t("cancel")),
            h("button", { class: "btn " + (c.mode === "delete" ? "danger" : "primary"), disabled: !canGo, onclick: async () => {
              try { await api(`/api/jobs/${id}/apply`, { method: "POST", body: c }); ov.remove(); mode = null; document.onkeydown = null; poll(); } catch (e) { toast(e.message, true); } } }, t("confirm_apply")))));
      };
      draw();
      document.body.append(ov);
    }

    refreshCounts().then(() => loadItems()).catch((e) => toast(e.message, true));
  }

  function renderDone(job) {
    const r = job.result || job.applied || {};
    const n = (r.trashed || 0) + (r.deleted || 0);
    const card = h("div", { class: "card glass stack fade-in", style: "text-align:center;align-items:center;padding:44px 22px" },
      h("div", { style: "font-size:54px" }, job.status === "undone" ? "↺" : "✨"),
      h("h1", {}, job.status === "undone" ? t("status_undone") : t("done_t")),
      job.status === "undone" ? h("p", { class: "lead" }, t("undo_done", { n: fmtNum(job.undo?.restored) })) : h("p", { class: "lead" }, t("done_d", { n: fmtNum(n), s: fmtBytes(r.freed_bytes) })),
      h("dl", { class: "kv", style: "text-align:left;max-width:640px;width:100%;margin-top:8px" },
        job.backup?.path ? [h("dt", {}, t("backup_at")), h("dd", { class: "mono" }, job.backup.path)] : null,
        r.trashed && job.status !== "undone" ? [h("dt", {}, t("trash_at")), h("dd", { class: "mono" }, `${job.label}/_PhotoSift_Trash`)] : null),
      h("div", { class: "row", style: "justify-content:center;margin-top:8px" },
        job.status === "done" && (r.trashed || r.reorganised) ? h("button", { class: "btn", onclick: async (e) => {
          e.target.disabled = true; try { const u = await api(`/api/jobs/${id}/undo`, { method: "POST" }); toast(t("undo_done", { n: u.restored })); mode = null; poll(); } catch (err) { toast(err.message, true); e.target.disabled = false; } } }, "↺ ", t("undo")) : null,
        h("a", { class: "btn primary", href: "#/new" }, t("new_cleanup"))));
    body.append(card);
  }

  poll();
}

// ---------------------------------------------------------------------------------------------------------
// boot
// ---------------------------------------------------------------------------------------------------------
renderChrome();
api("/api/system").then((s) => { system = s; renderChrome(); if (!location.hash || location.hash === "#/") route(); }).catch(() => {});
route();
