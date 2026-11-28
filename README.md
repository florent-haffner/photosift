# PhotoSift

Rangez des années de photos en quelques minutes. PhotoSift **sauvegarde** une photothèque, **la trie par date** et
demande à **Claude** (avec votre abonnement claude.ai, sans clé API) de mettre de côté les captures d'écran, les photos
d'écran, les photos floues ou ratées et les doublons. Vous validez tout, mois par mois, avant que quoi que ce soit ne
bouge, et vous pouvez tout annuler.

- **Pour tout le monde** : une app web locale, claire et sombre, en français ou en anglais, utilisable au clavier.
- **Pour les développeurs** : un workflow LangGraph avec checkpoint, une API locale documentée (`/api/docs`), un mode
  terminal (`photosift scan`), et des tests.

## Démarrer

Il faut [uv](https://docs.astral.sh/uv/). `ffmpeg` est facultatif : sans lui, les vidéos sont gardées sans aperçu.

```bash
uv sync
```

```bash
uv run photosift login
```

```bash
uv run photosift
```

`login` connecte Claude à votre compte claude.ai : un navigateur s'ouvre une seule fois. L'app s'ouvre ensuite sur
<http://127.0.0.1:8765>. Pour essayer sur une photothèque factice et désordonnée, lancez `make demo` puis choisissez
le dossier `sample-library`.

## Comment ça marche

1. **Photothèque** : un dossier local, un disque externe ou un partage réseau.
   - NFS, SMB/CIFS, AFP déjà **montés** : ils apparaissent dans « Réseau et disques ». Sous Windows, un chemin UNC
     (`\\nas\photos`) fonctionne directement.
   - **SMB direct**, sans montage : serveur, partage, dossier et identifiants. Le mot de passe reste en mémoire et
     n'est jamais écrit sur le disque.
2. **Sauvegarde** : un `.zip` (rapide, s'ouvre partout) ou un `.7z` de tout le dossier, avec vérification d'intégrité
   avant de continuer et contrôle de l'espace disque libre. Rien n'est modifié tant qu'elle n'existe pas.
3. **Analyse** :
   - **Dates** : métadonnées EXIF ou vidéo, sinon le nom du fichier (`IMG_20230514_…`, `PXL_…`, WhatsApp…), sinon la
     date du fichier.
   - **Signaux locaux** : nom et taille d'écran pour les captures, netteté (Laplacien sur les zones les plus nettes,
     pour ne pas pénaliser les arrière-plans flous volontaires), images uniformes.
   - **Doublons** : copies exactes (SHA-1) et rafales quasi identiques (dHash à quelques minutes d'écart). On garde la
     meilleure, et l'original plutôt qu'une copie de « Backup ».
4. **Claude** regarde les photos par lots et explique chaque choix en une phrase. Trois modes : chaque photo, seulement
   les douteuses, ou local uniquement.
5. **Revue** : par année, mois ou jour, avec trois onglets (« À supprimer », « À vérifier », « À garder »). Les raisons
   s'affichent, et pour un doublon la copie conservée apparaît à côté.
   Raccourcis : `←` `→` pour naviguer, `K` pour garder, `D` pour supprimer, `Espace` pour ouvrir.
6. **Application** : les fichiers écartés vont dans `_PhotoSift_Trash/`, à l'intérieur de la photothèque, avec leur
   arborescence. **Annuler le tri** les remet en place. La suppression définitive existe, mais demande une confirmation
   explicite. En option, les photos gardées peuvent être rangées en `Année/Année-Mois/`.

| Type | Par défaut |
|---|---|
| Photo, vidéo | garder |
| Capture d'écran (et enregistrement d'écran), photo d'écran, floue, ratée, doublon | supprimer |
| Document (ticket, papier…), mème ou image reçue | à vérifier |

La politique se règle par type dans « Réglages avancés ». Un « supprimer » peu sûr (confiance < 0,6) passe en
« à vérifier ».

## Sécurité et vie privée

- Le serveur n'écoute que sur `127.0.0.1`. Il refuse tout autre en-tête `Host`, et les écritures exigent un en-tête
  `X-PhotoSift` qu'une page web tierce ne peut pas envoyer.
- Claude reçoit uniquement des vignettes de 640 px et le nom des fichiers, jamais les originaux. Le CLI Claude Code
  embarqué est lancé sans vos réglages, sans `CLAUDE.md` et sans outils. `ANTHROPIC_API_KEY` est retirée de son
  environnement : c'est toujours l'abonnement qui est utilisé.
- Les données de travail (catalogue, vignettes, checkpoints) sont stockées hors de la photothèque :
  - macOS : `~/Library/Application Support/PhotoSift`
  - Linux : `~/.local/share/photosift`
  - Windows : `%LOCALAPPDATA%\PhotoSift`
  - ou bien `PHOTOSIFT_HOME` si la variable est définie.

## Développement

```bash
make check
```

```bash
make test-claude
```

`make check` lance ruff et pytest, sans aucun appel à Claude. `make test-claude` vérifie en plus de vrais verdicts
via votre abonnement (un seul appel).

```
src/photosift/
  graph.py       LangGraph : backup → explore → analyse → duplicates → vision → organise → review ⏸ → apply
  pipeline.py    le contenu de chaque étape, apply/undo
  jobs.py        jobs en arrière-plan, progression, reprise après arrêt (checkpoint SQLite)
  catalog.py     catalogue SQLite par job (l'état LangGraph reste léger, même avec 50 000 photos)
  vision.py      Claude Agent SDK : lots d'images, sortie JSON structurée
  heuristics.py  captures, netteté, images uniformes, dHash
  media.py       EXIF/HEIC, dates, ffprobe/ffmpeg pour les vidéos
  sources.py     dossier local ou partage SMB direct (smbprotocol), sélecteur de dossiers
  backup.py      zip / 7z, vérification, espace disque
  server.py      API FastAPI + app web statique (web/, sans étape de build)
  cli.py         photosift [serve|login|status|scan]
```

Le nœud `review` met le graphe en pause avec `interrupt()`. Les choix de l'utilisateur sont écrits dans le catalogue,
et `Command(resume=…)` indique seulement comment les appliquer. Un job arrêté ou interrompu par un redémarrage reprend
à l'étape où il était.

Mode terminal :

```bash
uv run photosift scan ~/Pictures/Export --backup 7z --vision uncertain
```

Il affiche la proposition en JSON. Rien n'est appliqué sans `--apply` (mode corbeille).
