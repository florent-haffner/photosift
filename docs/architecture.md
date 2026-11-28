# Architecture de PhotoSift

PhotoSift est une application de bureau locale écrite en Rust (macOS, Windows, Linux). Un cœur Rust sauvegarde,
analyse, fait juger les photos par un modèle d'images local sur le GPU puis par Claude, et s'arrête pour la revue avant
tout changement. L'interface est une page web (HTML, CSS, JS sans build) affichée dans une fenêtre native Tauri.

La version 0.2 (Python, LangGraph, Agent SDK) reste disponible sous le tag `v0.2.0`.

## Vue d'ensemble

```mermaid
flowchart LR
  subgraph "Fenêtre (Tauri : WebKit / WebView2 / WebKitGTK)"
    UI[web/index.html, app.js, app.css]
  end
  subgraph "Cœur Rust (crates/photosift-core)"
    SRV[server.rs<br/>HTTP 127.0.0.1, clé de session]
    API[api.rs<br/>routes JSON, fichiers]
    JOBS[jobs.rs<br/>threads, étapes, reprise]
    PIPE[pipeline.rs<br/>contenu des étapes]
    CAT[(catalog.sqlite<br/>par tri)]
    LIB[(library.sqlite<br/>par photothèque)]
  end
  SRC[(Photothèque<br/>locale ou montée)]
  BK[(Archives<br/>.zip / .7z)]
  GPU[[SigLIP ONNX<br/>WebGPU : Metal / D3D12 / Vulkan]]
  OLL[[Ollama<br/>Qwen, VLM local]]
  CLA[[CLI claude<br/>abonnement claude.ai]]

  UI <-->|JSON + vignettes| SRV --> API --> JOBS --> PIPE
  PIPE <--> CAT
  PIPE <--> LIB
  PIPE <-->|sources.rs| SRC
  PIPE -->|backup.rs| BK
  PIPE -->|prefilter.rs, ort| GPU
  PIPE -->|prefilter.rs, HTTP| OLL
  PIPE -->|vision.rs, stream-json| CLA
```

| Crate / dossier | Rôle |
|---|---|
| `crates/photosift-core` | Tout le métier : sources, médias, RAW, heuristiques, catalogue, mémoire, sauvegarde, pré-tri, Claude, étapes, tris, API, serveur |
| `app/` | L'application de bureau : démarre le serveur du cœur sur un port libre et ouvre une fenêtre dessus (une trentaine de lignes) |
| `crates/photosift-cli` | `photosift` en ligne de commande : `serve` (interface dans un navigateur), `status`, `model`, `scan`, `calibrate` |
| `web/` | L'interface, embarquée dans le binaire à la compilation (`include_dir`) |
| `models/siglip_classes.json` | Les embeddings de texte des catégories (zero-shot), calculés une fois par `scripts/siglip_classes.py` |

## Le workflow

```mermaid
flowchart LR
  B[backup] --> E[explore] --> A[analyse] --> D[duplicates] --> P[prefilter] --> V[vision] --> O[organise] --> R{{review ⏸}}
  R -->|appliquer| AP[apply]
  AP -->|annuler| U[undo]
```

