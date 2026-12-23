# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Clock

local-bottom-player = Joueur du bas
local-top-player = Joueur du haut
local-player = Joueur { $index }
local-player-clock-press-after-your-move = Pendule du joueur { $index }, { $time }. Appuyez après votre coup.
local-rotate-player-clock-currently-degrees = Tourner la pendule du joueur { $index }, actuellement { $degrees } degrés
local-player-1 = Joueur 1
local-player-1-minutes = Minutes du joueur 1
local-player-2 = Joueur 2
local-player-2-minutes = Minutes du joueur 2
local-increment = Incrément
local-increment-in-seconds = Incrément en secondes
local-layout = Disposition
local-clock-layout = Disposition de la pendule
local-rotate = Tourner
local-reset = Remettre à zéro
local-pause = Pause
local-start = Démarrer
local-space-switches-turns-p-pauses = Espace change de tour · P met en pause
local-time-up = Temps écoulé
local-your-turn = À vous
local-waiting = En attente
local-ready = Prêt

## Draw

local-shared-board = Échiquier partagé
local-chess-clock = Pendule d’échecs
local-either-player-can-say-e-four = Chaque joueur peut dire « E four » ou « Knight F three »
local-to-move = Trait aux { $white }
local-take-back = Reprendre
local-resume = Reprendre la partie
local-draw = Nulle
local-resign = Abandonner
local-new-game = Nouvelle partie
local-flip-after-each-move = Retourner à chaque coup
local-copy-pgn = Copier le PGN
local-analyse = Analyser
local-moves = Coups
local-no-moves-yet = Aucun coup
local-the-first-move-starts-the-clock = Le premier coup lance la pendule
local-black-min = {" "}(Noirs { $minutes } min)
local-white-wins = Les Blancs gagnent
local-black-wins = Les Noirs gagnent
local-clock-paused = Pendule en pause
local-check = Échec

## Page

local-space = Espace
local-press-the-clock = Appuyez sur la pendule
local-side-by-side = Côte à côte
local-stacked = Empilés
local-resign-for = Abandonner pour { $name } ?
local-the-other-side-wins-the-game = L’autre camp gagne. La partie reste sur l’échiquier.
local-new-game-over-the-board = Nouvelle partie sur l’échiquier
local-start-a-new-game = Commencer une nouvelle partie ?
local-the-game-on-the-board-is = La partie en cours sur l’échiquier sera perdue.
local-pgn-copied = PGN copié
local-could-not-copy-the-pgn = Impossible de copier le PGN
local-redo-move = Rétablir le coup

## New game

local-enter-a-number-from-0-to = Saisissez un nombre de 0 à 959
local-clock = Pendule
local-blacks-minutes-odds = Minutes des Noirs (handicap)
local-leave-empty-for-equal-time = Vide : temps égal

## Page tests

local-at = { $variant } { $join } au { $ply }{ $review }
local-reviewed = , analysée
local-black-to-move = Trait aux Noirs

## Counts

local-moves-count =
    { $count ->
        [one] { $count } coup
       *[other] { $count } coups
    }
local-white-to-move = Trait aux Blancs
local-minutes-unit = min
local-seconds-unit = s
