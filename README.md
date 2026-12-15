# mpc-sampler

Sampler desktop en Rust qui cherche à retrouver le son des boîtes à rythmes échantillonneuses
de la fin des années 80 : conversion 12 bits non linéaire à 40 kHz, filtres à ~18 kHz,
séquenceur 96 PPQN avec swing de 50 à 75 %.

![Capture de l'application](docs/capture.png)

Fiche technique et sources : voir le document « Fiche technique : son MPC60 et pile Rust » du projet.

## État

| Étape | Contenu | État |
| --- | --- | --- |
| 1 | Fiche son + pile technique | fait |
| 2 | Moteur sonore : samples, couleur 12 bits, voix, horloge 96 PPQN, swing | fait |
| 3 | Interface graphique (egui) : grille de pas, boucles, tempo, swing | fait |
| 4 | Pads au clavier / MIDI, enregistrement, formats MP3/FLAC/AIFF, app Mac | en cours |

## Installation

1. Installer Rust : <https://rustup.rs>
2. Linux uniquement : `sudo apt install libasound2-dev pkg-config libxkbcommon-x11-0 libgl1`
3. Dans ce dossier : `cargo build --release`

## L'application

```sh
cargo run --release
```

La fenêtre s'ouvre avec le kit de batterie acoustique et une boucle d'exemple.

- **Clic** sur une case : pose ou enlève un coup. **Clic droit** (ou Maj + clic) : accent.
- **Espace** ou ▶ : lecture / arrêt. La case jouée est entourée en blanc.
- **Tempo**, **Swing** (50 à 75 %), **Mesures** (1 à 4 ; en allongeant, la boucle est recopiée).
- **Couleur MPC** : active ou coupe le son 12 bits / 40 kHz pour comparer.
- Bouton numéroté : écouter le pad. Bouton avec le nom : charger un autre WAV sur ce pad.
- **Pads au clavier** (positions 4 × 4 comme sur la machine) : `W X C V` = pads 1–4, `Q S D F` = 5–8, `A Z E R` = 9–12, `1 2 3 4` = 13–16 (clavier AZERTY).
- **Contrôleur MIDI** : branché avant le lancement, ses notes 36 à 51 jouent les pads 1 à 16.
- **● Rec** pendant la lecture : les pads joués s'inscrivent dans la grille, calés sur la double-croche la plus proche.
- **Ouvrir / Enregistrer la grille** (format texte ci-dessous), **Charger un kit** (dossier de sons), **Exporter** la boucle (4 tours) en WAV, AIFF, FLAC ou MP3 320 kb/s.
- Sons acceptés : WAV, AIFF, MP3, FLAC, OGG, M4A/AAC.

## Ligne de commande

```sh
# Écouter la boucle de démo (batterie synthétique) sur la carte son
cargo run --release -- play

# Écouter la boucle avec le kit de vraie batterie fourni (samples CC0)
cargo run --release -- play --kit examples/kit-acoustique --pattern examples/acoustique.txt --bpm 92 --swing 60

# Avec vos samples et votre grille
cargo run --release -- play --kit ./mes-samples --pattern examples/boom-bap.txt --bpm 92 --swing 62

# Comparer avec / sans la couleur MPC (l'extension choisit le format : .wav, .aiff, .flac, .mp3)
cargo run --release -- render avec.wav --pattern examples/boom-bap.txt
cargo run --release -- render sans.wav --pattern examples/boom-bap.txt --clean

# Appliquer la couleur à un seul fichier
cargo run --release -- process mon-sample.wav mon-sample-mpc.wav --drive 0.3 --mu 24
```

Le dossier `--kit` est lu par ordre alphabétique : nommez les fichiers `01_kick.wav`, `02_snare.wav`, etc.
Les fichiers vont sur les pads 1 à 16 dans cet ordre.

### Réglages de la couleur

| Option | Défaut | Effet |
| --- | --- | --- |
| `--rate` | 40000 | Fréquence d'échantillonnage simulée (Hz) |
| `--bits` | 12 | Résolution simulée |
| `--mu` | 24 | Courbe non linéaire ; 0 = linéaire. La vraie courbe n'est pas publiée : à régler à l'oreille |
| `--drive` | 0.15 | Saturation de l'étage d'entrée |
| `--cutoff` | 18000 | Coupure des filtres d'entrée et de sortie (Hz) |
| `--clean` | – | Désactive tout le traitement |

### Format de grille

Une ligne par piste : le numéro de pad (1 à 16), puis un caractère par double-croche.
`x` = coup, `X` = accent, `.` = silence ; espaces et `|` ignorés, `#` = commentaire.
16 pas = 1 mesure ; la boucle fait autant de mesures que la ligne la plus longue.

```text
1  x . . . . . . x . . x . . . . .
2  . . . . X . . . . . . . X . . x
3  x . x x x . x . x . x x x . x .
```

## Architecture

- `src/dsp.rs` : saturation, rééchantillonnage sinc fenêtré (filtres intégrés), quantification loi µ.
  La couleur est calculée une fois au chargement de chaque sample.
- `src/sequencer.rs` : horloge 96 PPQN, swing (seule la 2e double-croche de chaque croche est retardée), grille.
- `src/engine.rs` : 16 pads, 16 voix avec vol de la plus ancienne, transport. Les commandes arrivent par une
  file sans verrou (`rtrb`) pour ne jamais bloquer le thread audio.
- `src/audio.rs` : sortie cpal (feature `playback`, active par défaut).

Tests : `cargo test`.
