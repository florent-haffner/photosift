# Architecture de PhotoSift

PhotoSift est une application de bureau locale écrite en Rust (macOS, Windows, Linux). Un cœur Rust sauvegarde,
analyse, fait juger les photos par un modèle d'images local sur le GPU puis par Claude, et s'arrête pour la revue avant
tout changement. L'interface est native, en Rust elle aussi (egui), dans le même processus que le moteur.

La version 0.2 (Python, LangGraph, Agent SDK) reste disponible sous le tag `v0.2.0`.

## Vue d'ensemble

```mermaid
flowchart LR
  subgraph "Application (un seul processus Rust)"
    UI[app/ : egui<br/>accueil, assistant, progression, revue]
    JOBS[jobs.rs<br/>threads, étapes, reprise]
    PIPE[pipeline.rs<br/>contenu des étapes]
    REV[review.rs<br/>éléments, périodes, décisions]
    CAT[(catalog.sqlite<br/>par tri)]
    LIB[(library.sqlite<br/>par photothèque)]
  end
  SRC[(Photothèque<br/>locale ou montée)]
  BK[(Archives<br/>.zip / .7z)]
  GPU[[SigLIP ONNX<br/>WebGPU : Metal / D3D12 / Vulkan]]
  OLL[[Ollama<br/>Qwen, VLM local]]
  CLA[[CLI claude<br/>abonnement claude.ai]]

  UI --> JOBS --> PIPE
  UI --> REV --> CAT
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
| `crates/photosift-core` | Tout le métier : sources, médias, RAW, heuristiques, catalogue, mémoire, sauvegarde, pré-tri, Claude, étapes, tris, revue |
| `app/` | L'application egui : thème, polices système et icônes Phosphor, écrans, vignettes, tests `egui_kittest` |
| `crates/photosift-cli` | `photosift` en ligne de commande : `status`, `model`, `scan`, `calibrate` |
| `packaging/` | Les installateurs par système (cargo-packager), bibliothèque GPU comprise |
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
| **SigLIP** | `ort` (ONNX Runtime 1.31) sur l'encodeur d'images `Xenova/siglip-base-patch16-224` en fp16 (deux fois plus rapide sur GPU que le fp32, même résultat). Un seul chemin GPU pour les trois systèmes : le moteur WebGPU d'ONNX Runtime (Dawn), qui passe par Metal sur macOS, Direct3D 12 sous Windows et Vulkan sous Linux. CUDA et DirectML restent des options de compilation. Dawn (le moteur WebGPU) est une bibliothèque partagée livrée dans chaque installateur (`packaging/<système>.json`) ; sous Linux elle exige glibc 2.38. Un accélérateur qui échoue retombe sur tous les cœurs du CPU. Les embeddings de texte sont précalculés | Pas de PyTorch ni de tokenizer à embarquer ; même résultat que le modèle de référence, GPU compris (test `siglip_matches_the_reference_model`). CoreML refuse cet export, et la version int8 s'écarte trop du modèle (cosinus 0,90) |
| **VLM local** | API HTTP d'Ollama (`/api/generate`, image en base64, température 0), par exemple `qwen3.6:27b` | Utilise les modèles déjà installés |
| **JPEG** | `jpeg-decoder` avec réduction DCT (1/2, 1/4, 1/8) jusqu'à 1 280 px, `fast_image_resize` (SIMD), `jpeg-encoder` | Le décodage réduit évite de décompresser 12 Mpx pour en garder 1,6 |
| **HEIC / AVIF** | macOS : ImageIO (décodeur matériel). Linux : `heif-dec` / `heif-convert` (paquet libheif-examples), ou libheif liée avec la fonctionnalité `heif`. Windows et secours : ffmpeg | libheif ≥ 1.18, exigée par `libheif-rs`, n'est pas encore dans les distributions courantes |
| **RAW** | Lecteur maison : métadonnées TIFF et boîtes ISO-BMFF du CR3, plus grand JPEG intégré (SOF0 à SOF2) ; ImageIO en secours sur macOS | Aucune bibliothèque C à embarquer ; voir `raw.rs` |
| **EXIF** | `kamadak-exif` (JPEG, HEIF, PNG, WebP, TIFF) | Rust pur |
| **Vidéo** | `ffprobe` / `ffmpeg` en sous-processus ; vignettes Synology `@eaDir` en secours | |
| **Partages réseau** | Montés par le système : « Se connecter » lance `open smb://…` (macOS) ou `gio mount` (Linux) ; chemin UNC direct sous Windows | Le système garde le mot de passe dans son trousseau ; PhotoSift ne le voit jamais |
| **Programmes externes** | `tools.rs` les cherche dans le PATH, dans les dossiers d'installation courants, puis via le shell de connexion | Une app lancée depuis le Finder n'hérite pas du PATH du terminal |

