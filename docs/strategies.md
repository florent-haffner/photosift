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

Pour 100 000 photos, le poste dominant reste Claude : environ 8 h en mode « chaque photo ».

## 3. À explorer

Classées par intérêt estimé. Les gains sont des ordres de grandeur ; une page de diagnostic (point 1) les mesurerait
sur une vraie photothèque.

| # | Piste | Gain | Risque | Effort | Notes |
|---|---|---|---|---|---|
| 1 | **Diagnostic sans modification** : Go et nombre de fichiers récupérables par stratégie, avant d'activer quoi que ce soit | Aide à décider | Nul | Moyen | Premier écran naturel d'une console d'admin |
| 2 | **Doublons recompressés partout** : empreintes perceptuelles indexées sur toute la photothèque, sans fenêtre de temps, confirmées par une 2ᵉ mesure ; dossiers WhatsApp « Sent » en priorité | Élevé | Faible | Moyen | Plus gros trou actuel : les copies WhatsApp ou exportées n'ont plus ni la même empreinte ni l'EXIF |
| 3 | **Rafales jugées par Claude** : les photos d'un même moment envoyées ensemble, Claude garde la ou les meilleures (yeux, bougé, cadrage) | Élevé | Moyen | Moyen | Toujours « à vérifier » |
| 4 | **Ré-encodage vidéo HEVC / AV1** | Le plus gros gain en octets (souvent 40 à 50 % sur les vidéos) | Moyen : qualité, date de création à préserver | Moyen | En option, original gardé jusqu'à validation |
| 5 | **Tri local sur GPU avant Claude** (2080 Ti, M5 Pro) : petit modèle de vision ou embeddings CLIP, seuls les cas douteux partent chez Claude | Divise le temps Claude | Faible | Moyen | Le plus grand levier de vitesse globale |
| 6 | **HEIC plus rapide** : vignette intégrée au fichier pour les aperçus, décodage matériel (ImageIO sur macOS) | Jusqu'à ×5 sur les photothèques iPhone | Nul | Faible à moyen | Goulot local mesuré ci-dessus |
| 7 | **Politique RAW** : ne garder que le JPEG des paires non retouchées ou non favorites (notes XMP) | Très élevé (25 à 60 Mo par RAW) | Moyen (préférence du photographe) | Moyen | |
| 8 | **Documents éphémères anciens** : proposer la suppression des `ephemeral` de plus de N mois | Moyen | Faible | Faible | Prolonge le quick win |
| 9 | **Motion Photos Android** (vidéo intégrée au JPEG Samsung / Pixel) | Moyen | Faible | Moyen | Pendant Android des Live Photos |
| 10 | **Bracketing HDR et sources de panorama** (EXIF : correction d'exposition, même seconde) | Faible | Faible | Moyen | Pour les photographes |
| 11 | **Archivage à froid** vers un autre disque plutôt que suppression | Allège la photothèque principale | Nul | Faible | Pour les indécis |
| 12 | **JPEG → JPEG XL sans perte** (environ 20 %, réversible au bit près) | Moyen | Compatibilité (Synology Photos ne lit pas le JXL) | Faible | À revoir quand le format sera mieux pris en charge |
| 13 | **« Photos faibles »** (note esthétique basse) | Moyen | Élevé, très subjectif | Faible | À réserver à un filtre de revue, jamais en automatique |
| 14 | **Mode copie de travail** : archiver, extraire ou cloner (APFS `cp -c`, reflink), trier la copie, puis remplacer ou publier | | Nul | Moyen | Flux souhaité ; il faut trancher ce que devient la copie triée |
