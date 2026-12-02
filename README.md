# PhotoSift

Rangez des années de photos en quelques minutes. PhotoSift **sauvegarde** une photothèque, **la trie par date** et met
de côté les captures d'écran, les photos d'écran, les photos floues ou ratées et les doublons. Un **modèle d'images
local** (sur le GPU) tranche les cas évidents, et **Claude** (avec votre abonnement Claude ou votre clé API, au choix) regarde
le reste. Vous validez tout, mois par mois, avant que quoi que ce soit ne bouge, et vous pouvez tout annuler.

L'objectif : une **console d'entretien pour une grosse photothèque** (un NAS avec des années de photos de famille,
par exemple), qui classe automatiquement et se souvient d'un tri à l'autre.

![Revue mois par mois](docs/screenshots/review-dark.jpg)

- **Une application de bureau native** pour macOS, Windows et Linux, entièrement en Rust (egui) :
  pas de navigateur ni de technologie web. Claire ou sombre, en français ou en anglais, utilisable au clavier.
- **Le GPU sur les trois systèmes**, par un seul chemin (WebGPU) : Metal sur Mac, Direct3D 12 sous Windows,
  Vulkan sous Linux ; le processeur si aucun GPU ne répond. CUDA et DirectML restent disponibles en option.
- **Des modèles locaux en renfort** : un VLM d'Ollama (Qwen, Gemma…) peut trancher avant Claude.

## Installer

Téléchargez l'installateur de votre système dans les [releases](../../releases) (ou dans les artefacts de la CI
pour une version de développement) :

| Système | Fichier |
|---|---|
| macOS (Apple Silicon) | `PhotoSift_x.y.z_aarch64.dmg` |
| Windows | `PhotoSift_x.y.z_x64-setup.exe` |
| Linux (glibc 2.38 ou plus : Ubuntu 24.04, Debian 13, Fedora 39…) | `photosift_x.y.z_amd64.deb` ou `.AppImage` |

Les installateurs ne sont pas encore signés. La première fois, macOS demande de passer par Réglages Système ›
Confidentialité et sécurité › « Ouvrir quand même », et Windows SmartScreen par « Informations complémentaires ›
Exécuter quand même ».

Ensuite :

