# Español (es). Borrador automático pendiente de revisión por hablantes nativos.
# Spanish, machine-drafted: a draft awaiting native review.

## Import

friends-filter-by-name = Filtrar por nombre
friends-filter-followed-players = Filtrar jugadores seguidos
friends-clear = Borrar
friends-select-all = Seleccionar todo
friends-no-followed-players-found = No se encontraron jugadores seguidos
friends-nobody-new-to-add = Nadie nuevo que añadir
friends-follow-players-on-lichess-org-and = Sigue a jugadores en lichess.org y aparecerán aquí
friends-everyone-they-follow-is-already-in = Ya sigues a todos los que sigue
friends-already-added = { $already } ya añadidos
friends-blitz = Blitz { $blitz }
friends-rapid = Rápidas { $rapid }
friends-removed-before = Quitado antes
friends-via = vía { $join }
friends-asking-lichess = Consultando a Lichess…
friends-players-your-connected-accounts-follow-on = Jugadores que siguen en Lichess tus cuentas conectadas
friends-could-not-read-who-it-follows = @{ $account }: no se pudo leer a quién sigue. { $message }
friends-could-not-reach-lichess = No se pudo conectar con Lichess: { $error }
friends-selected = { $value } seleccionados

## Page

friends-lichess-username = Usuario de Lichess
friends-the-players-followed-changed = cambiaron los jugadores seguidos
friends-the-page-was-shown = se mostró la página
friends-page-read = lectura { $reads_started } de la página { $entity_id }
friends-asks-for-the-saved-profile-of = { $value }: pide el perfil guardado de { $name }
friends-asks-lichess-for = { $value }: pide a Lichess { $chunk }
friends-ends = { $value }: termina
friends-a-follow-ended = terminó un seguimiento
friends-stop-following-this-player = ¿Dejar de seguir a este jugador?
friends-remove = Quitar
friends-deletes-s-stored-games-and-cached =
    { $games ->
        [one] Borra de este dispositivo { $games } partida guardada y el perfil en caché de @{ $name } ({ $stored }). Sigue en Siguiendo, y al sincronizar se descarga todo de nuevo.
       *[other] Borra de este dispositivo las { $games } partidas guardadas y el perfil en caché de @{ $name } ({ $stored }). Sigue en Siguiendo, y al sincronizar se descarga todo de nuevo.
    }
friends-clear-this-players-synced-data = ¿Borrar los datos sincronizados de este jugador?
friends-clear-data = Borrar datos
friends-import-followed-players-from-lichess = Importar jugadores seguidos de Lichess
friends-new-games-to-sync = Partidas nuevas que sincronizar
friends-new = Nuevo
friends-status-unknown = Estado desconocido
friends-playing-now = Jugando ahora
friends-online = En línea
friends-seen = {" "}· visto { $f64 }
friends-no-games = Sin partidas
friends-not-synced = Sin sincronizar
friends-stop-alerts-when-they-play = No avisar cuando juegue
friends-alert-me-when-they-play = Avisarme cuando juegue
friends-challenge = Desafiar
friends-sync = Sincronizar
friends-import-from-lichess = Importar de Lichess
friends-adds-players-without-downloading-their-games = Añade jugadores sin descargar sus partidas
friends-sync-all = Sincronizar todo
friends-sync-all-new = Sincronizar todo · { $value } nuevos
friends-1-player-has-new-games = 1 jugador tiene partidas nuevas
friends-players-have-new-games = { $value } jugadores tienen partidas nuevas
friends-player = Jugador
friends-you-vs-them = Tú vs. rival
friends-synced = Sincronizado
friends-lichess-username-to-follow = Usuario de Lichess a seguir
friends-follow = Seguir
friends-recent = Recientes
friends-follow-your-first-player = Sigue a tu primer jugador
friends-see-when-the-players-you-follow = Mira cuándo se conectan los jugadores que sigues y ve sus partidas.
friends-timeline = Actividad
friends-loading = Cargando…
friends-nothing-new = Nada nuevo
friends-show-more = Ver más
friends-follow-player = Seguir jugador
friends-show-removed = Mostrar { $count } que quitaste antes
friends-hide-removed = Ocultar { $count } que quitaste antes
friends-remove-description = @{ $name } y sus { $games ->
    [one] { $games } partida guardada
   *[other] { $games } partidas guardadas
} ({ $size }) se borrarán de este dispositivo. Seguirá quitado hasta que lo vuelvas a añadir.
friends-remove-description-unfollow = @{ $name } y sus { $games ->
    [one] { $games } partida guardada
   *[other] { $games } partidas guardadas
} ({ $size }) se borrarán de este dispositivo. Seguirá quitado hasta que lo vuelvas a añadir. @{ $account } dejará de seguirlo en Lichess.
friends-players-summary = { $players ->
    [one] { $players } jugador
   *[other] { $players } jugadores
} · { $online } en línea · { $stored } en este equipo · { $downloaded } descargados
friends-more-actions = Más acciones
