#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub name: &'static str,
    pub owner: &'static str,
    pub url: &'static str,
    pub sends: &'static str,
}

const LICHESS_DATABASE: &str =
    "Lichess (database.lichess.org; its scripts are github.com/lichess-org/database)";

pub const LICHESS_BROADCAST: Source = Source {
    name: "Lichess broadcast games",
    owner: LICHESS_DATABASE,
    url: "https://database.lichess.org/broadcast/",
    sends: "The monthly broadcast archives you download, and nothing about you.",
};

pub const LICHESS_STANDARD: Source = Source {
    name: "Lichess rated games",
    owner: LICHESS_DATABASE,
    url: "https://database.lichess.org/standard/",
    sends: "The monthly archives of rated games you download into a database, and nothing about you.",
};

pub const LICHESS_PUZZLES: Source = Source {
    name: "Lichess puzzles",
    owner: LICHESS_DATABASE,
    url: "https://database.lichess.org/lichess_db_puzzle.csv.zst",
    sends: "A request for the puzzle database when you install it, and nothing about you.",
};

pub const LICHESS: Source = Source {
    name: "Lichess",
    owner: "Lichess (lichess.org; its API is documented at lichess.org/api)",
    url: "https://lichess.org",
    sends: "Your sign-in, your moves, challenges and messages, the players you look up, follow or download games of, and, with cloud evaluation on, each position you analyse.",
};

pub const TCEC: Source = Source {
    name: "TCEC engine games",
    owner: "TCEC, the Top Chess Engine Championship (tcec-chess.com; GitHub TCEC-Chess/tcecgames)",
    url: "https://api.github.com/repos/TCEC-Chess/tcecgames/releases/latest",
    sends: "A request for TCEC's latest games, asked of GitHub's API, when you download them.",
};
pub const TCEC_DOWNLOADS: &str = "https://github.com/TCEC-Chess/tcecgames/releases/download/";
pub const TCEC_ASSET: &str = "TCEC-everything-compact.zip";

pub const STOCKFISH: Source = Source {
    name: "Stockfish",
    owner: "The Stockfish developers (stockfishchess.org; GitHub official-stockfish/Stockfish)",
    url: "https://api.github.com/repos/official-stockfish/Stockfish/releases/latest",
    sends: "A request for the latest Stockfish release, asked of GitHub's API, when you install or update Stockfish.",
};
pub const STOCKFISH_TAGS: &str =
    "https://api.github.com/repos/official-stockfish/Stockfish/releases/tags/";
pub const STOCKFISH_DOWNLOADS: &str =
    "https://github.com/official-stockfish/Stockfish/releases/download/";

pub const VOSK_MODEL: Source = Source {
    name: "Vosk English speech model",
    owner: "Alpha Cephei, Vosk's authors (alphacephei.com/vosk; GitHub alphacep/vosk-api)",
    url: "https://alphacephei.com/vosk/models/vosk-model-small-en-us-0.15.zip",
    sends: "A request for the speech model when you turn voice input on. Your voice never leaves this computer.",
};

pub const SYZYGY: Source = Source {
    name: "Syzygy endgame tables",
    owner: "Lichess (tablebase.lichess.ovh, its mirror of the Syzygy tables)",
    url: "https://tablebase.lichess.ovh/tables/standard",
    sends: "Requests for the endgame table files you download.",
};

pub const HUMAN_MODEL: Source = Source {
    name: "Maia-3 human play model",
    owner: "bqrio's conversion of the University of Toronto CSSLab's model (Hugging Face bqrio/maia3-onnx; GitHub CSSLab/maia3)",
    url: "https://huggingface.co/bqrio/maia3-onnx/resolve/923df9a2e9396b54a09b168bb858ebbd5e5b76bc/maia3-5m.fp32.onnx",
    sends: "A request for the Maia model when you download it. Your games never leave this computer.",
};

