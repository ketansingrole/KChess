# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Chesscom

services-chess-com-games-synced = Партии Chess.com синхронизированы
services-removed-their-chess-com-games-were = { $username } удалён. Партии Chess.com удалены с этого устройства.

## Details

services-connect-again-to-allow-reading-its = Подключите @{ $username } снова, чтобы разрешить чтение настроек
services-connect-again-to-allow-kid-mode = Подключите @{ $username } снова, чтобы разрешить детский режим

## Login

services-was-already-connected-so-its-login = @{ $username } уже подключён, вход обновлён. Чтобы добавить другой аккаунт, сначала войдите в него на lichess.org.
services-connected = @{ $username } подключён
services-removed-their-stored-games-were-deleted = @{ $username } удалён. Сохранённые партии удалены с этого устройства.

## Picker

services-chess-com = @{ $player } · Chess.com

## Players

services-connect-again-to-players-on-lichess = Подключите @{ $account } снова, чтобы { $action } игроков на Lichess
services-lichess-needs-a-new-permission = Lichess требуется новое разрешение
services-reconnect = Переподключить
services-cleared-s-synced-data-you-still = Синхронизированные данные @{ $username } удалены. Подписка осталась; синхронизируйте, чтобы скачать снова.
services-added-to-following-their-games-arent = Добавлено в подписки: { $f64 }. Партии не скачаются до синхронизации.

## Syncs

services-lichess-games-synced-downloaded = Партии Lichess синхронизированы · скачано { $downloaded }
services-lichess-games-synced = Партии Lichess синхронизированы

## Core

services-the-core-did-not-close-within = Ядро не закрылось за { $as_secs } с
services-the-kchess-core-stopped = Ядро KChess остановилось

## Crashes


## Lichess engines

services-connect-again-to-allow-lichess-engines = Подключите @{ $account } снова, чтобы разрешить движки Lichess

## Loading

services-epoch = Эпоха
services-loading = Загрузка

## Played

services-the-game-history-is-closed = История партий закрыта
services-a-game-could-not-be-saved = Не удалось сохранить партию: { $cause }

## Prefs

services-a-view-preference-could-not-be = Не удалось сохранить настройку вида: { $cause }
services-view-preferences-are-closed = Настройки вида закрыты

## Quit

services-saving-is-taking-longer-than-expected = Сохранение идёт дольше обычного
services-some-changes-could-not-be-saved = Часть изменений не удалось сохранить

## Scripted

services-is-not-scripted = { $m_e_t_h_o_d } не задан в сценарии

## Setting notice

services-undo = Отменить

## Settings

services-the-settings-writer-stopped = Запись настроек остановлена
services-settings-could-not-be-saved = Не удалось сохранить настройки: { $cause }

## Studies

services-the-study-library-is-closed = Библиотека студий закрыта
services-a-study-could-not-be-saved = Не удалось сохранить студию: { $cause }

## Counts

services-players-count =
    { $count ->
        [one] { $count } игрок
        [few] { $count } игрока
        [many] { $count } игроков
       *[other] { $count } игрока
    }
