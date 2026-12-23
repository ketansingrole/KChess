# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Grid

studies-on-this-device = На этом устройстве
studies-offline-lichess = Без сети · Lichess
studies-upload-as-new-cloud-study = Загрузить как новую студию
studies-upload-to-lichess = Загрузить на Lichess
studies-upload-changes = Загрузить изменения
studies-edited = Изменено { $now }

## Import

studies-paste-valid-pgn-with-up-to = Вставьте корректный PGN, не более 64 глав
studies-a-chapter-is-in-a-variant = В одной из глав вариант, который KChess не поддерживает
studies-chapter = Глава { $index }
studies-import-a-study = Импорт студии
studies-name-optional-taken-from-the-pgn = Название (необязательно: из PGN)
studies-imported-study = Импортированная студия
studies-study-imported = Студия импортирована
studies-paste-pgn-chapters = Вставьте главы PGN
studies-study-name = Название студии
studies-import = Импорт

## Page

studies-recently-edited = Недавно изменённые
studies-remove-offline-copy = Удалить локальную копию
studies-delete = Удалить
studies-search-by-name-players-or-event = Поиск по названию, игрокам или турниру
studies-untitled-study = Студия без названия
studies-rename-study = Переименовать студию
studies-rename = Переименовать
studies-deleted = Удалено: «{ $name }»
studies-undo = Отменить
studies-pgn-copied = PGN скопирован
studies-pgn-saved = PGN сохранён
studies-could-not-save-the-pgn = Не удалось сохранить PGN
studies-connect-lichess-to-upload-a-study = Подключите Lichess, чтобы загрузить студию
studies-switch-to-to-upload-changes-to = Переключитесь на @{ $cloud_account }, чтобы загрузить изменения студии
studies-the-study-is-gone = Студии больше нет
studies-the-page-closed = Страница закрылась
studies-study-uploaded = Студия загружена
studies-import-pgn = Импорт PGN
studies-new-study = Новая студия
studies-actions-for = Действия: { $name }
studies-drill-as-repertoire = Учить как репертуар
studies-rename-2 = Переименовать…
studies-duplicate = Дублировать
studies-copy-pgn = Копировать PGN
studies-save-pgn = Сохранить PGN…
studies-upload-a-new-cloud-copy = Загрузить новую копию в облако
studies-search-studies = Поиск студий
studies-sort-studies = Сортировка студий
studies-of = { $items_count } из { $max_studies }
studies-no-study-matches = Нет студий по запросу «{ $value }»
studies-no-studies-yet = Студий пока нет
studies-a-study-keeps-games-and-lines = Студия хранит партии и варианты по главам, с вашими заметками и стрелками.
studies-connect-again-to-allow-study-access = Подключите @{ $account } снова, чтобы разрешить доступ к студиям.
studies-uploaded-but-study-access-needs-reconnection = Загружено, но для доступа к студиям нужно переподключение
studies-on-this-device-2 = На этом устройстве · { $value }

## Lichess

studies-a-new-private-study = Новая личная студия
studies-the-study-could-not-be-saved = Не удалось сохранить студию локально
studies-already-up-to-date = Уже актуально
studies-your-offline-edits-were-kept-the = Ваши правки без сети сохранены. Облачная версия скачана отдельной копией.
studies-study-available-offline = Студия доступна без сети
studies-kchess-analysis = Анализ KChess
studies-created-a-private-study-with = Создана личная студия с главой «{ $chapter_name }»
studies-added-as-a-chapter = «{ $chapter_name }» добавлено главой
studies-could-not-send-to-lichess = Не удалось отправить на Lichess
studies-made-the-study-without-this-board = Lichess создал студию «{ $chapter_name }» без этой доски. Отправьте ещё раз, чтобы добавить.
studies-send-the-analysis-board-to = Отправить доску анализа в
studies-send = Отправить
studies-edited-2 = Изменено { $at }
studies-download-latest = Скачать новую версию
studies-make-available-offline = Сделать доступной без сети
studies-no-studies-on-this-account-yet = На этом аккаунте пока нет студий
studies-account = Аккаунт
studies-refresh = Обновить
studies-make-all-available-offline = Все доступными без сети
studies-connect-again-to-let-kchess-read = Подключите @{ $account } снова, чтобы KChess читал студии.
studies-connect-again = Подключить @{ $account } снова
studies-lichess-needs-a-new-permission-to = Lichess требуется новое разрешение, чтобы делиться студиями с KChess.
studies-reconnect = Переподключить
studies-close = Закрыть
studies-available-offline = Доступно без сети: { $f64 }
studies-in-variants-kchess-does-not-play = {" "}· пропущено в неподдерживаемых вариантах: { $skipped }

## Counts

studies-chapters-count =
    { $count ->
        [one] { $count } глава
        [few] { $count } главы
        [many] { $count } глав
       *[other] { $count } главы
    }
studies-studies-count =
    { $count ->
        [one] { $count } студия
        [few] { $count } студии
        [many] { $count } студий
       *[other] { $count } студии
    }
studies-save-pdf = Сохранить PDF…
studies-pdf-saved = PDF сохранён
studies-could-not-save-the-pdf = Не удалось сохранить PDF