| Étape | Fonction | Ce qu'elle fait | Écrit dans |
|---|---|---|---|
| `backup` | `pipeline::inventory`, `run_backup`, `backup.rs` | Inventaire. Archive complète (`zip` stocké, `7z` LZMA2 rapide) relue et vérifiée avant de continuer, ou différée (`changes`) jusqu'à l'application | `files`, meta `inventory`, `backup` |
| `explore` | `pipeline::explore` | Organisation (dossiers par année, pellicule, WhatsApp…), médias, paires RAW + JPEG et Live Photos | `items`, meta `structure` |
| `analyse` | `pipeline::analyse_one`, `media.rs`, `raw.rs`, `heuristics.rs` | Date (EXIF, vidéo, nom, fichier), aperçus 360 et 1 280 px, netteté, captures, images uniformes, fichiers inutiles, dHash. Rayon : un thread par cœur. Les photos déjà connues sont reprises de la mémoire | `items`, `thumbs/` |
| `duplicates` | `pipeline::find_duplicates` | Copies exactes (SHA-1) et rafales (dHash à 15 min près) ; garde la meilleure version, l'original plutôt qu'une copie | `items.dup_group` |
| `prefilter` | `prefilter.rs`, `pipeline::run_prefilter` | SigLIP sur le GPU, puis VLM Ollama facultatif ; ne tranche que « photo ordinaire » et « capture évidente » | `items.ai_*` (source locale), embeddings dans la mémoire |
| `vision` | `vision.rs` | Claude par lots de 8 images, réponse JSON imposée par schéma, 3 lots en parallèle | `items.ai_*` (source `claude`) |
| `organise` | `pipeline::combine`, `organise` | Catégorie finale, décision selon la politique, période, sort des paires ; sauvegarde dans la mémoire | `items.category`, `auto_decision` |
| `review` | `jobs.rs` | Le tri s'arrête au statut `review` ; l'utilisateur modifie `user_decision` via l'API | `items.user_decision` |
| `apply` / `undo` | `pipeline::apply`, `undo` | Sauvegarde ciblée si demandée, corbeille `_PhotoSift_Trash/` ou suppression, rangement Année/Mois facultatif, nettoyage des dossiers vides ; annulable | `items.applied` |

**Reprise.** `jobs.rs` exécute les étapes dans l'ordre et note chacune dans `job.json` (`finished_steps`) dès
qu'elle se termine. Chaque étape est idempotente sur le catalogue (`analysed=0`, verdicts déjà présents…). Un tri
arrêté, interrompu par la fermeture de l'app ou en erreur reprend donc à l'étape en cours. C'est ce que faisait
LangGraph dans la version 0.2, ici sans dépendance.

## Données

```
~/Library/Application Support/PhotoSift/     (Linux : ~/.local/share/photosift, Windows : %LOCALAPPDATA%\PhotoSift,
├── jobs/<id>/                     un tri          ou $PHOTOSIFT_HOME)
│   ├── job.json                   statut, réglages, étapes terminées, journal
│   ├── catalog.sqlite             items, files, meta
│   ├── thumbs/<item>.jpg, <item>_l.jpg
│   └── error.log
├── libraries/<hash du chemin>/    une photothèque, conservée d'un tri à l'autre
│   ├── library.sqlite             analyses, verdicts, choix « garder », embeddings (f16), tête du pré-tri
│   └── thumbs/<sha1>.jpg
└── models/siglip-base-patch16-224/vision_model_fp16.onnx   (téléchargé à la demande, 186 Mo)
```

- **Catalogue d'un tri** (`catalog.rs`). Une ligne par média : signaux locaux (`heur_*`), verdict (`ai_*`,
  `verdict_source` = `claude`, `local` ou `local_vlm`), avis du pré-tri (`local_*`), catégorie, décision
  automatique et décision de l'utilisateur. La décision effective est `COALESCE(user_decision, auto_decision)`.
  Même schéma que la version Python.
- **Mémoire d'une photothèque** (`library.rs`). Les analyses sont retrouvées par nom + taille + date de
  modification (ce qui survit au rangement Année/Mois) ; verdicts, choix « garder » et embeddings par SHA-1 (ce qui
  survit aux déplacements et renommages).
- **Paires** : `items.companion_of`. Un RAW suit sa photo dans les deux sens. La vidéo d'une Live Photo suit sa
  photo, mais une décision prise sur la vidéo ne touche jamais la photo.

## Intégrations externes

