# हिन्दी (hi)। मशीन से तैयार मसौदा, जिसे अभी मातृभाषी समीक्षकों की जाँच बाकी है।
# Hindi, machine-drafted: a draft awaiting native review.

## Draw

insights-in-a-row-now = अभी लगातार { $f64 }
insights-no-streak-now = अभी कोई सिलसिला नहीं
insights-acpl = {" "}· ACPL { $round }
insights-won-drawn-lost = { $win } जीते · { $draw } ड्रॉ · { $loss } हारे
insights-score = स्कोर
insights-streaks = सिलसिले
insights-accuracy = सटीकता
insights-no-saved-online-games-to-explore = देखने के लिए कोई सहेजा ऑनलाइन गेम नहीं
insights-insights-finds-patterns-in-your-synced = इनसाइट्स आपके सिंक किए ऑनलाइन गेम में पैटर्न खोजता है: ओपनिंग, परिणाम और गलतियाँ।
insights-follow-a-player = खिलाड़ी फ़ॉलो करें
insights-analyse-a-pgn = PGN का विश्लेषण करें
insights-no-finished-games-match = कोई पूरा गेम मेल नहीं खाता
insights-sync-games-from-history-or-widen = इतिहास से गेम सिंक करें, या फ़िल्टर ढीले करें
insights-open-history = इतिहास खोलें
insights-loading-insights = इनसाइट्स लोड हो रही हैं…
insights-widen-the-filters-to-include-more = और गेम शामिल करने के लिए फ़िल्टर ढीले करें।
insights-account = खाता
insights-speed = गति
insights-period = अवधि
insights-rated-or-casual = रेटेड या अनरेटेड
insights-variant = वैरिएंट
insights-by-clock = घड़ी के हिसाब से

## Figures

insights-short-of-time = समय कम
insights-time-to-spare = समय बहुत
insights-min-s = { $whole } मिनट { $whole2 } से
insights-with-time-to-spare = भरपूर समय में { $rate }
insights-by-colour = रंग के हिसाब से
insights-by-speed = गति के हिसाब से
insights-by-opponent-rating = प्रतिद्वंद्वी की रेटिंग के हिसाब से
insights-by-game-length = गेम की लंबाई के हिसाब से
insights-by-day = दिन के हिसाब से
insights-by-time-of-day = दिन के समय के हिसाब से
insights-how-games-ended = गेम कैसे खत्म हुए

## Page

insights-all-speeds = सभी गतियाँ
insights-all-time = पूरा समय
insights-last-30-days = पिछले 30 दिन
insights-last-90-days = पिछले 90 दिन
insights-last-year = पिछला साल
insights-rated-and-casual = रेटेड और अनरेटेड
insights-rated-only = केवल रेटेड
insights-casual-only = केवल अनरेटेड
insights-standard = स्टैंडर्ड

## Sections

insights-clock-at-move = चाल { $at_move } पर घड़ी
insights-left = { $round }% बचा
insights-opponent = प्रतिद्वंद्वी { $round }%
insights-blunders-per-100-moves-short-of = समय कम होने पर प्रति 100 चाल भारी चूक
insights-opening = ओपनिंग
insights-middlegame = मिडलगेम
insights-endgame = एंडगेम
insights-a-move = प्रति चाल { $seconds }
insights-of-time = { $whose ->
        [their] {" "}· उनके समय का { $round }%
       *[your] {" "}· आपके समय का { $round }%
    }
insights-time-use = समय का इस्तेमाल
insights-their-pawn-structures = उनकी प्यादा संरचनाएँ
insights-opponents-pawn-structures = प्रतिद्वंद्वियों की प्यादा संरचनाएँ
insights-your-pawn-structures = आपकी प्यादा संरचनाएँ
insights-times =
    { $count ->
        [1] एक बार
       *[other] { $count } बार
    }
insights-tactics-you-miss = आपसे छूटने वाली टैक्टिक्स
insights-get-the-tablebases = टेबलबेस लें
insights-endgames = एंडगेम
insights-let-go = { $let_go } गँवाए
insights-let-go-2 = { $material }: { $let_go } गँवाए
insights-won-endgames = जीते हुए एंडगेम
insights-drawn-endgames = ड्रॉ एंडगेम
insights-best-weakest-at-least-5-games = सबसे अच्छा: { $top } · सबसे कमज़ोर: { $bottom } (कम से कम 5 गेम)
insights-no-opening-has-two-synced-games = अभी किसी ओपनिंग के दो सिंक गेम नहीं
insights-as-white = सफ़ेद से { $as_white }

## Counts

insights-wins-count =
    { $count ->
        [one] { $count } जीत
       *[other] { $count } जीत
    }
insights-losses-count =
    { $count ->
        [one] { $count } हार
       *[other] { $count } हार
    }
insights-games-with-clocks = { $count ->
    [one] घड़ी वाला { $count } गेम
   *[other] घड़ी वाले { $count } गेम
}
