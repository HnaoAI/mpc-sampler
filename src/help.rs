//! Section Aide : chapitres affichés dans la fenêtre « ❓ Aide ».
//!
//! Mise en forme minimale du texte : une ligne « # » = intertitre, « - » = puce,
//! « > » = astuce, « @ nom | légende » = capture d'écran (dossier assets/aide),
//! ligne vide = nouveau paragraphe.

use eframe::egui;

pub struct Chapter {
    pub title: &'static str,
    pub body: &'static str,
}

pub const CHAPTERS: &[Chapter] = &[
    Chapter {
        title: "1. Prise en main",
        body: "Faire tourner une boucle en une minute.

# Au lancement
Un kit de batterie acoustique est déjà chargé : chaque ligne du séquenceur est un son (grosse caisse, caisse claire, charleston…) et une boucle de démonstration est posée.

# Trois gestes pour commencer
- Appuie sur Espace (ou sur PLAY) : la boucle joue, le trait blanc parcourt la grille.
- Clique dans une case vide pour poser un coup, clique sur un coup pour l'enlever.
- Change le Tempo et le Swing en haut, pendant que ça joue.

# Et ensuite
- Mets tes propres sons : glisse un son de la bibliothèque (à gauche) sur une ligne de la grille, ou charge tout un kit depuis son onglet « Kits » (chapitre 2).
- Règle le son choisi dans la page Sample (touche SAMPLE, à gauche des pads) : forme d'onde, et à droite l'inspecteur avec volume, accord, enveloppe, égaliseur, filtre, effets (chapitres 8 et 9). L'égaliseur, le filtre et les effets sont repliés : clique sur leur titre pour les ouvrir.
- Enregistre ton travail avec « ☰ Fichier › Enregistrer le projet » (Cmd+S). De toute façon, l'app fait une sauvegarde automatique toutes les 30 secondes.
- Une erreur ? Cmd+Z annule la dernière opération.
- Pour partir d'une page blanche (sans les sons et la boucle de démo) : « ☰ Fichier › Nouveau projet » (Cmd+N, chapitre 12).

# Trouver une réponse dans l'aide
- Tape un mot dans « 🔍 Rechercher dans l'aide », en haut à gauche de cette fenêtre (Cmd+F quand l'aide est ouverte) : seuls les chapitres qui en parlent restent dans le sommaire, et les passages trouvés s'affichent, surlignés.
- Les majuscules et les accents ne comptent pas : « velocite » trouve « vélocité ». Avec plusieurs mots, un chapitre doit les contenir tous.
- Clique sur un passage pour ouvrir son chapitre (les mots restent surlignés), « ← Résultats » pour revenir à la liste, ✕ pour effacer la recherche.
- Les captures d'écran montrent où se trouve chaque fonction (cadres et étiquettes orange). Clique sur une capture pour l'agrandir.

# Faire une boucle à partir d'un son
- Charge un morceau ou un break sur un pad, ouvre la page Sample (touche SAMPLE) et regarde la section « Tempo du son » de l'inspecteur, à droite.
- « ⇥ Appliquer au projet » met le séquenceur au même tempo. À l'inverse, « ⇤ Caler le son sur le projet » met le son au tempo du séquenceur, sans changer sa hauteur.
- « ⟲ 1 mesure » ou « ⟲ 2 mesures » découpe une boucle exacte ; ajuste DÉBUT et FIN à la souris si besoin (chapitre 8).",
    },
    Chapter {
        title: "2. L'écran et le transport",
        body: "# L'écran en un coup d'œil
@ ecran-principal | L'écran principal : barre du haut, bibliothèque, séquenceur, pads.
- En haut, une seule barre : l'écran LCD, les touches REC / STOP / PLAY / PAUSE, le tempo, le swing et la machine. Tout à droite : la version, « ☰ Fichier » (Nouveau, Ouvrir, Enregistrer, Charger un kit, Exporter l'audio, Grille texte, Skin), « Thème clair / sombre » et « ❓ Aide ».
- Au milieu : la barre de la séquence et la grille du séquenceur.
- En bas : les 16 pads en 4 × 4, comme sur la MPC (chapitre 4). À leur gauche, en colonne : la molette de vélocité, la touche TABLE DE MIXAGE et la touche SAMPLE. À leur droite : FULL LEVEL, 16 LEVELS, 16 HAUTEURS et NOTE REPEAT, puis les touches AUTOTUNE et HARMONISER.
- À gauche : la bibliothèque (sons, kits, projets), décrite plus bas.

# Les autres écrans
- La touche SAMPLE ouvre la page Sample sur toute la fenêtre : la forme d'onde en grand (chapitre 8), avec les onglets Sample, Enregistrer, Stems, Song et MIDI ; à gauche, des petits pads pour choisir le pad à éditer ; à droite, l'inspecteur avec tous les réglages du pad choisi (chapitre 9). « ◀ Séquenceur » ou Échap pour revenir. La barre du haut reste affichée.
- La touche TABLE DE MIXAGE ouvre la console (chapitre 9). « ◀ Séquenceur » ou Échap pour revenir.
- La touche AUTOTUNE, à droite des pads sous NOTE REPEAT, ouvre l'écran qui corrige la justesse d'une voix sur toute une piste (chapitre 9). « ◀ Séquenceur » ou Échap pour revenir.
- La touche HARMONISER, à côté d'AUTOTUNE, ouvre l'écran qui ramène un son sur le tempo et la tonalité d'un autre, pour les jouer ensemble (chapitre 9). « ◀ Séquenceur » ou Échap pour revenir.
- Les bords des panneaux se glissent pour les élargir.

