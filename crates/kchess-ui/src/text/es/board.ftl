# Español (es). Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Ai

board-when-you-ask-for-an-explanation = Al pedir una explicación, la posición, la jugada y la mejor línea del motor se envían a OpenAI, y nada más
board-using-your-chatgpt-plan = Se usa tu plan de ChatGPT
board-explanations-you-ask-for-use-your = Las explicaciones que pidas usan tu plan de ChatGPT. Gestiona el uso en los ajustes de ChatGPT.
board-got-it = Entendido
board-sign-in-to-chatgpt-again = Vuelve a iniciar sesión en ChatGPT.
board-chatgpt-usage-limit-reached = Límite de uso de ChatGPT alcanzado.
board-this-chatgpt-plan-cant-be-used = Este plan de ChatGPT no se puede usar aquí.
board-this-model-cant-answer-here = Este modelo no puede responder aquí.
board-no-reliable-explanation-for-this-one = No hay una explicación fiable para esta.
board-chatgpt-is-unavailable = ChatGPT no está disponible.
board-manage-usage = Gestionar uso
board-explaining = Explicando…
board-using-chatgpt-plan = Con plan de ChatGPT
board-continue-with-chatgpt = Continuar con ChatGPT

## Analysis

board-brilliant = Brillante
board-best = La mejor
board-excellent = Excelente
board-good = Buena
board-inaccuracy = Imprecisión
board-inaccuracies-count =
    { $count ->
        [one] { $count } imprecisión
       *[other] { $count } imprecisiones
    }
board-mistakes-count =
    { $count ->
        [one] { $count } error
       *[other] { $count } errores
    }
board-blunders-count =
    { $count ->
        [one] { $count } error grave
       *[other] { $count } errores graves
    }
board-mistake = Error
board-blunder = Error grave
board-could-not-open-the-game = No se pudo abrir la partida

## Keyboard

board-queen = Dama
board-knight = Caballo
board-rook = Torre
board-bishop = Alfil
board-king = Rey
board-white = blancas{" "}
board-black = negras{" "}
board-legal-move = , jugada legal

## Looks

board-is-not-rrggbb = { $text } no es #rrggbb

## Pocket

board-in-hand = { $side }: { $role } en reserva: { $value }

## Size

board-board-size = Tamaño del tablero
board-drag-to-resize-the-board-double = Arrastra para cambiar el tamaño · doble clic para ajustar

## State

board-solution = Solución
board-hint = Pista

## View

board-choose-promotion-piece = Elige pieza de coronación
board-black-to-move = Juegan negras
board-white-to-move = Juegan blancas
board-checkmate = , jaque mate
board-check = , jaque
board-last-move = Última jugada { $piece }{ $from }–{ $to }{ $check }
board-chess-board = Tablero de ajedrez

## Broadcast push

board-send-to-a-broadcast = Enviar a una retransmisión
board-sent = Enviadas: { $games }
board-sent-lichess-refused = Enviadas: { $games }; Lichess rechazó: { $join }
board-you-run-no-broadcast-round = No diriges ninguna ronda de retransmisión
board-round = Ronda
board-reading-your-rounds = Leyendo tus rondas…
board-connect-again-to-allow-running-broadcasts = Vuelve a conectar @{ $account } para permitir dirigir retransmisiones
board-send = Enviar

## Engine view

board-game-over = Fin de la partida, { $result }
board-waiting-for-the-engine = Esperando al motor
board-black-mates-in = Las negras dan mate en { $moves }
board-white-mates-in = Las blancas dan mate en { $moves }
board-white-is-better = Las blancas están mejor
board-black-is-better = Las negras están mejor
board-equal = igualado
board-evaluation = Evaluación
board-play-line = Jugar línea { $line }
board-line-still-calculating = La línea aún se calcula
board-position-after = Posición tras { $played }
board-stockfish = Stockfish

## Export

