# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Draw

insights-in-a-row-now = Сейчас подряд: { $f64 }
insights-no-streak-now = Сейчас серии нет
insights-acpl = {" "}· ACPL { $round }
insights-won-drawn-lost = Побед: { $win } · ничьих: { $draw } · поражений: { $loss }
insights-score = Результат
insights-streaks = Серии
insights-accuracy = Точность
insights-no-saved-online-games-to-explore = Нет сохранённых партий онлайн
insights-insights-finds-patterns-in-your-synced = Статистика находит закономерности в ваших синхронизированных партиях: дебюты, результаты и ошибки.
insights-follow-a-player = Подписаться на игрока
insights-analyse-a-pgn = Анализ PGN
insights-no-finished-games-match = Нет подходящих законченных партий
insights-sync-games-from-history-or-widen = Синхронизируйте партии в истории или расширьте фильтры
insights-open-history = Открыть историю
insights-loading-insights = Загрузка статистики…
insights-widen-the-filters-to-include-more = Расширьте фильтры, чтобы учесть больше партий.
insights-account = Аккаунт
insights-speed = Контроль
insights-period = Период
insights-rated-or-casual = Рейтинг
insights-variant = Вариант
insights-by-clock = По часам

## Figures

insights-short-of-time = В цейтноте
insights-time-to-spare = С запасом времени
insights-min-s = { $whole } мин { $whole2 } с
insights-with-time-to-spare = { $rate } с запасом времени
insights-by-colour = По цвету
insights-by-speed = По контролю
insights-by-opponent-rating = По рейтингу соперника
insights-by-game-length = По длине партии
insights-by-day = По дням
insights-by-time-of-day = По времени суток
insights-how-games-ended = Как кончались партии

## Page

insights-all-speeds = Все контроли
insights-all-time = За всё время
insights-last-30-days = Последние 30 дней
insights-last-90-days = Последние 90 дней
insights-last-year = Последний год
insights-rated-and-casual = Все партии
insights-rated-only = Только рейтинговые
insights-casual-only = Только без рейтинга
insights-standard = Обычные

## Sections

insights-clock-at-move = Часы на ходу { $at_move }
insights-left = осталось { $round }%
insights-opponent = Соперник { $round }%
insights-blunders-per-100-moves-short-of = Зевков на 100 ходов в цейтноте
insights-opening = Дебют
insights-middlegame = Миттельшпиль
insights-endgame = Эндшпиль
insights-a-move = { $seconds } на ход
insights-of-time = { $whose ->
        [their] {" "}· { $round }% времени игрока
       *[your] {" "}· { $round }% вашего времени
    }
insights-time-use = Расход времени
insights-their-pawn-structures = Их пешечные структуры
insights-opponents-pawn-structures = Пешечные структуры соперников
insights-your-pawn-structures = Ваши пешечные структуры
insights-times =
    { $count ->
        [1] один раз
        [few] { $count } раза
       *[other] { $count } раз
    }
insights-tactics-you-miss = Тактика, которую вы упускаете
insights-get-the-tablebases = Скачать таблицы
insights-endgames = Эндшпили
insights-let-go = упущено: { $let_go }
insights-let-go-2 = { $material }: упущено: { $let_go }
insights-won-endgames = Выигранные эндшпили
insights-drawn-endgames = Ничейные эндшпили
insights-best-weakest-at-least-5-games = Лучший: { $top } · слабейший: { $bottom } (не менее 5 партий)
insights-no-opening-has-two-synced-games = Пока ни в одном дебюте нет двух синхронизированных партий
insights-as-white = Белыми: { $as_white }

## Counts

insights-wins-count =
    { $count ->
        [one] { $count } победа
        [few] { $count } победы
        [many] { $count } побед
       *[other] { $count } победы
    }
insights-losses-count =
    { $count ->
        [one] { $count } поражение
        [few] { $count } поражения
        [many] { $count } поражений
       *[other] { $count } поражения
    }
insights-games-with-clocks = { $count ->
    [one] { $count } партия с часами
    [few] { $count } партии с часами
    [many] { $count } партий с часами
   *[other] { $count } партии с часами
}
