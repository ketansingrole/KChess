# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Pages

page-home = Главная
page-online = Игра на Lichess
page-online-short = Онлайн
page-computer = Игра с компьютером
page-computer-short = Компьютер
page-local = За доской
page-puzzles = Задачи
page-practice = Практика
page-openings = Дебюты
page-studies = Студии
page-books = Книги
page-analysis = Доска анализа
page-editor = Редактор доски
page-history = Ваши партии
page-database = База партий
page-database-short = База
page-insights = Статистика
page-watch = Трансляции
page-tournaments = Турниры
page-teams = Команды
page-players = Игроки
page-friends = Подписки
page-settings = Настройки

nav-play = Игра
nav-train = Тренировка
nav-review = Разбор
nav-lichess = Lichess

## The shell

go-back = Назад
go-forward = Вперёд
drop-to-open = Открыть
offline = Нет сети
offline-detail = Доступны локальная игра, анализ и загруженные материалы
settings = Настройки
hide-sidebar = Скрыть панель
show-sidebar = Показать панель
development-build = Сборка для разработки
page-your-move = { $page }, ваш ход
page-game-in-progress = { $page }, идёт партия
flip-board = Перевернуть доску

activity = Активность
activity-named = Активность: { $running }
activity-show-running = Показать, что выполняется
activity-show = Показать
activity-more = { $first } · ещё { $more }
activity-reviewing = Разбор партии…
activity-reviewing-move = Разбор партии · ход { $move_number } из { $total }
activity-waiting = В очереди: { $waiting }
activity-puzzles = Задачи · { $progress }
activity-syncing-games = Синхронизация ваших партий…
activity-updating-account = Обновление аккаунта Lichess…
activity-finding-opponent = Поиск соперника…
activity-waiting-for-lichess = Ожидание Lichess…

## Shared widgets

cancel = Отмена
name = Название
try-again = Повторить
no-messages = Нет сообщений
earlier-position = Прошлая позиция
back-to-game = К партии
show-all = Показать все
open-named = Открыть { $name }
show-secret = Показать { $name }
hide-secret = Скрыть { $name }
games-per-page = Партий на странице
previous-page = Предыдущая страница
next-page = Следующая страница
score = результат
result-summary = { $label }: { $games } · побед: { $won }, ничьих: { $drawn }, поражений: { $lost } · результат { $score }%
page-range =
    { $first }–{ $last } из { $count ->
        [one] { $count } партии
        [few] { $count } партий
        [many] { $count } партий
       *[other] { $count } партии
    }

size-bytes = { $size } Б
size-kilobytes = { $size } КБ
size-megabytes = { $size } МБ
size-gigabytes = { $size } ГБ

time-never = никогда
time-just-now = только что
minutes-ago = { $minutes } мин назад
hours-ago = { $hours } ч назад
days-ago =
    { $days ->
        [one] { $days } день назад
        [few] { $days } дня назад
        [many] { $days } дней назад
       *[other] { $days } дня назад
    }
due-in-minutes = через { $minutes } мин
due-in-hours = через { $hours } ч
due-in-days =
    через { $days ->
        [one] { $days } день
        [few] { $days } дня
        [many] { $days } дней
       *[other] { $days } дня
    }

spoken-hours =
    { $hours ->
        [one] { $hours } час
        [few] { $hours } часа
        [many] { $hours } часов
       *[other] { $hours } часа
    }
spoken-minutes =
    { $minutes ->
        [one] { $minutes } минута
        [few] { $minutes } минуты
        [many] { $minutes } минут
       *[other] { $minutes } минуты
    }
spoken-seconds =
    { $seconds ->
        [one] { $seconds } секунда
        [few] { $seconds } секунды
        [many] { $seconds } секунд
       *[other] { $seconds } секунды
    }

## Counts

games-count =
    { $count ->
        [one] { $count } партия
        [few] { $count } партии
        [many] { $count } партий
       *[other] { $count } партии
    }
puzzles-count =
    { $count ->
        [one] { $count } задача
        [few] { $count } задачи
        [many] { $count } задач
       *[other] { $count } задачи
    }
lines-count =
    { $count ->
        [one] { $count } вариант
        [few] { $count } варианта
        [many] { $count } вариантов
       *[other] { $count } варианта
    }
positions-count =
    { $count ->
        [one] { $count } позиция
        [few] { $count } позиции
        [many] { $count } позиций
       *[other] { $count } позиции
    }
endgames-count =
    { $count ->
        [one] { $count } эндшпиль
        [few] { $count } эндшпиля
        [many] { $count } эндшпилей
       *[other] { $count } эндшпиля
    }
