# Compte rendu : passage de PhotoSift en Rust (0.2 → 0.3)

Novembre 2026. La version Python (FastAPI, LangGraph, Claude Agent SDK, PyTorch) est figée sous le tag `v0.2.0`. La
version 0.3 est une application de bureau 100 % Rust, avec les mêmes écrans et les mêmes étapes, dans une interface
native egui.

## Résumé

- **But** : une vraie application de bureau, simple à installer sur macOS, Windows et Linux, sans Python, uv ni
  PyTorch à mettre en place.
- **Fait** : tout le cœur est porté. LangGraph est remplacé par une machine à états, l'Agent SDK par un appel direct
  au CLI `claude`, PyTorch par ONNX Runtime. L'interface est native, en egui.
- **Gagné** : une app native en un seul binaire (installateur macOS de 20 Mo), un démarrage instantané, HEIC environ 3 fois plus rapide sur Mac, une
  dépendance de moins au cycle de mises à jour de LangChain, un typage fort.
- **Moins bien qu'avant** : sur Mac, le modèle d'images local tourne sur le GPU par WebGPU à 105 images/s (fp16),
  contre 145 avec PyTorch sur MPS en 0.2 (fp32) ; voir [gpu-mac.md](gpu-mac.md). Le SMB direct est remplacé par le montage du système.
- **À vérifier** : WebGPU sur la 2080 Ti (Windows et Linux) ; la calibration du pré-tri sur une
  vraie photothèque.

## Ce qui a été porté

| Python 0.2 | Rust 0.3 | Commentaire |
|---|---|---|
| `server.py` (FastAPI, uvicorn) et `web/` | `app/` (egui) et `review.rs` | Plus de serveur ni de page web : l'interface native appelle directement le moteur. Une première version Tauri (page web dans une fenêtre) a été remplacée par egui, pour une app 100 % Rust |
| `graph.py` + `jobs.py` (LangGraph, checkpoint SQLite) | `jobs.rs` | Étapes terminées notées dans `job.json` ; la reprise repose sur le catalogue, comme avant |
| `vision.py` (Agent SDK) | `vision/cli.rs` (et `vision/api.rs` pour une clé API) | `claude -p --input-format stream-json --output-format stream-json --json-schema …`, sans outils, sans réglages, sans MCP |
| `prefilter.py` (PyTorch, open_clip) | `prefilter/` (ort, ONNX Runtime 1.31) | Encodeur d'images `Xenova/siglip-base-patch16-224` ; embeddings de texte précalculés (`models/siglip_classes.json`) ; tête logistique avec ndarray |
| `media.py` (Pillow, pillow-heif) | `media/` | `jpeg-decoder` avec réduction DCT, `fast_image_resize`, `kamadak-exif` ; HEIC par ImageIO (macOS), `heif-convert` (Linux) ou ffmpeg |
| `raw.py` (rawpy / LibRaw) | `raw.rs` | Plus de LibRaw : le plus grand JPEG intégré, ImageIO en secours sur Mac |
| `catalog.py`, `library.py` | `catalog.rs`, `library.rs` (rusqlite) | Mêmes schémas SQLite |
| `backup.py` (zipfile, py7zr) | `backup.rs` (zip, sevenz-rust2) | Archives relues et vérifiées |
| `sources.py` (SMB direct par smbprotocol) | `sources.rs` | Partages montés par le système ; bouton « Se connecter » |
| `cli.py` | `crates/photosift-cli` | `status`, `model`, `scan`, `calibrate` |
| — | `packaging/` (cargo-packager) | Installateurs `.dmg`, `.exe`, `.deb`, AppImage, bibliothèque GPU comprise |

Volume : 4 241 lignes de Python (plus 1 169 de tests) et 1 100 lignes de web deviennent 5 717 lignes de Rust pour le
moteur (tests unitaires compris), 3 347 pour l'interface egui et 277 de tests d'intégration. Le binaire de
l'application fait 40 Mo, l'installateur macOS 20 Mo.

## LangGraph : ce que son retrait a changé

LangGraph servait à quatre choses : enchaîner neuf étapes, mettre en pause pour la revue, reprendre après un arrêt, et
publier la progression. En Rust, une boucle sur `pipeline::STEPS` le remplace, avec une liste `finished_steps` dans
`job.json`. Le statut `review` remplace `interrupt()`, et l'appel à `apply` remplace `Command(resume=…)`.

- **Avantages constatés** : environ 40 dépendances Python en moins (langchain-core, langsmith…), plus d'avertissement
  de dépréciation à filtrer, un seul endroit où lire l'état d'un tri, et une reprise testée (`stopped_job_resumes_where_it_was`).
