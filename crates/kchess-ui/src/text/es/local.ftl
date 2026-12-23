# Español (es). Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Clock

local-bottom-player = Jugador de abajo
local-top-player = Jugador de arriba
local-player = Jugador { $index }
local-player-clock-press-after-your-move = Reloj del jugador { $index }, { $time }. Púlsalo tras tu jugada.
local-rotate-player-clock-currently-degrees = Girar reloj del jugador { $index }, ahora a { $degrees } grados
local-player-1 = Jugador 1
local-player-1-minutes = Minutos del jugador 1
local-player-2 = Jugador 2
local-player-2-minutes = Minutos del jugador 2
local-increment = Incremento
local-increment-in-seconds = Incremento en segundos
local-layout = Disposición
local-clock-layout = Disposición del reloj
local-rotate = Girar
local-reset = Reiniciar
local-pause = Pausa
local-start = Empezar
local-space-switches-turns-p-pauses = Espacio cambia de turno · P pausa
local-time-up = Tiempo agotado
local-your-turn = Tu turno
local-waiting = Esperando
local-ready = Listo

## Draw

local-shared-board = Tablero compartido
local-chess-clock = Reloj de ajedrez
local-either-player-can-say-e-four = Cualquier jugador puede decir “E four” o “Knight F three”
local-to-move = Juegan { $white }
local-take-back = Deshacer jugada
local-resume = Reanudar
local-draw = Tablas
local-resign = Abandonar
local-new-game = Nueva partida
local-flip-after-each-move = Girar tras cada jugada
local-copy-pgn = Copiar PGN
local-analyse = Analizar
local-moves = Jugadas
local-no-moves-yet = Aún no hay jugadas
local-the-first-move-starts-the-clock = La primera jugada pone en marcha el reloj
local-black-min = {" "}(Negras { $minutes } min)
local-white-wins = Ganan blancas
local-black-wins = Ganan negras
local-clock-paused = Reloj en pausa
local-check = Jaque

## Page

local-space = Espacio
local-press-the-clock = Pulsar el reloj
local-side-by-side = Lado a lado
local-stacked = Apilados
local-resign-for = ¿Abandonar por { $name }?
local-the-other-side-wins-the-game = Gana el otro bando. La partida queda en el tablero.
local-new-game-over-the-board = Nueva partida en el tablero
local-start-a-new-game = ¿Empezar una partida nueva?
local-the-game-on-the-board-is = La partida del tablero sigue en curso y se perderá.
local-pgn-copied = PGN copiado
local-could-not-copy-the-pgn = No se pudo copiar el PGN
local-redo-move = Rehacer jugada

## New game

local-enter-a-number-from-0-to = Escribe un número de 0 a 959
local-clock = Reloj
local-blacks-minutes-odds = Minutos de las negras (ventaja)
local-leave-empty-for-equal-time = Deja vacío para igual tiempo

## Page tests

local-at = { $variant } { $join } en { $ply }{ $review }
local-reviewed = , revisada
local-black-to-move = Juegan negras

## Counts

local-moves-count =
    { $count ->
        [one] { $count } jugada
       *[other] { $count } jugadas
    }
local-white-to-move = Juegan blancas
local-minutes-unit = min
local-seconds-unit = s
