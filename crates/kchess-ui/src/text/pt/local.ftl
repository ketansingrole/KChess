# Português (Brasil). Rascunho feito por máquina, aguardando revisão de falantes nativos.
# Portuguese (Brazil), machine-drafted: a draft awaiting native review.

local-bottom-player = Jogador de baixo
local-top-player = Jogador de cima
local-player = Jogador { $index }
local-player-clock-press-after-your-move = Relógio do jogador { $index }, { $time }. Aperte após seu lance.
local-rotate-player-clock-currently-degrees = Girar relógio do jogador { $index }, agora em { $degrees } graus
local-player-1 = Jogador 1
local-player-1-minutes = Minutos do jogador 1
local-player-2 = Jogador 2
local-player-2-minutes = Minutos do jogador 2
local-increment = Incremento
local-increment-in-seconds = Incremento em segundos
local-layout = Disposição
local-clock-layout = Disposição do relógio
local-rotate = Girar
local-reset = Zerar
local-pause = Pausar
local-start = Iniciar
local-space-switches-turns-p-pauses = Espaço passa a vez · P pausa
local-time-up = Tempo esgotado
local-your-turn = Sua vez
local-waiting = Aguardando
local-ready = Pronto

local-shared-board = Tabuleiro compartilhado
local-chess-clock = Relógio de xadrez
local-either-player-can-say-e-four = Qualquer jogador pode dizer “E four” ou “Knight F three”
local-to-move = { $white } jogam
local-take-back = Voltar lance
local-resume = Retomar
local-draw = Empate
local-resign = Abandonar
local-new-game = Nova partida
local-flip-after-each-move = Virar após cada lance
local-copy-pgn = Copiar PGN
local-analyse = Analisar
local-moves = Lances
local-no-moves-yet = Nenhum lance ainda
local-the-first-move-starts-the-clock = O primeiro lance inicia o relógio
local-black-min = {" "}(Pretas { $minutes } min)
local-white-wins = Brancas vencem
local-black-wins = Pretas vencem
local-clock-paused = Relógio pausado
local-check = Xeque

local-space = Espaço
local-press-the-clock = Aperte o relógio
local-side-by-side = Lado a lado
local-stacked = Empilhado
local-resign-for = Abandonar por { $name }?
local-the-other-side-wins-the-game = O outro lado vence. A partida fica no tabuleiro.
local-new-game-over-the-board = Nova partida no tabuleiro
local-start-a-new-game = Começar nova partida?
local-the-game-on-the-board-is = A partida no tabuleiro está em andamento e será perdida.
local-pgn-copied = PGN copiado
local-could-not-copy-the-pgn = Não foi possível copiar o PGN
local-redo-move = Refazer lance

local-enter-a-number-from-0-to = Digite um número de 0 a 959
local-clock = Relógio
local-blacks-minutes-odds = Minutos das pretas (vantagem)
local-leave-empty-for-equal-time = Deixe vazio para tempo igual

local-at = { $variant } { $join } no { $ply }{ $review }
local-reviewed = , revisada
local-black-to-move = Pretas jogam

local-moves-count =
    { $count ->
        [one] { $count } lance
       *[other] { $count } lances
    }
local-white-to-move = Brancas jogam
local-minutes-unit = min
local-seconds-unit = s
