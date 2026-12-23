# हिन्दी (hi)। मशीन से तैयार मसौदा, जिसे अभी मातृभाषी समीक्षकों की जाँच बाकी है।
# Hindi, machine-drafted: a draft awaiting native review.

## Clock

local-bottom-player = नीचे वाला खिलाड़ी
local-top-player = ऊपर वाला खिलाड़ी
local-player = खिलाड़ी { $index }
local-player-clock-press-after-your-move = खिलाड़ी { $index } की घड़ी, { $time }। अपनी चाल के बाद दबाएँ।
local-rotate-player-clock-currently-degrees = खिलाड़ी { $index } की घड़ी घुमाएँ, अभी { $degrees } डिग्री
local-player-1 = खिलाड़ी 1
local-player-1-minutes = खिलाड़ी 1 के मिनट
local-player-2 = खिलाड़ी 2
local-player-2-minutes = खिलाड़ी 2 के मिनट
local-increment = इन्क्रीमेंट
local-increment-in-seconds = इन्क्रीमेंट सेकंड में
local-layout = लेआउट
local-clock-layout = घड़ी का लेआउट
local-rotate = घुमाएँ
local-reset = रीसेट
local-pause = रोकें
local-start = शुरू करें
local-space-switches-turns-p-pauses = Space से बारी बदलें · P से रोकें
local-time-up = समय खत्म
local-your-turn = आपकी बारी
local-waiting = इंतज़ार
local-ready = तैयार

## Draw

local-shared-board = साझा बोर्ड
local-chess-clock = शतरंज घड़ी
local-either-player-can-say-e-four = कोई भी खिलाड़ी “E four” या “Knight F three” कह सकता है
local-to-move = { $white } की चाल
local-take-back = चाल वापस लें
local-resume = फिर शुरू करें
local-draw = ड्रॉ
local-resign = हार मानें
local-new-game = नया गेम
local-flip-after-each-move = हर चाल के बाद पलटें
local-copy-pgn = PGN कॉपी करें
local-analyse = विश्लेषण करें
local-moves = चालें
local-no-moves-yet = अभी कोई चाल नहीं
local-the-first-move-starts-the-clock = पहली चाल से घड़ी शुरू होती है
local-black-min = {" "}(काला { $minutes } मिनट)
local-white-wins = सफ़ेद जीता
local-black-wins = काला जीता
local-clock-paused = घड़ी रुकी है
local-check = शह

## Page

local-space = स्पेस
local-press-the-clock = घड़ी दबाएँ
local-side-by-side = अगल-बगल
local-stacked = ऊपर-नीचे
local-resign-for = { $name } की ओर से हार मानें?
local-the-other-side-wins-the-game = दूसरा पक्ष जीतेगा। गेम बोर्ड पर रहेगा।
local-new-game-over-the-board = आमने-सामने नया गेम
local-start-a-new-game = नया गेम शुरू करें?
local-the-game-on-the-board-is = बोर्ड का गेम अभी जारी है और खो जाएगा।
local-pgn-copied = PGN कॉपी हुआ
local-could-not-copy-the-pgn = PGN कॉपी नहीं हो सका
local-redo-move = चाल फिर चलें

## New game

local-enter-a-number-from-0-to = 0 से 959 तक कोई संख्या लिखें
local-clock = घड़ी
local-blacks-minutes-odds = काले के मिनट (ऑड्स)
local-leave-empty-for-equal-time = बराबर समय के लिए खाली छोड़ें

## Page tests

local-at = { $variant } { $join }, { $ply } पर{ $review }
local-reviewed = , समीक्षित
local-black-to-move = काले की चाल

## Counts

local-moves-count =
    { $count ->
        [one] { $count } चाल
       *[other] { $count } चालें
    }
local-white-to-move = सफ़ेद की चाल
local-minutes-unit = मिनट
local-seconds-unit = से
