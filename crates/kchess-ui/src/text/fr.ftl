# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Pages

page-home = Accueil
page-online = Jouer sur Lichess
page-online-short = Jouer en ligne
page-computer = Jouer contre l’ordinateur
page-computer-short = Ordinateur
page-local = Sur l’échiquier
page-puzzles = Problèmes
page-practice = Entraînement
page-openings = Ouvertures
page-studies = Études
page-books = Livres
page-analysis = Échiquier d’analyse
page-editor = Éditeur d’échiquier
page-history = Vos parties
page-database = Base de parties
page-database-short = Base
page-insights = Statistiques
page-watch = Regarder
page-tournaments = Tournois
page-teams = Équipes
page-players = Joueurs
page-friends = Abonnements
page-settings = Réglages

nav-play = Jouer
nav-train = S’entraîner
nav-review = Revoir
nav-lichess = Lichess

## The shell

go-back = Retour
go-forward = Suivant
drop-to-open = Ouvrir
offline = Hors ligne
offline-detail = Le jeu local, l’analyse et les contenus téléchargés restent disponibles
settings = Réglages
hide-sidebar = Masquer la barre latérale
show-sidebar = Afficher la barre latérale
development-build = Version de développement
page-your-move = { $page }, à vous de jouer
page-game-in-progress = { $page }, partie en cours
flip-board = Retourner l’échiquier

activity = Activité
activity-named = Activité : { $running }
activity-show-running = Afficher les tâches en cours
activity-show = Afficher
activity-more = { $first } · { $more } de plus
activity-reviewing = Analyse d’une partie…
activity-reviewing-move = Analyse d’une partie · coup { $move_number } sur { $total }
activity-waiting = { $waiting } en attente
activity-puzzles = Problèmes · { $progress }
activity-syncing-games = Synchronisation de vos parties…
activity-updating-account = Mise à jour de votre compte Lichess…
activity-finding-opponent = Recherche d’un adversaire…
activity-waiting-for-lichess = En attente de Lichess…

## Shared widgets

cancel = Annuler
name = Nom
try-again = Réessayer
no-messages = Aucun message
earlier-position = Position antérieure
back-to-game = Retour à la partie
show-all = Tout afficher
open-named = Ouvrir { $name }
show-secret = Afficher { $name }
hide-secret = Masquer { $name }
games-per-page = Parties par page
previous-page = Page précédente
next-page = Page suivante
score = score
result-summary = { $label } : { $games } · { $won } gagnées, { $drawn } nulles, { $lost } perdues · score { $score } %
page-range =
    { $first }–{ $last } sur { $count ->
        [one] { $count } partie
       *[other] { $count } parties
    }

size-bytes = { $size } o
size-kilobytes = { $size } Ko
size-megabytes = { $size } Mo
size-gigabytes = { $size } Go

time-never = jamais
time-just-now = à l’instant
minutes-ago = il y a { $minutes } min
hours-ago = il y a { $hours } h
days-ago =
    { $days ->
        [one] il y a { $days } jour
       *[other] il y a { $days } jours
    }
due-in-minutes = dans { $minutes } min
due-in-hours = dans { $hours } h
due-in-days =
    dans { $days ->
        [one] { $days } jour
       *[other] { $days } jours
    }

spoken-hours =
    { $hours ->
        [one] { $hours } heure
       *[other] { $hours } heures
    }
spoken-minutes =
    { $minutes ->
        [one] { $minutes } minute
       *[other] { $minutes } minutes
    }
spoken-seconds =
    { $seconds ->
        [one] { $seconds } seconde
       *[other] { $seconds } secondes
    }

## Counts

games-count =
    { $count ->
        [one] { $count } partie
       *[other] { $count } parties
    }
puzzles-count =
    { $count ->
        [one] { $count } problème
       *[other] { $count } problèmes
    }
lines-count =
    { $count ->
        [one] { $count } variante
       *[other] { $count } variantes
    }
positions-count =
    { $count ->
        [one] { $count } position
       *[other] { $count } positions
    }
endgames-count =
    { $count ->
        [one] { $count } finale
       *[other] { $count } finales
    }
reviewed-games-count =
    { $count ->
        [one] { $count } partie analysée
       *[other] { $count } parties analysées
    }
