# Architecture de PhotoSift

PhotoSift est une application locale. Un serveur Python (FastAPI) et une interface web statique tournent sur la même
machine que les photos. Le serveur pilote un workflow LangGraph qui sauvegarde, analyse, fait juger les photos par un
modèle local puis par Claude, et met en pause pour la revue avant tout changement.

## Vue d'ensemble

```mermaid
flowchart LR
  subgraph Navigateur
    UI[App web statique<br/>web/index.html, app.js, app.css]
  end
  subgraph "Serveur local (127.0.0.1)"
    API[server.py<br/>FastAPI]
    JOBS[jobs.py<br/>threads, progression, reprise]
    GRAPH[graph.py<br/>LangGraph]
    PIPE[pipeline.py<br/>contenu des étapes]
    CAT[(catalog.sqlite<br/>par tri)]
    LIB[(library.sqlite<br/>par photothèque)]
    CKPT[(checkpoints.sqlite)]
  end
  SRC[(Photothèque<br/>locale, montée ou SMB)]
  BK[(Archives<br/>.zip / .7z)]
  GPU[[SigLIP<br/>CUDA / MPS / CPU]]
  OLL[[Ollama<br/>VLM local]]
  CLA[[Claude Code CLI<br/>abonnement claude.ai]]

  UI <-->|JSON + vignettes| API
  API --> JOBS --> GRAPH --> PIPE
  GRAPH <--> CKPT
  PIPE <--> CAT
  PIPE <--> LIB
  PIPE <-->|sources.py| SRC
  PIPE -->|backup.py| BK
  PIPE -->|prefilter.py| GPU
  PIPE -->|prefilter.py| OLL
  PIPE -->|vision.py, Agent SDK| CLA
```

## Le workflow

```mermaid
flowchart LR
  B[backup] --> E[explore] --> A[analyse] --> D[duplicates] --> P[prefilter] --> V[vision] --> O[organise] --> R{{review ⏸}}
  R -->|appliquer| AP[apply]
  R -->|abandon| END((fin))
```

| Étape | Module | Ce qu'elle fait | Écrit dans |
|---|---|---|---|
| `backup` | `pipeline.inventory`, `pipeline.run_backup`, `backup.py` | Inventaire de tous les fichiers. Archive complète (`zip` stocké, `7z` LZMA rapide) vérifiée avant de continuer, ou différée (`changes`) jusqu'à l'application | `files`, meta `inventory`, `backup` |
| `explore` | `pipeline.explore` | Repère l'organisation (dossiers par année, pellicule, WhatsApp…), enregistre les médias, lie les paires RAW + JPEG et les Live Photos | `items`, meta `structure` |
| `analyse` | `pipeline.analyse_one`, `media.py`, `raw.py`, `heuristics.py` | Date (EXIF, vidéo, nom, fichier), aperçus 360 et 1 280 px, netteté, captures, images uniformes, fichiers inutiles, dHash. Un thread par cœur. Les photos déjà connues sont reprises de la mémoire | `items`, `thumbs/` |
| `duplicates` | `pipeline.find_duplicates` | Copies exactes (SHA-1) et rafales (dHash à 15 min près) ; garde la meilleure version | `items.dup_group` |
| `prefilter` | `prefilter.py`, `pipeline.run_prefilter` | Cascade locale : SigLIP sur GPU, puis VLM Ollama facultatif ; ne tranche que ce que ses règles autorisent | `items.ai_*` (source locale), embeddings dans la mémoire |
| `vision` | `vision.py` | Claude par lots de 8 images, sortie JSON imposée par schéma, 3 lots en parallèle | `items.ai_*` (source `claude`) |
| `organise` | `pipeline.combine`, `pipeline.organise` | Catégorie finale (signaux locaux + verdict), décision selon la politique, période, sort des paires ; sauvegarde dans la mémoire | `items.category`, `auto_decision` |
| `review` | `graph.node_review` | `interrupt()` : le graphe s'arrête. L'utilisateur modifie `user_decision` via l'API | `items.user_decision` |
| `apply` | `pipeline.apply`, `pipeline.undo` | Sauvegarde ciblée si demandée, corbeille `_PhotoSift_Trash/` ou suppression, rangement Année/Mois facultatif, nettoyage des dossiers vides ; annulable | `items.applied` |