- **Inconvénient** : plus de cadre prêt à l'emploi si le workflow devenait un jour agentique (branches parallèles,
  plusieurs pauses). Ce n'est pas le cas aujourd'hui.

## Mesures (Mac M5 Pro, 18 cœurs)

| | Python 0.2 | Rust 0.3 |
|---|---|---|
| 960 JPEG de 12 Mpx (commande `scan`, démarrage compris) | 5,6 s | 5,1 s |
| 120 HEIC | 7,2 s | **2,6 s** |
| Démarrage | environ 1 s | instantané |
| SigLIP | **145 images/s** (GPU, PyTorch MPS, fp32) | 105 images/s (GPU, WebGPU/Metal, fp16) ; 24 à 42 sur CPU |
| Claude | environ 7 s par lot de 8 | identique (même CLI) |

Sur 100 000 photos, Claude reste le poste dominant (plusieurs heures). Le pré-tri local passe de 12 à 40 minutes sur
Mac, ce qui pèse peu face à ce total.

## Difficultés rencontrées

- **CoreML refuse le modèle SigLIP.** Au format MLProgram, la première convolution n'a pas d'attribut `pads` ;
  corrigée à la main, le modèle bute ensuite sur les formes dynamiques, même avec une taille de lot fixée. Au format
  NeuralNetwork, c'est la tête d'attention qui échoue. La version int8 du modèle est plus rapide (55 images/s), mais
  trop éloignée du modèle de référence (cosinus 0,90 au lieu de plus de 0,98). Le Mac passe donc par WebGPU (Metal),
  voir plus bas. Tout accélérateur qui échoue retombe sur le CPU sans casser le pré-tri.
- **ONNX Runtime 1.31** exige macOS 13.4 et la bibliothèque `clang_rt` de Clang à l'édition de liens : c'est le rôle
  de `crates/photosift-core/build.rs` et de `.cargo/config.toml`.
- **libheif** : `libheif-rs` demande libheif 1.18, absente d'Ubuntu 22.04 et 24.04. Sous Linux, les HEIC passent par
  l'outil `heif-convert`, que le paquet `.deb` installe.
- **Casse des noms de fichiers** : sur le disque d'un Mac, `PhotoSift` (l'app) et `photosift` (le CLI) sont le même
  fichier dans `target/release`. Le binaire de l'app s'appelle donc `photosift-app` ; le `.app` garde le nom
  PhotoSift.
- **Wikimedia Commons** refuse aux robots les originaux et les tailles de vignette non standard, puis bloque
  l'adresse (429) après quelques dizaines de fichiers. Le script de photos d'exemple passe donc par Openverse (images
  sous licence libre, surtout hébergées sur Flickr) ; Commons reste disponible avec `--source commons`.

## GPU : un seul chemin pour les trois systèmes

Question posée : puisque ONNX Runtime ne passe pas par le GPU du Mac, faut-il un petit environnement Python embarqué
pour cette partie du pipeline, avec le même code sur les trois systèmes ?

| Option | Mac (M5 Pro) | Windows / Linux | Coût | Verdict |
|---|---|---|---|---|
| Python + `onnxruntime` embarqué | Même moteur que Rust : CoreML refuse le modèle, rien de gagné | Identique à Rust | Un interpréteur à embarquer et signer, un processus de plus | **Non** : aucun gain |
| Python + PyTorch embarqué | 145 images/s (MPS) | CUDA ; pas de GPU AMD ou Intel sous Windows | 0,7 à 2 Go par système, packaging fragile (PyInstaller, signature), démarrage lent | **Non** : environ 15 minutes gagnées sur 100 000 photos, pour un traitement de plusieurs heures (Claude) |
| **ONNX Runtime + WebGPU, en Rust** | **105 images/s** en fp16, sur le GPU (Metal) | Direct3D 12 (toutes cartes) et Vulkan | Rien : une fonctionnalité de la même bibliothèque, toujours un binaire unique | **Retenu** |
| Rust + candle (Metal, CUDA) | Probablement proche de PyTorch | CUDA seulement | Réécrire le modèle et la conversion des poids | Piste si le GPU du Mac devenait un goulot |

Ce qui est en place :
- La fonctionnalité `webgpu` est activée par défaut dans l'app et le CLI, sur les trois systèmes.
- Mesures sur le M5 Pro : 105 images/s avec le modèle fp16 (58 en fp32), et la même vitesse avec un seul cœur CPU,
  preuve que le GPU fait le calcul. Sans WebGPU : 24 images/s sur 18 cœurs en fp16, 41 en fp32.
