use super::{Argument, Message, arguments, format};

labels! {
    DENY = "audio-deny";
    WINDOWS_MEDIA_CONTROLS_REFUSED_KCHESSS_PLAYING = "audio-windows-media-controls-refused-kchesss-playing";
    KCHESS = "audio-kchess";
    WINDOWS_MEDIA_SESSIONS_COULD_NOT_BE = "audio-windows-media-sessions-could-not-be";
    VOICE_INPUT_UNAVAILABLE = "audio-voice-input-unavailable";
    READY_FOR_YOUR_NEXT_TURN_OR = "audio-ready-for-your-next-turn-or";
    HOLD_SPACE_TO_SPEAK = "audio-hold-space-to-speak";
    PRIVACY_SETTINGS = "audio-privacy-settings";
    VOICE = "audio-voice";
    TURN_OFF_VOICE_INPUT = "audio-turn-off-voice-input";
    VOICE_INPUT_SPEAK_YOUR_MOVES = "audio-voice-input-speak-your-moves";
    VOICE_INPUT = "audio-voice-input";
    HOLD_TO_SPEAK = "audio-hold-to-speak";
    NO_MICROPHONE_WAS_FOUND_CONNECT_ONE = "audio-no-microphone-was-found-connect-one";
    KCHESS_ISNT_ALLOWED_TO_USE_THE = "audio-kchess-isnt-allowed-to-use-the";
    TEST_AUDIO = "audio-test-audio";
    THE_MICROPHONE_DID_NOT_ANSWER = "audio-the-microphone-did-not-answer";
    NOT_A_16_BIT_PCM_WAV = "audio-not-a-16-bit-pcm-wav";
    THE_MICROPHONE = "audio-the-microphone";
    PREPARING_VOICE_INPUT = "audio-preparing-voice-input";
    DOWNLOADING_VOICE_MODEL_ABOUT_40_MB = "audio-downloading-voice-model-about-40-mb";
    PREPARING_VOICE_MODEL = "audio-preparing-voice-model";
    LOADING_VOICE_MODEL = "audio-loading-voice-model";
    THE_VOICE_MODEL_COULD_NOT_DOWNLOAD = "audio-the-voice-model-could-not-download";
    NOT_YOUR_MOVE = "audio-not-your-move";
    CHOOSE_ONE_OF_THE_NUMBERED_MOVES = "audio-choose-one-of-the-numbered-moves";
    SAY_A_MOVE_OR_CHOOSE_ITS = "audio-say-a-move-or-choose-its";
    DIDNT_CATCH_THAT_REPEAT_OR_TRY = "audio-didnt-catch-that-repeat-or-try";
    SEVERAL_MOVES_MATCH_SAY_ITS_NUMBER = "audio-several-moves-match-say-its-number";
    CANCEL_MOVE = "audio-cancel-move";
    MOVE_CANCELLED = "audio-move-cancelled";
    CASTLES_KINGSIDE = "audio-castles-kingside";
    CASTLES_QUEENSIDE = "audio-castles-queenside";
    SPOKEN_CHECK = "audio-spoken-check";
    SPOKEN_CHECKMATE = "audio-spoken-checkmate";
    SPOKEN_DRAW = "audio-spoken-draw";
    SPOKEN_YOU_WON = "audio-spoken-you-won";
    SPOKEN_YOU_LOST = "audio-spoken-you-lost";
    SPOKEN_WHITE_WON = "audio-spoken-white-won";
    SPOKEN_BLACK_WON = "audio-spoken-black-won";
}

messages! {
    fn hearing(partial: impl Argument) = "audio-hearing";
    fn heard(heard: impl Argument) = "audio-heard";
    fn listening(hint: impl Argument) = "audio-listening";
    fn the_microphone_could_not_start_another(detail: impl Argument) = "audio-the-microphone-could-not-start-another";
    fn unsupported_sample_format(format: impl Argument) = "audio-unsupported-sample-format";
    fn no_sound_from_check_that_its(device: impl Argument) = "audio-no-sound-from-check-that-its";
    fn sounds_quiet_speak_up_or_raise(device: impl Argument) = "audio-sounds-quiet-speak-up-or-raise";
    fn downloading_voice_model(min: impl Argument) = "audio-downloading-voice-model";
    fn heard_no_legal_move_matches(text: impl Argument) = "audio-heard-no-legal-move-matches";
    fn repeat(sans: impl Argument) = "audio-repeat";
    fn did_you_mean_say_confirm_or(san: impl Argument) = "audio-did-you-mean-say-confirm-or";
    fn play_say_confirm_or_cancel(san: impl Argument) = "audio-play-say-confirm-or-cancel";
    fn played(san: impl Argument) = "audio-played";
    fn piece_takes(mover: impl Argument, square: impl Argument) = "audio-piece-takes";
    fn piece_dropped_on(piece: impl Argument, square: impl Argument) = "audio-piece-dropped-on";
    fn promotes_to(piece: impl Argument) = "audio-promotes-to";
}
