# Русский (ru). Машинный черновик, ожидает проверки носителями языка.
# Russian, machine-drafted: a draft awaiting native review.

## Clock

local-bottom-player = Нижний игрок
local-top-player = Верхний игрок
local-player = Игрок { $index }
local-player-clock-press-after-your-move = Часы игрока { $index }, { $time }. Нажмите после хода.
local-rotate-player-clock-currently-degrees = Повернуть часы игрока { $index }, сейчас { $degrees }°
local-player-1 = Игрок 1
local-player-1-minutes = Минуты игрока 1
local-player-2 = Игрок 2
local-player-2-minutes = Минуты игрока 2
local-increment = Добавка
local-increment-in-seconds = Добавка в секундах
local-layout = Раскладка
local-clock-layout = Расположение часов
local-rotate = Повернуть
local-reset = Сброс
local-pause = Пауза
local-start = Старт
local-space-switches-turns-p-pauses = Пробел — передать ход · P — пауза
local-time-up = Время вышло
local-your-turn = Ваш ход
local-waiting = Ожидание
local-ready = Готово

## Draw

local-shared-board = Общая доска
local-chess-clock = Шахматные часы
local-either-player-can-say-e-four = Любой игрок может сказать “E four” или “Knight F three”
local-to-move = Ход: { $white }
local-take-back = Взять назад
local-resume = Продолжить
local-draw = Ничья
local-resign = Сдаться
local-new-game = Новая партия
local-flip-after-each-move = Переворачивать после хода
local-copy-pgn = Копировать PGN
local-analyse = Анализ
local-moves = Ходы
local-no-moves-yet = Ходов пока нет
local-the-first-move-starts-the-clock = Часы пойдут с первого хода
local-black-min = {" "}(чёрные { $minutes } мин)
local-white-wins = Победа белых
local-black-wins = Победа чёрных
local-clock-paused = Часы на паузе
local-check = Шах

## Page

local-space = Пробел
local-press-the-clock = Нажать часы
local-side-by-side = Рядом
local-stacked = Друг над другом
local-resign-for = Сдаться за { $name }?
local-the-other-side-wins-the-game = Победит другая сторона. Партия останется на доске.
local-new-game-over-the-board = Новая партия за доской
local-start-a-new-game = Начать новую партию?
local-the-game-on-the-board-is = Партия на доске ещё идёт и будет потеряна.
local-pgn-copied = PGN скопирован
local-could-not-copy-the-pgn = Не удалось скопировать PGN
local-redo-move = Вернуть ход

## New game

local-enter-a-number-from-0-to = Введите число от 0 до 959
local-clock = Часы
local-blacks-minutes-odds = Минуты чёрных (фора)
local-leave-empty-for-equal-time = Пусто — равное время

## Page tests

local-at = { $variant } { $join }, ход { $ply }{ $review }
local-reviewed = , разобрана
local-black-to-move = Ход чёрных

## Counts

local-moves-count =
    { $count ->
        [one] { $count } ход
        [few] { $count } хода
        [many] { $count } ходов
       *[other] { $count } хода
    }
local-white-to-move = Ход белых
local-minutes-unit = мин
local-seconds-unit = с