- Analyse complète et pistes pour aller plus loin (MLX, MPSGraph, Core ML) : [gpu-mac.md](gpu-mac.md).
- Le test de référence passe sur le GPU : même résultat que le modèle Python.
- Dawn, le moteur WebGPU, est une bibliothèque partagée : elle est livrée dans les installateurs (dossier
  `Frameworks` du `.app`, à côté du `.exe`, dans `/usr/lib/PhotoSift` sous Linux), et l'exécutable sait l'y trouver.
  La version Linux exige glibc 2.38 : les paquets Linux sont construits sur Ubuntu 24.04.
- Si aucun GPU ne répond (pas de pilote Vulkan, machine virtuelle), la session retombe sur le CPU.
  `PHOTOSIFT_GPU=off` force le CPU.
- CUDA et DirectML restent disponibles à la compilation (`FEATURES=cuda`, `FEATURES=directml`).

## Découpage par responsabilité

Une fois l'interface en egui, les plus gros fichiers ont été coupés pour qu'un fichier ait un seul rôle. Les noms
publics n'ont pas changé (`pipeline::run_vision`, `prefilter::embedder`, `media::read_image`…) : chaque dossier
réexporte ses sous-modules.

| Avant | Après |
|---|---|
| `pipeline.rs` (1 250 lignes) | `pipeline/` : `mod.rs` (contexte d'un tri, aides communes) et un fichier par étape : `inventory`, `explore`, `analyse`, `duplicates`, `presort`, `claude`, `organise`, `apply` (100 à 240 lignes) |
| `prefilter.rs` (550) | `prefilter/` : `model` (fichier et téléchargement), `embedder` (ONNX Runtime, GPU), `head` (zero-shot, tête apprise, calibration), `ollama` |
| `media.rs` (490) | `media/` : `dates`, `metadata`, `images` (dont HEIC), `video` |
| `sources.rs` (360) | `sources.rs` (fichiers d'une photothèque) et `places.rs` (ce que propose le sélecteur de dossier) |
| `app/src/review.rs` (710) | `review/` : `mod.rs` (état, barre du bas), `periods`, `gallery`, `viewer`, `apply` |
| `app/src/wizard.rs` (430) | `wizard/` : `mod.rs` (navigation, lancement) et une étape par fichier : `source`, `backup`, `analysis` |

Doublons retirés :

- Nombres et tailles : `core::i18n::num`, `bytes` et `decimal` servent au moteur et à l'interface. `pipeline::gb`
  et les copies de `app/src/format.rs` ont disparu ; les messages du tri affichent « 1,2 Go » au lieu de « 1,23 Go ».
- Les étapes de la frise (`app/src/job.rs`) viennent de `pipeline::STEPS` au lieu d'une seconde liste.
- Le nom des vignettes (`{id}.jpg`, `{id}_l.jpg`) est donné par `pipeline::thumb_file`, utilisé par l'analyse, le
  pré-tri et l'interface.
- `pipeline::system_tools` devient `tools::summary` ; `status_color` passe de `home.rs` à `theme.rs`, où `job.rs`
  le trouve aussi.

## Vérifications faites

- `make test-gpu` : SigLIP sur le GPU du Mac par WebGPU, identique au modèle de référence.
- `make check` : formatage, clippy sans avertissement (avec et sans le modèle local), 20 tests. Parmi eux, un tri
  complet sur une photothèque synthétique : sauvegarde, faux Claude, revue par l'API, corbeille, rangement par date,
  annulation, mémoire d'un tri à l'autre. S'y ajoutent la reprise après arrêt et un test de l'interface de bout en bout (`egui_kittest`).
- SigLIP en Rust donne le même résultat que le modèle de référence Python (cosinus > 0,98).
- Un vrai tri dans l'interface, avec le vrai Claude : 75 photos, 6 requêtes, aucune en échec, explications en
  français.
- Calibration (`make calibrate`) sur la photothèque de test (335 fichiers, 312 verdicts de Claude, 42 requêtes) :
  en zero-shot, le pré-tri tranche 11 % des photos seul ; la tête apprise sur ces verdicts en tranche 31 %, avec
  100 % d'accord avec Claude dans les deux cas. Le seuil zero-shot « photo » est passé de 0,90 à 0,95 après cette
  mesure (voir `docs/strategies.md`).
- L'installateur macOS se construit (`make bundle`) et l'application démarre.

## Suite

1. Lancer la CI (`make ci`) pour vérifier les builds Windows et Linux, puis tester l'application sur le PC.
2. Calibrer le pré-tri sur vos photos : `make calibrate DIR=… N=1500` (environ 190 requêtes Claude).
3. Mesurer WebGPU sur la 2080 Ti ; si CUDA y fait nettement mieux, le proposer dans l'installateur Linux.
4. Signer les installateurs (Developer ID, Authenticode), puis fusionner `rust` dans `main` et poser le tag `v0.3.0`.
