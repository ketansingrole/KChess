use super::{Argument, Message, arguments, format};

labels! {
    SEARCH_OPENINGS = "openings-search-openings";
    RECENT = "openings-recent";
    POPULAR = "openings-popular";
    NO_OPENINGS_FOUND = "openings-no-openings-found";
    ALL_OPENINGS = "openings-all-openings";
    STARTING_POSITION = "openings-starting-position";
    EXCERPT_FROM = "openings-excerpt-from";
    WIKIBOOKS = "openings-wikibooks";
    CC_BY_SA_4_0 = "openings-cc-by-sa-4-0";
    SHARE_OF_LICHESS_BLITZ_RAPID_AND = "openings-share-of-lichess-blitz-rapid-and";
    TRAIN_THIS_LINE = "openings-train-this-line";
    ANALYSE = "openings-analyse";
    TRAIN_WITH_PUZZLES = "openings-train-with-puzzles";
    OTHER = "openings-other";
    SEARCH_OPENINGS_OR_ECO_CODES = "openings-search-openings-or-eco-codes";
    SHOW_LESS = "openings-show-less";
    SHOW_MORE = "openings-show-more";
}

messages! {
    fn train(name: impl Argument) = "openings-train";
    fn of_openings(limit: impl Argument, total: impl Argument) = "openings-of-openings";
    fn popularity_of(popularity_san: impl Argument) = "openings-popularity-of";
    fn was_chosen_in_of_games_in(san: impl Argument, value: impl Argument, first_month: impl Argument, value2: impl Argument, last_month: impl Argument) = "openings-was-chosen-in-of-games-in";
    fn show_variations(name: impl Argument) = "openings-show-variations";
    fn hide_variations(name: impl Argument) = "openings-hide-variations";
}
