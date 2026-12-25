# Português (Brasil). Rascunho feito por máquina, aguardando revisão de falantes nativos.
# Portuguese (Brazil), machine-drafted: a draft awaiting native review.

board-when-you-ask-for-an-explanation = Ao pedir uma explicação, a posição, o lance e a melhor linha do motor vão para a OpenAI, e nada mais
board-using-your-chatgpt-plan = Usando seu plano do ChatGPT
board-explanations-you-ask-for-use-your = As explicações usam seu plano do ChatGPT. Gerencie o uso nas configurações do ChatGPT.
board-got-it = Entendi
board-sign-in-to-chatgpt-again = Entre no ChatGPT de novo.
board-chatgpt-usage-limit-reached = Limite de uso do ChatGPT atingido.
board-this-chatgpt-plan-cant-be-used = Este plano do ChatGPT não pode ser usado aqui.
board-this-model-cant-answer-here = Este modelo não pode responder aqui.
board-no-reliable-explanation-for-this-one = Sem explicação confiável para este.
board-chatgpt-is-unavailable = ChatGPT indisponível.
board-manage-usage = Gerenciar uso
board-explaining = Explicando…
board-using-chatgpt-plan = Usando plano ChatGPT
board-continue-with-chatgpt = Continuar com ChatGPT

board-brilliant = Brilhante
board-best = Melhor
board-excellent = Excelente
board-good = Bom
board-inaccuracy = Imprecisão
board-inaccuracies-count =
    { $count ->
        [one] { $count } imprecisão
       *[other] { $count } imprecisões
    }
board-mistakes-count =
    { $count ->
        [one] { $count } erro
       *[other] { $count } erros
    }
board-blunders-count =
    { $count ->
        [one] { $count } erro grave
       *[other] { $count } erros graves
    }
board-mistake = Erro
board-blunder = Erro grave
board-could-not-open-the-game = Não foi possível abrir a partida

board-queen = Dama
board-knight = Cavalo
board-rook = Torre
board-bishop = Bispo
board-king = Rei
board-white = brancas:{" "}
board-black = pretas:{" "}
board-legal-move = , lance legal

board-is-not-rrggbb = { $text } não é #rrggbb

board-in-hand = { $side }: { $role } na mão: { $value }

board-board-size = Tamanho do tabuleiro
board-drag-to-resize-the-board-double = Arraste para redimensionar · clique duplo para ajustar

board-solution = Solução
board-hint = Dica

board-choose-promotion-piece = Escolha a peça da promoção
board-black-to-move = Pretas jogam
board-white-to-move = Brancas jogam
board-checkmate = , xeque-mate
board-check = , xeque
board-last-move = Último lance { $piece }{ $from }–{ $to }{ $check }
board-chess-board = Tabuleiro de xadrez

board-send-to-a-broadcast = Enviar a uma transmissão
board-sent = { $games } enviadas
board-sent-lichess-refused = { $games } enviadas; o Lichess recusou: { $join }
board-you-run-no-broadcast-round = Você não administra nenhuma rodada de transmissão
board-round = Rodada
board-reading-your-rounds = Lendo suas rodadas…
board-connect-again-to-allow-running-broadcasts = Conecte @{ $account } de novo para permitir administrar transmissões
board-send = Enviar

board-game-over = Fim de partida, { $result }
board-waiting-for-the-engine = Aguardando o motor
board-black-mates-in = Pretas dão mate em { $moves }
board-white-mates-in = Brancas dão mate em { $moves }
board-white-is-better = Brancas estão melhores
board-black-is-better = Pretas estão melhores
board-equal = igual
board-evaluation = Avaliação
board-play-line = Jogar linha { $line }
board-line-still-calculating = Linha ainda em cálculo
board-position-after = Posição após { $played }
board-stockfish = Stockfish

