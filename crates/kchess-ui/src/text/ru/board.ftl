# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Ai

board-when-you-ask-for-an-explanation = Когда вы просите объяснение, в OpenAI отправляются позиция, ход и лучший вариант движка, и ничего больше
board-using-your-chatgpt-plan = Используется ваш тариф ChatGPT
board-explanations-you-ask-for-use-your = Запрошенные объяснения расходуют ваш тариф ChatGPT. Управлять расходом можно в настройках ChatGPT.
board-got-it = Понятно
board-sign-in-to-chatgpt-again = Войдите в ChatGPT снова.
board-chatgpt-usage-limit-reached = Достигнут лимит использования ChatGPT.
board-this-chatgpt-plan-cant-be-used = Этот тариф ChatGPT здесь не подходит.
board-this-model-cant-answer-here = Эта модель не может здесь отвечать.
board-no-reliable-explanation-for-this-one = Для этого нет надёжного объяснения.
board-chatgpt-is-unavailable = ChatGPT недоступен.
board-manage-usage = Управлять расходом
board-explaining = Объясняю…
board-using-chatgpt-plan = Тариф ChatGPT
board-continue-with-chatgpt = Продолжить с ChatGPT

## Analysis

board-brilliant = Блестяще
board-best = Лучший
board-excellent = Отлично
board-good = Хорошо
board-inaccuracy = Неточность
board-inaccuracies-count =
    { $count ->
        [one] { $count } неточность
        [few] { $count } неточности
        [many] { $count } неточностей
       *[other] { $count } неточности
    }
board-mistakes-count =
    { $count ->
        [one] { $count } ошибка
        [few] { $count } ошибки
        [many] { $count } ошибок
       *[other] { $count } ошибки
    }
board-blunders-count =
    { $count ->
        [one] { $count } зевок
        [few] { $count } зевка
        [many] { $count } зевков
       *[other] { $count } зевка
    }
board-mistake = Ошибка
board-blunder = Зевок
board-could-not-open-the-game = Не удалось открыть партию

## Keyboard

board-queen = Ферзь
board-knight = Конь
board-rook = Ладья
board-bishop = Слон
board-king = Король
board-white = белые:{" "}
board-black = чёрные:{" "}
board-legal-move = , возможный ход

## Looks

board-is-not-rrggbb = { $text } — не #rrggbb

## Pocket

board-in-hand = { $side }, в резерве { $role }: { $value }

## Size

board-board-size = Размер доски
board-drag-to-resize-the-board-double = Тяните, чтобы изменить размер · двойной щелчок — по размеру окна

## State

board-solution = Решение
board-hint = Подсказка

## View

board-choose-promotion-piece = Выберите фигуру для превращения
board-black-to-move = Ход чёрных
board-white-to-move = Ход белых
board-checkmate = , мат
board-check = , шах
board-last-move = Последний ход: { $piece }{ $from }–{ $to }{ $check }
board-chess-board = Шахматная доска

## Broadcast push

board-send-to-a-broadcast = Отправить в трансляцию
board-sent = Отправлено: { $games }
board-sent-lichess-refused = Отправлено: { $games }; Lichess отклонил: { $join }
board-you-run-no-broadcast-round = Вы не ведёте ни одного тура трансляции
board-round = Тур
board-reading-your-rounds = Чтение ваших туров…
board-connect-again-to-allow-running-broadcasts = Подключите @{ $account } снова, чтобы разрешить ведение трансляций
board-send = Отправить

## Engine view

board-game-over = Партия окончена, { $result }
board-waiting-for-the-engine = Ожидание движка
board-black-mates-in = Чёрные ставят мат в { $moves }
board-white-mates-in = Белые ставят мат в { $moves }
board-white-is-better = У белых лучше
board-black-is-better = У чёрных лучше
board-equal = равенство
board-evaluation = Оценка
board-play-line = Сыграть вариант { $line }
board-line-still-calculating = Вариант ещё считается
board-position-after = Позиция после { $played }
board-stockfish = Stockfish

## Export