pub const CHESSCOM: Source = Source {
    name: "Chess.com games",
    owner: "Chess.com (its published-data API, chess.com/news/view/published-data-api)",
    url: "https://api.chess.com",
    sends: "The Chess.com usernames you add, to download their public games.",
};

pub const DOWNLOADS: &[Source] = &[
    LICHESS_BROADCAST,
    LICHESS_STANDARD,
    LICHESS_PUZZLES,
    LICHESS,
    TCEC,
    STOCKFISH,
    VOSK_MODEL,
    SYZYGY,
    HUMAN_MODEL,
    CHESSCOM,
];

pub const LICHESS_EXPLORER: Source = Source {
    name: "Lichess opening explorer",
    owner: "Lichess (explorer.lichess.org; GitHub lichess-org/lila-openingexplorer)",
    url: "https://explorer.lichess.org",
    sends: "Each position you look up in the opening explorer, with your Lichess sign-in.",
};

pub const LICHESS_TABLEBASE: Source = Source {
    name: "Lichess tablebase lookup",
    owner: "Lichess (tablebase.lichess.org; GitHub lichess-org/lila-tablebase)",
    url: "https://tablebase.lichess.org",
    sends: "Each endgame position you look up.",
};

pub const LICHESS_ENGINE: Source = Source {
    name: "Lichess external engine host",
    owner: "Lichess (engine.lichess.ovh; GitHub lichess-org/lila-engine)",
    url: "https://engine.lichess.ovh",
    sends: "The positions an engine you share on Lichess, or use from it, analyses.",
};

pub const WIKIBOOKS: Source = Source {
    name: "Wikibooks opening descriptions",
    owner: "The Wikimedia Foundation (en.wikibooks.org, its Chess Opening Theory book)",
    url: "https://en.wikibooks.org/w/api.php",
    sends: "The name of an opening, to show its description.",
};
pub const WIKIBOOKS_PAGES: &str = "https://en.wikibooks.org/wiki/";

pub const OPENAI_AUTH: Source = Source {
    name: "OpenAI sign-in",
    owner: "OpenAI (auth.openai.com)",
    url: "https://auth.openai.com",
    sends: "Your ChatGPT sign-in, when you connect ChatGPT.",
};

pub const OPENAI_API: Source = Source {
    name: "OpenAI API",
    owner: "OpenAI (api.openai.com)",
    url: "https://api.openai.com",
    sends: "The position, the move and the engine's best line you ask the AI coach to explain.",
};
pub const OPENAI_RESOURCE: &str = "https://api.openai.com/v1";

pub const SERVICES: &[Source] = &[
    LICHESS_EXPLORER,
    LICHESS_TABLEBASE,
    LICHESS_ENGINE,
    WIKIBOOKS,
    OPENAI_AUTH,
    OPENAI_API,
];

pub const GITHUB_DOWNLOADS: Source = Source {
    name: "GitHub release downloads",
    owner: "GitHub (github.com, which hands each file on to its own file hosts)",
    url: "https://github.com",
    sends: "Requests for the Stockfish and TCEC files you download.",
};

pub const LICHESS_IMAGES: Source = Source {
    name: "Lichess pictures",
    owner: "Lichess (image.lichess.org)",
    url: "https://image.lichess.org",
    sends: "Requests for the broadcast cover pictures you see.",
};

pub const LICHESS_IMAGES_OLD: Source = Source {
    name: "Lichess pictures, older address",
    owner: "Lichess (image.lichess1.org, which now sends to image.lichess.org)",
    url: "https://image.lichess1.org",
    sends: "Requests for the broadcast cover pictures you see.",
};

pub const OTHER_ADDRESSES: &[Source] = &[GITHUB_DOWNLOADS, LICHESS_IMAGES, LICHESS_IMAGES_OLD];

pub const EVERY_SOURCE: [&[Source]; 3] = [DOWNLOADS, SERVICES, OTHER_ADDRESSES];

pub fn host_of(url: &str) -> &str {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    rest.split(['/', '?', ':']).next().unwrap_or(rest)
}
