# Compte rendu : passage de PhotoSift en Rust (0.2 → 0.3)

Novembre 2026. La version Python (FastAPI, LangGraph, Claude Agent SDK, PyTorch) est figée sous le tag `v0.2.0`. La
version 0.3 est une application de bureau en Rust, avec la même interface et les mêmes étapes.

## Résumé

- **But** : une vraie application de bureau, simple à installer sur macOS, Windows et Linux, sans Python, uv ni
  PyTorch à mettre en place.
- **Fait** : tout le cœur est porté. LangGraph est remplacé par une machine à états, l'Agent SDK par un appel direct
  au CLI `claude`, PyTorch par ONNX Runtime. Une coquille Tauri affiche l'interface.
- **Gagné** : un installateur de 13 Mo, un démarrage instantané, HEIC environ 3 fois plus rapide sur Mac, une
  dépendance de moins au cycle de mises à jour de LangChain, un typage fort.
- **Perdu** : le modèle d'images local ne tourne plus sur le GPU du Mac (42 images/s sur le processeur au lieu de 145
  sur MPS). Le SMB direct est remplacé par le montage du système.
- **À vérifier** : les builds Windows (DirectML) et Linux, à lancer dans la CI ; la calibration du pré-tri sur une
  vraie photothèque.

## Ce qui a été porté

| Python 0.2 | Rust 0.3 | Commentaire |
|---|---|---|
| `server.py` (FastAPI, uvicorn) | `api.rs` + `server.rs` (tiny_http) | Mêmes routes. Le serveur écoute sur un port tiré au hasard et n'obéit qu'à la fenêtre (clé de session, cookie `SameSite=Strict`) |
| `graph.py` + `jobs.py` (LangGraph, checkpoint SQLite) | `jobs.rs` | Étapes terminées notées dans `job.json` ; la reprise repose sur le catalogue, comme avant |
| `vision.py` (Agent SDK) | `vision.rs` | `claude -p --input-format stream-json --output-format stream-json --json-schema …`, sans outils, sans réglages, sans MCP |
| `prefilter.py` (PyTorch, open_clip) | `prefilter.rs` (ort, ONNX Runtime 1.31) | Encodeur d'images `Xenova/siglip-base-patch16-224` ; embeddings de texte précalculés (`models/siglip_classes.json`) ; tête logistique avec ndarray |
| `media.py` (Pillow, pillow-heif) | `media.rs` | `jpeg-decoder` avec réduction DCT, `fast_image_resize`, `kamadak-exif` ; HEIC par ImageIO (macOS), `heif-convert` (Linux) ou ffmpeg |
| `raw.py` (rawpy / LibRaw) | `raw.rs` | Plus de LibRaw : le plus grand JPEG intégré, ImageIO en secours sur Mac |
| `catalog.py`, `library.py` | `catalog.rs`, `library.rs` (rusqlite) | Mêmes schémas SQLite |
| `backup.py` (zipfile, py7zr) | `backup.rs` (zip, sevenz-rust2) | Archives relues et vérifiées |
| `sources.py` (SMB direct par smbprotocol) | `sources.rs` | Partages montés par le système ; bouton « Se connecter » |
| `cli.py` | `crates/photosift-cli` | `serve`, `status`, `model`, `scan`, `calibrate` |
| — | `app/` (Tauri 2) | Fenêtre native, installateurs `.dmg`, `.msi` / `.exe`, `.deb` / AppImage |
| `web/` | `web/` | Repris ; nouvelle palette (anthracite, orange, corail, violet), modèle local téléchargeable depuis l'assistant |

Volume : 4 241 lignes de Python (plus 1 169 de tests) deviennent 5 994 lignes de Rust, tests unitaires compris, plus
315 lignes de tests d'intégration. Le binaire de l'application fait 31 Mo, et l'installateur macOS 13 Mo.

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
| SigLIP | **145 images/s** (GPU MPS) | 42 images/s (CPU) |
| Claude | environ 7 s par lot de 8 | identique (même CLI) |

Sur 100 000 photos, Claude reste le poste dominant (plusieurs heures). Le pré-tri local passe de 12 à 40 minutes sur
Mac, ce qui pèse peu face à ce total.

## Difficultés rencontrées

- **CoreML refuse le modèle SigLIP.** Au format MLProgram, la première convolution n'a pas d'attribut `pads` ;
  corrigée à la main, le modèle bute ensuite sur les formes dynamiques, même avec une taille de lot fixée. Au format
  NeuralNetwork, c'est la tête d'attention qui échoue. La version int8 du modèle est plus rapide (55 images/s), mais
  trop éloignée du modèle de référence (cosinus 0,90 au lieu de plus de 0,98). Le Mac tourne donc sur le CPU, et
  `PHOTOSIFT_COREML=on` permet de retenter. Tout accélérateur qui échoue retombe sur le CPU sans casser le pré-tri.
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

## Vérifications faites

- `make check` : formatage, clippy sans avertissement (avec et sans le modèle local), 20 tests. Parmi eux, un tri
  complet sur une photothèque synthétique : sauvegarde, faux Claude, revue par l'API, corbeille, rangement par date,
  annulation, mémoire d'un tri à l'autre. S'y ajoutent la reprise après arrêt et la protection HTTP.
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
3. Remettre SigLIP sur le GPU du Mac : un export ONNX à formes statiques que CoreML accepte, ou candle avec Metal.
4. Signer les installateurs (Developer ID, Authenticode), puis fusionner `rust` dans `main` et poser le tag `v0.3.0`.