days-count =
    { $days ->
        [one] { $days } jour
       *[other] { $days } jours
    }
days-per-move =
    { $days ->
        [one] { $days } jour par coup
       *[other] { $days } jours par coup
    }
add-players =
    { $count ->
        [0] Ajouter des joueurs
        [one] Ajouter { $count } joueur
       *[other] Ajouter { $count } joueurs
    }

## Home

side-white = Blancs
side-black = Noirs
you-play-white = Vous jouez les Blancs
you-play-black = Vous jouez les Noirs
your-move = À vous de jouer
stockfish-to-move = Au tour de Stockfish
move-number = Coup { $number }
full-strength = Pleine puissance
stockfish-level = Stockfish · { $level }
play = Jouer
play-the-computer = Jouer contre l’ordinateur
continue = Continuer
review = Revoir
review-last-game = Revoir la dernière partie
analysis-board = Échiquier d’analyse
over-the-board = Sur l’échiquier
play-on-lichess = Jouer sur Lichess
puzzles = Problèmes
game-players = { $white } – { $black }
game-in-variant = { $game }, { $variant }
todays-practice = Entraînement du jour
your-mistakes = Vos erreurs
missed-endgames = Finales ratées
missed-puzzles = Problèmes ratés
your-games = Vos parties
recent-games = Parties récentes
no-games-yet = Aucune partie
no-games-yet-detail = Les parties jouées ici sont listées avec leurs résultats.
start-here = Commencez ici
start-computer-detail = Tous les niveaux, sans compte ni connexion.
solve-puzzles = Résoudre des problèmes
solve-puzzles-detail = Hors ligne, une fois la base de problèmes téléchargée (environ { $size }).
connect-lichess = Connecter Lichess
connect-lichess-detail = Pour jouer en ligne, rejoindre des tournois et synchroniser vos parties et classements.
lichess = Lichess
chesscom = Chess.com
lichess-detail = Jouez en ligne et synchronisez vos classements et parties
lichess-games-hint = Établi à partir de vos parties classées synchronisées. Lichess n’a pas d’historique de classement pour ce compte.
chesscom-games-hint = Établi à partir de vos parties classées synchronisées.
games = Parties
ratings = Classements
sync-games = Synchroniser
needs-lichess-connection = Nécessite une connexion à Lichess
no-synced-games = Aucune partie synchronisée
no-synced-games-detail = Les parties synchronisées restent sur cet ordinateur, pour revoir et travailler vos erreurs.
speed-rating = Classement { $speed } { $rating }
speed-unrated = Classement { $speed }
record-won = V
record-lost = D
record-drawn = N
speed-bullet = Bullet
speed-blitz = Blitz
speed-rapid = Rapide
speed-classical = Classique
speed-correspondence = Correspondance
speed-puzzles = Problèmes
speed-ultrabullet = UltraBullet
speed-daily-960 = Différé 960
variant-standard = Standard
variant-chess960 = Échecs960
variant-king-of-the-hill = Roi de la colline
variant-three-check = Trois échecs
variant-antichess = Qui perd gagne
variant-atomic = Atomique
variant-horde = Horde
variant-racing-kings = Course des rois
variant-crazyhouse = Crazyhouse
variant-standard-hint = Les échecs classiques.
variant-chess960-hint = Les pièces de la première rangée sont mélangées ; le roque reste possible.
variant-king-of-the-hill-hint = Gagnez en amenant votre roi sur l’une des quatre cases centrales.
variant-three-check-hint = Gagnez en donnant échec trois fois.
variant-antichess-hint = Les prises sont obligatoires ; perdez toutes vos pièces pour gagner.
variant-atomic-hint = Les prises explosent et retirent toutes les pièces voisines sauf les pions.
variant-horde-hint = Les Blancs ont 36 pions et doivent mater ; les Noirs doivent tous les prendre.
variant-racing-kings-hint = Aucun échec permis ; le premier roi à la huitième rangée gagne.
variant-crazyhouse-hint = Les pièces prises changent de camp et peuvent être reposées sur l’échiquier.
piece-pawn = pion
piece-knight = cavalier
piece-bishop = fou
piece-rook = tour
piece-queen = dame
piece-king = roi
side-white-lower = blancs
side-black-lower = noirs
