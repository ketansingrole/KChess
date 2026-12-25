# Français (fr). Ébauche traduite par machine, en attente de relecture par des locuteurs natifs.
# French, machine-drafted: a draft awaiting native review.

## Ai

board-when-you-ask-for-an-explanation = Quand vous demandez une explication, la position, le coup et la meilleure ligne du moteur sont envoyés à OpenAI, et rien d’autre
board-using-your-chatgpt-plan = Avec votre abonnement ChatGPT
board-explanations-you-ask-for-use-your = Les explications demandées utilisent votre abonnement ChatGPT. Gérez l’utilisation dans les réglages de ChatGPT.
board-got-it = Compris
board-sign-in-to-chatgpt-again = Reconnectez-vous à ChatGPT.
board-chatgpt-usage-limit-reached = Limite d’utilisation de ChatGPT atteinte.
board-this-chatgpt-plan-cant-be-used = Cet abonnement ChatGPT ne peut pas être utilisé ici.
board-this-model-cant-answer-here = Ce modèle ne peut pas répondre ici.
board-no-reliable-explanation-for-this-one = Pas d’explication fiable ici.
board-chatgpt-is-unavailable = ChatGPT est indisponible.
board-manage-usage = Gérer l’utilisation
board-explaining = Explication…
board-using-chatgpt-plan = Abonnement ChatGPT
board-continue-with-chatgpt = Continuer avec ChatGPT

## Analysis

board-brilliant = Brillant
board-best = Meilleur
board-excellent = Excellent
board-good = Bon
board-inaccuracy = Imprécision
board-inaccuracies-count =
    { $count ->
        [one] { $count } imprécision
       *[other] { $count } imprécisions
    }
board-mistakes-count =
    { $count ->
        [one] { $count } erreur
       *[other] { $count } erreurs
    }
board-blunders-count =
    { $count ->
        [one] { $count } gaffe
       *[other] { $count } gaffes
    }
board-mistake = Erreur
board-blunder = Gaffe
board-could-not-open-the-game = Impossible d’ouvrir la partie

## Keyboard

board-queen = Dame
board-knight = Cavalier
board-rook = Tour
board-bishop = Fou
board-king = Roi
board-white = blancs{" "}
board-black = noirs{" "}
board-legal-move = , coup légal

## Looks

board-is-not-rrggbb = { $text } n’est pas #rrggbb

## Pocket

board-in-hand = { $role } en réserve ({ $side }) : { $value }

## Size

board-board-size = Taille de l’échiquier
board-drag-to-resize-the-board-double = Glissez pour redimensionner · double-clic pour ajuster

## State

board-solution = Solution
board-hint = Indice

## View

board-choose-promotion-piece = Choisissez la pièce de promotion
board-black-to-move = Trait aux Noirs
board-white-to-move = Trait aux Blancs
board-checkmate = , échec et mat
board-check = , échec
board-last-move = Dernier coup { $piece }{ $from }–{ $to }{ $check }
board-chess-board = Échiquier

## Broadcast push

board-send-to-a-broadcast = Envoyer à une retransmission
board-sent = { $games } envoyées
board-sent-lichess-refused = { $games } envoyées ; refusé par Lichess : { $join }
board-you-run-no-broadcast-round = Vous ne gérez aucune ronde retransmise
board-round = Ronde
board-reading-your-rounds = Lecture de vos rondes…
board-connect-again-to-allow-running-broadcasts = Reconnectez @{ $account } pour gérer les retransmissions
board-send = Envoyer

## Engine view

board-game-over = Partie terminée, { $result }
board-waiting-for-the-engine = En attente du moteur
board-black-mates-in = Les Noirs matent en { $moves }
board-white-mates-in = Les Blancs matent en { $moves }
board-white-is-better = Les Blancs sont mieux
board-black-is-better = Les Noirs sont mieux
board-equal = égal
board-evaluation = Évaluation
board-play-line = Jouer la ligne { $line }
board-line-still-calculating = Ligne en cours de calcul
board-position-after = Position après { $played }
board-stockfish = Stockfish

## Export