# La bibliothèque (à gauche)
@ bibliotheque | La bibliothèque, à gauche de l'écran principal.
- Onglet « Sons » : les sons de ton dossier (au départ, ton dossier Musique). « Choisir le dossier… » en change ; il est gardé d'un lancement à l'autre. Clique sur un dossier pour l'ouvrir, ⬆ pour remonter, ⟳ pour relire.
- ▶ devant un son le fait écouter (■ l'arrête), sans toucher aux pads ni à la séquence.
- Glisse le nom d'un son sur une ligne de la grille (sur son nom ou sur ses cases) : il est chargé sur ce pad, qui devient le pad choisi. Double-clic sur un son : il va sur le pad choisi.
- « Filtrer » cherche dans le dossier et ses sous-dossiers (sans tenir compte des majuscules et des accents) ; le sous-dossier de chaque son trouvé s'affiche à droite.
- Onglet « Kits » : le kit fourni et chaque dossier de sons de ton dossier, avec un aperçu des pads qu'il remplit. Clic sur un kit : la liste de ses sons (à écouter ou à glisser). « Charger » met ses sons sur les pads 1, 2, 3… (Cmd+Z pour revenir).
- « Enregistrer les pads comme kit » : donne un nom et les sons de tous les pads sont copiés dans un nouveau dossier de ton dossier de sons, numérotés dans l'ordre des pads (01-, 02-…). Un son enregistré ou modifié est écrit en WAV.
- Onglet « Projets » : les projets récents (les 10 derniers ouverts ou enregistrés) ; un clic en ouvre un. « 📁 Ouvrir un projet… » pour les autres.
- ◀ masque la bibliothèque, ▶ la fait revenir.

# L'écran LCD (en haut à gauche)
Il affiche la séquence en cours, la mesure et le temps qui jouent, le tempo, le swing et l'état (STOP, PLAY, REC, PAUSE).

# Les touches de transport (dans la barre du haut)
- REC : arme l'enregistrement (la touche s'allume, l'écran affiche REC). Tu peux l'armer avant ou pendant la lecture : tant qu'elle joue, les pads que tu frappes s'inscrivent dans la séquence. Un second clic désarme.
- STOP : arrête et revient au début de la séquence (ou du morceau en mode Song).
- PLAY : lance la lecture. Espace fait lecture / arrêt.
- PAUSE : fige la lecture à l'endroit où elle est ; PAUSE, PLAY ou Espace repart au même endroit.

# Tempo et Swing
- Tempo : en BPM. Glisse sur la valeur ou double-clique pour la taper.
- Swing : de 50 % (droit) à 75 % (très ternaire). Il retarde une double-croche sur deux, comme sur une MPC. Avec la machine SP-1200, seules ses valeurs d'origine sont possibles : 50, 54, 58, 63, 67 ou 71 %.",
    },
    Chapter {
        title: "3. La grille du séquenceur",
        body: "Chaque ligne est un pad (un son), chaque colonne une case de la grille de quantification.
@ grille | La grille du séquenceur et les boutons au début de chaque ligne.

# Poser et effacer
- Clic sur une case vide : pose un coup, à la vélocité de la molette « VÉLOCITÉ » (à gauche des pads).
- Clic sur un coup : l'efface.
- Clic droit (ou Maj + clic) : coup accentué (vélocité maximale, 127). Un second clic droit l'enlève.
- Molette (ou deux doigts sur le trackpad) au-dessus d'un coup : change sa vélocité. Plus la case est claire, plus le coup est fort.

# Au début de chaque ligne
- M (Mute) : coupe le son de cette piste dans le séquenceur. Le pad reste jouable au clavier.
- S (Solo) : n'entend que cette piste. Tu peux mettre plusieurs pistes en solo.
- Le petit bouton rond (volume) : règle le volume de la piste, de silence (tout à gauche) à +6 dB. Glisse vers le haut ou la droite pour monter, vers le bas ou la gauche pour baisser, ou utilise la molette (1 dB par cran). Maj en glissant : réglage fin. Double-clic : retour à 0 dB. Passe la souris dessus pour lire la valeur. L'arc devient rouge au-dessus de 0 dB et gris quand la piste est coupée. C'est le même réglage que « Volume » dans la section Son de l'inspecteur.
- Le numéro : joue le pad.
- Le nom : sélectionne le pad : sa forme d'onde et ses réglages sont dans la page Sample (touche SAMPLE).
- Clic droit sur le nom : renomme la piste. Tape le nouveau nom puis Entrée (ou clique ailleurs) ; Échap annule. Le nom est gardé dans le projet et Cmd+Z le remet.
- La petite croix ✕ au bout de la ligne : retire la ligne (voir « Moins de lignes »).

# Plus de lignes
« ＋ Ajouter une ligne » sous la grille affiche les pads suivants, jusqu'à 16.

# Moins de lignes
- La croix ✕ au bout d'une ligne ouvre une fenêtre « Retirer la ligne ? ». Rien n'est supprimé tant que tu n'as pas cliqué sur « 🗑 Retirer » ; « Annuler » ou Échap referment la fenêtre.
- Une fois confirmé, le son du pad, ses réglages et ses coups dans toutes les séquences disparaissent. Les lignes du dessous remontent d'un cran (le pad 5 devient le pad 4, avec sa touche du clavier).
- Il reste toujours au moins une ligne.
- Cmd+Z remet la ligne telle qu'elle était.

# Annuler
↶ et ↷ au début de la barre de séquence (ou Cmd+Z / Cmd+Maj+Z) annulent et rétablissent la dernière opération.",
    },
    Chapter {
        title: "4. Les pads",
        body: "Un pad, c'est un son. Sur une vraie MPC, ce sont les 16 gros boutons carrés qu'on frappe ; ici, chaque pad correspond à une ligne du séquenceur.

# Jouer un pad
- Au clavier, disposé en 4 × 4 comme sur la machine (clavier Mac français) :
- W X C V = pads 1 à 4
- Q S D F = pads 5 à 8
- A Z E R = pads 9 à 12
- 1 2 3 4 = pads 13 à 16
- À la souris : clique sur un des 16 pads sous le séquenceur (ou sur le numéro au début d'une ligne). Le pad joue dès que tu appuies, s'allume en orange et devient le pad choisi (contour clair).
- Avec un contrôleur MIDI : voir le chapitre MIDI.

# Les 16 pads sous le séquenceur
@ pads | Les pads, avec à gauche la vélocité, TABLE DE MIXAGE et SAMPLE, à droite les modes.
- Ils sont disposés comme sur la machine : pad 1 en bas à gauche, pad 16 en haut à droite, dans le même ordre que les touches du clavier. Chaque pad affiche son numéro, sa touche et le nom de son son.
- Glisse un son de la bibliothèque sur un pad pour l'y charger.
- FULL LEVEL : tous les coups partent à la vélocité maximale (127), quelle que soit la molette de vélocité. Rappuie pour l'arrêter.
- 16 LEVELS : le son du pad choisi joue sur les 16 pads, du plus doux (pad 1, vélocité 8) au plus fort (pad 16, vélocité 127), comme sur la MPC60. Chaque pad affiche sa vélocité ; en enregistrement, les coups s'inscrivent sur la ligne de ce son. Rappuie pour retrouver les 16 sons. FULL LEVEL et 16 LEVELS ne marchent pas ensemble : allumer l'un éteint l'autre.
- 16 HAUTEURS : le son du pad choisi se joue comme un clavier sur les 16 pads (voir plus bas).
- NOTE REPEAT : tenir un pad le rejoue en rythme (le pas se règle dans la barre de la séquence, chapitre 5).

# Jouer une mélodie avec un seul son (16 HAUTEURS)
@ hauteurs | 16 HAUTEURS allumé : chaque pad joue le même son, un demi-ton plus haut que le précédent.
- Choisis le pad du son (une basse, une note de piano, une voix…), puis appuie sur 16 HAUTEURS, à droite des pads.
- Le pad 1 joue le son à sa hauteur d'origine, le pad 2 un demi-ton au-dessus, et ainsi de suite jusqu'au pad 16 (+15). Chaque pad affiche son écart en demi-tons (dt).
- « Octave − » et « + » décalent les 16 pads d'une octave : jusqu'à deux octaves plus grave et une plus aiguë.
- Tu peux jouer à la souris, au clavier de l'ordinateur ou avec un contrôleur MIDI. Avec un clavier MIDI, les touches au-delà des 16 pads jouent aussi, jusqu'à trois octaves de part et d'autre.
- Plusieurs pads ensemble font un accord. NOTE REPEAT et FULL LEVEL marchent aussi dans ce mode.
- En enregistrement (REC), les notes s'inscrivent toutes sur la ligne du son, avec leur hauteur. La grille l'affiche dans la case (« +3 » ; « ×3 » pour un accord de trois notes). Un coup posé à la souris dans la grille reste à la hauteur du pad.
- Rappuie sur 16 HAUTEURS pour retrouver les 16 sons.
> Comme sur les machines d'origine, un son plus aigu est aussi plus court, et un son plus grave plus long. Un son en boucle ne joue qu'une note à la fois, et tourne jusqu'à STOP.

# Régler un pad
Choisis-le (clic sur un pad ou sur le nom de sa ligne), puis appuie sur la touche SAMPLE, à gauche des pads : la page Sample affiche sa forme d'onde et l'inspecteur, à droite, ses réglages : volume, accord, enveloppe, égaliseur, filtre, effets.",
    },
    Chapter {
        title: "5. Enregistrer en direct",
        body: "# Jouer par-dessus la boucle
- Clique sur REC, puis lance la lecture (PLAY ou Espace).
- Joue les pads au clavier, à la souris ou en MIDI : chaque coup s'inscrit dans la séquence, avec sa vélocité en MIDI.
- Appuie sur STOP pour finir. Cmd+Z retire ce que tu viens d'enregistrer.

# Quantification (« Quantif. »)
- Les coups sont calés sur la grille choisie : 1/8, 1/8 T (triolets), 1/16, 1/16 T, 1/32.
- « Aucune » : les coups sont gardés tels que tu les as joués, au tick près (96 par noire, comme la MPC60).
- Le bouton « Quantifier » recale après coup toutes les notes de la séquence sur la grille choisie.
- Pour changer le tempo d'un sample sans changer sa hauteur, ce n'est pas la quantification : voir « ⇤ Caler le son sur le projet » (chapitre 8).

# Note Repeat
Dans la barre de la séquence, active « 🔁 Note Repeat » et choisis une valeur (1/16 par exemple). Tant que tu tiens un pad, il se répète à ce rythme, calé sur le tempo. Pratique pour les roulements de charleston. En enregistrement, les répétitions s'inscrivent dans la séquence.",
    },
    Chapter {
        title: "6. Séquences et mode Song",
        body: "# Les séquences
Un projet contient jusqu'à 99 séquences : par exemple un couplet, un refrain, un pont. Dans la barre au-dessus de la grille :
- La liste déroulante choisit la séquence affichée et jouée.
- ＋ crée une séquence vide ; le bouton juste à côté copie la séquence courante dans une nouvelle.
- Le champ texte donne un nom à la séquence.
- « Mesures » : de 1 à 64 mesures.
- Un son plus long que la séquence repart au début à chaque tour de boucle. Une ligne orange le signale sous la barre : « ⟷ Séquence à N mesures » allonge la séquence à la durée du son (zone DÉBUT–FIN), qui joue alors en entier puis repart sur le temps. Les autres pistes sont recopiées sur les nouvelles mesures (Cmd+Z annule).
- « 🗑 Effacer » vide la séquence (Cmd+Z la récupère).

# Le mode Song (onglet « 🎼 Song »)
@ onglet-song | L'onglet Song, dans la page Sample (touche SAMPLE).
- Ajoute des étapes : chaque étape joue une séquence un certain nombre de fois.
- Coche « Mode Song » (dans la barre de la séquence ou dans l'onglet) pour que la lecture enchaîne les étapes dans l'ordre.
- La durée totale du morceau s'affiche en mesures et en minutes ; l'étape qui joue est mise en évidence.",
    },
    Chapter {
        title: "7. La molette de vélocité",
        body: "La molette graduée à gauche des pads, au-dessus de la touche TABLE DE MIXAGE, règle la vélocité, c'est-à-dire la force d'un coup (1 à 127).

- Quand tu poses une note ou tournes la molette de la souris sur une note, la molette s'y attache : elle affiche « Pad n · mesure.temps » et règle cette note-là.
- Sinon, elle règle la force des nouvelles notes (« Nouvelles notes »).
- Pour la tourner : glisse dessus avec la souris, utilise la molette ou le trackpad, ou glisse le curseur.",
    },
    Chapter {
        title: "8. Éditer un sample",
        body: "Page Sample (touche SAMPLE, à gauche des pads), onglet « 〰 Sample », pour le pad sélectionné.
@ page-sample | La page Sample : où se trouve chaque fonction. L'égaliseur est dans l'inspecteur, à droite.

# Charger, écouter, retirer
- « 📂 Charger un son » : WAV, AIFF, MP3, FLAC, OGG, M4A/AAC, CAF. Tu peux aussi glisser un son depuis la bibliothèque, à gauche (chapitre 2).
- « ▶ Écouter » joue le son ; un trait blanc suit la lecture sur la forme d'onde. « ■ Stop » le coupe (utile pour un son long ou en boucle) sans arrêter la séquence.
- « 🗑 Retirer le son » vide le pad (les notes de la grille restent).

# Début et fin
- Clique ou glisse sur la forme d'onde : le marqueur le plus proche se déplace (vert = DÉBUT, rouge = FIN). Seule la partie entre les deux est jouée.
- « Boucle » (onglet Sample, entre « ▶ Écouter » et « ■ Stop ») : la zone se répète jusqu'au coup suivant sur ce pad ou jusqu'à l'arrêt. Le bouton s'allume en vert, avec sa LED, quand la boucle est active ; un clic l'éteint.
- « ↺ Son entier » remet les marqueurs aux extrémités.
- « ⧉ Copier la zone » copie le son sur le premier pad vide en ne gardant que la partie entre DÉBUT et FIN : tout ce qui est avant DÉBUT et après FIN est effacé dans la copie. Le pad d'origine reste intact ; la copie garde ses réglages (accord, filtre, égaliseur, volume) et devient le pad sélectionné. Cmd+Z pour annuler.
- « Rogner » garde seulement la partie entre DÉBUT et FIN, sur le même pad : tout ce qui est avant DÉBUT et après FIN est effacé, et les marqueurs passent aux deux bouts du son rogné. Les autres tranches du même son ne changent pas. Le projet garde une copie du son rogné. Cmd+Z pour annuler.
- « ◀ Inverser » retourne le son entre DÉBUT et FIN : il se joue à l'envers (le « reverse » des MPC, pratique pour une cymbale ou une voix qui monte au lieu de retomber). Les marqueurs ne bougent pas, et ce qui est hors de la zone reste à l'endroit. Rappuie sur le bouton pour remettre le son à l'endroit, ou Cmd+Z. Seul ce pad change : les autres tranches du même son restent intactes. Le projet garde une copie du son inversé.

# Tempo du son (BPM)
- Dans l'inspecteur, à droite, la section « Tempo du son » affiche le tempo du sample du pad sélectionné (la zone entre DÉBUT et FIN), calculé à partir de ses coups, et sa fiabilité (élevée, moyenne, faible). Ce n'est pas le tempo du projet, qui reste en haut de la fenêtre. Il est recalculé dès que tu lâches un marqueur.
- Si la zone dure un nombre exact de temps (« boucle de 8 temps (2 mesures) »), c'est une boucle et son tempo est exact.
- Il arrive que le tempo trouvé soit le double ou la moitié du vrai (boucle très lente, rythme « half-time ») : « ×2 » et « ÷2 » corrigent.
- « ⇥ Appliquer au projet » règle le tempo du projet sur celui du son (le bouton montre l'ancien et le nouveau tempo). Une fois fait, il affiche « ✓ Déjà le tempo du projet » : les deux tempos sont égaux. Cmd + Z annule.
- Si le sample a été fait au tempo du projet (export de l'app, enregistrement du son du Mac pendant la lecture), il est normal de retrouver le même chiffre.
- Sur un son sans rythme (nappe tenue, coup isolé, voix) ou une zone trop courte, l'app affiche « introuvable » plutôt que d'inventer un tempo : il faut au moins quatre coups réguliers. « Boucle auto » se cale alors sur le tempo du projet, et l'indique.
- Le tempo du son apparaît depuis la version 0.1.10 (numéro en haut à droite).

# Caler le son sur le tempo du projet (étirement)
- « ⇤ Caler le son sur le projet » fait l'inverse d'« Appliquer au projet » : le tempo du projet ne bouge pas, c'est le son qui accélère ou ralentit jusqu'à ce tempo, sans changer de hauteur (une caisse claire garde le même ton, une voix ne devient ni grave ni aiguë). Le bouton montre le tempo du son et celui visé.
- Ce n'est pas « Quantifier » : quantifier recale les coups du séquenceur sur la grille ; ici, c'est l'enregistrement lui-même qui est étiré ou resserré (en anglais : « time-stretch »).
- Tout le son est étiré, pas seulement la zone : DÉBUT et FIN suivent, et les tranches d'un même son découpé (« Découper la zone en ») sont étirées ensemble.
- Fais d'abord confiance au tempo affiché : s'il est au double ou à la moitié du vrai, corrige avec ×2 ou ÷2 avant de caler, sinon le son serait étiré deux fois trop.
- Méthode, dans la liste à droite du bouton (gardée pour les prochaines fois) :
- « Son d'origine » (par défaut) : chaque attaque (caisse claire, charleston, grosse caisse…) est recopiée telle quelle à sa nouvelle place, et seul l'espace entre deux coups est allongé ou raccourci avec des morceaux du son d'origine. Pas de son métallique : le grain du sample est gardé. Idéal pour la batterie et la plupart des samples. Sur un son tenu poussé loin (au-delà de ±25 %), on peut entendre un léger « bégaiement ».
- « Fluide (nappes) » : l'ancienne méthode (vocodeur de phase). Plus lisse sur une nappe, des cordes ou une voix tenue, mais les attaques s'adoucissent et le son devient métallique au-delà d'environ ±15 %. Si un son sonne métallique après l'étirement : Cmd + Z, choisis « Son d'origine » et recommence.
- Limite : de la moitié au double du tempo du son (par exemple de 46 à 184 BPM pour un son à 92). Au-delà, le bouton est grisé.
- Cmd + Z rend le son d'origine. Le son étiré est gardé dans le projet : à l'enregistrement, une copie WAV est écrite dans le dossier « <projet>_sons ».
- Sur un long morceau, le calcul peut prendre une ou deux secondes.
- La couleur de la machine (12 bits, MPC60, SP-1200…) est appliquée après l'étirement, comme si la machine avait échantillonné le son déjà calé.

# Boucle auto (1 ou 2 mesures)
- Sous le tempo du son (inspecteur), « ⟲ 1 mesure » et « ⟲ 2 mesures » règlent DÉBUT et FIN sur une boucle exacte, allument « Boucle » et zooment sur la zone. Une mesure à 4 temps dure 240 ÷ BPM secondes (2,61 s à 92 BPM).
- « calée sur » : « début de la zone » fait partir la boucle du marqueur DÉBUT ; « premier coup » la fait partir du premier coup qui suit (le silence du début est sauté).
- Le calcul prend le tempo du son (avec ×2 / ÷2 si tu les as utilisés), ou celui du projet si le son n'a pas de tempo net. Le tempo utilisé est rappelé à côté.
- Pour une autre boucle plus loin dans le son, place d'abord DÉBUT à l'endroit voulu.
- Bouton grisé : son info-bulle dit pourquoi (son trop court, avec le nombre de mesures disponibles, ou aucun coup après DÉBUT).

# Caler et découper en un clic (boucle sur le tempo du séquenceur)
- Sous « Boucle auto », la ligne « Caler et découper » fait tout d'un coup : « ✂ 1 mesure », « ✂ 2 mesures » ou « ✂ 4 mesures ».
- 1. Le son prend le tempo du séquenceur sans changer de hauteur (comme « ⇤ Caler le son sur le projet »). S'il y est déjà, il n'est pas étiré.
- 2. La boucle part du « 1 » : le premier coup après DÉBUT, ou la poignée jaune si tu l'as placée à la main (voir « Repères de temps et de mesure »).
- 3. Elle est découpée sur chaque temps : un pad par temps, à partir du pad sélectionné (4 pads pour 1 mesure, 8 pour 2, 16 pour 4 : partir du pad 1 pour 4 mesures).
- 4. La séquence en cours rejoue les tranches dans l'ordre, chacune sur son temps : tranche 1 sur le temps 1, tranche 2 sur le temps 2… Appuie sur PLAY : la boucle tourne pile en mesure avec le reste. Les autres pistes ne bougent pas ; si la séquence est plus longue que la boucle, la boucle y est répétée, si elle est plus courte, elle est allongée.
- Comme chaque temps est un coup du séquenceur, la boucle suit si tu changes le tempo du projet ensuite (comme sur une MPC), et tu peux déplacer, effacer ou doubler des temps dans la grille pour refaire le rythme.
- Vérifie d'abord le tempo du son : s'il est au double ou à la moitié, corrige avec ×2 ou ÷2. Si le son n'a pas de tempo net, il est coupé au tempo du projet sans être étiré.
- Bouton grisé : son info-bulle dit pourquoi (pas assez de pads après le pad choisi, son trop court, écart de tempo de plus du double). Cmd + Z annule tout d'un coup.

# Régler la boucle à la main
- La boucle auto n'est qu'un point de départ : glisse DÉBUT (vert) et FIN (rouge) sur la forme d'onde pour la recaler. Zoome (« Début », « Fin ») pour placer chaque marqueur au plus près du coup.
- « ▶ Écouter » fait tourner la boucle pour vérifier qu'elle s'enchaîne sans à-coup (« ■ Stop » l'arrête) ; le tempo du son est recalculé sur la nouvelle zone.
- Cmd + Z annule la boucle auto comme chaque déplacement de marqueur.

# Repères de temps et de mesure
- Case « Repères temps et mesures », au-dessus de la forme d'onde : des traits bleus fins marquent chaque temps, des traits bleus épais numérotés (1, 2, 3…) chaque mesure de 4 temps. La case reste comme tu l'as laissée d'un lancement à l'autre.
- La grille suit le tempo du son (avec ×2 / ÷2 si tu les as utilisés), ou celui du projet si le son n'a pas de tempo net. Le tempo utilisé est rappelé sur la ligne.
- Le « 1 » part du premier coup après DÉBUT. S'il tombe à côté, glisse la poignée jaune (le petit triangle en bas de la forme d'onde) : toute la grille suit. « ⟲ Recaler » la remet sur le premier coup. Le « 1 » choisi est gardé dans le projet et Cmd + Z l'annule.
- Avant le « 1 », la grille continue en plus pâle, sans numéros.
- Zoome pour voir les temps : quand ils sont trop serrés, seuls les traits de mesure restent.
- « ✂ Aux temps » et « ✂ Aux mesures » (sous la forme d'onde) découpent la zone sur ces repères.

# Zoomer pour découper précisément
- Pince le trackpad ou fais Cmd + molette sur la forme d'onde : le zoom se fait autour du pointeur, jusqu'à voir chaque échantillon.
- Glisse à deux doigts vers la gauche ou la droite (ou utilise la barre sous le son) pour te déplacer.
- Boutons : − et ＋ ; « Zone » montre la partie entre DÉBUT et FIN ; « Début » et « Fin » font un gros plan sur un marqueur ; « Tout » revient au son entier.

# Réglette de vitesse (pitch, façon platine)
- À droite de la forme d'onde, la réglette « PITCH ADJ. » imite celle d'une platine Technics SL-1200 MK2 : elle fait tourner le son plus vite ou plus lentement, de −8 % à +8 %. Comme sur un vinyle, la hauteur et la durée changent ensemble (+8 % : plus aigu et plus court).
- Comme sur la platine, « − » est en haut et « + » en bas : tire la réglette vers toi pour accélérer.
- Au milieu, un cran : la réglette « tombe » sur 0 % quand tu passes à côté, et le voyant vert s'allume. Double-clic : retour à 0 %. Maj en glissant : réglage fin. Molette sur la réglette : ±0,1 %.
- Le changement s'entend tout de suite, même pendant que le son joue (en boucle, c'est comme bouger la réglette pendant que le disque tourne).
- Sous la réglette : l'écart en %, et le tempo du son à cette vitesse quand il est connu (sinon le rapport de vitesse, ×1.040 par exemple). Pour accélérer sans changer la hauteur, utilise plutôt « ⇤ Caler le son sur le projet ».
- Le réglage est propre à chaque pad, s'ajoute à l'Accord (section Son de l'inspecteur), est gardé dans le projet et Cmd + Z l'annule.

# La page Sample en plein écran
- La touche SAMPLE, à gauche des pads, ouvre la page Sample sur toute la fenêtre (à la place du séquenceur et des pads) : la forme d'onde prend toute la hauteur, pratique pour placer DÉBUT et FIN au plus près. L'inspecteur est à droite.
- À gauche, les petits pads 4 × 4 servent à choisir le pad à éditer (un clic le choisit sans le jouer). Tu peux aussi y glisser un son de la bibliothèque.
- En haut à droite, les onglets Sample, Enregistrer, Stems, Song et MIDI.
- Sous la forme d'onde, deux grosses touches servent à écouter le sample : PLAY joue la zone entre DÉBUT et FIN (en boucle si le bouton « Boucle » est allumé), sa lumière verte reste allumée pendant que le son joue et le temps écoulé s'affiche à côté (« 0.19 s / 0.60 s ») ; STOP coupe le son en douceur, sans clic. Ces touches ne lancent ni n'arrêtent la séquence : c'est le PLAY / STOP du transport, dans la barre du haut, qui fait ça.
- « ◀ Séquenceur » ou la touche Échap ramène le séquenceur et les pads. Les pads au clavier et Espace (lecture) marchent toujours dans la page Sample.

# Découper en tranches (chop)
- « Découper la zone en » 2, 4, 8 ou 16 : tranches égales, placées sur ce pad et les suivants.
- « ✂ Aux attaques » : une tranche par coup détecté. Le curseur « sensibilité » règle combien d'attaques sont trouvées.
- « ✂ Aux temps » : une tranche par temps ; « ✂ Aux mesures » : une tranche par mesure de 4 temps, sur les repères bleus (voir « Repères de temps et de mesure »). Une levée d'au moins un demi-temps avant le premier repère a sa propre tranche.
- Pour caler une boucle sur le tempo du séquenceur, la découper aux temps et la faire rejouer par la séquence en un seul clic : « Caler et découper » (voir plus haut).",
    },
    Chapter {
        title: "9. Table de mixage, autotune, harmoniser et inspecteur (son, égaliseur, filtre, effets)",
        body: "# La table de mixage (toutes les pistes d'un coup)
La touche « TABLE DE MIXAGE », à gauche des pads sous la molette de vélocité, ouvre un écran de console de studio (inspiré des grandes tables SSL) : une tranche verticale par piste du séquenceur, et la tranche MASTER à droite.
@ table-de-mixage | La table de mixage : une tranche par piste et le MASTER.
- De haut en bas, chaque tranche a : le numéro de piste, l'égaliseur (bouton EQ pour l'activer, puis 4 boutons de couleur : rouge = aigus, vert = hauts-médiums, bleu = bas-médiums, brun = graves, de −15 à +15 dB), les envois RÉVERB et DELAY, le panoramique PAN (G / D), les boutons M (mute) et S (solo), le long fader de volume avec son vu-mètre, et le nom du son.
- Glisse un bouton ou un fader vers le haut pour monter (Maj = réglage fin), ou utilise la molette. Double-clic : retour à la valeur normale (0 dB, centre, égaliseur à plat).
- Le vu-mètre de chaque piste s'allume en vert, jaune au-dessus de −6 dB et rouge au-dessus de 0 dB ; le trait qui reste en haut un instant est la crête.
- Clique sur le nom d'une piste pour choisir ce pad (page Sample et inspecteur).
- « ◀ Séquenceur » ou Échap ramène le séquenceur et les pads.
- Tranche MASTER : retours de la réverbération et du delay (leur réglage fin est dans l'inspecteur, section Effets › « Réverbération et delay »), fader de volume général et vu-mètre stéréo G / D. Si le son sature, la bande du bas affiche « SATURE ! » en rouge : baisse le master ou les pistes les plus fortes.
- Les touches REC, STOP, PLAY et PAUSE sont aussi en haut de l'écran, et les pads au clavier marchent toujours.
- « ◀ Séquenceur » ou la touche Échap ramène la grille.
- Ce sont les mêmes réglages que dans l'inspecteur et que le petit bouton de volume de la grille : tout est gardé dans le projet, s'entend à l'export et s'annule avec Cmd+Z.

# L'écran Autotune (corriger la justesse d'une voix)
La touche « AUTOTUNE », à droite des pads sous NOTE REPEAT, ouvre un écran à part, comme la table de mixage. Il corrige la justesse d'une voix chantée (ou d'un instrument qui joue une note à la fois) : chaque note est ramenée sur la note la plus proche de la gamme choisie. La durée ne change pas et le timbre de la voix est gardé.
@ autotune | L'écran Autotune : les pistes à gauche, les réglages en haut, la courbe de hauteur.
- À gauche, la liste des pistes : clique sur celle à corriger. C'est toute la piste qui est corrigée, du début à la fin du son (pas seulement entre DÉBUT et FIN).
- Tonalité : la tonique (Do à Si) et la gamme (chromatique, majeur, mineur, mineur harmonique, pentatonique majeure ou mineure). En chromatique, chaque note va sur le demi-ton le plus proche : pratique quand on ne connaît pas la tonalité. Dans une gamme, les notes qui n'en font pas partie sont évitées.
- « Trouver la tonalité » écoute la piste et règle la tonique et la gamme toute seule (majeur ou mineur). Vérifie à l'oreille : un morceau peut hésiter entre deux tonalités voisines (par exemple Do majeur et La mineur).
- Vitesse : le temps que met une note à rejoindre la bonne hauteur. 0 ms = tout de suite : c'est l'effet robot, les notes sautent d'une marche à l'autre. De 50 à 200 ms, la correction est discrète : le vibrato et les glissés restent.
- Force : la part de la correction, de 0 % (rien) à 100 % (note juste).
- La courbe montre la hauteur chantée (points gris) et la hauteur après autotune (trait de couleur), sur les lignes des notes ; les notes de la gamme sont marquées et nommées. Elle change dès que tu touches un réglage : tu vois le résultat avant d'appliquer.
- « Justesse » donne l'écart moyen avec les notes justes, en cents (100 cents = un demi-ton).
- « ♪ Appliquer à toute la piste » corrige le son. « ▶ Écouter » et « ■ Stop » pour l'entendre. Rappuyer corrige encore ; Cmd+Z revient au son d'avant.
- Seule cette piste change : les autres tranches du même son gardent l'original, et le projet garde une copie du son corrigé.
- « ◀ Séquenceur » ou Échap ramène la grille.
> L'autotune a besoin d'une seule note à la fois. Sur un morceau entier, isole d'abord la voix avec « ✂ Stems » (chapitre 15), puis corrige la piste de la voix.

# L'écran Harmoniser (jouer deux sons ensemble)
La touche « HARMONISER », à droite des pads à côté d'AUTOTUNE, ouvre un écran à part. Il ramène un son sur le tempo et la tonalité d'un autre : par exemple une boucle de piano à 100 BPM en Ré mineur sur une boucle de guitare à 90 BPM en La mineur.
@ harmoniser | L'écran Harmoniser : la référence à gauche, le son à transformer à droite, ce qui va changer en dessous.
- À gauche, la référence : elle ne change pas. À droite, le son à harmoniser. Choisis un pad dans chaque liste ; « Échanger » inverse les deux.
- L'app cherche le tempo et la tonalité de chacun, entre DÉBUT et FIN. L'accord et la réglette PITCH ADJ. des pads sont pris en compte.
- Si une valeur est fausse, corrige-la : glisse ou double-clique sur le tempo, ×2 et ÷2 s'il est compté au double ou à la moitié, et choisis la tonique, majeur ou mineur. « aucune » empêche de changer la hauteur.
- Caler le tempo : étire le second son sans changer sa hauteur. S'il est plus proche en le comptant au double ou à la moitié, l'app le fait toute seule.
- Accorder la tonalité : monte ou descend le second son, au plus court (6 demi-tons au maximum), sans changer sa durée. Le petit écart d'accord d'un vinyle est corrigé aussi. Entre un son majeur et un son mineur, l'app vise la tonalité relative, qui a les mêmes notes (La mineur et Do majeur).
- Aligner les départs : déplace DÉBUT du second son pour que les premiers coups tombent ensemble. Une boucle déjà coupée juste n'est pas touchée.
- Régler aussi le tempo du projet : met le séquenceur au tempo de la référence, pour poser les deux sons dans la grille.
- Les lignes sous les cases disent ce qui va changer. « ♪ Harmoniser le son 2 » transforme tout le son du second pad ; « ▶ Écouter les deux » les lance ensemble. Cmd+Z revient au son d'avant.
- Seul ce pad change : les autres tranches du même son gardent l'original, et le projet garde une copie du son transformé.
> Une batterie n'a pas de tonalité : seul son tempo est calé. La tonalité d'un morceau est une estimation : si les deux sons frottent encore, essaie une autre tonique.

# L'inspecteur (page Sample, à droite, pour le pad sélectionné)
Il regroupe tous les réglages du pad choisi, en sections qu'un clic sur le titre ouvre ou ferme. De haut en bas : Son, Tempo du son, Enveloppe (ouvertes au départ), puis Égaliseur, Filtre et Effets (repliées au départ : clique sur leur titre pour les ouvrir). Fermée, une section montre ses réglages en résumé (« Son · gain +6.0 dB · +0.0 dB · +0.0 dt »). En haut : le numéro et le nom du pad, la durée du son et celle de la zone jouée.

# Section Son
- Gain : remonte un sample enregistré trop faiblement (vieux vinyle, enregistrement au téléphone, source de mauvaise qualité), de 0 à +24 dB. Il agit sur le son lui-même, avant l'égaliseur et le filtre, et la forme d'onde grandit en même temps. « Auto » normalise : le gain monte jusqu'à ce que le passage le plus fort de la zone DÉBUT–FIN arrive juste sous le maximum (−1 dB). « 0 » revient au niveau d'origine. Le souffle de la source monte aussi : un coup d'égaliseur ou de filtre passe-haut peut l'atténuer. Le gain est gardé dans le projet et s'annule avec Cmd+Z.
- Volume (aussi réglable avec le petit bouton rond au début de la ligne, dans la grille), Pan (gauche / droite).
- Accord : de −24 à +24 demi-tons. Sur la SP-1200, le son change de hauteur à la manière de la machine (avec son grain). Pour un réglage fin façon platine (±8 %), utilise la réglette de vitesse à droite de la forme d'onde (onglet Sample).

# Section Tempo du son
Le tempo du sample, « Appliquer au projet », « Caler le son sur le projet », la boucle auto et « Caler et découper » (chapitre 8).

# Section Enveloppe
- Fondu d'entrée : le son monte en douceur depuis le silence (de « aucun » à 5 s).
- Fondu de sortie (fade out) : le son s'éteint en douceur avant la fin de sa zone DÉBUT–FIN. Pour un son en boucle, c'est la durée d'extinction quand tu appuies sur STOP. Le bouton « 0 » enlève le fondu.
- Même sans réglage, un mini-fondu de 5 ms évite les clics quand une boucle est relancée, au STOP et quand toutes les voix sont prises.

# Section Égaliseur
Dans la page Sample (touche SAMPLE, à gauche des pads), colonne de droite : la section « Égaliseur » est sous « Enveloppe ». Elle est repliée au départ : clique sur son titre (« Égaliseur · actif » ou « Égaliseur · coupé ») pour l'ouvrir.
@ egaliseur | Ouvrir l'égaliseur du pad : clic sur « Égaliseur » dans l'inspecteur.
L'égaliseur (EQ) monte ou baisse certaines fréquences du son : plus de graves, moins de « boue », plus de brillance…
- 4 bandes : 1 Graves (tout ce qui est sous la fréquence), 2 Bas-médiums et 3 Hauts-médiums (une cloche autour de la fréquence), 4 Aigus (tout ce qui est au-dessus). Chaque bande va de −15 à +15 dB.
- La courbe montre l'effet de l'égaliseur ; en gris derrière, le spectre de la zone DÉBUT–FIN du son, pour voir où est son énergie.
- Tire un point numéroté : gauche-droite change la fréquence, haut-bas le gain. Molette sur le point 2 ou 3 : cloche plus large ou plus étroite. Double clic sur un point : retour à 0 dB.
- Sous la courbe, un curseur de gain par bande. Quand l'inspecteur est très large, les curseurs Fréquence et Largeur apparaissent aussi.
- « Égaliseur actif » : décoche pour comparer avec le son d'origine. « ⟲ Remettre à plat » remet tout à 0 dB.
- « Préréglage ▾ » : Plus de punch, Moins boueux, Plus brillant, Radio / téléphone, À plat.
- L'égaliseur passe avant le filtre. Il est gardé dans le projet et s'entend à l'export.

# Section Filtre
- Passe-bas, passe-haut ou passe-bande, avec fréquence et résonance.

# Section Effets
- Reverb et Delay : la quantité de son de ce pad envoyée vers la réverbération et le delay.
- « Réverbération et delay (communs à tous les pads) » : réverbération (taille, amortissement, niveau) et delay calé sur le tempo (1/4, 1/8 pointée, 1/8, 1/16 ; répétitions, niveau).",
    },
    Chapter {
        title: "10. Enregistrer un son",
        body: "Onglet « 🎙 Enregistrer » (page Sample, touche SAMPLE) : le son enregistré va sur le pad sélectionné.
@ onglet-enregistrer | L'onglet Enregistrer, dans la page Sample.

- Entrée : choisis le micro, une carte son, ou « 🔊 Son du Mac » pour enregistrer ce que joue ton Mac (un morceau, une vidéo…). Cette dernière demande macOS 14.6 ou plus récent ; la première fois, macOS demande l'autorisation.
- « Démarrer au-dessus de » : l'enregistrement attend que le son dépasse ce niveau, pour ne pas garder de blanc au début. « tout de suite » démarre immédiatement.
- « ● Enregistrer sur le pad n » démarre ; « ■ Arrêter » finit. Le son apparaît dans l'onglet Sample, prêt à être découpé.

> Attention aux droits : sampler un enregistrement protégé pour le diffuser demande l'accord des ayants droit.",
    },
    Chapter {
        title: "11. Les machines et la couleur du son",
        body: "Le menu « Machine » choisit la machine dont l'app imite le son et l'horloge :

- Akai MPC60 : 12 bits non linéaires, 40 kHz, 16 voix, 96 pas par noire. Le son chaud et granuleux de la MPC60.
- E-mu SP-1200 : 12 bits, 26,04 kHz, avec repliement (aliasing), 8 voix, 24 pas par noire. Plus sale et plus « crunchy ».
- Akai MPC3000 : 16 bits, 44,1 kHz, 32 voix. Plus propre, avec le groove MPC.
- Neutre : aucune machine. Tu entends les sons d'origine, sans coloration (32 voix, 96 pas par noire).

Choisir une machine applique sa couleur d'office à tous les pads : il n'y a plus de case à cocher. Pour comparer avec le son d'origine, passe sur « Neutre », puis reviens sur ta machine.

Le choix de machine est gardé d'un lancement à l'autre et enregistré dans le projet.",
    },
    Chapter {
        title: "12. Projets, sauvegarde et export",
        body: "# Projets
Tout est dans le menu « ☰ Fichier », en haut à droite.
@ menu-fichier | Le menu Fichier, en haut à droite.
- « 🗋 Nouveau projet » (Cmd+N) : repart de zéro en un clic. La lecture s'arrête, toutes les séquences et le song sont effacés (il reste une « Séquence 1 » vide d'une mesure), tous les pads sont vidés (les sons de démo aussi) et le tempo, le swing et les effets reviennent à leurs valeurs de départ (92 BPM, swing 58 %). La machine et le skin ne changent pas. Pense à enregistrer avant si tu veux garder ton travail. Cmd+Z remet tout comme avant.
- « 💾 Enregistrer le projet » (Cmd+S) : enregistre séquences, song, sons et réglages dans un fichier .mpcproj. Tous les sons sont copiés dans un dossier « nom-du-projet_sons » à côté du fichier : tu peux déplacer ou supprimer les fichiers d'origine, ou copier le projet sur un autre Mac (le .mpcproj et son dossier _sons ensemble), rien ne manquera.
- Si un son reste introuvable à l'ouverture, l'app le cherche aussi dans le dossier _sons et à côté du projet.
- « Enregistrer sous… » (Cmd+Maj+S) : une copie sous un autre nom.
- « 📁 Ouvrir un projet » (Cmd+O) : reprend un projet enregistré. Les 10 derniers sont aussi dans l'onglet « Projets » de la bibliothèque, à gauche.

# Sauvegarde automatique
- Ta session est sauvegardée toutes les 30 secondes et à la fermeture de l'app, sans que tu aies rien à faire.
- Au lancement suivant, une fenêtre « Session précédente » propose « ↺ Reprendre » ou « Nouvelle session ».
- Cela ne remplace pas « Enregistrer le projet » : seule la dernière session est gardée.

# Annuler et rétablir
- Cmd+Z annule la dernière opération, quelle qu'elle soit : note, son, réglage, séquence, skin… jusqu'à 200 fois.
- Cmd+Maj+Z (ou Cmd+Y) rétablit. Les boutons ↶ ↷ font la même chose.

# Exporter
- « ☰ Fichier › ⬇ Exporter l'audio » : WAV, AIFF, FLAC ou MP3 320 kb/s. La séquence courante est rendue 4 fois en boucle ; en mode Song, le morceau entier.
- « 📄 Grille texte » : enregistre la séquence sous forme de texte (une ligne par pad, des x pour les coups), ou en ouvre une dans la séquence courante.",
    },
    Chapter {
        title: "13. MIDI",
        body: "Onglet « 🎹 MIDI » (page Sample, touche SAMPLE).
@ onglet-midi | L'onglet MIDI, dans la page Sample.

# Entrées : jouer avec un contrôleur
- Branche ton contrôleur (pads, clavier) avant de lancer l'app ; il apparaît dans la liste. S'il n'y est pas, laisse-le branché, enregistre ton projet, puis quitte et relance l'app : les entrées sont cherchées au lancement seulement.
- Les notes 36 à 51 (C1 à D#2) jouent les pads 1 à 16, avec la vélocité. C'est la disposition habituelle des contrôleurs à pads.
- Quand 16 HAUTEURS est allumé (chapitre 4), les notes jouent le son choisi à toutes les hauteurs : un clavier MIDI devient un vrai clavier pour ce son.

# Sortie : piloter une autre machine
Choisis une sortie MIDI (⟳ actualise la liste des sorties) : la séquence y est envoyée pendant la lecture, avec les mêmes notes (36 à 51). Pratique pour faire jouer une vraie boîte à rythmes ou un logiciel. La hauteur des notes jouées en 16 HAUTEURS n'est pas envoyée.",
    },
    Chapter {
        title: "14. Skins, réglages et mises à jour",
        body: "# Skins
- Le skin de départ est « Papier anthracite » : fond gris anthracite, traits nets, angles droits, police à chasse fixe et accent orange (coups accentués, tête de lecture, sélection).
- Le bouton « Thème clair » en haut à droite, à côté de « ❓ Aide », passe à « Papier clair » (fond blanc cassé, traits noirs). Il devient alors « Thème sombre » pour revenir au gris anthracite.
- Menu « ☰ Fichier › 🎨 Skin » : « Papier anthracite », « Papier clair », « Gris anthracite », « Noir » ou « Clair ».
- Le skin et la machine sont gardés d'un lancement à l'autre.

# Mises à jour
- La version installée est affichée en haut à droite.
- Au démarrage, l'app regarde s'il existe une nouvelle version. Si oui, elle propose de l'installer : elle se télécharge, se remplace et se relance toute seule.
- Le bouton ⟳ à côté de la version relance la recherche.",
    },
    Chapter {
        title: "15. Séparer le son d'un pad en stems",
        body: "Le bouton « ✂ Stems » de la page Sample sépare le son d'un pad en 4 pistes : voix, batterie, basse et autres. Pratique pour récupérer un break de batterie, une ligne de basse ou une voix a cappella.

# Séparer
- Dans l'onglet « 〰 Sample » (touche SAMPLE), choisis le pad puis clique sur « ✂ Stems ».
- C'est la zone jouée du pad (entre DÉBUT et FIN) qui est séparée : découpe d'abord si tu ne veux qu'un passage. Ça marche aussi pour un son enregistré au micro ou étiré au tempo.
- Pour séparer un morceau entier, charge-le d'abord sur un pad.
- L'onglet « ✂ Stems » s'ouvre tout seul et la séparation démarre. La barre montre l'avancement : compte environ 12 s par minute de musique sur un Mac M3.
- Pendant le calcul, tu peux continuer à jouer et à éditer : la séparation tourne à part.

# Écouter et poser sur les pads
- Chaque stem a sa ligne de boutons : « ▶ Écouter » le fait entendre, « ■ Arrêter » le coupe.
- Choisis le pad de chaque stem dans sa liste « Pad ». Par défaut, ce sont les 4 premiers pads libres.
- « ⬇ Poser les 4 stems sur les pads… » les charge : une pastille de couleur apparaît devant leur nom dans la grille. Ensuite, découpe-les comme n'importe quel son (chapitre 8).
- « ⬇ Exporter… » enregistre un stem en WAV, AIFF, FLAC ou MP3.

# Où sont les fichiers
Les 4 stems sont rangés dans Musique › MPC Sampler › Stems › « nom du son - stems ». Si seule une partie du son est jouée, cette partie passe par Musique › MPC Sampler › Stems › Sons des pads. Clique sur le chemin affiché pour ouvrir le dossier dans le Finder.

# Premier usage
- Le modèle de séparation (HT-Demucs, environ 200 Mo) se télécharge une seule fois, avec sa propre barre de progression. Il faut une connexion Internet pour cette fois-là.
- La toute première séparation prend aussi une trentaine de secondes de plus : le Mac prépare le modèle pour sa puce.
- Pendant le calcul, l'app utilise 4 à 5 Go de mémoire.

> La séparation n'est pas parfaite : un peu de batterie peut rester dans « autres », ou de la grosse caisse dans « basse ». Écoute avant de poser.",
    },
    Chapter {
        title: "16. Raccourcis clavier",
        body: "# Lecture
- Espace : lecture / arrêt (depuis la pause : reprise)

# Édition
- Cmd+Z : annuler la dernière opération
- Cmd+Maj+Z ou Cmd+Y : rétablir
- Cmd+N : nouveau projet
- Cmd+O : ouvrir un projet
- Cmd+S : enregistrer le projet
- Cmd+Maj+S : enregistrer sous un autre nom
- Cmd+F (aide ouverte) : rechercher dans l'aide
- Échap : quitter la page Sample, la table de mixage, l'écran Autotune ou l'écran Harmoniser

# Pads (clavier Mac français)
- W X C V : pads 1 à 4
- Q S D F : pads 5 à 8
- A Z E R : pads 9 à 12
- 1 2 3 4 : pads 13 à 16

# Souris et trackpad
- Clic sur une case : poser ou effacer un coup
- Clic droit ou Maj + clic : coup accentué
- Molette sur un coup : vélocité
- Pincer ou Cmd + molette sur la forme d'onde : zoom
- Deux doigts ← → sur la forme d'onde : défiler",
    },
];

/// Captures d'écran de l'aide, intégrées à l'app (dossier assets/aide). Elles sont
/// annotées : cadres et étiquettes orange qui montrent où se trouve chaque fonction.
pub const CAPTURES: &[(&str, &[u8])] = &[
    (
        "ecran-principal",
        include_bytes!("../assets/aide/ecran-principal.png"),
    ),
    (
        "bibliotheque",
        include_bytes!("../assets/aide/bibliotheque.png"),
    ),
    ("grille", include_bytes!("../assets/aide/grille.png")),
    ("pads", include_bytes!("../assets/aide/pads.png")),
    ("hauteurs", include_bytes!("../assets/aide/hauteurs.png")),
    (
        "page-sample",
        include_bytes!("../assets/aide/page-sample.png"),
    ),
    ("egaliseur", include_bytes!("../assets/aide/egaliseur.png")),
    ("autotune", include_bytes!("../assets/aide/autotune.png")),
    (
        "harmoniser",
        include_bytes!("../assets/aide/harmoniser.png"),
    ),
    (
        "table-de-mixage",
        include_bytes!("../assets/aide/table-de-mixage.png"),
    ),
    (
        "menu-fichier",
        include_bytes!("../assets/aide/menu-fichier.png"),
    ),
    (
        "onglet-enregistrer",
        include_bytes!("../assets/aide/onglet-enregistrer.png"),
    ),
    (
        "onglet-song",
        include_bytes!("../assets/aide/onglet-song.png"),
    ),
    (
        "onglet-midi",
        include_bytes!("../assets/aide/onglet-midi.png"),
    ),
];

/// Une ligne « @ nom | légende » : le nom de la capture et sa légende.
pub fn capture_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("@ ")?;
    let (name, caption) = rest.split_once('|').unwrap_or((rest, ""));
    Some((name.trim(), caption.trim()))
}

/// Image décodée d'une capture (RGBA), ou `None` si le nom est inconnu.
pub fn decode_capture(name: &str) -> Option<egui::ColorImage> {
    let (_, png) = CAPTURES.iter().find(|(n, _)| *n == name)?;
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Texture d'une capture, décodée une seule fois puis gardée par egui.
fn capture_texture(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("aide-capture", name));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let tex = ctx.load_texture(
        format!("aide-{name}"),
        decode_capture(name)?,
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

fn zoom_id() -> egui::Id {
    egui::Id::unique("aide-capture-agrandie")
}

/// Une capture à la largeur du texte (sans dépasser sa taille réelle) ; un clic l'agrandit.
fn show_capture(ui: &mut egui::Ui, name: &str, caption: &str, terms: &[String]) {
    let Some(tex) = capture_texture(ui.ctx(), name) else {
        return;
    };
    let size = tex.resolution_vec2();
    let w = ui.available_width().min(size.x).max(1.0);
    ui.add_space(4.0);
    let r = ui
        .add(
            egui::Image::new(&tex)
                .fit_to_exact_size(egui::vec2(w, size.y * w / size.x))
                .sense(egui::Sense::click()),
        )
        .on_hover_cursor(egui::CursorIcon::ZoomIn)
        .on_hover_text("Cliquer pour agrandir");
    if r.clicked() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(zoom_id(), name.to_string()));
    }
    if !caption.is_empty() {
        let mut fmt = body_format(ui);
        fmt.italics = true;
        fmt.color = ui.visuals().weak_text_color();
        let job = highlighted(ui, caption, terms, fmt);
        ui.label(job);
    }
    ui.add_space(4.0);
}

/// Fenêtre qui montre en grand la capture cliquée dans l'aide.
pub fn zoom_window(ctx: &egui::Context) {
    let Some(name) = ctx.data(|d| d.get_temp::<String>(zoom_id())) else {
        return;
    };
    let Some(tex) = capture_texture(ctx, &name) else {
        return;
    };
    let mut open = true;
    let screen = ctx.content_rect().size();
    let size = tex.resolution_vec2();
    let scale = ((screen.x - 60.0) / size.x)
        .min((screen.y - 90.0) / size.y)
        .clamp(0.2, 1.0);
    let mut close = false;
    egui::Window::new("Capture d'écran")
        .id(egui::Id::unique("aide-capture-fenetre"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let r = ui
                .add(
                    egui::Image::new(&tex)
                        .fit_to_exact_size(size * scale)
                        .sense(egui::Sense::click()),
                )
                .on_hover_text("Cliquer ou Échap pour fermer");
            close = r.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
        });
    if !open || close {
        ctx.data_mut(|d| d.remove::<String>(zoom_id()));
    }
}

/// Affiche le texte d'un chapitre, en surlignant les mots de `terms`
/// (liste vide = rien à surligner).
pub fn show_body(ui: &mut egui::Ui, body: &str, terms: &[String]) {
    for line in body.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            ui.add_space(6.0);
        } else if let Some((name, caption)) = capture_line(line) {
            show_capture(ui, name, caption, terms);
        } else if let Some(h) = line.strip_prefix("# ") {
            ui.add_space(4.0);
            let fmt = egui::TextFormat::simple(
                egui::FontId::proportional(15.0),
                ui.visuals().strong_text_color(),
            );
            let job = highlighted(ui, h, terms, fmt);
            ui.label(job);
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                ui.add_space(8.0);
                ui.label("•");
                let job = highlighted(ui, item, terms, body_format(ui));
                ui.add(egui::Label::new(job).wrap());
            });
        } else if let Some(tip) = line.strip_prefix("> ") {
            let mut fmt = body_format(ui);
            fmt.italics = true;
            fmt.color = ui.visuals().weak_text_color();
            let job = highlighted(ui, tip, terms, fmt);
            ui.label(job);
        } else {
            let job = highlighted(ui, line, terms, body_format(ui));
            ui.label(job);
        }
    }
}

