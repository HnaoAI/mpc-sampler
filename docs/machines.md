# Les trois machines : fiche technique

Le sampler peut prendre le son **et** l'horloge de trois machines. Le choix se fait dans la barre
du haut (menu « Machine »), en ligne de commande (`--machine mpc60|sp1200|mpc3000|neutre`) et il est
enregistré dans le projet (`.mpcproj`). La machine « Neutre » ne colore pas le son (son d'origine,
32 voix, 96 PPQN, lecture interpolée) ; elle remplace l'ancienne case « Couleur » décochée.

| | Akai MPC60 / MPC60 II | E-mu SP-1200 | Akai MPC3000 |
| --- | --- | --- | --- |
| Année | 1988 / 1991 | 1987 | 1994 |
| Échantillonnage | 40 kHz | 26,04 kHz | 44,1 kHz |
| Convertisseur | 12 bits **non linéaire** | 12 bits **linéaire** | 16 bits linéaire |
| Anti-repliement | filtres raides (~18 kHz) | filtre d'entrée doux : **repliement** audible | filtres raides |
| Changement de hauteur | – | sans interpolation (« drop-sample ») | – |
| Filtres de sortie | – | analogiques : SSM2044 dynamiques (voies 1-2), fixes (3-6), aucun (7-8) | filtre résonant 12 dB/oct par voix (numérique) |
| Polyphonie | 16 voix | 8 voix | 32 voix |
| Mémoire | 13 s (26 s étendue) | 10 s au total, 2,5 s max par son | 21,9 s (2 Mo) à 188 s (16 Mo) |
| Résolution du séquenceur | 96 PPQN | 24 positions par noire en enregistrement (« HiRes » = triolets de 1/64) | 96 PPQN |
| Swing | 50 à 75 % | 50, 54, 58, 63, 67 ou 71 % | 50 à 75 % (66 % = triolet) |
| Tempo | 30 à 300 BPM | 40 à 240 BPM, au 1/10 | 30 à 300 BPM, au 1/10 |

## Ce que fait l'application pour chaque machine

**MPC60** : inchangé (saturation douce, 40 kHz, 12 bits par loi µ, filtres à 18 kHz).

**SP-1200**
- Filtre d'entrée doux à 16 kHz (2 pôles), au-dessus du Nyquist de 13 kHz : les aigus se replient.
- Passage à 26 040 Hz sans interpolation, quantification 12 bits linéaire.
- Retour au taux de la carte son en marches d'escalier, puis passe-bas analogique 4 pôles à 11 kHz
  (approché : les coupures des filtres d'origine ne sont pas publiées).
- 8 voix : un 9e coup coupe le plus ancien.
- Horloge : les notes sont ramenées sur la grille de 24 positions par noire, et le swing ne prend
  que les six valeurs de la machine. À 96 PPQN, ces valeurs tombent pile sur 24, 26, 28, 30, 32 et
  34 ticks après la croche, ce qui confirme qu'elles sont des pas de 2 ticks.

**MPC3000**
- 16 bits linéaires à 44,1 kHz : propre, pas de grain.
- Étage de sortie légèrement saturé et passe-bas 2 pôles à 20 kHz (le « chaud » souvent cité ;
  non documenté par Akai, approché).
- 32 voix, 96 PPQN, swing 50–75 % comme la MPC60 (même concepteur, Roger Linn).
- Le filtre résonant par voix correspond au filtre par pad déjà présent dans l'onglet du pad.

## Accord des pads

Chaque pad a un réglage « Accord » de -24 à +24 demi-tons : le son est relu plus vite ou plus
lentement, comme sur les machines d'origine (il change aussi de durée). En MPC60 et MPC3000 la
lecture interpole entre les échantillons ; en SP-1200 elle n'interpole pas (« drop-sample »),
ce qui donne le grain et le repliement typiques d'un son accordé vers le grave ou l'aigu.

## Ce qui n'est pas reproduit

- Les 8 sorties séparées et leurs filtres différents selon la voie : un seul filtre de sortie est
  appliqué à tous les pads du SP-1200.
- Le filtre dynamique SSM2044 du SP-1200 (dont la coupure suit le temps) : remplacé par un filtre fixe.

## Sources

- SP-1200 Owner's Manual (E-mu, Craig Anderton) :
  https://archive.org/stream/synthmanual-emu-sp-1200-owners-manual/emusp-1200ownersmanual_djvu.txt
- Rossum Electro-Music, SP-1200 : https://www.rossum-electro.com/pages/education-sp-1200
- Wikipédia, E-mu SP-1200 : https://en.wikipedia.org/wiki/E-mu_SP-1200
- Sound On Sound, test de la MPC3000 : https://www.soundonsound.com/reviews/akai-mpc3000
- Manuel de la MPC3000, chapitre 3 (Timing Correct, swing) :
  https://www.manualslib.com/manual/207365/Akai-Mpc-3000.html?page=63
- Vintage Synth Explorer, MPC3000 : https://www.vintagesynth.com/akai/mpc3000