## Interface

L'interface est en egui (rendu immédiat sur le GPU, identique sur les trois systèmes), dans `app/src` :

| Module | Rôle |
|---|---|
| `app.rs` | La fenêtre : halos de couleur en fond, barre du haut (Claude, thème, langue), navigation, notifications, `--screenshot` |
| `home.rs`, `wizard.rs` | Accueil et tris récents ; assistant en trois étapes, sélecteur de dossier natif (`rfd`), montage SMB, téléchargement du modèle |
| `job.rs` | Progression (étapes, journal, contenu de la photothèque), résultat et annulation |
| `review.rs` | Périodes, onglets, grille virtualisée de vignettes, visionneuse au clavier, application des choix |
| `thumbs.rs` | Vignettes décodées en tâche de fond, envoyées au GPU, oubliées au-delà d'un budget (900) |
| `theme.rs`, `widgets.rs`, `fonts.rs` | Palette anthracite et couleurs chaudes, cartes translucides, boutons dégradés ; polices système |
| `i18n.rs`, `format.rs`, `prefs.rs` | Textes FR/EN, nombres et dates, préférences (thème, langue, derniers réglages) |

L'interface appelle directement le moteur (`JobManager`, `review`) : pas de serveur ni de port réseau. Elle relit
l'état d'un tri toutes les 500 ms pendant qu'il travaille.

## Concurrence

- **Un thread par tri** exécute les étapes ; l'interface relit son état toutes les 500 ms pendant qu'il travaille.
- **Analyse** : Rayon, un thread par cœur ; les résultats remontent par un canal et sont écrits par lots.
- **Claude** : N threads (3 par défaut) se partagent la file des lots ; chaque lot est un processus `claude`.
  Nouvelle tentative avec attente exponentielle ; arrêt net si la connexion au compte manque.
- **GPU** : une session ONNX par processus, partagée entre les tris ; lots de 32 images.
- **SQLite** (`rusqlite`, SQLite embarqué) en mode WAL, une connexion protégée par un mutex.

## Étendre

- **Nouvelle catégorie** : `config::CATEGORIES` et `default_policy` ; la consigne de `vision.rs` ; `prefilter::CLASSES`
  et les descriptions de `scripts/siglip_classes.py` (puis relancer le script) ; les libellés de `app/src/i18n.rs` ; les
  raisons dans `i18n.rs`.
- **Nouveau signal local** : `heuristics::analyse` ou `pipeline::analyse_one`, puis la priorité dans
  `pipeline::combine`.
- **Nouvelle étape** : une fonction dans `pipeline.rs`, une entrée dans `pipeline::STEPS` et dans le `match` de
  `jobs.rs`, et dans `STEPS` de `app/src/job.rs`.
- **Nouvelle source** (WebDAV, Synology Photos…) : aujourd'hui `sources::Source` est un dossier ; en faire un trait
  avec `walk`, `read`, `move_to`, `remove`.

## Tests et outils

| Commande | Couvre |
|---|---|
| `make check` | `cargo fmt`, clippy sans avertissement (avec et sans le modèle local), tests : unitaires, tri complet sur une photothèque synthétique avec un faux Claude (sauvegarde, revue, corbeille, rangement, annulation, mémoire), reprise après arrêt, et l'interface de bout en bout (`egui_kittest` : accueil, assistant, tri avec un faux Claude, décisions en revue). Ni réseau, ni GPU, ni Claude |
| `make test-gpu` | Le vrai SigLIP sur le GPU de la machine, comparé au modèle de référence |
| `make calibrate DIR=…` | Pré-tri face à Claude sur un échantillon d'une vraie photothèque (ne modifie rien) |
| `make samples` | Une photothèque de test libre de droits (Openverse, raw.pixls.us) dans `samples/` |
| CI (`.github/workflows/ci.yml`) | Les mêmes vérifications et les installateurs sur macOS, Linux et Windows, gardés comme artefacts |
| Release (`release.yml`) | Au tag `vX.Y.Z` : `.dmg`, `.exe`, `.deb` et AppImage dans la release GitHub |