/// Mise en forme du texte courant de l'aide.
pub fn body_format(ui: &egui::Ui) -> egui::TextFormat {
    egui::TextFormat::simple(
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().text_color(),
    )
}

/// Une ligne du texte sans sa marque de mise en forme, pour l'aperçu des
/// résultats de recherche.
pub fn plain_line(line: &str) -> String {
    if let Some((_, caption)) = capture_line(line) {
        format!("Capture : {caption}")
    } else if let Some(h) = line.strip_prefix("# ") {
        h.to_string()
    } else if let Some(item) = line.strip_prefix("- ") {
        format!("• {item}")
    } else if let Some(tip) = line.strip_prefix("> ") {
        tip.to_string()
    } else {
        line.to_string()
    }
}

// ---------------------------------------------------------------------------
// Recherche dans l'aide
// ---------------------------------------------------------------------------

/// Ramène un caractère à sa forme de recherche : minuscule, sans accent.
/// Un caractère donne toujours exactement un caractère, pour pouvoir
/// retrouver la position d'origine et surligner le texte affiché.
fn fold_char(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
        'ç' => 'c',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ÿ' => 'y',
        'ñ' => 'n',
        '’' | '‘' => '\'',
        _ => c,
    }
}

/// Texte ramené à sa forme de recherche (minuscules, sans accents).
pub fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

