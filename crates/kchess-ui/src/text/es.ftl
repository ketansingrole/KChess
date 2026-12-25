### Textos de KChess en español. Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Pages

page-home = Inicio
page-online = Jugar en Lichess
page-online-short = Jugar en línea
page-computer = Jugar contra el ordenador
page-computer-short = Ordenador
page-local = En el tablero
page-puzzles = Problemas
page-practice = Práctica
page-openings = Aperturas
page-studies = Estudios
page-books = Libros
page-analysis = Tablero de análisis
page-editor = Editor de tablero
page-history = Tus partidas
page-database = Base de partidas
page-database-short = Base de datos
page-insights = Estadísticas
page-watch = Mirar
page-tournaments = Torneos
page-teams = Equipos
page-players = Jugadores
page-friends = Siguiendo
page-settings = Ajustes

nav-play = Jugar
nav-train = Entrenar
nav-review = Revisar
nav-lichess = Lichess

## The shell

go-back = Atrás
go-forward = Adelante
drop-to-open = Abrir
offline = Sin conexión
offline-detail = El juego local, el análisis y lo descargado siguen disponibles
settings = Ajustes
hide-sidebar = Ocultar barra lateral
show-sidebar = Mostrar barra lateral
development-build = Versión de desarrollo
page-your-move = { $page }, te toca
page-game-in-progress = { $page }, partida en curso
flip-board = Girar tablero

activity = Actividad
activity-named = Actividad: { $running }
activity-show-running = Mostrar lo que está en marcha
activity-show = Mostrar
activity-more = { $first } · { $more } más
activity-reviewing = Revisando una partida…
activity-reviewing-move = Revisando una partida · jugada { $move_number } de { $total }
activity-waiting = { $waiting } en espera
activity-puzzles = Problemas · { $progress }
activity-syncing-games = Sincronizando tus partidas…
activity-updating-account = Actualizando tu cuenta de Lichess…
activity-finding-opponent = Buscando rival…
activity-waiting-for-lichess = Esperando a Lichess…

## Shared widgets

cancel = Cancelar
name = Nombre
try-again = Reintentar
no-messages = Sin mensajes
earlier-position = Posición anterior
back-to-game = Volver a la partida
show-all = Ver todo
open-named = Abrir { $name }
show-secret = Mostrar { $name }
hide-secret = Ocultar { $name }
games-per-page = Partidas por página
previous-page = Página anterior
next-page = Página siguiente
score = puntuación
result-summary = { $label }: { $games } · { $won } ganadas, { $drawn } tablas, { $lost } perdidas · puntuación { $score } %
page-range =
    { $first }–{ $last } de { $count ->
        [one] { $count } partida
       *[other] { $count } partidas
    }

size-bytes = { $size } B
size-kilobytes = { $size } KB
size-megabytes = { $size } MB
size-gigabytes = { $size } GB

time-never = nunca
time-just-now = ahora mismo
minutes-ago = hace { $minutes } min
hours-ago = hace { $hours } h
days-ago =
    { $days ->
        [one] hace { $days } día
       *[other] hace { $days } días
    }
due-in-minutes = en { $minutes } min
due-in-hours = en { $hours } h
due-in-days =
    en { $days ->
        [one] { $days } día
       *[other] { $days } días
    }

spoken-hours =
    { $hours ->
        [one] { $hours } hora
       *[other] { $hours } horas
    }
spoken-minutes =
    { $minutes ->
        [one] { $minutes } minuto
       *[other] { $minutes } minutos
    }
spoken-seconds =
    { $seconds ->
        [one] { $seconds } segundo
       *[other] { $seconds } segundos
    }

## Counts

games-count =
    { $count ->
        [one] { $count } partida
       *[other] { $count } partidas
    }
puzzles-count =
    { $count ->
        [one] { $count } problema
       *[other] { $count } problemas
    }
lines-count =
    { $count ->
        [one] { $count } línea
       *[other] { $count } líneas
    }
positions-count =
    { $count ->
        [one] { $count } posición
       *[other] { $count } posiciones
    }
endgames-count =
    { $count ->
        [one] { $count } final
       *[other] { $count } finales
    }
reviewed-games-count =
    { $count ->
        [one] { $count } partida revisada
       *[other] { $count } partidas revisadas
    }
