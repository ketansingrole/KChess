# हिन्दी (hi)। मशीन से तैयार मसौदा, जिसे अभी मातृभाषी समीक्षकों की जाँच बाकी है।
# Hindi, machine-drafted: a draft awaiting native review.

## Ai

board-when-you-ask-for-an-explanation = जब आप व्याख्या माँगते हैं, तो स्थिति, चाल और इंजन की सबसे अच्छी लाइन OpenAI को भेजी जाती है, और कुछ नहीं
board-using-your-chatgpt-plan = आपका ChatGPT प्लान इस्तेमाल हो रहा है
board-explanations-you-ask-for-use-your = आप जो व्याख्याएँ माँगते हैं, वे आपका ChatGPT प्लान इस्तेमाल करती हैं। उपयोग ChatGPT सेटिंग्स में प्रबंधित करें।
board-got-it = समझ गया
board-sign-in-to-chatgpt-again = ChatGPT में फिर साइन इन करें।
board-chatgpt-usage-limit-reached = ChatGPT उपयोग सीमा पूरी हो गई।
board-this-chatgpt-plan-cant-be-used = यह ChatGPT प्लान यहाँ इस्तेमाल नहीं हो सकता।
board-this-model-cant-answer-here = यह मॉडल यहाँ जवाब नहीं दे सकता।
board-no-reliable-explanation-for-this-one = इसकी कोई भरोसेमंद व्याख्या नहीं।
board-chatgpt-is-unavailable = ChatGPT उपलब्ध नहीं है।
board-manage-usage = उपयोग प्रबंधित करें
board-explaining = समझा रहा है…
board-using-chatgpt-plan = ChatGPT प्लान इस्तेमाल हो रहा है
board-continue-with-chatgpt = ChatGPT के साथ जारी रखें

## Analysis

board-brilliant = शानदार
board-best = सर्वश्रेष्ठ
board-excellent = उत्कृष्ट
board-good = अच्छी
board-inaccuracy = अशुद्धि
board-inaccuracies-count =
    { $count ->
        [one] { $count } अशुद्धि
       *[other] { $count } अशुद्धियाँ
    }
board-mistakes-count =
    { $count ->
        [one] { $count } गलती
       *[other] { $count } गलतियाँ
    }
board-blunders-count =
    { $count ->
        [one] { $count } भारी चूक
       *[other] { $count } भारी चूकें
    }
board-mistake = गलती
board-blunder = भारी चूक
board-could-not-open-the-game = गेम नहीं खुल सका

## Keyboard

board-queen = वज़ीर
board-knight = घोड़ा
board-rook = हाथी
board-bishop = ऊँट
board-king = बादशाह
board-white = सफ़ेद{" "}
board-black = काला{" "}
board-legal-move = , वैध चाल

## Looks

board-is-not-rrggbb = { $text } #rrggbb नहीं है

## Pocket

board-in-hand = हाथ में { $side } { $role }: { $value }

## Size

board-board-size = बोर्ड का आकार
board-drag-to-resize-the-board-double = आकार बदलने के लिए खींचें · फ़िट करने के लिए डबल-क्लिक

## State

board-solution = हल
board-hint = संकेत

## View

board-choose-promotion-piece = प्रमोशन का मोहरा चुनें
board-black-to-move = काले की चाल
board-white-to-move = सफ़ेद की चाल
board-checkmate = , शह और मात
board-check = , शह
board-last-move = पिछली चाल { $piece }{ $from }–{ $to }{ $check }
board-chess-board = शतरंज बोर्ड

## Broadcast push

board-send-to-a-broadcast = प्रसारण में भेजें
board-sent = { $games } भेजे गए
board-sent-lichess-refused = { $games } भेजे गए; Lichess ने अस्वीकार किया: { $join }
board-you-run-no-broadcast-round = आप कोई प्रसारण राउंड नहीं चलाते
board-round = राउंड
board-reading-your-rounds = आपके राउंड पढ़े जा रहे हैं…
board-connect-again-to-allow-running-broadcasts = प्रसारण चलाने की अनुमति के लिए @{ $account } से फिर जुड़ें
board-send = भेजें

## Engine view

board-game-over = गेम खत्म, { $result }
board-waiting-for-the-engine = इंजन का इंतज़ार
board-black-mates-in = काला { $moves } में मात देगा
board-white-mates-in = सफ़ेद { $moves } में मात देगा
board-white-is-better = सफ़ेद बेहतर है
board-black-is-better = काला बेहतर है
board-equal = बराबर
board-evaluation = मूल्यांकन
board-play-line = लाइन { $line } चलें
board-line-still-calculating = लाइन की गणना जारी
board-position-after = { $played } के बाद की स्थिति
board-stockfish = Stockfish

## Export