/// Mots de la recherche, déjà ramenés à leur forme de recherche.
pub fn query_terms(query: &str) -> Vec<String> {
    fold(query)
        .split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|t| t.trim_matches(|c: char| c == '«' || c == '»' || c == '"'))
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Positions (en octets, dans `text`) des passages qui correspondent à l'un des
/// mots, triées et fusionnées quand elles se chevauchent.
pub fn match_ranges(text: &str, terms: &[String]) -> Vec<std::ops::Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let folded: Vec<char> = chars.iter().map(|&(_, c)| fold_char(c)).collect();
    let byte_at = |i: usize| chars.get(i).map_or(text.len(), |&(b, _)| b);
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    for term in terms {
        let t: Vec<char> = term.chars().collect();
        if t.is_empty() || t.len() > folded.len() {
            continue;
        }
        for i in 0..=folded.len() - t.len() {
            if folded[i..i + t.len()] == t[..] {
                ranges.push(byte_at(i)..byte_at(i + t.len()));
            }
        }
    }
    ranges.sort_by_key(|r| r.start);
    let mut merged: Vec<std::ops::Range<usize>> = Vec::new();
    for r in ranges {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// Un paragraphe (une ligne du texte) qui contient la recherche.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    /// Intertitre sous lequel se trouve le passage (vide s'il n'y en a pas).
    pub section: &'static str,
    /// La ligne telle qu'écrite dans le chapitre (avec « - », « # » ou « > »).
    pub line: &'static str,
}