| Intégration | Comment | Pourquoi ainsi |
|---|---|---|
| **Claude** | `vision.rs` lance `claude -p --input-format stream-json --output-format stream-json --json-schema …` : un message avec les images en base64 (640 px), sans outils, sans réglages ni `CLAUDE.md`, sans MCP, sans session enregistrée, `ANTHROPIC_API_KEY` retirée | Utilise l'abonnement claude.ai du CLI déjà connecté ; pas de clé API ni de SDK. Le format de sortie est couvert par un test |
| **SigLIP** | `ort` (ONNX Runtime 1.31) sur l'encodeur d'images `Xenova/siglip-base-patch16-224` en fp16 (deux fois plus rapide sur GPU que le fp32, même résultat). Un seul chemin GPU pour les trois systèmes : le moteur WebGPU d'ONNX Runtime (Dawn), qui passe par Metal sur macOS, Direct3D 12 sous Windows et Vulkan sous Linux. CUDA et DirectML restent des options de compilation. Dawn (le moteur WebGPU) est une bibliothèque partagée livrée dans chaque installateur (`app/bundle/<système>.json`) ; sous Linux elle exige glibc 2.38. Un accélérateur qui échoue retombe sur tous les cœurs du CPU. Les embeddings de texte sont précalculés | Pas de PyTorch ni de tokenizer à embarquer ; même résultat que le modèle de référence, GPU compris (test `siglip_matches_the_reference_model`). CoreML refuse cet export, et la version int8 s'écarte trop du modèle (cosinus 0,90) |
| **VLM local** | API HTTP d'Ollama (`/api/generate`, image en base64, température 0), par exemple `qwen3.6:27b` | Utilise les modèles déjà installés |
| **JPEG** | `jpeg-decoder` avec réduction DCT (1/2, 1/4, 1/8) jusqu'à 1 280 px, `fast_image_resize` (SIMD), `jpeg-encoder` | Le décodage réduit évite de décompresser 12 Mpx pour en garder 1,6 |
| **HEIC / AVIF** | macOS : ImageIO (décodeur matériel). Linux : `heif-dec` / `heif-convert` (paquet libheif-examples), ou libheif liée avec la fonctionnalité `heif`. Windows et secours : ffmpeg | libheif ≥ 1.18, exigée par `libheif-rs`, n'est pas encore dans les distributions courantes |
| **RAW** | Lecteur maison : métadonnées TIFF et boîtes ISO-BMFF du CR3, plus grand JPEG intégré (SOF0 à SOF2) ; ImageIO en secours sur macOS | Aucune bibliothèque C à embarquer ; voir `raw.rs` |
| **EXIF** | `kamadak-exif` (JPEG, HEIF, PNG, WebP, TIFF) | Rust pur |
| **Vidéo** | `ffprobe` / `ffmpeg` en sous-processus ; vignettes Synology `@eaDir` en secours | |
| **Partages réseau** | Montés par le système : « Se connecter » lance `open smb://…` (macOS) ou `gio mount` (Linux) ; chemin UNC direct sous Windows | Le système garde le mot de passe dans son trousseau ; PhotoSift ne le voit jamais |
| **Programmes externes** | `tools.rs` les cherche dans le PATH, dans les dossiers d'installation courants, puis via le shell de connexion | Une app lancée depuis le Finder n'hérite pas du PATH du terminal |

## Interface et API

L'interface est en HTML, CSS et JS sans étape de build : routeur par `#hash`, i18n FR/EN, thèmes clair, sombre et
système. Palette : gris anthracite et lumières chaudes (orange, rouge corail, violet). Elle n'interroge le cœur que
pendant qu'un tri travaille.