days-count =
    { $days ->
        [one] { $days } día
       *[other] { $days } días
    }
days-per-move =
    { $days ->
        [one] { $days } día por jugada
       *[other] { $days } días por jugada
    }
add-players =
    { $count ->
        [0] Añadir jugadores
        [one] Añadir { $count } jugador
       *[other] Añadir { $count } jugadores
    }

## Home

side-white = Blancas
side-black = Negras
you-play-white = Juegas con blancas
you-play-black = Juegas con negras
your-move = Te toca
stockfish-to-move = Juega Stockfish
move-number = Jugada { $number }
full-strength = Máxima fuerza
stockfish-level = Stockfish · { $level }
play = Jugar
play-the-computer = Jugar contra el ordenador
continue = Continuar
review = Revisar
review-last-game = Revisar última partida
analysis-board = Tablero de análisis
over-the-board = En el tablero
play-on-lichess = Jugar en Lichess
puzzles = Problemas
game-players = { $white } vs. { $black }
game-in-variant = { $game }, { $variant }
todays-practice = Práctica de hoy
your-mistakes = Tus errores
missed-endgames = Finales fallados
missed-puzzles = Problemas fallados
your-games = Tus partidas
recent-games = Partidas recientes
no-games-yet = Aún no hay partidas
no-games-yet-detail = Aquí aparecen las partidas que juegues, con sus resultados.
start-here = Empieza aquí
start-computer-detail = A cualquier nivel, sin cuenta ni conexión.
solve-puzzles = Resolver problemas
solve-puzzles-detail = Sin conexión, tras descargar la base de problemas (unos { $size }).
connect-lichess = Conectar Lichess
connect-lichess-detail = Para jugar con gente en línea, unirte a torneos y sincronizar partidas y puntuaciones.
lichess = Lichess
chesscom = Chess.com
lichess-detail = Juega en línea y sincroniza puntuaciones y partidas
lichess-games-hint = A partir de tus partidas puntuadas sincronizadas. Lichess no tiene historial de puntuación de esta cuenta.
chesscom-games-hint = A partir de tus partidas puntuadas sincronizadas.
games = Partidas
ratings = Puntuaciones
sync-games = Sincronizar
needs-lichess-connection = Requiere conexión con Lichess
no-synced-games = Aún no hay partidas sincronizadas
no-synced-games-detail = Las partidas sincronizadas se guardan en este equipo para revisarlas y practicar tus errores.
speed-rating = Puntuación de { $speed } { $rating }
speed-unrated = Puntuación de { $speed }
record-won = G
record-lost = P
record-drawn = T
speed-bullet = Bullet
speed-blitz = Blitz
speed-rapid = Rápidas
speed-classical = Clásicas
speed-correspondence = Correspondencia
speed-puzzles = Problemas
speed-ultrabullet = UltraBullet
speed-daily-960 = Diarias 960
variant-standard = Estándar
variant-chess960 = Ajedrez960
variant-king-of-the-hill = Rey de la colina
variant-three-check = Tres jaques
variant-antichess = Antiajedrez
variant-atomic = Atómico
variant-horde = Horda
variant-racing-kings = Carrera de reyes
variant-crazyhouse = Crazyhouse
variant-standard-hint = Ajedrez normal.
variant-chess960-hint = Las piezas de la primera fila se barajan; el enroque sigue valiendo.
variant-king-of-the-hill-hint = Gana llevando tu rey a una de las cuatro casillas centrales.
variant-three-check-hint = Gana dando jaque tres veces.
variant-antichess-hint = Capturar es obligatorio; pierde todas tus piezas para ganar.
variant-atomic-hint = Las capturas explotan y eliminan las piezas vecinas salvo los peones.
variant-horde-hint = Las blancas tienen 36 peones y deben dar mate; las negras deben capturarlos todos.
variant-racing-kings-hint = No se permiten jaques; gana el primer rey en llegar a la octava fila.
variant-crazyhouse-hint = Las piezas capturadas cambian de bando y pueden volver al tablero.
piece-pawn = peón
piece-knight = caballo
piece-bishop = alfil
piece-rook = torre
piece-queen = dama
piece-king = rey
side-white-lower = blancas
side-black-lower = negras
