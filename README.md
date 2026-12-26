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
| 4 | Pads au clavier / MIDI, enregistrement, formats MP3/FLAC/AIFF, app Mac | fait |
| 5 | Séquenceur complet : 99 séquences, mode Song, quantification, Note Repeat, vélocité, sortie MIDI, projets | fait |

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
  **Molette** sur un coup : change sa vélocité (la barre blanche dans la case la montre).
- **Touches de transport** façon MPC : REC, STOP, PLAY, PAUSE, avec une LED au-dessus de chacune.
  PAUSE fige la lecture et PLAY repart du même endroit ; STOP revient au début.
  **Espace** : lecture / arrêt. Un trait blanc suit la lecture, la grille défile toute seule.
- **Écran LCD** : séquence, mesure, tempo, swing et état du transport.
- **Skin** : gris anthracite ou noir, au choix en haut de la fenêtre (gardé d'une session à l'autre).
- **Tempo**, **Swing** (50 à 75 %).
- **Séquences** : jusqu'à 99, chacune de 1 à 64 mesures (en allongeant, le contenu est recopié).
  ＋ crée une séquence vide, ⧉ copie la séquence courante ; le nom est modifiable.
- **Quantif.** : grille d'enregistrement et d'affichage (1/8, 1/8 T, 1/16, 1/16 T, 1/32) ou **Aucune** :
  les coups sont alors gardés au tick près (96 par noire), marqués d'un trait bleu dans la case.
  **Quantifier** cale après coup toute la séquence sur la grille choisie.
- **Vélocité** : force des coups posés à la souris et joués au clavier.
- **🔁 Note Repeat** : tant qu'un pad est tenu (touche, clic maintenu ou contrôleur MIDI), il se répète
  au rythme choisi (1/8 à 1/32, triolets compris), calé sur le tempo et le swing. Avec ● Rec, les coups s'inscrivent.
- **Mode Song** : enchaîne les séquences dans l'ordre de l'onglet 🎼 Song (chaque étape = une séquence × N fois).
- **Machine** : Akai MPC60, E-mu SP-1200, Akai MPC3000 ou Neutre. Choisir une machine applique d'office son son, sa polyphonie et son horloge (résolution, valeurs de swing). « Neutre » = son d'origine, sans coloration. Voir [docs/machines.md](docs/machines.md).
- Bouton numéroté : écouter le pad. Bouton avec le nom : charger un autre WAV sur ce pad.
- **Pads au clavier** (positions 4 × 4 comme sur la machine) : `W X C V` = pads 1–4, `Q S D F` = 5–8, `A Z E R` = 9–12, `1 2 3 4` = 13–16 (clavier AZERTY).
- **16 HAUTEURS** : le son du pad choisi se joue comme un clavier sur les 16 pads (un demi-ton par pad, octave réglable) ou sur un clavier MIDI ; les notes enregistrées gardent leur hauteur.
- **Contrôleur MIDI** : branché avant le lancement, ses notes 36 à 51 jouent les pads 1 à 16.
- **REC** pendant la lecture : les pads joués s'inscrivent dans la séquence qui joue, selon la quantification.
- **Projet** (`.mpcproj`, ⌘S) : séquences, song, tempo, swing, réglages des pads et effets, et l'emplacement des sons.
  Les sons enregistrés dans l'app sont copiés en WAV dans un dossier `<projet>_sons` à côté du fichier.
- **Charger un kit** (dossier de sons), **Exporter l'audio** en WAV, AIFF, FLAC ou MP3 320 kb/s
  (la boucle 4 fois, ou le morceau entier en mode Song), **Grille texte** (format ci-dessous) pour la séquence courante.
- Sons acceptés : WAV, AIFF, MP3, FLAC, OGG, M4A/AAC.
- Cliquez sur le **nom d'un pad** pour l'ouvrir dans l'éditeur en bas de la fenêtre :
  - **〰 Sample** : forme d'onde, marqueurs DÉBUT (vert) et FIN (rouge) à glisser, mode **Boucle**,
    **découpage** de la zone en 2, 4, 8 ou 16 tranches égales ou **aux attaques** (une tranche par coup) ;
    les tranches vont sur le pad choisi et les suivants. Au-dessus de la forme d'onde, le **tempo du son**
    (BPM détecté, fiabilité, ×2 / ÷2) et un bouton pour l'**appliquer au projet**.
  - **🎚 Filtre & mix** : volume, panoramique, filtre passe-bas / passe-haut / passe-bande avec résonance,
    envois vers la réverbération et le delay.
  - **✨ Effets** : réverbération (taille, amortissement, niveau) et delay ping-pong calé sur le tempo.
  - **🎙 Enregistrer** : enregistre une entrée audio sur le pad, avec départ automatique au-dessus d'un seuil.
  - **🎼 Song** : liste des étapes (séquence, nombre de répétitions, ordre), durée totale.
  - **🎹 MIDI** : contrôleurs détectés et choix de la **sortie MIDI** : chaque coup joué part sur le canal 10,
    notes 36 à 51, pour piloter une autre machine ou un logiciel.

