# Español (es). Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Activity

data-today = Hoy
data-yesterday = Ayer

## Database target

data-new-database = Nueva base de datos
data-new-study = Nuevo estudio
data-copy-to-a-database = Copiar a una base de datos
data-copy = Copiar { $f64 }
data-copy-anyway = Copiar igualmente

## Event rows

data-starts = empieza { $time }
data-players = { $name }, { $clock } { $rated }, { $as_f64 } jugadores, { $state }{ $playable }
data-rated = Puntuado
data-casual = Amistoso

## Game db

data-downloading-lichess-games = Descargando partidas de Lichess · { $month } · { $f64 }
data-downloading-broadcast-games = Descargando partidas retransmitidas · { $month }
data-downloading-broadcast-games-2 = Descargando partidas retransmitidas…
data-downloading-engine-games = Descargando partidas de motores…
data-downloading = Descargando · { $f64 }
data-downloading-games = Descargando partidas…
data-building-the-opening-tree = Creando el árbol de aperturas · { $f64 }
data-importing = Importando · { $f64 }
data-importing-2 = Importando…
data-import-anyway = Importar igualmente
data-import = Importar
data-import-pgn = Importar PGN

## Game db list

data-against = { $white } contra { $black }, { $result }

## Player search

data-online = { $label }, conectado

## Puzzle db

data-delete-the-puzzle-database = ¿Eliminar la base de problemas?
data-this-removes-the-puzzles-stored-on = Se borran los problemas guardados en este equipo. Storm, Streak, Rush y los problemas sin conexión dejan de funcionar hasta que la descargues otra vez. Tus puntuaciones se conservan.
data-delete = Eliminar
data-saving-puzzles = Guardando problemas…
data-the-download-failed = Falló la descarga
data-picked-so-far = { $text } · { $kept } elegidos
data-on-disk = { $f64 } · { $f642 } en disco
data-downloaded = {" "}· descargada { $day }
data-download-anyway = Descargar igualmente
data-update = Actualizar
data-download-a-fresh-sample-300-mb = Descargar muestra nueva (~300 MB)
data-delete-the-puzzles = Eliminar los problemas
data-about-300-mb-for-offline-puzzles = Unos 300 MB · para problemas sin conexión, Storm, Streak y Rush
data-download = Descargar
data-about-300-mb-download-keeps-100 = Descarga de unos 300 MB · conserva 100 000 problemas
data-download-puzzle-database = Descargar base de problemas
data-puzzle-database = Base de problemas
data-for-offline-puzzles-storm-streak-and = Para problemas sin conexión, Storm, Streak y Rush

## Rating history

data-puzzle = Problema
data-all = Todo
data-rating-history-from-to = Historial de puntuación de { $label } de { $round } a { $round2 }
data-rating-history = Historial de puntuación
data-rating-history-2 = Historial de puntuación de { $label }
data-speed = Ritmo
data-period = Periodo
data-no-rating-points = No hay datos de puntuación
data-try-another-mode-or-date-range = Prueba otra modalidad o intervalo
data-now = { $now } ahora ·
data-over-range = en el periodo

## Room

data-is-free-this-could-take-about = Hay { $free } libres. Esto podría ocupar unos { $f64 }.
data-is-free = Hay { $free } libres.
data-your-disk-is-almost-full = El disco está casi lleno
data-rating-now = { $now } ahora ·
data-event-summary = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } jugador
   *[other] { $players } jugadores
}, { $state }
data-event-summary-watch-only = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } jugador
   *[other] { $players } jugadores
}, { $state }, solo para mirar en KChess
data-event-finished = terminado
data-event-running = en curso
data-rated-lower = puntuado
data-casual-lower = amistoso
data-downloading-bytes = Descargando… { $received }
data-downloading-bytes-of = Descargando… { $received } de { $total }
