# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Activity

data-today = Aujourd’hui
data-yesterday = Hier

## Database target

data-new-database = Nouvelle base
data-new-study = Nouvelle étude
data-copy-to-a-database = Copier dans une base
data-copy = Copier { $f64 }
data-copy-anyway = Copier quand même

## Event rows

data-starts = commence { $time }
data-players = { $name }, { $clock } { $rated }, { $as_f64 } joueurs, { $state }{ $playable }
data-rated = Classé
data-casual = Amical

## Game db

data-downloading-lichess-games = Parties Lichess en téléchargement · { $month } · { $f64 }
data-downloading-broadcast-games = Parties retransmises en téléchargement · { $month }
data-downloading-broadcast-games-2 = Téléchargement des parties retransmises…
data-downloading-engine-games = Téléchargement de parties de moteurs…
data-downloading = Téléchargement · { $f64 }
data-downloading-games = Téléchargement des parties…
data-building-the-opening-tree = Construction de l’arbre d’ouvertures · { $f64 }
data-importing = Importation · { $f64 }
data-importing-2 = Importation…
data-import-anyway = Importer quand même
data-import = Importer
data-import-pgn = Importer un PGN

## Game db list

data-against = { $white } contre { $black }, { $result }

## Player search

data-online = { $label }, en ligne

## Puzzle db

data-delete-the-puzzle-database = Supprimer la base de problèmes ?
data-this-removes-the-puzzles-stored-on = Les problèmes enregistrés sur cet ordinateur seront supprimés. Storm, Streak, Rush et les problèmes hors ligne ne marcheront plus tant que vous ne les aurez pas retéléchargés. Vos scores sont conservés.
data-delete = Supprimer
data-saving-puzzles = Enregistrement des problèmes…
data-the-download-failed = Le téléchargement a échoué
data-picked-so-far = { $text } · { $kept } retenus jusqu’ici
data-on-disk = { $f64 } · { $f642 } sur le disque
data-downloaded = {" "}· téléchargé { $day }
data-download-anyway = Télécharger quand même
data-update = Actualiser
data-download-a-fresh-sample-300-mb = Télécharger un nouvel échantillon (~300 Mo)
data-delete-the-puzzles = Supprimer les problèmes
data-about-300-mb-for-offline-puzzles = Environ 300 Mo · problèmes hors ligne, Storm, Streak et Rush
data-download = Télécharger
data-about-300-mb-download-keeps-100 = Environ 300 Mo à télécharger · garde 100 000 problèmes
data-download-puzzle-database = Télécharger les problèmes
data-puzzle-database = Base de problèmes
data-for-offline-puzzles-storm-streak-and = Pour les problèmes hors ligne, Storm, Streak et Rush

## Rating history

data-puzzle = Problèmes
data-all = Tout
data-rating-history-from-to = Historique du classement { $label } de { $round } à { $round2 }
data-rating-history = Historique du classement
data-rating-history-2 = Historique du classement { $label }
data-speed = Cadence
data-period = Période
data-no-rating-points = Aucun point de classement
data-try-another-mode-or-date-range = Essayez un autre mode ou une autre période
data-now = { $now } actuel ·
data-over-range = sur la période

## Room

data-is-free-this-could-take-about = { $free } libres. Cela pourrait prendre environ { $f64 }.
data-is-free = { $free } libres.
data-your-disk-is-almost-full = Votre disque est presque plein
data-rating-now = { $now } actuel ·
data-event-summary = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } joueur
   *[other] { $players } joueurs
}, { $state }
data-event-summary-watch-only = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } joueur
   *[other] { $players } joueurs
}, { $state }, à regarder seulement dans KChess
data-event-finished = terminé
data-event-running = en cours
data-rated-lower = classé
data-casual-lower = amical
data-downloading-bytes = Téléchargement… { $received }
data-downloading-bytes-of = Téléchargement… { $received } sur { $total }