/// Un chapitre qui correspond à la recherche.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub chapter: usize,
    /// Le titre du chapitre contient l'un des mots.
    pub title_match: bool,
    /// Les paragraphes qui contiennent l'un des mots, dans l'ordre du texte.
    pub passages: Vec<Passage>,
}

/// Cherche dans tous les chapitres. Un chapitre est retenu s'il contient
/// tous les mots de la recherche (dans son titre ou son texte, pas forcément
/// dans la même phrase). Les chapitres gardent l'ordre du sommaire ; on ne
/// garde que les paragraphes où apparaît au moins un des mots.
/// Une recherche vide ne renvoie rien.
pub fn search(query: &str) -> Vec<SearchHit> {
    search_in(CHAPTERS, query)
}

pub fn search_in(chapters: &[Chapter], query: &str) -> Vec<SearchHit> {
    let terms = query_terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (i, c) in chapters.iter().enumerate() {
        let text: Vec<String> = c.body.lines().map(searchable).collect();
        let all = fold(&format!("{}\n{}", c.title, text.join("\n")));
        if !terms.iter().all(|t| all.contains(t.as_str())) {
            continue;
        }
        let title_match = {
            let t = fold(c.title);
            terms.iter().any(|w| t.contains(w.as_str()))
        };
        let mut section = "";
        let mut passages = Vec::new();
        for line in c.body.lines() {
            let line = line.trim_end();
            if line.is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix("# ") {
                section = h;
            }
            let f = fold(&searchable(line));
            if terms.iter().any(|w| f.contains(w.as_str())) {
                passages.push(Passage { section, line });
            }
        }
        hits.push(SearchHit {
            chapter: i,
            title_match,
            passages,
        });
    }
    hits
}

