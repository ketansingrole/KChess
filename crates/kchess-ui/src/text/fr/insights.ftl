# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Draw

insights-in-a-row-now = { $f64 } de suite actuellement
insights-no-streak-now = Aucune série en cours
insights-acpl = {" "}· ACPL { $round }
insights-won-drawn-lost = { $win } gagnées · { $draw } nulles · { $loss } perdues
insights-score = Score
insights-streaks = Séries
insights-accuracy = Précision
insights-no-saved-online-games-to-explore = Aucune partie en ligne à explorer
insights-insights-finds-patterns-in-your-synced = Les statistiques repèrent des tendances dans vos parties synchronisées : ouvertures, résultats et erreurs.
insights-follow-a-player = Suivre un joueur
insights-analyse-a-pgn = Analyser un PGN
insights-no-finished-games-match = Aucune partie terminée ne correspond
insights-sync-games-from-history-or-widen = Synchronisez des parties depuis Vos parties, ou élargissez les filtres
insights-open-history = Ouvrir l’historique
insights-loading-insights = Chargement des statistiques…
insights-widen-the-filters-to-include-more = Élargissez les filtres pour inclure plus de parties.
insights-account = Compte
insights-speed = Cadence
insights-period = Période
insights-rated-or-casual = Classé ou amical
insights-variant = Variante
insights-by-clock = Selon la pendule

## Figures

insights-short-of-time = En manque de temps
insights-time-to-spare = Temps confortable
insights-min-s = { $whole } min { $whole2 } s
insights-with-time-to-spare = { $rate } avec du temps
insights-by-colour = Par couleur
insights-by-speed = Par cadence
insights-by-opponent-rating = Par classement adverse
insights-by-game-length = Par durée de partie
insights-by-day = Par jour
insights-by-time-of-day = Par heure
insights-how-games-ended = Fin des parties

## Page

insights-all-speeds = Toutes les cadences
insights-all-time = Depuis toujours
insights-last-30-days = 30 derniers jours
insights-last-90-days = 90 derniers jours
insights-last-year = Année passée
insights-rated-and-casual = Classé et amical
insights-rated-only = Classé seulement
insights-casual-only = Amical seulement
insights-standard = Standard

## Sections

insights-clock-at-move = Pendule au coup { $at_move }
insights-left = { $round } % restant
insights-opponent = Adversaire { $round } %
insights-blunders-per-100-moves-short-of = Gaffes pour 100 coups en manque de temps
insights-opening = Ouverture
insights-middlegame = Milieu de jeu
insights-endgame = Finale
insights-a-move = { $seconds } par coup
insights-of-time = { $whose ->
        [their] {" "}· { $round } % de son temps
       *[your] {" "}· { $round } % de votre temps
    }
insights-time-use = Gestion du temps
insights-their-pawn-structures = Ses structures de pions
insights-opponents-pawn-structures = Structures de pions adverses
insights-your-pawn-structures = Vos structures de pions
insights-times =
    { $count ->
        [1] une fois
       *[other] { $count } fois
    }
insights-tactics-you-miss = Tactiques manquées
insights-get-the-tablebases = Obtenir les tables
insights-endgames = Finales
insights-let-go = { $let_go } laissées filer
insights-let-go-2 = { $material } : { $let_go } laissées filer
insights-won-endgames = Finales gagnantes
insights-drawn-endgames = Finales nulles
insights-best-weakest-at-least-5-games = Meilleure : { $top } · plus faible : { $bottom } (5 parties au moins)
insights-no-opening-has-two-synced-games = Aucune ouverture n’a encore deux parties synchronisées
insights-as-white = { $as_white } avec les Blancs

## Counts

insights-wins-count =
    { $count ->
        [one] { $count } victoire
       *[other] { $count } victoires
    }
insights-losses-count =
    { $count ->
        [one] { $count } défaite
       *[other] { $count } défaites
    }
insights-games-with-clocks = { $count ->
    [one] { $count } partie avec pendule
   *[other] { $count } parties avec pendules
}
