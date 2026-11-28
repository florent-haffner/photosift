# Analyse : le modèle d'images local sur le GPU du Mac, en Rust

Novembre 2026, Mac M5 Pro. Le problème : en Rust, le pré-tri SigLIP n'atteignait pas la vitesse de la version Python
(PyTorch sur MPS). Cette note mesure les options possibles en Rust et dit lesquelles valent l'effort.

## Résumé

- **Fait** : le modèle ONNX en **fp16** sur **WebGPU** atteint **105 images/s**, contre 58 en fp32, pour un résultat
  identique au modèle de référence (cosinus 0,9999). C'est le même code sur macOS, Windows et Linux, et le
  téléchargement passe de 372 à 186 Mo.
- **Encore possible** : PyTorch sur MPS reste plus rapide (147 images/s en fp32, 439 en fp16). Pour s'en approcher en
  Rust, il faut parler directement au GPU d'Apple : MLX (`mlx-rs`), MPSGraph ou Core ML. Chaque option demande un à
  quatre jours de travail et ne profite qu'au Mac.
- **Recommandation** : ne pas aller plus loin pour l'instant. À 105 images/s, le pré-tri de 100 000 photos prend
  environ 16 minutes, alors que Claude en prend plusieurs heures. Si le besoin apparaît, MLX est la piste la plus
  rentable.

## Mesures

SigLIP base (patch 16, 224 px), lots de 32 images, Mac M5 Pro (18 cœurs). « Modèle seul » exclut la préparation des
images (redimensionnement à 224 px), qui se fait désormais sur tous les cœurs.

| Moteur | Langage | fp32 | fp16 | Fidélité (cosinus avec la référence) |
|---|---|---|---|---|
| PyTorch, MPS (référence 0.2) | Python | 147 | **439** | référence |
| **ONNX Runtime, WebGPU (Metal)** | Rust, **en place** | 58 | **105** | 0,9999 |
| candle, Metal (prototype) | Rust | 70 à 73 | 74 à 76 | 1,0000 |
| candle, Metal + attention fusionnée (`sdpa`) | Rust | 73 | 76 | 1,0000 |
| ONNX Runtime, CPU 18 cœurs | Rust | 41 | 24 | 0,98+ |
| ONNX Runtime, CPU, int8 | Rust | 55 | — | 0,90 (écarté) |
| ONNX Runtime, CoreML | Rust | échec | — | — |

Ce que disent ces chiffres :
- **Le goulot est le calcul matriciel sur le GPU.** Avec un seul cœur CPU, WebGPU garde la même vitesse : le GPU fait
  bien le travail. Préparer les images en parallèle n'a rien changé pour WebGPU. candle, autre implémentation
  complète, plafonne au même niveau.
- **PyTorch passe par MPSGraph**, la bibliothèque d'Apple. Ses multiplications de matrices sont réglées à la main pour
  chaque génération de puce, et la demi-précision y est très rapide. Ni WebGPU (Dawn) ni candle n'utilisent ces
  routines : ils écrivent leurs propres shaders.
- **La demi-précision** double la vitesse sous WebGPU et la triple sous MPS, sans perte mesurable pour ce tri.
- **CoreML refuse l'export ONNX actuel.** Le format MLProgram bute d'abord sur une convolution sans `pads` explicite ;
  corrigée, il bute sur les formes dynamiques, même avec une taille de lot fixée. Le format NeuralNetwork échoue sur
  la tête d'attention.

## Options en Rust pour aller plus loin

| Option | Comment | Gain attendu sur Mac | Effort | Risques |
|---|---|---|---|---|
| **A. MLX via `mlx-rs`** | Réécrire l'encodeur ViT (une trentaine de couches : linéaires, LayerNorm, GELU, attention, tête d'attention) avec les modules `mlx-rs`, et charger les poids `safetensors` de Hugging Face. MLX est la bibliothèque d'Apple pour ses GPU | Probablement comparable à MPS en fp16, soit 300 à 450 images/s | 1 à 2 jours | Compilation de MLX (C++ et shaders Metal) dans la CI macOS ; seulement sur Mac ; vérifier la fidélité |
| **B. MPSGraph via `objc2`** | Construire le même graphe avec les liaisons `objc2-metal-performance-shaders-graph` : c'est ce que fait PyTorch | Comme PyTorch (147 fp32, environ 440 fp16) | 3 à 4 jours | API Objective-C verbeuse, beaucoup de code de liaison ; seulement sur Mac |
| **C. Core ML via `objc2-core-ml`** | Convertir le modèle une fois avec coremltools (Python, côté développement, comme `scripts/siglip_classes.py`) en `.mlpackage`, puis l'exécuter en Rust. Core ML choisit GPU ou Neural Engine | Potentiellement le plus rapide, et le plus économe en énergie (Neural Engine) | 1 à 2 jours | Le modèle converti doit être hébergé publiquement (dépôt privé) ou embarqué dans l'app (+180 Mo) ; le modèle n'existe qu'au format Apple |
| D. Réparer l'export pour le CoreML d'ONNX Runtime | Réexporter le modèle à formes statiques, contourner les opérateurs refusés | Incertain | 1 jour, avec un résultat incertain | Déjà deux essais infructueux ; la couverture de CoreML par ONNX Runtime reste partielle pour les transformers |
| E. Améliorer candle | Optimiser ses multiplications de matrices Metal | Incertain | Long | Travail sur une bibliothèque tierce |

Toutes ces options ne concernent que le Mac. Sous Windows et Linux, WebGPU (Direct3D 12, Vulkan) reste le chemin
commun ; CUDA et DirectML sont disponibles en option si la 2080 Ti s'y montre nettement plus rapide.

## Recommandation

1. **Garder WebGPU fp16 comme chemin unique** : c'est fait. 105 images/s sur Mac, et probablement davantage sur la
   2080 Ti, très à l'aise en demi-précision. À mesurer.
2. **Ne pas lancer A, B ou C maintenant.** Passer de 16 à environ 4 minutes de pré-tri sur 100 000 photos ne change
   rien à l'expérience tant que Claude prend des heures. Le levier le plus fort reste de **réduire les appels à
   Claude** : la tête apprise tranche déjà 31 % des photos de la photothèque de test.
3. **Si le Mac devient le goulot** (par exemple en mode « local uniquement » sur une très grosse photothèque) :
   choisir **A (MLX)**. Il offre le meilleur rapport gain sur effort, et le code reste en Rust. Le brancher comme
   moteur macOS derrière la même interface `Embedder`, et garder WebGPU en repli.

## Reproduire

- Moteur en place : `cargo run --release --features webgpu --example bench -p photosift-core -- <dossier de JPEG>`
  (`PHOTOSIFT_GPU=off` pour le CPU).
- Fidélité : `make test-gpu`.
- Le prototype candle n'est pas versionné : une quarantaine de lignes autour de
  `candle_transformers::models::siglip::VisionModel`, avec les poids `google/siglip-base-patch16-224`.