reviewed-games-count =
    { $count ->
        [one] { $count } разобранная партия
        [few] { $count } разобранные партии
        [many] { $count } разобранных партий
       *[other] { $count } разобранной партии
    }
days-count =
    { $days ->
        [one] { $days } день
        [few] { $days } дня
        [many] { $days } дней
       *[other] { $days } дня
    }
days-per-move =
    { $days ->
        [one] { $days } день на ход
        [few] { $days } дня на ход
        [many] { $days } дней на ход
       *[other] { $days } дня на ход
    }
add-players =
    { $count ->
        [0] Добавить игроков
        [one] Добавить { $count } игрока
        [few] Добавить { $count } игроков
        [many] Добавить { $count } игроков
       *[other] Добавить { $count } игрока
    }

## Home

side-white = Белые
side-black = Чёрные
you-play-white = Вы играете белыми
you-play-black = Вы играете чёрными
your-move = Ваш ход
stockfish-to-move = Ходит Stockfish
move-number = Ход { $number }
full-strength = Полная сила
stockfish-level = Stockfish · { $level }
play = Играть
play-the-computer = Играть с компьютером
continue = Продолжить
review = Разбор
review-last-game = Разобрать последнюю партию
analysis-board = Доска анализа
over-the-board = За доской
play-on-lichess = Играть на Lichess
puzzles = Задачи
game-players = { $white } — { $black }
game-in-variant = { $game }, { $variant }
todays-practice = Тренировка на сегодня
your-mistakes = Ваши ошибки
missed-endgames = Проваленные эндшпили
missed-puzzles = Нерешённые задачи
your-games = Ваши партии
recent-games = Недавние партии
no-games-yet = Партий пока нет
no-games-yet-detail = Здесь будут сыгранные партии и их результаты.
start-here = Начните здесь
start-computer-detail = Любая сила, без аккаунта и сети.
solve-puzzles = Решать задачи
solve-puzzles-detail = Без сети после загрузки базы задач (около { $size }).
connect-lichess = Подключить Lichess
connect-lichess-detail = Чтобы играть с людьми онлайн, участвовать в турнирах и синхронизировать партии и рейтинги.
lichess = Lichess
chesscom = Chess.com
lichess-detail = Играйте с людьми онлайн, синхронизируйте рейтинги и партии
lichess-games-hint = Построено по вашим синхронизированным рейтинговым партиям. У этого аккаунта на Lichess нет истории рейтинга.
chesscom-games-hint = Построено по вашим синхронизированным рейтинговым партиям.
games = Партии
ratings = Рейтинги
sync-games = Синхронизировать партии
needs-lichess-connection = Нужно подключение к Lichess
no-synced-games = Нет синхронизированных партий
no-synced-games-detail = Они хранятся на этом компьютере, чтобы разбирать партии и отрабатывать ошибки.
speed-rating = Рейтинг { $speed }: { $rating }
speed-unrated = Рейтинг { $speed }
record-won = П
record-lost = Пр
record-drawn = Н
speed-bullet = Пуля
speed-blitz = Блиц
speed-rapid = Рапид
speed-classical = Классика
speed-correspondence = По переписке
speed-puzzles = Задачи
speed-ultrabullet = Ультрапуля
speed-daily-960 = Ежедневные 960
variant-standard = Стандартные
variant-chess960 = Шахматы 960
variant-king-of-the-hill = Царь горы
variant-three-check = Три шаха
variant-antichess = Поддавки
variant-atomic = Атомные
variant-horde = Орда
variant-racing-kings = Гонка королей
variant-crazyhouse = Крейзихаус
variant-standard-hint = Обычные шахматы.
variant-chess960-hint = Фигуры последнего ряда перемешаны; рокировка сохраняется.
variant-king-of-the-hill-hint = Для победы приведите короля на одно из четырёх центральных полей.
variant-three-check-hint = Для победы дайте шах три раза.
variant-antichess-hint = Брать обязательно; побеждает тот, кто отдаст все фигуры.
variant-atomic-hint = Взятия взрываются, убирая все соседние фигуры, кроме пешек.
variant-horde-hint = У белых 36 пешек, и им нужно поставить мат; чёрные должны взять их все.
variant-racing-kings-hint = Шахи запрещены; побеждает король, первым дошедший до восьмой горизонтали.
variant-crazyhouse-hint = Взятые фигуры переходят к сопернику, и их можно выставить на доску.
piece-pawn = пешка
piece-knight = конь
piece-bishop = слон
piece-rook = ладья
piece-queen = ферзь
piece-king = король
side-white-lower = белые
side-black-lower = чёрные