board-show-in-folder = Afficher dans le dossier
board-vs = { $white } – { $black } { $today }
board-copied = { $what } copié
board-could-not-copy-the = Impossible de copier : { $what }
board-could-not-upload-the-game = Impossible d’envoyer la partie
board-that-game-cannot-be-replayed = Cette partie ne peut pas être rejouée
board-copied-the-lichess-link = Lien Lichess copié
board-saved-the = { $name } enregistré
board-could-not-export-the-game = Impossible d’exporter la partie
board-cancel-export = Annuler l’export
board-preparing-export = Préparation de l’export…
board-export = Exporter
board-animated-gif-of-the-game = GIF animé de la partie
board-png-of-this-position = PNG de cette position
board-pgn-file = Fichier PGN
board-copy-pgn = Copier le PGN
board-copy-fen = Copier la FEN
board-lichess-link = Lien Lichess

## Game

board-that-fen-is-not-a-legal = Cette FEN n’est pas une position légale
board-from-position = Depuis une position

## New game

board-start = Départ { $label }
board-variant = Variante
board-choose-a-variant = Choisir une variante
board-position-number-0959 = Numéro de position (0–959)
board-random = Aléatoire
board-start-from-a-fen-optional = Partir d’une FEN (facultatif)

## Session

board-your-unfinished-game-could-not-be = Impossible de lire votre partie inachevée : { $message }
board-automatic-saving = Enregistrement automatique : { $cause }

## Surface

board-type-a-move = Tapez un coup
board-enter-a-legal-move-such-as = Saisissez un coup légal, comme Nf3 ou g1f3

## Game image

board-the-image-could-not-be-made = Impossible de créer l’image
board-no-board-image-is-available = Aucune image d’échiquier disponible
board-an-image-for-the-export-could = Une image de l’export n’a pas pu être chargée
board-that-game-is-too-long-for = Partie trop longue pour un GIF (300 coups au plus)
board-cancelled = Annulé

## Game rows

board-win = Gain
board-loss = Défaite
board-draw = Nulle
board-white-won = Gain des Blancs
board-black-won = Gain des Noirs
board-unfinished = Inachevée
board-in-progress = En cours
board-clock = Pendule
board-vs-2 = { $white } – { $black }
board-reviewed = Analysée
board-game-against = Partie contre { $opponent }
board-rated = Classée
board-casual = Amicale

## Page

board-flip-board = Retourner l’échiquier ({ $key })

## Live game

board-checking-lichess-for-a-game-in = Recherche d’une partie en cours sur Lichess…
board-could-not-check-lichess-for-a = Impossible de vérifier les parties en cours sur Lichess
board-paused-during-your-lichess-game = En pause pendant votre partie Lichess
board-paused-while-you-are-in-a-lichess = En pause pendant votre arène Lichess
board-check-again = Revérifier

## Puzzle board

board-next-puzzle = Problème suivant
board-finish-this-puzzle-first = Terminez d’abord ce problème
board-hint-hidden = Indice masqué
board-hint-shown = Indice affiché
board-no-hint-now = Aucun indice maintenant
board-say-next-for-the-next-puzzle = Dites « next » pour le problème suivant
board-say-e-four-hint-or-next = Dites « E four », « hint » ou « next »
board-say-e-four-or-knight-f = Dites « E four » ou « Knight F three »

## Widgets

board-corr = Corr.

## Moves

board-analyse-from-here = Analyser d’ici
board-go-to-start = Aller au début
board-previous-move = Coup précédent
board-next-move = Coup suivant
board-go-to-last-move = Aller au dernier coup
board-enter-a-chess-move-in-san = Saisissez un coup en SAN ou UCI

## Players

board-clock-2 = Pendule de { $owner }, { $text }

## Reconnect

board-lichess-needs-a-new-permission = Lichess demande une nouvelle autorisation
board-reconnect = Reconnecter

## Setting rows

board-zen-mode = Mode zen ({ $key })
board-zen-mode-2 = Mode zen
board-blindfold-hide-the-pieces = À l’aveugle : masquer les pièces

## Counts

board-moves-count =
    { $count ->
        [one] { $count } coup
       *[other] { $count } coups
    }
board-game-cannot-be-replayed = Cette partie ne peut pas être rejouée
board-the-pdf-could-not-be-made = Impossible de créer le PDF
board-pdf-with-diagrams = PDF avec diagrammes