board-show-in-folder = Показать в папке
board-vs = { $white } — { $black } { $today }
board-copied = Скопировано: { $what }
board-could-not-copy-the = Не удалось скопировать: { $what }
board-could-not-upload-the-game = Не удалось загрузить партию на сайт
board-that-game-cannot-be-replayed = Эту партию нельзя воспроизвести
board-copied-the-lichess-link = Ссылка Lichess скопирована
board-saved-the = Сохранено: { $name }
board-could-not-export-the-game = Не удалось экспортировать партию
board-cancel-export = Отменить экспорт
board-preparing-export = Подготовка экспорта…
board-export = Экспорт
board-animated-gif-of-the-game = Анимированный GIF партии
board-png-of-this-position = PNG этой позиции
board-pgn-file = Файл PGN
board-copy-pgn = Копировать PGN
board-copy-fen = Копировать FEN
board-lichess-link = Ссылка Lichess

## Game

board-that-fen-is-not-a-legal = Этот FEN — невозможная позиция
board-from-position = Из позиции

## New game

board-start = Начало: { $label }
board-variant = Вариант
board-choose-a-variant = Выберите вариант
board-position-number-0959 = Номер позиции (0–959)
board-random = Случайная
board-start-from-a-fen-optional = Начать с FEN (необязательно)

## Session

board-your-unfinished-game-could-not-be = Не удалось прочитать незаконченную партию: { $message }
board-automatic-saving = Автосохранение: { $cause }

## Surface

board-type-a-move = Введите ход
board-enter-a-legal-move-such-as = Введите возможный ход, например Nf3 или g1f3

## Game image

board-the-image-could-not-be-made = Не удалось создать изображение
board-no-board-image-is-available = Нет изображения доски
board-an-image-for-the-export-could = Не удалось загрузить изображение для экспорта
board-that-game-is-too-long-for = Партия слишком длинная для GIF (не больше 300 ходов)
board-cancelled = Отменено

## Game rows

board-win = Победа
board-loss = Поражение
board-draw = Ничья
board-white-won = Победа белых
board-black-won = Победа чёрных
board-unfinished = Не окончена
board-in-progress = Идёт
board-clock = Часы
board-vs-2 = { $white } — { $black }
board-reviewed = Разобрана
board-game-against = Партия против { $opponent }
board-rated = Рейтинговая
board-casual = Без рейтинга

## Page

board-flip-board = Перевернуть доску ({ $key })

## Live game

board-checking-lichess-for-a-game-in = Проверяем на Lichess идущую партию…
board-could-not-check-lichess-for-a = Не удалось проверить Lichess на идущую партию
board-paused-during-your-lichess-game = Приостановлено на время партии на Lichess
board-paused-while-you-are-in-a-lichess = Приостановлено, пока вы на арене Lichess
board-check-again = Проверить снова

## Puzzle board

board-next-puzzle = Следующая задача
board-finish-this-puzzle-first = Сначала закончите эту задачу
board-hint-hidden = Подсказка скрыта
board-hint-shown = Подсказка показана
board-no-hint-now = Сейчас подсказки нет
board-say-next-for-the-next-puzzle = Скажите “next” для следующей задачи
board-say-e-four-hint-or-next = Скажите “E four”, “hint” или “next”
board-say-e-four-or-knight-f = Скажите “E four” или “Knight F three”

## Widgets

board-corr = Переп.

## Moves

board-analyse-from-here = Анализ отсюда
board-go-to-start = В начало
board-previous-move = Предыдущий ход
board-next-move = Следующий ход
board-go-to-last-move = К последнему ходу
board-enter-a-chess-move-in-san = Введите ход в SAN или UCI

## Players

board-clock-2 = Часы: { $owner }, { $text }

## Reconnect

board-lichess-needs-a-new-permission = Lichess требуется новое разрешение
board-reconnect = Переподключить

## Setting rows

board-zen-mode = Режим дзен ({ $key })
board-zen-mode-2 = Режим дзен
board-blindfold-hide-the-pieces = Вслепую: скрыть фигуры

## Counts

board-moves-count =
    { $count ->
        [one] { $count } ход
        [few] { $count } хода
        [many] { $count } ходов
       *[other] { $count } хода
    }
board-game-cannot-be-replayed = Эту партию нельзя воспроизвести
board-the-pdf-could-not-be-made = Не удалось создать PDF
board-pdf-with-diagrams = PDF с диаграммами