board-show-in-folder = Mostrar na pasta
board-vs = { $white } x { $black } { $today }
board-copied = { $what }: copiado
board-could-not-copy-the = Não foi possível copiar: { $what }
board-could-not-upload-the-game = Não foi possível enviar a partida
board-that-game-cannot-be-replayed = Essa partida não pode ser reproduzida
board-copied-the-lichess-link = Link do Lichess copiado
board-saved-the = { $name } salvo
board-could-not-export-the-game = Não foi possível exportar a partida
board-cancel-export = Cancelar exportação
board-preparing-export = Preparando exportação…
board-export = Exportar
board-animated-gif-of-the-game = GIF animado da partida
board-png-of-this-position = PNG desta posição
board-pgn-file = Arquivo PGN
board-copy-pgn = Copiar PGN
board-copy-fen = Copiar FEN
board-lichess-link = Link do Lichess

board-that-fen-is-not-a-legal = Esse FEN não é uma posição legal
board-from-position = A partir de posição

board-start = Início { $label }
board-variant = Variante
board-choose-a-variant = Escolha uma variante
board-position-number-0959 = Número da posição (0–959)
board-random = Aleatória
board-start-from-a-fen-optional = Começar de um FEN (opcional)

board-your-unfinished-game-could-not-be = Não foi possível ler sua partida inacabada: { $message }
board-automatic-saving = Salvamento automático: { $cause }

board-type-a-move = Digite um lance
board-enter-a-legal-move-such-as = Digite um lance legal, como Nf3 ou g1f3

board-the-image-could-not-be-made = Não foi possível criar a imagem
board-no-board-image-is-available = Nenhuma imagem de tabuleiro disponível
board-an-image-for-the-export-could = Não foi possível carregar uma imagem para a exportação
board-that-game-is-too-long-for = Partida longa demais para um GIF (máximo de 300 lances)
board-cancelled = Cancelado

board-win = Vitória
board-loss = Derrota
board-draw = Empate
board-white-won = Brancas venceram
board-black-won = Pretas venceram
board-unfinished = Inacabada
board-in-progress = Em andamento
board-clock = Relógio
board-vs-2 = { $white } x { $black }
board-reviewed = Revisada
board-game-against = Partida contra { $opponent }
board-rated = Ranqueada
board-casual = Amistosa

board-flip-board = Virar tabuleiro ({ $key })

board-checking-lichess-for-a-game-in = Verificando partida em andamento no Lichess…
board-could-not-check-lichess-for-a = Não foi possível verificar partida em andamento no Lichess
board-paused-during-your-lichess-game = Pausado durante sua partida no Lichess
board-paused-while-you-are-in-a-lichess = Pausado enquanto você está numa arena do Lichess
board-check-again = Verificar de novo

board-next-puzzle = Próximo problema
board-finish-this-puzzle-first = Termine este problema primeiro
board-hint-hidden = Dica oculta
board-hint-shown = Dica exibida
board-no-hint-now = Sem dica agora
board-say-next-for-the-next-puzzle = Diga “next” para o próximo problema
board-say-e-four-hint-or-next = Diga “E four”, “hint” ou “next”
board-say-e-four-or-knight-f = Diga “E four” ou “Knight F three”

board-corr = Corr.

board-analyse-from-here = Analisar daqui
board-go-to-start = Ir ao início
board-previous-move = Lance anterior
board-next-move = Próximo lance
board-go-to-last-move = Ir ao último lance
board-enter-a-chess-move-in-san = Digite um lance em SAN ou UCI

board-clock-2 = Relógio de { $owner }, { $text }

board-lichess-needs-a-new-permission = O Lichess pede nova permissão
board-reconnect = Reconectar

board-zen-mode = Modo zen ({ $key })
board-zen-mode-2 = Modo zen
board-blindfold-hide-the-pieces = Às cegas: ocultar as peças

board-moves-count =
    { $count ->
        [one] { $count } lance
       *[other] { $count } lances
    }
board-game-cannot-be-replayed = Essa partida não pode ser reproduzida
board-the-pdf-could-not-be-made = Não foi possível criar o PDF
board-pdf-with-diagrams = PDF com diagramas
