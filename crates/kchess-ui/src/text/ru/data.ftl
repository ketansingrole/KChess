# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Activity

data-today = Сегодня
data-yesterday = Вчера

## Database target

data-new-database = Новая база
data-new-study = Новая студия
data-copy-to-a-database = Копировать в базу
data-copy = Копировать { $f64 }
data-copy-anyway = Всё равно копировать

## Event rows

data-starts = начало { $time }
data-players = { $name }, { $clock } { $rated }, игроков: { $as_f64 }, { $state }{ $playable }
data-rated = Рейтинговый
data-casual = Без рейтинга

## Game db

data-downloading-lichess-games = Загрузка партий Lichess · { $month } · { $f64 }
data-downloading-broadcast-games = Загрузка партий трансляций · { $month }
data-downloading-broadcast-games-2 = Загрузка партий трансляций…
data-downloading-engine-games = Загрузка партий движков…
data-downloading = Загрузка · { $f64 }
data-downloading-games = Загрузка партий…
data-building-the-opening-tree = Построение дерева дебютов · { $f64 }
data-importing = Импорт · { $f64 }
data-importing-2 = Импорт…
data-import-anyway = Всё равно импортировать
data-import = Импортировать
data-import-pgn = Импорт PGN

## Game db list

data-against = { $white } против { $black }, { $result }

## Player search

data-online = { $label }, в сети

## Puzzle db

data-delete-the-puzzle-database = Удалить базу задач?
data-this-removes-the-puzzles-stored-on = Задачи с этого компьютера будут удалены. Storm, Streak, Rush и задачи без сети не будут работать, пока вы не скачаете базу снова. Ваши результаты сохранятся.
data-delete = Удалить
data-saving-puzzles = Сохранение задач…
data-the-download-failed = Загрузка не удалась
data-picked-so-far = { $text } · отобрано: { $kept }
data-on-disk = { $f64 } · { $f642 } на диске
data-downloaded = {" "}· скачано { $day }
data-download-anyway = Всё равно скачать
data-update = Обновить
data-download-a-fresh-sample-300-mb = Скачать новую выборку (~300 МБ)
data-delete-the-puzzles = Удалить задачи
data-about-300-mb-for-offline-puzzles = Около 300 МБ · для задач без сети, Storm, Streak и Rush
data-download = Скачать
data-about-300-mb-download-keeps-100 = Загрузка около 300 МБ · остаётся 100 000 задач
data-download-puzzle-database = Скачать базу задач
data-puzzle-database = База задач
data-for-offline-puzzles-storm-streak-and = Для задач без сети, Storm, Streak и Rush

## Rating history

data-puzzle = Задачи
data-all = Всё
data-rating-history-from-to = История рейтинга { $label } с { $round } по { $round2 }
data-rating-history = История рейтинга
data-rating-history-2 = История рейтинга: { $label }
data-speed = Контроль
data-period = Период
data-no-rating-points = Нет точек рейтинга
data-try-another-mode-or-date-range = Выберите другой режим или период
data-now = { $now } сейчас ·
data-over-range = за период

## Room

data-is-free-this-could-take-about = Свободно { $free }. Это может занять около { $f64 }.
data-is-free = Свободно { $free }.
data-your-disk-is-almost-full = Диск почти заполнен
data-rating-now = { $now } сейчас ·
data-event-summary = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } игрок
    [few] { $players } игрока
    [many] { $players } игроков
   *[other] { $players } игрока
}, { $state }
data-event-summary-watch-only = { $name }, { $control } { $mode }, { $players ->
    [one] { $players } игрок
    [few] { $players } игрока
    [many] { $players } игроков
   *[other] { $players } игрока
}, { $state }, в KChess только просмотр
data-event-finished = завершён
data-event-running = идёт
data-rated-lower = рейтинговый
data-casual-lower = без рейтинга
data-downloading-bytes = Загрузка… { $received }
data-downloading-bytes-of = Загрузка… { $received } из { $total }
