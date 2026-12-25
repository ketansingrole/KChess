# हिन्दी (hi)। मशीन से तैयार मसौदा, जिसे अभी मातृभाषी समीक्षकों की जाँच बाकी है।
# Hindi, machine-drafted: a draft awaiting native review.

## Pages

page-home = होम
page-online = Lichess पर खेलें
page-online-short = ऑनलाइन खेलें
page-computer = कंप्यूटर के साथ खेलें
page-computer-short = कंप्यूटर
page-local = आमने-सामने
page-puzzles = पहेलियाँ
page-practice = अभ्यास
page-openings = ओपनिंग
page-studies = स्टडी
page-books = किताबें
page-analysis = विश्लेषण बोर्ड
page-editor = बोर्ड एडिटर
page-history = आपके गेम
page-database = गेम डेटाबेस
page-database-short = डेटाबेस
page-insights = इनसाइट्स
page-watch = देखें
page-tournaments = टूर्नामेंट
page-teams = टीमें
page-players = खिलाड़ी
page-friends = फ़ॉलो किए हुए
page-settings = सेटिंग्स

nav-play = खेलें
nav-train = सीखें
nav-review = समीक्षा
nav-lichess = Lichess

## The shell

go-back = पीछे
go-forward = आगे
drop-to-open = खोलें
offline = ऑफ़लाइन
offline-detail = स्थानीय खेल, विश्लेषण और डाउनलोड की गई सामग्री उपलब्ध है
settings = सेटिंग्स
hide-sidebar = साइडबार छिपाएँ
show-sidebar = साइडबार दिखाएँ
development-build = डेवलपमेंट बिल्ड
page-your-move = { $page }, आपकी चाल
page-game-in-progress = { $page }, गेम जारी
flip-board = बोर्ड पलटें

activity = गतिविधि
activity-named = गतिविधि: { $running }
activity-show-running = चल रहे काम दिखाएँ
activity-show = दिखाएँ
activity-more = { $first } · { $more } और
activity-reviewing = गेम की समीक्षा हो रही है…
activity-reviewing-move = गेम की समीक्षा · { $total } में से चाल { $move_number }
activity-waiting = { $waiting } इंतज़ार में
activity-puzzles = पहेलियाँ · { $progress }
activity-syncing-games = आपके गेम सिंक हो रहे हैं…
activity-updating-account = आपका Lichess खाता अपडेट हो रहा है…
activity-finding-opponent = प्रतिद्वंद्वी खोजा जा रहा है…
activity-waiting-for-lichess = Lichess का इंतज़ार…

## Shared widgets

cancel = रद्द करें
name = नाम
try-again = फिर कोशिश करें
no-messages = कोई संदेश नहीं
earlier-position = पिछली स्थिति
back-to-game = गेम पर लौटें
show-all = सब दिखाएँ
open-named = { $name } खोलें
show-secret = { $name } दिखाएँ
hide-secret = { $name } छिपाएँ
games-per-page = प्रति पेज गेम
previous-page = पिछला पेज
next-page = अगला पेज
score = स्कोर
result-summary = { $label }: { $games } · { $won } जीते, { $drawn } ड्रॉ, { $lost } हारे · स्कोर { $score }%
page-range =
    { $count ->
        [one] { $count } गेम
       *[other] { $count } गेम
    } में से { $first }–{ $last }

size-bytes = { $size } B
size-kilobytes = { $size } KB
size-megabytes = { $size } MB
size-gigabytes = { $size } GB

time-never = कभी नहीं
time-just-now = अभी-अभी
minutes-ago = { $minutes } मिनट पहले
hours-ago = { $hours } घं पहले
days-ago =
    { $days ->
        [one] { $days } दिन पहले
       *[other] { $days } दिन पहले
    }
due-in-minutes = { $minutes } मिनट में
due-in-hours = { $hours } घं में
due-in-days =
    { $days ->
        [one] { $days } दिन
       *[other] { $days } दिन
    } में

spoken-hours =
    { $hours ->
        [one] { $hours } घंटा
       *[other] { $hours } घंटे
    }
spoken-minutes =
    { $minutes ->
        [one] { $minutes } मिनट
       *[other] { $minutes } मिनट
    }
spoken-seconds =
    { $seconds ->
        [one] { $seconds } सेकंड
       *[other] { $seconds } सेकंड
    }

## Counts

games-count =
    { $count ->
        [one] { $count } गेम
       *[other] { $count } गेम
    }
puzzles-count =
    { $count ->
        [one] { $count } पहेली
       *[other] { $count } पहेलियाँ
    }
lines-count =
    { $count ->
        [one] { $count } लाइन
       *[other] { $count } लाइनें
    }
positions-count =
    { $count ->
        [one] { $count } स्थिति
       *[other] { $count } स्थितियाँ
    }
endgames-count =
    { $count ->
        [one] { $count } एंडगेम
       *[other] { $count } एंडगेम
    }
reviewed-games-count =
    { $count ->
        [one] { $count } समीक्षित गेम
       *[other] { $count } समीक्षित गेम
    }
days-count =
    { $days ->
        [one] { $days } दिन
       *[other] { $days } दिन
    }