Chaque étape est **idempotente** : elle reprend là où elle s'est arrêtée grâce au catalogue (`analysed=0`, verdicts
déjà présents…). Un tri interrompu (arrêt, plantage, redémarrage) reprend à l'étape en cours.

## Données

```
~/Library/Application Support/PhotoSift/     (Linux : ~/.local/share/photosift, Windows : %LOCALAPPDATA%\PhotoSift,
├── checkpoints.sqlite                         ou $PHOTOSIFT_HOME)
├── jobs/<id>/                     un tri
│   ├── job.json                   statut, réglages (sans mot de passe), journal
│   ├── catalog.sqlite             items, files, meta
│   ├── thumbs/<item>.jpg, <item>_l.jpg
│   └── error.log
└── libraries/<hash du chemin>/    une photothèque, conservée d'un tri à l'autre
    ├── library.sqlite             analyses, verdicts, choix « garder », embeddings, tête du pré-tri
    └── thumbs/<sha1>.jpg
```

- **Catalogue d'un tri** (`catalog.py`). La table `items` porte une ligne par média : signaux locaux (`heur_*`),
  verdict (`ai_*`, `verdict_source` = `claude`, `local` ou `local_vlm`), avis du pré-tri (`local_*`), catégorie,
  décision automatique et décision de l'utilisateur. La décision effective est
  `COALESCE(user_decision, auto_decision)`. L'état LangGraph ne contient que des compteurs, si bien que 100 000 photos
  ne sont jamais sérialisées dans un checkpoint.
- **Mémoire d'une photothèque** (`library.py`). Les analyses sont retrouvées par nom + taille + date de
  modification, ce qui survit au rangement Année/Mois. Les verdicts, les choix « garder » et les embeddings sont
  retrouvés par empreinte SHA-1, ce qui survit aux déplacements et renommages.
- **Paires** : `items.companion_of`. Un RAW suit sa photo dans les deux sens. La vidéo d'une Live Photo suit sa photo,
  mais une décision prise sur la vidéo ne touche jamais la photo.

## Intégrations externes

| Intégration | Comment | Pourquoi ainsi |
|---|---|---|
| **Claude** | `claude-agent-sdk` lance le CLI Claude Code fourni avec le SDK : `--input-format/--output-format stream-json`, `--json-schema`, aucun outil, aucun réglage utilisateur chargé, `ANTHROPIC_API_KEY` retirée | Utilise l'abonnement claude.ai (`photosift login`), sans clé API |
| **SigLIP** | `open_clip`, `ViT-B-16-SigLIP` (WebLI), CUDA en fp16, sinon MPS ou CPU. Extra `gpu` facultatif | Embeddings rapides (145 images/s mesurées sur M5 Pro) |
| **VLM local** | API HTTP d'Ollama (`/api/generate`, images en base64, température 0) | Utilise les modèles déjà installés (Qwen, Gemma) |
| **RAW** | `rawpy` (LibRaw) pour l'aperçu ; lecteur maison TIFF / CR3 pour les métadonnées | LibRaw n'expose pas le boîtier ; voir `raw.py` |
| **HEIC** | `pillow-heif` (libheif) | |
| **Vidéo** | `ffprobe` / `ffmpeg` en sous-processus, vignettes Synology `@eaDir` en secours | |
| **SMB direct** | `smbprotocol` (`smbclient`) | Pour les partages non montés ; NFS, AFP et SMB montés passent par le système de fichiers |

## Interface et API

L'interface est en HTML, CSS et JS sans étape de build : un routeur par `#hash`, i18n FR/EN, thèmes clair, sombre et
système. Elle n'interroge le serveur que pendant qu'un tri travaille.

| Route | Rôle |
|---|---|
| `GET /api/system` | Version, Claude connecté, ffmpeg, GPU et modèles Ollama, politique par défaut |
| `GET /api/places`, `GET /api/browse` | Sélecteur de dossiers : emplacements, disques, partages montés |
| `GET/POST /api/jobs`, `GET/DELETE /api/jobs/{id}` | Lister, créer, suivre, retirer un tri |
| `POST /api/jobs/{id}/cancel`, `resume`, `unlock` | Arrêter, reprendre, redonner un mot de passe SMB |
| `GET /api/jobs/{id}/periods`, `items` | Revue : compteurs par période, éléments paginés par onglet |
| `POST /api/jobs/{id}/decisions` | Garder ou supprimer des éléments, ou une période entière |
| `POST /api/jobs/{id}/apply`, `undo` | Appliquer (corbeille ou suppression), annuler |
| `GET /api/jobs/{id}/thumb/{item}`, `original/{item}` | Vignettes, original |

