# Stratégies pour réduire une photothèque

Ce document suit ce que PhotoSift sait déjà faire, les quick wins intégrés, et les pistes encore à explorer. Il est
à mettre à jour à chaque nouvelle stratégie.

Chaque stratégie produit une **suggestion** : garder, supprimer ou vérifier. Rien ne bouge avant ta revue, et
l'application reste annulable.

- **Garde-fous communs**
  - Une suppression proposée avec une confiance inférieure à 0,6 passe en « à vérifier ».
  - La politique est réglable par type de photo.
  - Les photos gardées contre la suggestion le restent aux tris suivants.
- **Légende des tableaux**
  - Gain : nombre de fichiers ou octets récupérables.
  - Risque : probabilité de proposer la suppression d'une photo qui compte.
  - Effort : coût de développement.

## 1. Déjà en place

| Stratégie | Détection | Par défaut | Limites connues |
|---|---|---|---|
| Captures d'écran | Nom (FR, EN, DE, ES, IT, CN, JP), marqueur iOS/macOS, taille d'écran exacte sans données d'appareil, puis Claude | Supprimer | Une capture renommée et sans métadonnées dépend de Claude seul |
| Enregistrements d'écran | Nom du fichier, image vue par Claude | Supprimer | |
| Photos d'écran | Claude (moiré, reflets, cadre) | Supprimer | En mode « seulement les douteuses », une photo d'appareil nette n'est pas montrée à Claude |
| Photos floues | Netteté des zones les plus nettes (le bokeh n'est pas pénalisé), puis Claude | Supprimer | Si Claude dit flou mais que les pixels sont très nets, la photo passe en « à vérifier » |
| Photos ratées | Image presque uniforme, puis Claude | Supprimer | |
| Copies exactes | Empreinte SHA-1, dans toute la photothèque | Supprimer la copie | L'original est préféré à une copie rangée dans un dossier « Backup » |
| Rafales presque identiques | dHash proche, 15 min d'écart maximum | Supprimer sauf la meilleure | Meilleure = netteté × résolution, sans juger les yeux ou le sourire |
| Documents à archiver | Claude (identité, contrat, ordonnance…) | À vérifier | |
| Mèmes, images reçues | Claude | À vérifier | |
| Paires RAW + JPEG | Même dossier, même nom | Jugées ensemble | Protège, ne réduit rien |
| Entretien régulier | Mémoire par photothèque : analyses, verdicts Claude, choix de l'utilisateur | | Un nouveau tri ne traite que les nouveautés |

## 2. Quick wins intégrés (novembre 2026)

| Quick win | Ce qui change | Par défaut |
|---|---|---|
| **Tous les cœurs** | L'analyse utilise autant de threads que de cœurs (32 au maximum) au lieu de 6 | |
| **JPEG décodés en taille réduite** | Mise à l'échelle DCT (1/2, 1/4, 1/8) jusqu'à 1 280 px minimum ; la taille d'origine reste celle affichée | |
| **Live Photos** | Le `.MOV` voisin d'une photo de même nom suit son sort : supprimé avec elle ; si elle est gardée, la politique `live_motion` décide | Garder. Passer `live_motion` à « supprimer » pour ne garder que les photos fixes |
| **Vidéos accidentelles** | Moins de 1,5 s, ou première image noire ou masquée. Un verdict « ratée » de Claude ne supprime jamais une vidéo seul, car il n'en voit qu'une image | À vérifier |
| **Déchets techniques** | Fichiers vides, images de moins de 256 px (icônes, stickers, vignettes). Jamais envoyés à Claude, et jamais considérés comme la « meilleure version » d'un doublon | Supprimer |
| **Documents éphémères** | Claude distingue désormais `ephemeral` (ticket, place de parking, horaires, étiquette, tableau blanc) de `document` (identité, contrat, ordonnance) | À vérifier |
| **Images reçues** | Un dossier WhatsApp, Messenger, Telegram, Signal ou « reçu » est signalé à Claude comme indice | |

### Performance mesurée (M5 Pro, 18 cœurs, photos 12 MP)

| | Avant | Après |
|---|---|---|
| JPEG, par photo, 1 cœur | 103 ms | **55 ms** |
| JPEG seuls, 18 cœurs | 86 photos/s | **151 photos/s** (100 000 en environ 11 min) |
| JPEG + HEIC mélangés, réglages par défaut | 11,7 photos/s | **26,5 photos/s** |
| HEIC seuls | 16 photos/s | 16,6 photos/s (le décodage HEIC reste le goulot local) |

Version Rust 0.3, mêmes photos de test (fichiers 12 MP synthétiques, temps total de la commande `scan`, démarrage
compris) :

| | Python 0.2 | Rust 0.3 |
|---|---|---|
| 960 JPEG | 5,6 s | **5,1 s** (décodage seul : 263 photos/s, 46 ms par photo sur 1 cœur) |
| 120 HEIC | 7,2 s | **2,6 s** (ImageIO, décodeur matériel d'Apple) |
| Démarrage | environ 1 s (imports) | instantané |

Pour 100 000 photos, le poste dominant reste Claude : environ 8 h en mode « chaque photo ».

## 2 bis. Pré-tri local sur GPU (novembre 2026)

Le but est d'envoyer à Claude seulement les photos douteuses. C'est une cascade aux règles explicites :

| Niveau | Outil | Ce qu'il a le droit de décider seul |
|---|---|---|
| 1 | **SigLIP** (base, patch 16, 224 px ; encodeur d'images ONNX de 372 Mo) sur le GPU par WebGPU (Metal, Direct3D 12, Vulkan), CPU sinon | « Photo ordinaire → garder » et « capture d'écran », au-delà d'un seuil, et seulement pour les photos que l'analyse locale n'a pas déjà signalées (floue, ratée, doublon, fichier inutile…) |
| 2 | **VLM local** via Ollama, facultatif (ex. Qwen 3.6 27B sur le Mac) | Une catégorie, seulement si elle **concorde** avec la meilleure hypothèse du niveau 1 |
| 3 | **Claude** | Tout le reste, et c'est lui qui fournit les verdicts d'apprentissage |

- **Apprentissage** : dès qu'une photothèque a au moins 150 verdicts de Claude, une régression logistique apprise sur
  leurs embeddings remplace le zéro-shot. Ses seuils sont recalibrés en validation croisée pour atteindre 99 %
  d'accord avec Claude ; si ce n'est pas atteignable, le niveau 1 ne décide plus rien seul. Seuls les verdicts de
  Claude servent à l'entraînement, jamais les décisions locales.
- **Cache** : les embeddings sont gardés par empreinte dans la mémoire de la photothèque.
- **Visibilité** : la revue indique « Pré-tri local » au lieu de « Claude » pour les verdicts locaux.
- **Calibration** : `make calibrate DIR=… N=1500`. La commande ne modifie rien. Elle fait juger un échantillon
  par Claude, puis compare le zéro-shot et la tête apprise : part décidée seule, accord avec Claude, seuils.

Mesures sur le M5 Pro :

| | Résultat |
|---|---|
| SigLIP, version Python 0.2 (PyTorch, GPU MPS, fp32) | 145 images/s (100 000 en environ 12 min) |
| SigLIP, version Rust 0.3, CPU 18 cœurs (ONNX Runtime 1.31, fp32) | 39 à 42 images/s |
| SigLIP, version Rust 0.3, **GPU par WebGPU (Metal)** | **55 à 59 images/s** (100 000 en environ 30 min), le même avec un seul cœur CPU : le GPU fait le calcul. CoreML refuse ce modèle ; la version int8 s'écarte trop du modèle de référence |
| SigLIP zéro-shot, 61 images (démo + photos d'exemple macOS) | 21 justes sur 61 : captures, photo d'écran, ticket et mème justes ; photos ordinaires souvent prises pour des photos d'écran. **Aucune n'atteint le seuil pour décider seule**, donc pas de risque, mais pas de gain non plus sans apprentissage |
| Qwen 3.6 27B (Ollama), par image | 0,8 à 1 s (environ 28 h pour 100 000 : trop lent comme premier filtre, utile en niveau 2) |
| Cascade complète sur la démo, avec Qwen | 7 des 22 photos examinables tranchées en local, toutes correctement ; le reste est passé par Claude |

**Calibration sur la photothèque de test** (28/11/2026, version 0.3, `make samples` puis `make calibrate`) : 335
fichiers libres de droits (Openverse, raw.pixls.us), dont 312 jugés par Claude (229 photos, 25 captures, 21
documents, 15 notes éphémères, 15 mèmes, 6 photos d'écran, 1 ratée).

| | Tranche seul | Accord avec Claude sur ces photos | Exactitude globale |
|---|---|---|---|
| Zéro-shot, seuil « photo » 0,90 | 16,7 % | 96,2 % (2 erreurs, toutes « photo » au lieu de photo d'écran ou de mème : la photo aurait été gardée) | 56 % |
| Zéro-shot, seuil « photo » **0,95** (nouveau défaut) | 10,9 % | 100 % | |
| Tête apprise sur ces 312 verdicts (validation croisée) | **31,4 %** | 100 % ; les captures ne sont jamais tranchées seules (seuil inatteignable) | 85 % |

Conclusion : sans apprentissage, le pré-tri économise environ 1 appel Claude sur 10 ; après un premier tri d'une
photothèque, environ 1 sur 3. Une vraie photothèque, avec beaucoup plus de photos ordinaires, devrait faire mieux.
Reste à le vérifier sur des photos personnelles.

## 3. À explorer

Classées par intérêt estimé. Les gains sont des ordres de grandeur ; une page de diagnostic (point 1) les mesurerait
sur une vraie photothèque.

| # | Piste | Gain | Risque | Effort | Notes |
|---|---|---|---|---|---|
| 1 | **Diagnostic sans modification** : Go et nombre de fichiers récupérables par stratégie, avant d'activer quoi que ce soit | Aide à décider | Nul | Moyen | Premier écran naturel d'une console d'admin |
| 2 | **Doublons recompressés partout** : empreintes perceptuelles indexées sur toute la photothèque, sans fenêtre de temps, confirmées par une 2ᵉ mesure ; dossiers WhatsApp « Sent » en priorité | Élevé | Faible | Faible à moyen : les embeddings SigLIP sont déjà calculés et mis en cache | Plus gros trou actuel : les copies WhatsApp ou exportées n'ont plus ni la même empreinte ni l'EXIF |
| 3 | **Rafales jugées par Claude** : les photos d'un même moment envoyées ensemble, Claude garde la ou les meilleures (yeux, bougé, cadrage) | Élevé | Moyen | Moyen | Toujours « à vérifier » |
| 4 | **Ré-encodage vidéo HEVC / AV1** | Le plus gros gain en octets (souvent 40 à 50 % sur les vidéos) | Moyen : qualité, date de création à préserver | Moyen | En option, original gardé jusqu'à validation |
| 5 | ~~Tri local sur GPU avant Claude~~ | | | | **En place** (section 2 bis), calibration sur vraie photothèque à faire |
| 6 | **HEIC plus rapide** : vignette intégrée au fichier pour les aperçus | Jusqu'à ×5 sur les photothèques iPhone | Nul | Faible à moyen | Le décodage matériel (ImageIO) est en place sur macOS depuis la 0.3 |
| 15 | **SigLIP plus rapide sur le GPU Apple** : WebGPU (en place) plafonne à environ 58 images/s ; un backend Metal natif (candle) pourrait approcher les 145 de PyTorch | ×2,5 sur Mac | Nul | Moyen | Faible intérêt : Claude reste le poste dominant (plusieurs heures pour 100 000 photos) |
| 7 | **Politique RAW** : ne garder que le JPEG des paires non retouchées ou non favorites (notes XMP) | Très élevé (25 à 60 Mo par RAW) | Moyen (préférence du photographe) | Moyen | |
| 8 | **Documents éphémères anciens** : proposer la suppression des `ephemeral` de plus de N mois | Moyen | Faible | Faible | Prolonge le quick win |
| 9 | **Motion Photos Android** (vidéo intégrée au JPEG Samsung / Pixel) | Moyen | Faible | Moyen | Pendant Android des Live Photos |
| 10 | **Bracketing HDR et sources de panorama** (EXIF : correction d'exposition, même seconde) | Faible | Faible | Moyen | Pour les photographes |
| 11 | **Archivage à froid** vers un autre disque plutôt que suppression | Allège la photothèque principale | Nul | Faible | Pour les indécis |
| 12 | **JPEG → JPEG XL sans perte** (environ 20 %, réversible au bit près) | Moyen | Compatibilité (Synology Photos ne lit pas le JXL) | Faible | À revoir quand le format sera mieux pris en charge |
| 13 | **« Photos faibles »** (note esthétique basse) | Moyen | Élevé, très subjectif | Faible | À réserver à un filtre de revue, jamais en automatique |
| 14 | **Mode copie de travail** : archiver, extraire ou cloner (APFS `cp -c`, reflink), trier la copie, puis remplacer ou publier | | Nul | Moyen | Flux souhaité ; il faut trancher ce que devient la copie triée |