/// Ce qu'on cherche dans une ligne : pour une capture, sa légende seulement (pas le nom du fichier).
fn searchable(line: &str) -> String {
    match capture_line(line.trim_end()) {
        Some((_, caption)) => caption.to_string(),
        None => line.to_string(),
    }
}

/// Texte avec les passages trouvés surlignés.
pub fn highlighted(
    ui: &egui::Ui,
    text: &str,
    terms: &[String],
    base: egui::TextFormat,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let mut hl = base.clone();
    hl.background = egui::Color32::from_rgb(0xF2, 0xC1, 0x2E);
    hl.color = egui::Color32::BLACK;
    let mut pos = 0;
    for r in match_ranges(text, terms) {
        job.append(&text[pos..r.start], 0.0, base.clone());
        job.append(&text[r.clone()], 0.0, hl.clone());
        pos = r.end;
    }
    job.append(&text[pos..], 0.0, base);
    job.wrap.max_width = ui.available_width();
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_capture_line_points_to_a_capture_that_decodes() {
        let mut used = Vec::new();
        for c in CHAPTERS {
            for line in c.body.lines() {
                if let Some((name, caption)) = capture_line(line.trim_end()) {
                    let img = decode_capture(name)
                        .unwrap_or_else(|| panic!("capture inconnue « {name} » ({})", c.title));
                    assert!(
                        img.resolution()[0] > 100 && img.resolution()[1] > 100,
                        "{name}"
                    );
                    assert!(!caption.is_empty(), "{name} sans légende");
                    used.push(name);
                }
            }
        }
        for (name, _) in CAPTURES {
            assert!(used.contains(name), "capture « {name} » jamais montrée");
        }
    }

    #[test]
    fn stems_only_from_a_pad() {
        let ch = CHAPTERS
            .iter()
            .find(|c| c.title.starts_with("15."))
            .unwrap();
        assert!(ch.title.contains("pad"));
        assert!(!ch.body.contains("Choisir un morceau"));
        assert!(ch.body.contains("clique sur « ✂ Stems »"));
        assert!(search("separer stems")
            .iter()
            .any(|h| CHAPTERS[h.chapter].title.starts_with("15.")));
    }

    #[test]
    fn equalizer_location_is_documented_with_a_capture() {
        let hits = search("egaliseur replie");
        assert!(hits
            .iter()
            .any(|h| CHAPTERS[h.chapter].title.starts_with("9.")));
        let ch9 = CHAPTERS[8].body;
        let eq = ch9.find("# Section Égaliseur").unwrap();
        assert!(eq < ch9.find("# Section Filtre").unwrap());
        assert!(ch9[eq..].contains("@ egaliseur"));
    }

    #[test]
    fn capture_file_names_are_not_searched() {
        // « onglet-midi » est un nom de fichier : seule la légende compte.
        assert!(search("onglet-midi").is_empty());
        assert_eq!(plain_line("@ pads | Les pads."), "Capture : Les pads.");
    }

    #[test]
    fn chapters_are_numbered_in_order_and_not_empty() {
        assert_eq!(CHAPTERS.len(), 16);
        for (i, c) in CHAPTERS.iter().enumerate() {
            assert!(c.title.starts_with(&format!("{}. ", i + 1)), "{}", c.title);
            assert!(c.body.trim().len() > 100, "{}", c.title);
        }
    }
    #[test]
    fn search_ignores_case_and_accents() {
        let a = search("VELOCITE");
        let b = search("vélocité");
        assert_eq!(a, b);
        assert!(a
            .iter()
            .any(|h| CHAPTERS[h.chapter].title == "7. La molette de vélocité"));
        let h = a.iter().find(|h| h.chapter == 6).unwrap();
        assert!(h.title_match);
        assert!(!h.passages.is_empty());
    }

    #[test]
    fn new_project_is_documented() {
        let hits = search("nouveau projet");
        assert!(hits
            .iter()
            .any(|h| h.chapter == 11 && !h.passages.is_empty()));
    }

    #[test]
    fn full_screen_is_documented() {
        let hits = search("plein ecran");
        assert!(hits.iter().any(|h| h.chapter == 7));
        assert!(search("echap").iter().any(|h| h.chapter == 15));
        // Les touches d'écoute du plein écran sont décrites avec lui.
        assert!(search("ecouter le sample play stop")
            .iter()
            .any(|h| h.chapter == 7));
    }

    #[test]
    fn library_is_documented() {
        assert!(search("bibliotheque glisse kit")
            .iter()
            .any(|h| h.chapter == 1));
        assert!(search("projets recents")
            .iter()
            .any(|h| h.chapter == 1 || h.chapter == 11));
    }

    #[test]
    fn studio_layout_is_documented() {
        // L'inspecteur à droite (chapitre 9) et le menu Fichier (chapitre 12).
        assert!(search("inspecteur egaliseur filtre")
            .iter()
            .any(|h| h.chapter == 8));
        assert!(search("fichier enregistrer sous")
            .iter()
            .any(|h| h.chapter == 11));
        assert!(search("barre du haut inspecteur")
            .iter()
            .any(|h| h.chapter == 1));
    }

    #[test]
    fn pads_and_sample_page_are_documented() {
        assert!(search("16 levels").iter().any(|h| h.chapter == 3));
        assert!(search("full level").iter().any(|h| h.chapter == 3));
        assert!(search("touche sample page").iter().any(|h| h.chapter == 1));
        assert!(search("page sample sequenceur echap")
            .iter()
            .any(|h| h.chapter == 7));
    }

    #[test]
    fn mixer_is_documented() {
        assert!(search("table de mixage").iter().any(|h| h.chapter == 8));
        assert!(search("vu-metre").iter().any(|h| h.chapter == 8));
    }

    #[test]
    fn empty_or_unknown_query_finds_nothing() {
        assert!(search("").is_empty());
        assert!(search("   ").is_empty());
        assert!(search("zzqxw").is_empty());
    }

    #[test]
    fn all_words_must_be_in_the_chapter() {
        let one = search("swing");
        let both = search("swing sp-1200");
        assert!(!both.is_empty());
        assert!(both.len() <= one.len());
        for h in &both {
            let all = fold(&format!(
                "{}\n{}",
                CHAPTERS[h.chapter].title, CHAPTERS[h.chapter].body
            ));
            assert!(all.contains("swing") && all.contains("sp-1200"));
        }
        // Les chapitres gardent l'ordre du sommaire.
        assert!(one.windows(2).all(|w| w[0].chapter < w[1].chapter));
    }

    #[test]
    fn passages_keep_their_section_heading() {
        let hits = search("Note Repeat");
        let h = hits.iter().find(|h| h.chapter == 4).expect("chapitre 5");
        let p = h
            .passages
            .iter()
            .find(|p| p.line.starts_with("Dans la barre de la séquence, active"))
            .unwrap();
        assert_eq!(p.section, "Note Repeat");
    }

    #[test]
    fn each_chapter_is_found_by_its_title() {
        for (i, c) in CHAPTERS.iter().enumerate() {
            let words = c.title.split_once(". ").unwrap().1;
            let hits = search(words);
            assert!(
                hits.iter().any(|h| h.chapter == i && h.title_match),
                "{}",
                c.title
            );
        }
    }

    #[test]
    fn match_ranges_point_at_the_accented_text() {
        let text = "La Vélocité, c'est la vélocité.";
        let r = match_ranges(text, &query_terms("velocite"));
        assert_eq!(r.len(), 2);
        assert_eq!(&text[r[0].clone()], "Vélocité");
        assert_eq!(&text[r[1].clone()], "vélocité");
        // Chevauchements fusionnés.
        let r = match_ranges("tempo", &query_terms("temp empo"));
        assert_eq!(r, vec![0..5]);
        assert!(match_ranges("abc", &[]).is_empty());
    }

    #[test]
    fn fold_keeps_one_char_per_char() {
        for c in CHAPTERS {
            assert_eq!(fold(c.body).chars().count(), c.body.chars().count());
        }
        assert_eq!(fold("Ça Évite L’ÉTÉ"), "ca evite l'ete");
    }
}