**Sécurité** : le serveur n'écoute que sur 127.0.0.1. Il refuse tout autre en-tête `Host` (protection contre le
DNS rebinding) et exige un en-tête `X-PhotoSift` sur toute écriture (protection contre les requêtes inter-sites). Le
mot de passe SMB reste en mémoire et n'est jamais écrit sur le disque.

## Concurrence

- **Un thread par tri** exécute le graphe. L'interface interroge `GET /api/jobs/{id}` pendant qu'il travaille.
- **Analyse** : un `ThreadPoolExecutor` d'autant de threads que de cœurs (32 au plus). Le décodage se fait en C
  (libjpeg-turbo, libheif, LibRaw, numpy) qui libère le GIL : 18 threads valent 18 processus (mesuré).
- **Claude** : `asyncio` avec un sémaphore (3 requêtes simultanées par défaut).
- **GPU** : un seul modèle SigLIP par processus, partagé entre les tris ; lots de 128 images.
- **SQLite** en mode WAL, avec un verrou par connexion.

## Rôle de LangGraph et couplage

| Ce que LangGraph fournit ici | Où |
|---|---|
| Un graphe de 9 nœuds, linéaire avec une bifurcation après la revue | `graph.build` |
| La pause pour la revue : `interrupt()`, puis `Command(resume=…)` | `graph.node_review`, `jobs.apply` |
| Le checkpoint SQLite par tri : reprise à l'étape en cours | `graph.sqlite_checkpointer`, `jobs.JobManager` |
| Le flux des étapes terminées (`stream_mode="updates"`) | `jobs._worker` |

Le couplage est limité à **2 fichiers et une dizaine d'appels**. Les étapes elles-mêmes (`pipeline.py`) sont des
fonctions Python ordinaires qui ne connaissent pas LangGraph. Leur reprise repose sur le catalogue, pas sur l'état
du graphe. Remplacer LangGraph par une machine à états maison toucherait donc `graph.py` et `jobs.py` seulement.

Coût mesuré : environ 40 paquets transitifs (langchain-core, langsmith, pydantic…) et environ 1 s d'import au
démarrage. Ses atouts serviraient vraiment si le workflow devenait agentique : branches parallèles, sous-graphes,
plusieurs pauses humaines, retour arrière.

## Étendre

- **Nouvelle catégorie** :
  - `config.CATEGORIES` et `DEFAULT_POLICY` ;
  - la consigne et le schéma dans `vision.py` si Claude doit la reconnaître ;
  - `prefilter.CLASSES` et `PROMPTS` si le pré-tri doit la connaître ;
  - les libellés dans `web/app.js` ;
  - les raisons dans `i18n.py`.
- **Nouveau signal local** : `heuristics.analyse` ou `pipeline.analyse_one`, puis la règle de priorité dans
  `pipeline.combine`.
- **Nouvelle étape** : une fonction dans `pipeline.py`, un nœud et une arête dans `graph.py`, une entrée dans
  `graph.STEPS` et dans `STEPS` de `web/app.js`.
- **Nouvelle source** (WebDAV, Synology Photos…) : une classe qui respecte le protocole `sources.Source`.

## Tests

| Commande | Couvre |
|---|---|
| `make check` | ruff (lint et format) et pytest : unitaires, workflow complet avec un faux Claude, API, cascade de pré-tri avec un faux modèle. Ni réseau, ni GPU, ni Claude |
| `make test-claude` | Verdicts réels de Claude sur 5 cas difficiles (1 requête) |
| `make test-gpu` | Le vrai SigLIP sur GPU |
| `make calibrate DIR=…` | Mesure du pré-tri face à Claude sur une vraie photothèque (ne modifie rien) |
| `scripts/screenshots.py` | Captures du README : démo, vrai tri, Chrome piloté par Playwright |

La bibliothèque de test (`tests/sample_library.py`) est synthétique. Elle contient des photos d'exemple de macOS, des
captures générées, une photo d'écran avec moiré, des RAW à la structure fidèle, des Live Photos et des vidéos. Elle
liste la catégorie attendue de chaque fichier dans `expected.json`.