### Enregistrer le son du Mac (navigateur, lecteur…)

Avec macOS 14.6 ou plus récent, choisissez l'entrée **🔊 Son du Mac** dans l'onglet 🎙 : l'app enregistre tout
ce que joue le Mac, sans rien installer (le son continue de sortir des haut-parleurs). La première fois, macOS
demande l'autorisation « Enregistrement audio du système » (Réglages Système › Confidentialité et sécurité).

Sur un macOS plus ancien :

1. Installez [BlackHole 2ch](https://github.com/ExistentialAudio/BlackHole) (gratuit).
2. Ouvrez **Configuration audio et MIDI**, cliquez sur **+** › **Créer un périphérique à sorties multiples**,
   cochez vos haut-parleurs (ou casque) et **BlackHole 2ch**.
3. Choisissez ce périphérique comme sortie du Mac (menu Son).
4. Dans l'onglet 🎙 de l'app, choisissez **BlackHole 2ch** comme entrée.

## Application Mac

Le workflow GitHub « App Mac » construit à chaque envoi un `.dmg` pour Mac Apple Silicon (M1, M2, M3…), téléchargeable
dans l'onglet **Actions** du dépôt (ou dans **Releases** pour les versions `v*`). Sur un Mac, on peut aussi
lancer `packaging/macos/build-dmg.sh`.

L'app n'est pas signée par Apple : au premier lancement, faites **clic droit › Ouvrir**, puis **Ouvrir**.

### Mises à jour automatiques

Chaque fusion dans `main` publie une nouvelle version dans **Releases** (`v0.1.1`, `v0.1.2`…), avec le `.dmg`
et `MPC-Sampler-mac.zip`. Pour passer à `0.2.0`, changez `version` dans `Cargo.toml`.

Au démarrage, l'app compare sa version (affichée en bas à droite de la fenêtre et dans le titre) à la dernière
publiée. Si elle est plus récente, une fenêtre propose **Mettre à jour et relancer** : l'app télécharge la
nouvelle version, remplace « MPC Sampler.app » sur place et redémarre. Le téléchargement se fait sans
quarantaine, donc pas de nouvelle alerte « Ouvrir quand même ». Le bouton ⟳ en bas à droite relance la recherche.
L'app doit être dans le dossier **Applications** (pas lancée directement depuis le `.dmg`).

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

# Tempo (BPM) d'un ou plusieurs fichiers
cargo run --release -- bpm ma-boucle.wav autre-boucle.mp3

# Autotune d'une voix (tonalité devinée si absente ; --vitesse 0 = effet robot)
cargo run --release -- autotune voix.wav voix-juste.wav --tonalite la --gamme mineur --vitesse 20

# Ramener un son sur le tempo et la tonalité d'un autre (la référence, qui ne change pas)
cargo run --release -- harmoniser reference.wav autre-son.wav autre-son-harmonise.wav

# Comparer les machines
cargo run --release -- render sp1200.wav --pattern examples/boom-bap.txt --machine sp1200
cargo run --release -- render mpc3000.wav --pattern examples/boom-bap.txt --machine mpc3000

# Appliquer la couleur à un seul fichier
cargo run --release -- process mon-sample.wav mon-sample-mpc.wav --drive 0.3 --mu 24
```

### Séparation en stems (en cours d'intégration)

Avec la fonctionnalité `stems`, un morceau est séparé en 4 fichiers : voix, batterie, basse et
autres, par HT-Demucs v4 (licence MIT) via ONNX Runtime, accéléré par Core ML sur Mac
(environ 12 s par minute de musique sur un M3 Pro, 4 à 5 Go de mémoire).
Le modèle (~200 Mo) est téléchargé au premier usage puis gardé en cache.

```sh
cargo run --release --features stems -- stems mon-morceau.mp3            # crée « mon-morceau - stems/ » à côté
cargo test --no-default-features --features stems-mock --test stems_mock # test sans modèle ni Internet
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
| `--machine` | – | `mpc60`, `sp1200` ou `mpc3000` : préréglage complet (son, polyphonie, horloge), remplace les options ci-dessus |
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

- `src/stems.rs` (feature `stems`) : séparation voix / batterie / basse / autres, téléchargement du modèle, avancement.
- `src/dsp.rs` : saturation, rééchantillonnage sinc fenêtré (filtres intégrés), quantification loi µ.
  La couleur est calculée une fois au chargement de chaque sample.
- `src/sequencer.rs` : horloge 96 PPQN, swing (seule la 2e double-croche de chaque croche est retardée), grille.
- `src/engine.rs` : 16 pads, 16 voix avec vol de la plus ancienne, transport. Les commandes arrivent par une
  file sans verrou (`rtrb`) pour ne jamais bloquer le thread audio.
- `src/audio.rs` : sortie cpal (feature `playback`, active par défaut).

Tests : `cargo test`.
