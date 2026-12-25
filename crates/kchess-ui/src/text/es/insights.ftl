# Español (es). Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Draw

insights-in-a-row-now = { $f64 } seguidas ahora
insights-no-streak-now = Sin racha ahora
insights-acpl = {" "}· ACPL { $round }
insights-won-drawn-lost = { $win } ganadas · { $draw } tablas · { $loss } perdidas
insights-score = Puntuación
insights-streaks = Rachas
insights-accuracy = Precisión
insights-no-saved-online-games-to-explore = No hay partidas en línea que explorar
insights-insights-finds-patterns-in-your-synced = Estadísticas halla patrones en tus partidas sincronizadas: aperturas, resultados y errores.
insights-follow-a-player = Seguir a un jugador
insights-analyse-a-pgn = Analizar un PGN
insights-no-finished-games-match = Ninguna partida terminada coincide
insights-sync-games-from-history-or-widen = Sincroniza desde el Historial o amplía los filtros
insights-open-history = Abrir historial
insights-loading-insights = Cargando estadísticas…
insights-widen-the-filters-to-include-more = Amplía los filtros para incluir más partidas.
insights-account = Cuenta
insights-speed = Ritmo
insights-period = Periodo
insights-rated-or-casual = Puntuadas o amistosas
insights-variant = Variante
insights-by-clock = Por reloj

## Figures

insights-short-of-time = Con poco tiempo
insights-time-to-spare = Con tiempo de sobra
insights-min-s = { $whole } min { $whole2 } s
insights-with-time-to-spare = { $rate } con tiempo de sobra
insights-by-colour = Por color
insights-by-speed = Por ritmo
insights-by-opponent-rating = Por puntuación del rival
insights-by-game-length = Por duración
insights-by-day = Por día
insights-by-time-of-day = Por hora del día
insights-how-games-ended = Cómo acabaron

## Page

insights-all-speeds = Todos los ritmos
insights-all-time = Todo el tiempo
insights-last-30-days = Últimos 30 días
insights-last-90-days = Últimos 90 días
insights-last-year = Último año
insights-rated-and-casual = Puntuadas y amistosas
insights-rated-only = Solo puntuadas
insights-casual-only = Solo amistosas
insights-standard = Estándar

## Sections

insights-clock-at-move = Reloj en la jugada { $at_move }
insights-left = queda { $round } %
insights-opponent = Rival { $round } %
insights-blunders-per-100-moves-short-of = Errores graves por 100 jugadas con poco tiempo
insights-opening = Apertura
insights-middlegame = Medio juego
insights-endgame = Final
insights-a-move = { $seconds } por jugada
insights-of-time = { $whose ->
        [their] {" "}· { $round } % de su tiempo
       *[your] {" "}· { $round } % de tu tiempo
    }
insights-time-use = Uso del tiempo
insights-their-pawn-structures = Sus estructuras de peones
insights-opponents-pawn-structures = Estructuras de peones rivales
insights-your-pawn-structures = Tus estructuras de peones
insights-times =
    { $count ->
        [1] una vez
       *[other] { $count } veces
    }
insights-tactics-you-miss = Tácticas que se te escapan
insights-get-the-tablebases = Obtener las tablebases
insights-endgames = Finales
insights-let-go = { $let_go } desperdiciados
insights-let-go-2 = { $material }: { $let_go } desperdiciados
insights-won-endgames = Finales ganados
insights-drawn-endgames = Finales de tablas
insights-best-weakest-at-least-5-games = Mejor: { $top } · peor: { $bottom } (mínimo 5 partidas)
insights-no-opening-has-two-synced-games = Ninguna apertura tiene aún dos partidas sincronizadas
insights-as-white = { $as_white } con blancas

## Counts

insights-wins-count =
    { $count ->
        [one] { $count } victoria
       *[other] { $count } victorias
    }
insights-losses-count =
    { $count ->
        [one] { $count } derrota
       *[other] { $count } derrotas
    }
insights-games-with-clocks = { $count ->
    [one] { $count } partida con reloj
   *[other] { $count } partidas con reloj
}
