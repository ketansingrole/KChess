# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Import

friends-filter-by-name = Фильтр по имени
friends-filter-followed-players = Фильтр подписок
friends-clear = Очистить
friends-select-all = Выбрать всех
friends-no-followed-players-found = Подписки не найдены
friends-nobody-new-to-add = Некого добавить
friends-follow-players-on-lichess-org-and = Подпишитесь на игроков на lichess.org, и они появятся здесь
friends-everyone-they-follow-is-already-in = Все из этих подписок уже есть в «Подписках»
friends-already-added = Уже добавлено: { $already }
friends-blitz = Блиц { $blitz }
friends-rapid = Рапид { $rapid }
friends-removed-before = Удалялся ранее
friends-via = через { $join }
friends-asking-lichess = Запрос к Lichess…
friends-players-your-connected-accounts-follow-on = Игроки, на которых подписаны ваши аккаунты Lichess
friends-could-not-read-who-it-follows = @{ $account }: не удалось прочитать подписки. { $message }
friends-could-not-reach-lichess = Нет связи с Lichess: { $error }
friends-selected = Выбрано: { $value }

## Page

friends-lichess-username = Имя на Lichess
friends-the-players-followed-changed = список подписок изменился
friends-the-page-was-shown = страница показана
friends-page-read = страница { $entity_id }, чтение { $reads_started }
friends-asks-for-the-saved-profile-of = { $value }: запрашивает сохранённый профиль { $name }
friends-asks-lichess-for = { $value }: запрашивает у Lichess { $chunk }
friends-ends = { $value }: завершение
friends-a-follow-ended = подписка отменена
friends-stop-following-this-player = Отписаться от игрока?
friends-remove = Убрать
friends-deletes-s-stored-games-and-cached = С этого устройства будут удалены сохранённые партии @{ $name } ({ $games }) и профиль ({ $stored }). Подписка останется, при синхронизации всё скачается заново.
friends-clear-this-players-synced-data = Удалить синхронизированные данные игрока?
friends-clear-data = Удалить данные
friends-import-followed-players-from-lichess = Импорт подписок с Lichess
friends-new-games-to-sync = Есть новые партии
friends-new = Новые
friends-status-unknown = Статус неизвестен
friends-playing-now = Сейчас играет
friends-online = В сети
friends-seen = {" "}· в сети { $f64 }
friends-no-games = Партий нет
friends-not-synced = Не синхронизировано
friends-stop-alerts-when-they-play = Не сообщать о партиях
friends-alert-me-when-they-play = Сообщать, когда играет
friends-challenge = Вызвать
friends-sync = Синхронизировать
friends-import-from-lichess = Импорт с Lichess
friends-adds-players-without-downloading-their-games = Добавляет игроков без загрузки их партий
friends-sync-all = Синхронизировать всех
friends-sync-all-new = Синхронизировать всех · новых: { $value }
friends-1-player-has-new-games = Новые партии есть у 1 игрока
friends-players-have-new-games = Игроков с новыми партиями: { $value }
friends-player = Игрок
friends-you-vs-them = Вы против них
friends-synced = Синхронизировано
friends-lichess-username-to-follow = Имя на Lichess для подписки
friends-follow = Подписаться
friends-recent = Недавние
friends-follow-your-first-player = Подпишитесь на первого игрока
friends-see-when-the-players-you-follow = Узнавайте, когда ваши игроки в сети, и смотрите их партии.
friends-timeline = Лента
friends-loading = Загрузка…
friends-nothing-new = Ничего нового
friends-show-more = Показать ещё
friends-follow-player = Подписаться на игрока
friends-show-removed = Показать удалённых ранее: { $count }
friends-hide-removed = Скрыть удалённых ранее: { $count }
friends-remove-description = @{ $name } и { $games ->
    [one] { $games } сохранённая партия
    [few] { $games } сохранённые партии
    [many] { $games } сохранённых партий
   *[other] { $games } сохранённой партии
} ({ $size }) будут удалены с этого устройства. Они не вернутся, пока вы не добавите игрока снова.
friends-remove-description-unfollow = @{ $name } и { $games ->
    [one] { $games } сохранённая партия
    [few] { $games } сохранённые партии
    [many] { $games } сохранённых партий
   *[other] { $games } сохранённой партии
} ({ $size }) будут удалены с этого устройства. Они не вернутся, пока вы не добавите игрока снова. @{ $account } отпишется от него на Lichess.
friends-players-summary = { $players ->
    [one] { $players } игрок
    [few] { $players } игрока
    [many] { $players } игроков
   *[other] { $players } игрока
} · в сети: { $online } · на компьютере: { $stored } · скачано: { $downloaded }
friends-more-actions = Другие действия
