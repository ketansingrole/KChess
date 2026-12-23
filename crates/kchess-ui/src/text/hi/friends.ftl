# हिन्दी (hi)। मशीन से तैयार मसौदा, जिसे अभी मातृभाषी समीक्षकों की जाँच बाकी है।
# Hindi, machine-drafted: a draft awaiting native review.

## Import

friends-filter-by-name = नाम से छाँटें
friends-filter-followed-players = फ़ॉलो किए खिलाड़ी छाँटें
friends-clear = साफ़ करें
friends-select-all = सब चुनें
friends-no-followed-players-found = कोई फ़ॉलो किया खिलाड़ी नहीं मिला
friends-nobody-new-to-add = जोड़ने के लिए कोई नया नहीं
friends-follow-players-on-lichess-org-and = lichess.org पर खिलाड़ियों को फ़ॉलो करें, वे यहाँ दिखेंगे
friends-everyone-they-follow-is-already-in = वे जिन्हें फ़ॉलो करते हैं, सब पहले से “फ़ॉलो किए हुए” में हैं
friends-already-added = { $already } पहले से जुड़े
friends-blitz = ब्लिट्ज़ { $blitz }
friends-rapid = रैपिड { $rapid }
friends-removed-before = पहले हटाया गया
friends-via = { $join } के ज़रिए
friends-asking-lichess = Lichess से पूछ रहे हैं…
friends-players-your-connected-accounts-follow-on = वे खिलाड़ी जिन्हें आपके जुड़े खाते Lichess पर फ़ॉलो करते हैं
friends-could-not-read-who-it-follows = @{ $account }: फ़ॉलो सूची पढ़ी नहीं जा सकी। { $message }
friends-could-not-reach-lichess = Lichess तक नहीं पहुँच सके: { $error }
friends-selected = { $value } चुने

## Page

friends-lichess-username = Lichess यूज़रनेम
friends-the-players-followed-changed = फ़ॉलो किए खिलाड़ी बदल गए
friends-the-page-was-shown = पेज दिखाया गया
friends-page-read = पेज { $entity_id } पढ़ा { $reads_started }
friends-asks-for-the-saved-profile-of = { $value }: { $name } की सहेजी प्रोफ़ाइल माँगता है
friends-asks-lichess-for = { $value }: Lichess से { $chunk } माँगता है
friends-ends = { $value }: समाप्त
friends-a-follow-ended = एक फ़ॉलो समाप्त हुआ
friends-stop-following-this-player = इस खिलाड़ी को फ़ॉलो करना बंद करें?
friends-remove = हटाएँ
friends-deletes-s-stored-games-and-cached = इस डिवाइस से @{ $name } के सहेजे { $games } गेम और कैश प्रोफ़ाइल ({ $stored }) हटाता है। वे “फ़ॉलो किए हुए” में बने रहते हैं, और दोबारा सिंक करने पर सब कुछ नए सिरे से डाउनलोड होता है।
friends-clear-this-players-synced-data = इस खिलाड़ी का सिंक डेटा साफ़ करें?
friends-clear-data = डेटा साफ़ करें
friends-import-followed-players-from-lichess = Lichess से फ़ॉलो किए खिलाड़ी इंपोर्ट करें
friends-new-games-to-sync = सिंक के लिए नए गेम
friends-new = नया
friends-status-unknown = स्थिति अज्ञात
friends-playing-now = अभी खेल रहे हैं
friends-online = ऑनलाइन
friends-seen = {" "}· आखिरी बार { $f64 }
friends-no-games = कोई गेम नहीं
friends-not-synced = सिंक नहीं हुआ
friends-stop-alerts-when-they-play = उनके खेलने पर अलर्ट बंद करें
friends-alert-me-when-they-play = उनके खेलने पर अलर्ट दें
friends-challenge = चुनौती दें
friends-sync = सिंक करें
friends-import-from-lichess = Lichess से इंपोर्ट करें
friends-adds-players-without-downloading-their-games = गेम डाउनलोड किए बिना खिलाड़ी जोड़ता है
friends-sync-all = सब सिंक करें
friends-sync-all-new = सब सिंक करें · { $value } नए
friends-1-player-has-new-games = 1 खिलाड़ी के नए गेम हैं
friends-players-have-new-games = { $value } खिलाड़ियों के नए गेम हैं
friends-player = खिलाड़ी
friends-you-vs-them = आप बनाम वे
friends-synced = सिंक हुआ
friends-lichess-username-to-follow = फ़ॉलो करने के लिए Lichess यूज़रनेम
friends-follow = फ़ॉलो करें
friends-recent = हाल के
friends-follow-your-first-player = अपना पहला खिलाड़ी फ़ॉलो करें
friends-see-when-the-players-you-follow = देखें कि आपके फ़ॉलो किए खिलाड़ी कब ऑनलाइन हैं और उनके गेम देखें।
friends-timeline = टाइमलाइन
friends-loading = लोड हो रहा है…
friends-nothing-new = कुछ नया नहीं
friends-show-more = और दिखाएँ
friends-follow-player = खिलाड़ी फ़ॉलो करें
friends-show-removed = पहले हटाए { $count } दिखाएँ
friends-hide-removed = पहले हटाए { $count } छिपाएँ
friends-remove-description = @{ $name } और उनके { $games ->
    [one] { $games } सहेजा गेम
   *[other] { $games } सहेजे गेम
} ({ $size }) इस डिवाइस से हटा दिए जाएँगे। दोबारा जोड़ने तक वे हटे रहेंगे।
friends-remove-description-unfollow = @{ $name } और उनके { $games ->
    [one] { $games } सहेजा गेम
   *[other] { $games } सहेजे गेम
} ({ $size }) इस डिवाइस से हटा दिए जाएँगे। दोबारा जोड़ने तक वे हटे रहेंगे। @{ $account } Lichess पर उन्हें फ़ॉलो करना बंद कर देगा।
friends-players-summary = { $players ->
    [one] { $players } खिलाड़ी
   *[other] { $players } खिलाड़ी
} · { $online } ऑनलाइन · { $stored } इस कंप्यूटर पर · { $downloaded } डाउनलोड
friends-more-actions = और विकल्प