board-show-in-folder = फ़ोल्डर में दिखाएँ
board-vs = { $white } बनाम { $black } { $today }
board-copied = { $what } कॉपी हुआ
board-could-not-copy-the = { $what } कॉपी नहीं हो सका
board-could-not-upload-the-game = गेम अपलोड नहीं हो सका
board-that-game-cannot-be-replayed = वह गेम दोबारा नहीं चलाया जा सकता
board-copied-the-lichess-link = Lichess लिंक कॉपी हुआ
board-saved-the = { $name } सहेजा गया
board-could-not-export-the-game = गेम एक्सपोर्ट नहीं हो सका
board-cancel-export = एक्सपोर्ट रद्द करें
board-preparing-export = एक्सपोर्ट तैयार हो रहा है…
board-export = एक्सपोर्ट करें
board-animated-gif-of-the-game = गेम का एनिमेटेड GIF
board-png-of-this-position = इस स्थिति का PNG
board-pgn-file = PGN फ़ाइल
board-copy-pgn = PGN कॉपी करें
board-copy-fen = FEN कॉपी करें
board-lichess-link = Lichess लिंक

## Game

board-that-fen-is-not-a-legal = वह FEN वैध स्थिति नहीं है
board-from-position = स्थिति से

## New game

board-start = { $label } शुरुआत
board-variant = वैरिएंट
board-choose-a-variant = वैरिएंट चुनें
board-position-number-0959 = स्थिति संख्या (0–959)
board-random = कोई भी
board-start-from-a-fen-optional = FEN से शुरू करें (वैकल्पिक)

## Session

board-your-unfinished-game-could-not-be = आपका अधूरा गेम पढ़ा नहीं जा सका: { $message }
board-automatic-saving = अपने-आप सहेजना: { $cause }

## Surface

board-type-a-move = चाल लिखें
board-enter-a-legal-move-such-as = वैध चाल लिखें, जैसे Nf3 या g1f3

## Game image

board-the-image-could-not-be-made = चित्र नहीं बन सका
board-no-board-image-is-available = बोर्ड का कोई चित्र उपलब्ध नहीं
board-an-image-for-the-export-could = एक्सपोर्ट का एक चित्र लोड नहीं हो सका
board-that-game-is-too-long-for = GIF के लिए वह गेम बहुत लंबा है (अधिकतम 300 चालें)
board-cancelled = रद्द

## Game rows

board-win = जीत
board-loss = हार
board-draw = ड्रॉ
board-white-won = सफ़ेद जीता
board-black-won = काला जीता
board-unfinished = अधूरा
board-in-progress = जारी
board-clock = घड़ी
board-vs-2 = { $white } बनाम { $black }
board-reviewed = समीक्षित
board-game-against = { $opponent } के खिलाफ़ गेम
board-rated = रेटेड
board-casual = अनरेटेड

## Page

board-flip-board = बोर्ड पलटें ({ $key })

## Live game

board-checking-lichess-for-a-game-in = Lichess पर जारी गेम जाँचा जा रहा है…
board-could-not-check-lichess-for-a = Lichess पर जारी गेम जाँचा नहीं जा सका
board-paused-during-your-lichess-game = आपके Lichess गेम के दौरान रुका हुआ
board-paused-while-you-are-in-a-lichess = Lichess एरिना में रहते हुए रुका हुआ
board-check-again = फिर जाँचें

## Puzzle board

board-next-puzzle = अगली पहेली
board-finish-this-puzzle-first = पहले यह पहेली पूरी करें
board-hint-hidden = संकेत छिपा है
board-hint-shown = संकेत दिखाया गया
board-no-hint-now = अभी कोई संकेत नहीं
board-say-next-for-the-next-puzzle = अगली पहेली के लिए “next” कहें
board-say-e-four-hint-or-next = “E four”, “hint” या “next” कहें
board-say-e-four-or-knight-f = “E four” या “Knight F three” कहें

## Widgets

board-corr = कॉरेस.

## Moves

board-analyse-from-here = यहाँ से विश्लेषण करें
board-go-to-start = शुरुआत पर जाएँ
board-previous-move = पिछली चाल
board-next-move = अगली चाल
board-go-to-last-move = आखिरी चाल पर जाएँ
board-enter-a-chess-move-in-san = SAN या UCI में चाल लिखें

## Players

board-clock-2 = { $owner } की घड़ी, { $text }

## Reconnect

board-lichess-needs-a-new-permission = Lichess को नई अनुमति चाहिए
board-reconnect = फिर जुड़ें

## Setting rows

board-zen-mode = ज़ेन मोड ({ $key })
board-zen-mode-2 = ज़ेन मोड
board-blindfold-hide-the-pieces = आँखें बंद: मोहरे छिपाएँ

## Counts

board-moves-count =
    { $count ->
        [one] { $count } चाल
       *[other] { $count } चालें
    }
board-game-cannot-be-replayed = वह गेम दोबारा नहीं चलाया जा सकता
board-the-pdf-could-not-be-made = PDF नहीं बन सका
board-pdf-with-diagrams = आरेखों वाला PDF