board-show-in-folder = Mostrar en la carpeta
board-vs = { $white } vs. { $black } { $today }
board-copied = { $what }: copiado
board-could-not-copy-the = No se pudo copiar: { $what }
board-could-not-upload-the-game = No se pudo subir la partida
board-that-game-cannot-be-replayed = Esa partida no se puede reproducir
board-copied-the-lichess-link = Enlace de Lichess copiado
board-saved-the = Guardado: { $name }
board-could-not-export-the-game = No se pudo exportar la partida
board-cancel-export = Cancelar exportación
board-preparing-export = Preparando exportación…
board-export = Exportar
board-animated-gif-of-the-game = GIF animado de la partida
board-png-of-this-position = PNG de esta posición
board-pgn-file = Archivo PGN
board-copy-pgn = Copiar PGN
board-copy-fen = Copiar FEN
board-lichess-link = Enlace de Lichess

## Game

board-that-fen-is-not-a-legal = Ese FEN no es una posición legal
board-from-position = Desde posición

## New game

board-start = Posición inicial { $label }
board-variant = Variante
board-choose-a-variant = Elige una variante
board-position-number-0959 = Número de posición (0–959)
board-random = Al azar
board-start-from-a-fen-optional = Empezar desde un FEN (opcional)

## Session

board-your-unfinished-game-could-not-be = No se pudo leer tu partida sin terminar: { $message }
board-automatic-saving = Guardado automático: { $cause }

## Surface

board-type-a-move = Escribe una jugada
board-enter-a-legal-move-such-as = Escribe una jugada legal, p. ej. Nf3 o g1f3

## Game image

board-the-image-could-not-be-made = No se pudo crear la imagen
board-no-board-image-is-available = No hay imagen de tablero
board-an-image-for-the-export-could = No se pudo cargar una imagen de la exportación
board-that-game-is-too-long-for = La partida es demasiado larga para un GIF (300 jugadas como máximo)
board-cancelled = Cancelado

## Game rows

board-win = Victoria
board-loss = Derrota
board-draw = Tablas
board-white-won = Ganan blancas
board-black-won = Ganan negras
board-unfinished = Sin terminar
board-in-progress = En curso
board-clock = Reloj
board-vs-2 = { $white } vs. { $black }
board-reviewed = Revisada
board-game-against = Partida contra { $opponent }
board-rated = Puntuada
board-casual = Amistosa

## Page

board-flip-board = Girar tablero ({ $key })

## Live game

board-checking-lichess-for-a-game-in = Buscando en Lichess una partida en curso…
board-could-not-check-lichess-for-a = No se pudo comprobar en Lichess si hay una partida en curso
board-paused-during-your-lichess-game = En pausa durante tu partida de Lichess
board-paused-while-you-are-in-a-lichess = En pausa mientras estás en una arena de Lichess
board-check-again = Comprobar de nuevo

## Puzzle board

board-next-puzzle = Siguiente problema
board-finish-this-puzzle-first = Termina antes este problema
board-hint-hidden = Pista oculta
board-hint-shown = Pista mostrada
board-no-hint-now = Ahora no hay pista
board-say-next-for-the-next-puzzle = Di “next” para el siguiente problema
board-say-e-four-hint-or-next = Di “E four”, “hint” o “next”
board-say-e-four-or-knight-f = Di “E four” o “Knight F three”

## Widgets

board-corr = Corr.

## Moves

board-analyse-from-here = Analizar desde aquí
board-go-to-start = Ir al inicio
board-previous-move = Jugada anterior
board-next-move = Jugada siguiente
board-go-to-last-move = Ir a la última jugada
board-enter-a-chess-move-in-san = Escribe una jugada en SAN o UCI

## Players

board-clock-2 = Reloj de { $owner }, { $text }

## Reconnect

board-lichess-needs-a-new-permission = Lichess necesita un permiso nuevo
board-reconnect = Reconectar

## Setting rows

board-zen-mode = Modo zen ({ $key })
board-zen-mode-2 = Modo zen
board-blindfold-hide-the-pieces = A ciegas: ocultar las piezas

## Counts

board-moves-count =
    { $count ->
        [one] { $count } jugada
       *[other] { $count } jugadas
    }
board-game-cannot-be-replayed = Esa partida no se puede reproducir
board-the-pdf-could-not-be-made = No se pudo crear el PDF
board-pdf-with-diagrams = PDF con diagramas