| Route | Rôle |
|---|---|
| `GET /api/system` | Version, Claude connecté, ffmpeg, HEIC, modèle local et GPU, modèles Ollama, politique par défaut |
| `GET /api/places`, `GET /api/browse`, `POST /api/mount` | Sélecteur de dossiers ; montage d'un partage SMB par le système |
| `GET/POST /api/models/siglip` | État et téléchargement du modèle local |
| `GET/POST /api/jobs`, `GET/DELETE /api/jobs/{id}` | Lister, créer, suivre, retirer un tri |
| `POST /api/jobs/{id}/cancel`, `resume` | Arrêter, reprendre |
| `GET /api/jobs/{id}/periods`, `items` | Revue : compteurs par période, éléments paginés par onglet |
| `POST /api/jobs/{id}/decisions` | Garder ou supprimer des éléments, ou une période entière |
| `POST /api/jobs/{id}/apply`, `undo` | Appliquer (corbeille ou suppression), annuler |
| `GET /api/jobs/{id}/thumb/{item}`, `original/{item}`, `POST …/open/{item}` | Vignettes, original, ouverture dans l'app du système |

**Sécurité.** Le serveur n'écoute que sur 127.0.0.1, sur un port libre tiré au démarrage. La fenêtre l'ouvre avec
une clé de session aléatoire, échangée contre un cookie `HttpOnly; SameSite=Strict` : sans lui, l'API répond 403. Il
refuse tout autre en-tête `Host` (DNS rebinding) et exige un en-tête `X-PhotoSift` sur toute écriture (requêtes
inter-sites). Claude ne reçoit que des vignettes de 640 px et les noms de fichiers.

## Concurrence

- **Un thread par tri** exécute les étapes ; l'interface interroge `GET /api/jobs/{id}` pendant qu'il travaille.
- **Analyse** : Rayon, un thread par cœur ; les résultats remontent par un canal et sont écrits par lots.
- **Claude** : N threads (3 par défaut) se partagent la file des lots ; chaque lot est un processus `claude`.
  Nouvelle tentative avec attente exponentielle ; arrêt net si la connexion au compte manque.
- **GPU** : une session ONNX par processus, partagée entre les tris ; lots de 32 images.
- **SQLite** (`rusqlite`, SQLite embarqué) en mode WAL, une connexion protégée par un mutex.

## Étendre

- **Nouvelle catégorie** : `config::CATEGORIES` et `default_policy` ; la consigne de `vision.rs` ; `prefilter::CLASSES`
  et les descriptions de `scripts/siglip_classes.py` (puis relancer le script) ; les libellés de `web/app.js` ; les
  raisons dans `i18n.rs`.
- **Nouveau signal local** : `heuristics::analyse` ou `pipeline::analyse_one`, puis la priorité dans
  `pipeline::combine`.
- **Nouvelle étape** : une fonction dans `pipeline.rs`, une entrée dans `pipeline::STEPS` et dans le `match` de
  `jobs.rs`, et dans `STEPS` de `web/app.js`.
- **Nouvelle source** (WebDAV, Synology Photos…) : aujourd'hui `sources::Source` est un dossier ; en faire un trait
  avec `walk`, `read`, `move_to`, `remove`.

## Tests et outils

| Commande | Couvre |
|---|---|
| `make check` | `cargo fmt`, clippy sans avertissement (avec et sans le modèle local), tests : unitaires, tri complet sur une photothèque synthétique avec un faux Claude (sauvegarde, revue par l'API, corbeille, rangement, annulation, mémoire), reprise après arrêt, protection HTTP. Ni réseau, ni GPU, ni Claude |
| `make test-gpu` | Le vrai SigLIP sur le GPU de la machine, comparé au modèle de référence |
| `make calibrate DIR=…` | Pré-tri face à Claude sur un échantillon d'une vraie photothèque (ne modifie rien) |
| `make samples` | Une photothèque de test libre de droits (Openverse, raw.pixls.us) dans `samples/` |
| CI (`.github/workflows/ci.yml`) | Les mêmes vérifications et les installateurs sur macOS, Linux et Windows, gardés comme artefacts |
| Release (`release.yml`) | Au tag `vX.Y.Z` : `.dmg`, `.msi` et `.exe`, `.deb` et AppImage dans la release GitHub |