1. **Claude** : dans les **Réglages** (roue dentée en haut à droite), choisissez comment PhotoSift y accède :
   - **Abonnement Claude** : installez [Claude Code](https://code.claude.com), lancez `claude` dans un terminal et
     connectez-vous avec votre compte Claude (une seule fois). Le tri est compris dans l'usage de votre forfait.
   - **Clé API Anthropic** : collez une clé créée dans la [Console](https://console.anthropic.com/settings/keys).
     Facturée à l'usage, hors abonnement, sans Claude Code. Modèle par défaut : `claude-opus-5-5`.

   Tant que rien n'est choisi, PhotoSift trie avec l'analyse locale seule.
2. **Modèle local** (facultatif, recommandé) : à la première analyse, PhotoSift propose de télécharger SigLIP
   (186 Mo, une fois).
3. **ffmpeg** (facultatif) pour les vidéos ; sous Linux, `libheif-examples` pour les photos HEIC d'iPhone.

## Captures

| | |
|---|---|
| ![Accueil](docs/screenshots/home-dark.jpg) | ![Analyse en cours](docs/screenshots/progress-dark.jpg) |
| ![Visionneuse : avis de Claude et analyse locale](docs/screenshots/viewer-dark.jpg) | ![Revue, thème clair](docs/screenshots/review-light.jpg) |
| ![Assistant : pré-tri local et Claude](docs/screenshots/wizard-light.jpg) | ![Accueil, thème clair](docs/screenshots/home-light.jpg) |
| ![Réglages : accès à Claude, mises à jour](docs/screenshots/settings-light.jpg) | |

Elles sont faites sur la photothèque de test (`make samples` : images sous licence libre d'Openverse, RAW de
raw.pixls.us), après un vrai tri
avec Claude, par `make screenshots`.

## Comment ça marche

1. **Photothèque** : un dossier, un disque externe ou un partage réseau.
   - Un partage déjà **monté** (SMB, NFS, AFP) apparaît dans « Réseau et disques ». Sous Windows, un chemin UNC
     (`\\nas\photos`) fonctionne directement.
   - **Se connecter** à un partage SMB : PhotoSift demande au système de le monter (Finder sur Mac, gio sous Linux) ;
     le mot de passe reste dans le trousseau du système.
2. **Sauvegarde** : un `.zip` (rapide, s'ouvre partout) ou un `.7z` de tout le dossier, relu et vérifié, avec contrôle
   de l'espace libre. Rien n'est modifié tant qu'elle n'existe pas. Pour un NAS de plusieurs To, le **.zip ciblé**
   n'archive que les fichiers qui vont bouger, juste avant l'application.
3. **Analyse** :
   - **Dates** : EXIF ou métadonnées vidéo, sinon le nom du fichier (`IMG_20230514_…`, `PXL_…`, WhatsApp…), sinon
     la date du fichier.
   - **Signaux locaux** : nom et taille d'écran pour les captures, netteté (Laplacien sur les zones les plus nettes,
     pour ne pas pénaliser un arrière-plan flou volontaire), images uniformes, fichiers vides et icônes.
   - **Doublons** : copies exactes (SHA-1) et rafales quasi identiques (dHash à quelques minutes d'écart). On garde la
     meilleure, et l'original plutôt qu'une copie de « Backup ».
4. **Pré-tri local** : SigLIP tourne sur le GPU et ne tranche seul que les photos ordinaires et les captures
   évidentes, au-dessus d'un seuil de confiance. Il apprend ensuite des verdicts de Claude sur votre photothèque. Un
   VLM d'Ollama peut confirmer les cas douteux : sa réponse ne compte que si elle concorde.
5. **Claude** regarde le reste par lots et explique chaque choix en une phrase. Trois modes : chaque photo, seulement
   les douteuses, ou local uniquement.
6. **Revue** : par année, mois ou jour, avec trois onglets (« À supprimer », « À vérifier », « À garder »). Les raisons
   s'affichent ; pour un doublon, la copie conservée apparaît à côté.
   Raccourcis : `←` `→` pour naviguer, `K` pour garder, `D` pour supprimer, `Espace` pour ouvrir.
7. **Application** : les fichiers écartés vont dans `_PhotoSift_Trash/`, dans la photothèque, avec leur arborescence.
   **Annuler le tri** les remet en place. La suppression définitive existe, mais demande une confirmation explicite.
   En option, les photos gardées sont rangées en `Année/Année-Mois/`.

| Type | Par défaut |
|---|---|
| Photo, vidéo, vidéo d'une Live Photo | garder |
| Capture d'écran, photo d'écran, floue, ratée, doublon, fichier inutile (vide, icône) | supprimer |
| Document à archiver, note éphémère (ticket, parking…), mème ou image reçue, vidéo très courte | à vérifier |

La politique se règle par type dans « Réglages avancés ». Un « supprimer » peu sûr (confiance < 0,6) passe en
« à vérifier ». Le détail des stratégies et des mesures est dans [docs/strategies.md](docs/strategies.md),
l'architecture dans [docs/architecture.md](docs/architecture.md), le passage de Python à Rust dans
[docs/refactoring-rust.md](docs/refactoring-rust.md), et l'analyse du GPU sur Mac dans [docs/gpu-mac.md](docs/gpu-mac.md).

## Photos RAW

| Marque | Formats |
|---|---|
| Canon | CR2, CR3 (EOS R, M50 et suivants), CRW |
| Nikon | NEF (reflex et Z), NRW (Coolpix) |
| Sony | ARW (α, NEX, RX), SR2, SRF |
| Autres | DNG, ORF, RW2, RAF, PEF |

- **Aperçu** : le plus grand JPEG que l'appareil intègre au RAW (pleine taille ou presque sur les boîtiers récents).
  Rien n'est développé. Sur Mac, ImageIO prend le relais pour les fichiers sans aperçu utilisable.
- **Métadonnées** : boîtier, date et orientation viennent d'un lecteur maison (structure TIFF, boîtes ISO-BMFF du CR3).
- **Paires RAW + JPEG** (`IMG_0001.CR3` à côté de `IMG_0001.JPG`) : une seule photo. Jamais traitées comme doublons,
  envoyées une seule fois à Claude, gardées ou écartées ensemble.

## Lightroom et autres logiciels photo

Ce que vous avez déjà décidé dans votre logiciel photo passe avant tout le reste. PhotoSift lit le XMP de chaque
photo : le fichier `.xmp` à côté d'un RAW (Lightroom avec « Enregistrer automatiquement les modifications dans XMP »,
Camera Raw, Bridge, Capture One, darktable), ou le XMP intégré à un JPEG, un DNG ou un HEIC.

- **Notée** (une étoile ou plus) ou **retouchée** (exposition, tons, couleur, recadrage, retouches locales) : gardée.
- **Rejetée** (note −1, écrite par Bridge et Lightroom cloud) : proposée à la suppression.
- Ces photos ne sont pas envoyées à Claude ; la revue indique pourquoi (« notée 4 ★ dans Lightroom »), et la
  visionneuse montre la note, les retouches et le libellé de couleur.
- Dans une paire RAW + JPEG, le XMP du RAW décide pour les deux.
- Le `.xmp` suit sa photo : corbeille, rangement par date, suppression, annulation et sauvegarde ciblée.

Limites :
- Les drapeaux « choisie / rejetée » de Lightroom Classic restent dans son catalogue et ne sont pas écrits dans le
  XMP : seuls les notes, libellés et réglages le sont.
- L'aperçu reste le rendu de l'appareil : les réglages de développement ne sont pas appliqués.

## Entretien d'une grosse photothèque

- **Mémoire par photothèque** : analyses, verdicts de Claude et embeddings sont conservés. Un nouveau tri ne relit et
  n'envoie à Claude que les nouvelles photos, même après un rangement Année/Mois. Les photos que vous avez gardées
  contre la suggestion le restent.
- **NAS** : les dossiers système Synology et QNAP (`@eaDir`, `#recycle`, `#snapshot`, `@Recycle`, `.@__thumb`) sont
  ignorés ; les vignettes `@eaDir/…/SYNOPHOTO_THUMB_XL.jpg` servent d'aperçu en secours.
- **Volume** : 960 JPEG de 12 Mpx analysés en 5 s sur un Mac M5 Pro. Avec Claude, compter environ 7 s par lot de
  8 photos, 3 lots en parallèle ; le pré-tri local et le mode « seulement les douteuses » réduisent ce volume.

## Sécurité et vie privée

- Tout tourne sur votre machine, dans un seul processus : l'interface appelle directement le moteur, aucun port
  réseau n'est ouvert.
- Claude reçoit uniquement des vignettes de 640 px et le nom des fichiers, jamais les originaux. Avec l'abonnement,
  le CLI est lancé sans vos réglages, sans `CLAUDE.md`, sans outils ni serveurs MCP, et sans `ANTHROPIC_API_KEY` :
  c'est toujours l'abonnement qui paie. Avec une clé API, PhotoSift appelle directement `api.anthropic.com`.
- La clé API est enregistrée dans le fichier `api-key` du dossier de données, lisible par vous seul (droits 600 sous
  macOS et Linux), jamais dans une photothèque ni un journal ; les réglages n'en montrent que la fin (`sk-ant-…a1b2`).
- Mises à jour : au lancement (désactivable dans les Réglages, ou avec `PHOTOSIFT_NO_UPDATE_CHECK=1`), une requête
  anonyme demande à GitHub la dernière version. Rien n'est installé sans clic : l'installateur est téléchargé depuis la
  release GitHub, refusé si son SHA-256 ne correspond pas, puis remplace l'app au même endroit (`.app` sur macOS,
  AppImage sous Linux, installateur sous Windows). Une installation `.deb` se met à jour à la main.
- Les données de travail (catalogues, vignettes, mémoire, modèle) sont hors de la photothèque :
  - macOS : `~/Library/Application Support/PhotoSift`
  - Linux : `~/.local/share/photosift`
  - Windows : `%LOCALAPPDATA%\PhotoSift`
  - ou bien `PHOTOSIFT_HOME` si la variable est définie.

## Feuille de route

- Tableau de bord par photothèque : évolution, volume par année, doublons, espace récupérable.
- Tris planifiés : scan hebdomadaire des nouveautés, avec notification quand une revue attend.
- Intégration Synology Photos (API DSM) : albums, personnes, sans passer par le système de fichiers.
- Étiquettes et recherche (« plage », « anniversaire ») à partir des légendes que Claude produit déjà.
- Installateurs signés (Developer ID, Authenticode).

## Développement

Il faut Rust (stable), et cargo-packager pour les installateurs (`cargo install cargo-packager --locked`). Sous
Linux : `libgtk-3-dev libxkbcommon-dev libwayland-dev` (sélecteur de dossiers, fenêtre).

```bash
make check
```

```bash
make run
```

| Commande | Rôle |
|---|---|
| `make check` | Formatage, clippy sans avertissement, tests du moteur et de l'interface (egui_kittest), sans Claude, réseau ni GPU |
| `make run` | L'application de bureau |
| `make bundle`, `make install` | Les installateurs de ce système dans `dist/packages/` ; sur Mac, `install` copie l'app dans `/Applications` |
| `make ci` | La CI GitHub sur la branche courante : vérifications et installateurs de Linux et Windows |
| `make status` | Connexion à Claude, modèle local, GPU, ffmpeg |
| `make model`, `make test-gpu` | Télécharger SigLIP ; le vérifier sur le GPU face au modèle de référence |
| `make samples` | Une photothèque de test sous licence libre dans `samples/` (Openverse, raw.pixls.us) |
| `make calibrate DIR=…` | Mesurer le pré-tri face à Claude sur un échantillon (ne modifie rien) |
| `make screenshots` | Les captures du README, faites par l'app elle-même (`--screenshot`) après un vrai tri |
| `FEATURES=cuda make run` | SigLIP sur CUDA au lieu de WebGPU (Linux, CUDA et cuDNN installés) ; `directml` sous Windows |

```
crates/photosift-core/src/
  jobs.rs        tris en arrière-plan, étapes, reprise après arrêt
  pipeline/      un fichier par étape : inventory, explore, analyse, duplicates, presort, claude, organise, apply
  review.rs      ce que la revue lit et change : éléments, périodes, décisions
  catalog.rs     catalogue SQLite par tri ; library.rs : mémoire par photothèque
  vision/        Claude par lots, sortie JSON imposée : cli.rs (abonnement), api.rs (clé API), access.rs (le choix, la clé)
  update/        nouvelle version sur GitHub ; install.rs : téléchargement vérifié (SHA-256) et remplacement
  prefilter/     SigLIP : modèle et téléchargement, embeddings (ONNX Runtime, WebGPU), tête apprise ; Ollama
  media/         dates, métadonnées, images (HEIC, réduction, JPEG), vidéo (ffmpeg)
  raw.rs         RAW : métadonnées et aperçu intégré ; imageio.rs : ImageIO sur Mac (HEIC, AVIF, RAW)
  sources.rs     accès aux fichiers d'une photothèque ; places.rs : ce que propose le sélecteur de dossier
  xmp.rs         notes, rejets, libellés et retouches lus dans le XMP (Lightroom, Capture One, darktable)
  heuristics.rs  captures, netteté, images uniformes, dHash ; backup.rs : zip / 7z vérifiés
app/src/         l'application egui : home, wizard/ (une étape par fichier), job, review/ (périodes, grille,
                 visionneuse, application), settings (Claude, mises à jour, à propos), thèmes
crates/photosift-cli   photosift status|model|scan|calibrate
```

Mode terminal :

```bash
photosift scan ~/Pictures/Export --vision uncertain
```

Il affiche la proposition sans rien modifier. La version Python (LangGraph, Agent SDK) est conservée sous le tag
`v0.2.0`.