days-per-move =
    { $days ->
        [one] प्रति चाल { $days } दिन
       *[other] प्रति चाल { $days } दिन
    }
add-players =
    { $count ->
        [0] खिलाड़ी जोड़ें
        [one] { $count } खिलाड़ी जोड़ें
       *[other] { $count } खिलाड़ी जोड़ें
    }

## Home

side-white = सफ़ेद
side-black = काला
you-play-white = आप सफ़ेद से खेलते हैं
you-play-black = आप काले से खेलते हैं
your-move = आपकी चाल
stockfish-to-move = Stockfish की चाल
move-number = चाल { $number }
full-strength = पूरी ताकत
stockfish-level = Stockfish · { $level }
play = खेलें
play-the-computer = कंप्यूटर से खेलें
continue = जारी रखें
review = समीक्षा
review-last-game = पिछले गेम की समीक्षा
analysis-board = विश्लेषण बोर्ड
over-the-board = आमने-सामने
play-on-lichess = Lichess पर खेलें
puzzles = पहेलियाँ
game-players = { $white } बनाम { $black }
game-in-variant = { $game }, { $variant }
todays-practice = आज का अभ्यास
your-mistakes = आपकी गलतियाँ
missed-endgames = चूके एंडगेम
missed-puzzles = चूकी पहेलियाँ
your-games = आपके गेम
recent-games = हाल के गेम
no-games-yet = अभी कोई गेम नहीं
no-games-yet-detail = यहाँ खेले गए गेम परिणाम सहित दिखते हैं।
start-here = यहाँ से शुरू करें
start-computer-detail = कोई भी स्तर, बिना खाते या कनेक्शन के।
solve-puzzles = पहेलियाँ हल करें
solve-puzzles-detail = पहेली डेटाबेस डाउनलोड होने के बाद ऑफ़लाइन (लगभग { $size })।
connect-lichess = Lichess से जुड़ें
connect-lichess-detail = लोगों से ऑनलाइन खेलने, टूर्नामेंट में भाग लेने, और अपने गेम व रेटिंग सिंक करने के लिए।
lichess = Lichess
chesscom = Chess.com
lichess-detail = लोगों से ऑनलाइन खेलें, और अपनी रेटिंग व गेम सिंक करें
lichess-games-hint = आपके सिंक किए रेटेड गेम से बना। Lichess के पास इस खाते का रेटिंग इतिहास नहीं है।
chesscom-games-hint = आपके सिंक किए रेटेड गेम से बना।
games = गेम
ratings = रेटिंग
sync-games = गेम सिंक करें
needs-lichess-connection = Lichess से कनेक्शन चाहिए
no-synced-games = अभी कोई सिंक गेम नहीं
no-synced-games-detail = सिंक किए गेम इस कंप्यूटर पर रखे जाते हैं, ताकि आप समीक्षा और अपनी गलतियों का अभ्यास कर सकें।
speed-rating = { $speed } रेटिंग { $rating }
speed-unrated = { $speed } रेटिंग
record-won = जी
record-lost = हा
record-drawn = ड्रॉ
speed-bullet = बुलेट
speed-blitz = ब्लिट्ज़
speed-rapid = रैपिड
speed-classical = क्लासिकल
speed-correspondence = कॉरेस्पॉन्डेंस
speed-puzzles = पहेलियाँ
speed-ultrabullet = अल्ट्राबुलेट
speed-daily-960 = डेली 960
variant-standard = स्टैंडर्ड
variant-chess960 = चेस960
variant-king-of-the-hill = किंग ऑफ़ द हिल
variant-three-check = तीन शह
variant-antichess = एंटीचेस
variant-atomic = एटॉमिक
variant-horde = होर्ड
variant-racing-kings = रेसिंग किंग्स
variant-crazyhouse = क्रेज़ीहाउस
variant-standard-hint = सामान्य शतरंज।
variant-chess960-hint = पिछली पंक्ति के मोहरे फेंटे जाते हैं; कैसलिंग फिर भी होती है।
variant-king-of-the-hill-hint = अपने बादशाह को चार बीच के खानों में से किसी पर पहुँचाकर जीतें।
variant-three-check-hint = तीन बार शह देकर जीतें।
variant-antichess-hint = मारना अनिवार्य है; जीतने के लिए अपने सारे मोहरे गँवाएँ।
variant-atomic-hint = मारने पर विस्फोट होता है, आस-पास के प्यादों को छोड़कर सभी मोहरे हट जाते हैं।
variant-horde-hint = सफ़ेद के 36 प्यादे हैं और उसे मात देनी है; काले को सब मारने हैं।
variant-racing-kings-hint = शह देना मना है; पहले आठवीं रैंक पर पहुँचने वाला बादशाह जीतता है।
variant-crazyhouse-hint = मारे गए मोहरे पक्ष बदलते हैं और बोर्ड पर वापस रखे जा सकते हैं।
piece-pawn = प्यादा
piece-knight = घोड़ा
piece-bishop = ऊँट
piece-rook = हाथी
piece-queen = वज़ीर
piece-king = बादशाह
side-white-lower = सफ़ेद
side-black-lower = काला
