//! Section Aide : chapitres affichés dans la fenêtre « ❓ Aide ».
//!
//! Mise en forme minimale du texte : une ligne « # » = intertitre, « - » = puce,
//! « > » = astuce, ligne vide = nouveau paragraphe.

use eframe::egui::{self, RichText};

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
- Mets tes propres sons : clique sur le nom d'une ligne puis « 📂 Charger un son » en bas, ou « Charger un kit (dossier) » pour tout un dossier.
- Enregistre ton travail avec « 💾 Enregistrer le projet » (Cmd+S). De toute façon, l'app fait une sauvegarde automatique toutes les 30 secondes.
- Une erreur ? Cmd+Z annule la dernière opération.

# Faire une boucle à partir d'un son
- Charge un morceau ou un break sur un pad, puis regarde « Tempo du son » au-dessus de la forme d'onde.
- « ⇥ Appliquer au projet » met le séquenceur au même tempo. À l'inverse, « ⇤ Caler le son sur le projet » met le son au tempo du séquenceur, sans changer sa hauteur.
- « ⟲ 1 mesure » ou « ⟲ 2 mesures » découpe une boucle exacte ; ajuste DÉBUT et FIN à la souris si besoin (chapitre 8).",
    },
    Chapter {
        title: "2. L'écran et le transport",
        body: "# L'écran LCD (en haut à gauche)
Il affiche la séquence en cours, la mesure et le temps qui jouent, le tempo, le swing et l'état (STOP, PLAY, REC, PAUSE).

# Les touches de transport (sous la grille)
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

# Poser et effacer
- Clic sur une case vide : pose un coup, à la vélocité choisie dans la barre (« Vélocité »).
- Clic sur un coup : l'efface.
- Clic droit (ou Maj + clic) : coup accentué (vélocité maximale, 127). Un second clic droit l'enlève.
- Molette (ou deux doigts sur le trackpad) au-dessus d'un coup : change sa vélocité. Plus la case est claire, plus le coup est fort.

# Au début de chaque ligne
- M (Mute) : coupe le son de cette piste dans le séquenceur. Le pad reste jouable au clavier.
- S (Solo) : n'entend que cette piste. Tu peux mettre plusieurs pistes en solo.
- Le numéro : joue le pad.
- Le nom : sélectionne le pad pour le régler dans l'éditeur du bas.

# Plus de lignes
« ＋ Ajouter une ligne » sous la grille affiche les pads suivants, jusqu'à 16.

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
- À la souris : clique sur le numéro au début de la ligne.
- Avec un contrôleur MIDI : voir le chapitre MIDI.

# Régler un pad
Clique sur le nom du son au début de sa ligne. L'éditeur du bas affiche alors ce pad : forme d'onde, filtre, volume, effets.",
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
Active « 🔁 Note Repeat » et choisis une valeur (1/16 par exemple). Tant que tu tiens un pad, il se répète à ce rythme, calé sur le tempo. Pratique pour les roulements de charleston. En enregistrement, les répétitions s'inscrivent dans la séquence.",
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
- Ajoute des étapes : chaque étape joue une séquence un certain nombre de fois.
- Coche « Mode Song » (en haut ou dans l'onglet) pour que la lecture enchaîne les étapes dans l'ordre.
- La durée totale du morceau s'affiche en mesures et en minutes ; l'étape qui joue est mise en évidence.",
    },
    Chapter {
        title: "7. La molette de vélocité",
        body: "La molette graduée à côté des touches de transport règle la vélocité, c'est-à-dire la force d'un coup (1 à 127).

- Quand tu poses une note ou tournes la molette de la souris sur une note, la molette s'y attache : elle affiche « Pad n · mesure.temps » et règle cette note-là.
- Sinon, elle règle la force des nouvelles notes (« Nouvelles notes »).
- Pour la tourner : glisse dessus avec la souris, utilise la molette ou le trackpad, ou glisse le curseur.",
    },
    Chapter {
        title: "8. Éditer un sample",
        body: "Onglet « 〰 Sample », pour le pad sélectionné.

# Charger, écouter, retirer
- « 📂 Charger un son » : WAV, AIFF, MP3, FLAC, OGG, M4A/AAC, CAF.
- « ▶ Écouter » joue le son ; un trait blanc suit la lecture sur la forme d'onde.
- « 🗑 Retirer le son » vide le pad (les notes de la grille restent).

# Début et fin
- Clique ou glisse sur la forme d'onde : le marqueur le plus proche se déplace (vert = DÉBUT, rouge = FIN). Seule la partie entre les deux est jouée.
- « Boucle » : la zone se répète jusqu'au coup suivant sur ce pad ou jusqu'à l'arrêt.
- « ↺ Son entier » remet les marqueurs aux extrémités.

# Tempo du son (BPM)
- Au-dessus de la forme d'onde, la ligne « Tempo du son » affiche le tempo du sample du pad sélectionné (la zone entre DÉBUT et FIN), calculé à partir de ses coups, et sa fiabilité (élevée, moyenne, faible). Ce n'est pas le tempo du projet, qui reste en haut de la fenêtre. Il est recalculé dès que tu lâches un marqueur.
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
- Qualité : jusqu'à 10 % d'écart, la différence est quasi inaudible ; jusqu'à 25 %, très bonne ; au-delà, les attaques (caisse claire, charleston) deviennent un peu moins sèches et les sons tenus peuvent sonner légèrement « métalliques ». L'info-bulle du bouton donne la qualité attendue.
- Limite : de la moitié au double du tempo du son (par exemple de 46 à 184 BPM pour un son à 92). Au-delà, le bouton est grisé.
- Cmd + Z rend le son d'origine. Le son étiré est gardé dans le projet : à l'enregistrement, une copie WAV est écrite dans le dossier « <projet>_sons ».
- Sur un long morceau, le calcul peut prendre une ou deux secondes.
- La couleur de la machine (12 bits, MPC60, SP-1200…) est appliquée après l'étirement, comme si la machine avait échantillonné le son déjà calé.

# Boucle auto (1 ou 2 mesures)
- Sous le tempo du son, « ⟲ 1 mesure » et « ⟲ 2 mesures » règlent DÉBUT et FIN sur une boucle exacte, cochent « Boucle » et zooment sur la zone. Une mesure à 4 temps dure 240 ÷ BPM secondes (2,61 s à 92 BPM).
- « calée sur » : « début de la zone » fait partir la boucle du marqueur DÉBUT ; « premier coup » la fait partir du premier coup qui suit (le silence du début est sauté).
- Le calcul prend le tempo du son (avec ×2 / ÷2 si tu les as utilisés), ou celui du projet si le son n'a pas de tempo net. Le tempo utilisé est rappelé en bout de ligne.
- Pour une autre boucle plus loin dans le son, place d'abord DÉBUT à l'endroit voulu.
- Bouton grisé : son info-bulle dit pourquoi (son trop court, avec le nombre de mesures disponibles, ou aucun coup après DÉBUT).

# Régler la boucle à la main
- La boucle auto n'est qu'un point de départ : glisse DÉBUT (vert) et FIN (rouge) sur la forme d'onde pour la recaler. Zoome (« Début », « Fin ») pour placer chaque marqueur au plus près du coup.
- « ▶ Écouter » fait tourner la boucle pour vérifier qu'elle s'enchaîne sans à-coup (STOP l'arrête) ; le tempo du son est recalculé sur la nouvelle zone.
- Cmd + Z annule la boucle auto comme chaque déplacement de marqueur.

# Zoomer pour découper précisément
- Pince le trackpad ou fais Cmd + molette sur la forme d'onde : le zoom se fait autour du pointeur, jusqu'à voir chaque échantillon.
- Glisse à deux doigts vers la gauche ou la droite (ou utilise la barre sous le son) pour te déplacer.
- Boutons : − et ＋ ; « Zone » montre la partie entre DÉBUT et FIN ; « Début » et « Fin » font un gros plan sur un marqueur ; « Tout » revient au son entier.

# Découper en tranches (chop)
- « Découper la zone en » 2, 4, 8 ou 16 : tranches égales, placées sur ce pad et les suivants.
- « ✂ Aux attaques » : une tranche par coup détecté. Le curseur « sensibilité » règle combien d'attaques sont trouvées.",
    },
    Chapter {
        title: "9. Filtre & mix, Effets",
        body: "# Onglet « 🎚 Filtre & mix » (pour le pad sélectionné)
- Volume, Panoramique (gauche / droite).
- Accord : de −24 à +24 demi-tons. Sur la SP-1200, le son change de hauteur à la manière de la machine (avec son grain).
- Filtre : passe-bas, passe-haut ou passe-bande, avec fréquence et résonance.
- Envoi réverbération et Envoi delay : la quantité de son envoyée vers les effets.

# Onglet « ✨ Effets » (communs à tous les pads)
- Réverbération : niveau, taille, amortissement.
- Delay calé sur le tempo (1/4, 1/8 pointée, 1/8, 1/16) : niveau et répétitions.",
    },
    Chapter {
        title: "10. Enregistrer un son",
        body: "Onglet « 🎙 Enregistrer » : le son enregistré va sur le pad sélectionné.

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

# La case « Couleur »
- Cochée : les sons passent par la conversion de la machine choisie.
- Décochée : tu entends les sons d'origine, sans coloration.

Le choix de machine et la case Couleur sont gardés d'un lancement à l'autre.",
    },
    Chapter {
        title: "12. Projets, sauvegarde et export",
        body: "# Projets
- « 💾 Enregistrer le projet » (Cmd+S) : enregistre séquences, song, sons et réglages dans un fichier .mpcproj. Les sons enregistrés ou découpés sont copiés dans un dossier à côté.
- « Enregistrer sous… » : une copie sous un autre nom.
- « 📁 Ouvrir un projet » : reprend un projet enregistré.

# Sauvegarde automatique
- Ta session est sauvegardée toutes les 30 secondes et à la fermeture de l'app, sans que tu aies rien à faire.
- Au lancement suivant, une fenêtre « Session précédente » propose « ↺ Reprendre » ou « Nouvelle session ».
- Cela ne remplace pas « Enregistrer le projet » : seule la dernière session est gardée.

# Annuler et rétablir
- Cmd+Z annule la dernière opération, quelle qu'elle soit : note, son, réglage, séquence, skin… jusqu'à 200 fois.
- Cmd+Maj+Z (ou Cmd+Y) rétablit. Les boutons ↶ ↷ font la même chose.

# Exporter
- « ⬇ Exporter l'audio » : WAV, AIFF, FLAC ou MP3 320 kb/s. La séquence courante est rendue 4 fois en boucle ; en mode Song, le morceau entier.
- « 📄 Grille texte » : enregistre la séquence sous forme de texte (une ligne par pad, des x pour les coups), ou en ouvre une dans la séquence courante.",
    },
    Chapter {
        title: "13. MIDI",
        body: "Onglet « 🎹 MIDI ».

# Entrées : jouer avec un contrôleur
- Branche ton contrôleur (pads, clavier) ; il apparaît dans la liste. Sinon, clique « Actualiser la liste ».
- Les notes 36 à 51 (C1 à D#2) jouent les pads 1 à 16, avec la vélocité. C'est la disposition habituelle des contrôleurs à pads.

# Sortie : piloter une autre machine
Choisis une sortie MIDI : la séquence y est envoyée pendant la lecture, avec les mêmes notes (36 à 51). Pratique pour faire jouer une vraie boîte à rythmes ou un logiciel.",
    },
    Chapter {
        title: "14. Skins, réglages et mises à jour",
        body: "# Skins
En haut : « Gris anthracite », « Noir » ou « Clair ». Le skin, la machine et la case Couleur sont gardés d'un lancement à l'autre.

# Mises à jour
- La version installée est affichée en haut à droite.
- Au démarrage, l'app regarde s'il existe une nouvelle version. Si oui, elle propose de l'installer : elle se télécharge, se remplace et se relance toute seule.
- Le bouton ⟳ à côté de la version relance la recherche.",
    },
    Chapter {
        title: "15. Séparer un morceau en stems",
        body: "L'onglet « ✂ Stems » (en bas) sépare un morceau en 4 pistes : voix, batterie, basse et autres. Pratique pour récupérer un break de batterie, une ligne de basse ou une voix a cappella.

# Séparer
- Clique sur « 📂 Choisir un morceau… » : WAV, AIFF, MP3, FLAC, OGG ou M4A.
- Clique sur « ✂ Séparer en 4 stems ». La barre montre l'avancement : compte environ 12 s par minute de musique sur un Mac M3.
- Pendant le calcul, tu peux continuer à jouer et à éditer : la séparation tourne à part.

# Écouter et poser sur les pads
- Chaque stem a sa forme d'onde : « ▶ Écouter » (ou un clic sur la forme d'onde) le fait entendre, « ■ Arrêter » le coupe.
- Choisis le pad de chaque stem dans sa liste « Pad ». Par défaut, ce sont les 4 premiers pads libres.
- « ⬇ Poser les 4 stems sur les pads… » les charge : une pastille de couleur apparaît devant leur nom dans la grille. Ensuite, découpe-les comme n'importe quel son (chapitre 8).
- « ⬇ Exporter… » enregistre un stem en WAV, AIFF, FLAC ou MP3.

# Où sont les fichiers
Les 4 stems sont rangés dans Musique › MPC Sampler › Stems › « nom du morceau - stems ». Clique sur le chemin affiché pour ouvrir le dossier dans le Finder.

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
- Cmd+S : enregistrer le projet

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

/// Affiche le texte d'un chapitre.
pub fn show_body(ui: &mut egui::Ui, body: &str) {
    for line in body.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            ui.add_space(6.0);
        } else if let Some(h) = line.strip_prefix("# ") {
            ui.add_space(4.0);
            ui.label(RichText::new(h).strong().size(15.0));
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                ui.add_space(8.0);
                ui.label("•");
                ui.add(egui::Label::new(item).wrap());
            });
        } else if let Some(tip) = line.strip_prefix("> ") {
            ui.label(RichText::new(tip).italics().weak());
        } else {
            ui.label(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters_are_numbered_in_order_and_not_empty() {
        assert_eq!(CHAPTERS.len(), 16);
        for (i, c) in CHAPTERS.iter().enumerate() {
            assert!(c.title.starts_with(&format!("{}. ", i + 1)), "{}", c.title);
            assert!(c.body.trim().len() > 100, "{}", c.title);
        }
    }
}
