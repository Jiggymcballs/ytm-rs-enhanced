//! Reactive keyword-driven lyric effects for the Canvas Stage karaoke bar.
//!
//! Pure logic (keyword classification, per-line priority and cooldown selection,
//! split-gap layout math, fixed-cap particle simulation, and one-shot burst gating)
//! lives alongside the egui foreground/scrim painters so every rule is unit-tested
//! without a GUI.

use std::collections::HashMap;
use std::sync::OnceLock;

use egui::{Color32, Mesh, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

use crate::theme;

/// Minimum non-effect lyric lines required after an effect line before another may fire (`Subtle` default).
pub const COOLDOWN_LINES: usize = 2;
/// Minimum song time (seconds) elapsed after an effect line starts before another may fire (`Subtle` default).
pub const COOLDOWN_SECS: f64 = 8.0;

/// Cooldown intensity preset for reactive lyric effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FxIntensity {
    /// 2 plain/suppressed lines and 8.0 s between effects.
    Subtle,
    /// 1 plain/suppressed line and 3.5 s between effects (default).
    #[default]
    Normal,
    /// 0 lines and 0.8 s between effects.
    Lavish,
}

impl FxIntensity {
    pub const ALL: [Self; 3] = [Self::Subtle, Self::Normal, Self::Lavish];

    pub const fn cooldown(self) -> (usize, f64) {
        match self {
            Self::Subtle => (2, 8.0),
            Self::Normal => (1, 3.5),
            Self::Lavish => (0, 0.8),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Subtle => "subtle",
            Self::Normal => "normal",
            Self::Lavish => "lavish",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "subtle" => Self::Subtle,
            "lavish" => Self::Lavish,
            _ => Self::Normal,
        }
    }
}
/// Hard cap on live particles in the fixed-capacity pool.
pub const MAX_PARTICLES: usize = 240;

/// Baseline desired width (px) of the mid-line split gap on a compact `38 px` bar.
pub const GAP_DESIRED: f32 = 38.0;
/// Baseline minimum width (px) of the mid-line split gap before skipping the split entirely.
pub const GAP_MIN: f32 = 24.0;

/// Computes responsive `(desired_gap, min_gap)` widths from the active bar height:
/// `38 px` bar -> `(38, 24) px`; `60â€“64 px` desktop bar -> up to `(56, 36) px`.
pub fn split_gap_bounds(bar_height: f32) -> (f32, f32) {
    let h = bar_height.max(38.0);
    let desired = (h * 0.90).clamp(GAP_DESIRED, 56.0);
    let min_gap = (h * 0.56).clamp(GAP_MIN, 36.0);
    (desired, min_gap)
}

/// Proportional motif scale factor relative to the baseline `38 px` bar (`1.0..=1.68`).
fn bar_scale(bar_height: f32) -> f32 {
    (bar_height / 38.0).clamp(1.0, 1.68)
}

/// Vertical drift scale factor for `Float`, `Abyss`, `Halo`, and `Phoenix` (`1.0..=1.45`).
fn drift_scale(bar_height: f32) -> f32 {
    (bar_height / 38.0).clamp(1.0, 1.45)
}

/// Horizontal shear tangent (`dx / dy`) used to italicize `"rush"` in the Wave effect.
pub const RUSH_SKEW_TAN: f32 = 0.24;
/// Maximum total width expansion (px) applied by Disintegrate letter separation so letters
/// stay clear of the next word on tight lines.
const DISINTEGRATE_MAX_TOTAL_SPREAD_PX: f32 = 2.4;
/// Maximum per-step gap increase between adjacent letters during Disintegrate.
const DISINTEGRATE_MAX_STEP_PX: f32 = 0.85;

/// Visual staging used for effect motifs now that split-gap sentence breaks are removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MotifStaging {
    /// Oversized right-side backdrop cropped softly inside the glass bar behind lyrics.
    BackdropRight,
    /// Energy anchored behind the matched keyword (`mid_back`), never splitting text.
    WordAnchored,
    /// Atmospheric sweep spanning across the full glass bar behind lyrics.
    FullBarSweep,
    /// Existing per-keyword or ambient staging.
    Standard,
}

/// Visual effect categories driven by English keywords on synced lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EffectKind {
    // Split-gap spectacle motifs (18)
    Blackhole,
    Phoenix,
    Firework,
    Butterfly,
    Galaxy,
    Halo,
    Arcane,
    Portal,
    Compass,
    Vinyl,
    Euphoria,
    Crown,
    Time,
    Bloom,
    Moon,
    Sun,
    World,
    Heart,
    // Bar & kinetic effects (32)
    Slash,
    Bass,
    Speed,
    Lightning,
    Fire,
    Glitch,
    Shatter,
    Toxic,
    Chains,
    Mercury,
    Code,
    Ink,
    Sandstorm,
    Crimson,
    Fortune,
    Velvet,
    Party,
    Sunset,
    Forest,
    Aurora,
    Stars,
    Wave,
    Wind,
    City,
    Smoke,
    Rain,
    Snow,
    Ghost,
    Sleep,
    Float,
    Abyss,
    Disintegrate,
}

impl EffectKind {
    /// All fifty effect kinds in display / preview order.
    pub const ALL: [EffectKind; 50] = [
        EffectKind::Sun,
        EffectKind::Wave,
        EffectKind::Stars,
        EffectKind::Heart,
        EffectKind::Disintegrate,
        EffectKind::Float,
        EffectKind::World,
        EffectKind::Fire,
        EffectKind::Lightning,
        EffectKind::Rain,
        EffectKind::Snow,
        EffectKind::Moon,
        EffectKind::Glitch,
        EffectKind::Crimson,
        EffectKind::Crown,
        EffectKind::Aurora,
        EffectKind::Ghost,
        EffectKind::Wind,
        EffectKind::Shatter,
        EffectKind::Time,
        EffectKind::Bloom,
        EffectKind::Abyss,
        EffectKind::Galaxy,
        EffectKind::Bass,
        EffectKind::Speed,
        EffectKind::Slash,
        EffectKind::Smoke,
        EffectKind::Fortune,
        EffectKind::Halo,
        EffectKind::Arcane,
        EffectKind::Sunset,
        EffectKind::City,
        EffectKind::Portal,
        EffectKind::Toxic,
        EffectKind::Party,
        EffectKind::Blackhole,
        EffectKind::Phoenix,
        EffectKind::Firework,
        EffectKind::Butterfly,
        EffectKind::Vinyl,
        EffectKind::Compass,
        EffectKind::Euphoria,
        EffectKind::Chains,
        EffectKind::Mercury,
        EffectKind::Code,
        EffectKind::Forest,
        EffectKind::Ink,
        EffectKind::Velvet,
        EffectKind::Sandstorm,
        EffectKind::Sleep,
    ];

    /// Fixed priority used to pick one effect per line (50 total â€” ultra-rare spectacle motifs
    /// highest so common everyday words never drown out rarer effects):
    /// Split-gap motifs (18): Blackhole > Phoenix > Firework > Butterfly > Galaxy > Halo >
    /// Arcane > Portal > Compass > Vinyl > Euphoria > Crown > Time > Bloom > Moon > Sun >
    /// World > Heart.
    /// Bar/kinetic effects (32): Slash > Bass > Speed > Lightning > Fire > Glitch > Shatter >
    /// Toxic > Chains > Mercury > Code > Ink > Sandstorm > Crimson > Fortune > Velvet > Party >
    /// Sunset > Forest > Aurora > Stars > Wave > Wind > City > Smoke > Rain > Snow > Ghost >
    /// Sleep > Float > Abyss > Disintegrate.
    pub const fn priority(self) -> u8 {
        match self {
            Self::Blackhole => 49,
            Self::Phoenix => 48,
            Self::Firework => 47,
            Self::Butterfly => 46,
            Self::Galaxy => 45,
            Self::Halo => 44,
            Self::Arcane => 43,
            Self::Portal => 42,
            Self::Compass => 41,
            Self::Vinyl => 40,
            Self::Euphoria => 39,
            Self::Crown => 38,
            Self::Time => 37,
            Self::Bloom => 36,
            Self::Moon => 35,
            Self::Sun => 34,
            Self::World => 33,
            Self::Heart => 32,
            Self::Slash => 31,
            Self::Bass => 30,
            Self::Speed => 29,
            Self::Lightning => 28,
            Self::Fire => 27,
            Self::Glitch => 26,
            Self::Shatter => 25,
            Self::Toxic => 24,
            Self::Chains => 23,
            Self::Mercury => 22,
            Self::Code => 21,
            Self::Ink => 20,
            Self::Sandstorm => 19,
            Self::Crimson => 18,
            Self::Fortune => 17,
            Self::Velvet => 16,
            Self::Party => 15,
            Self::Sunset => 14,
            Self::Forest => 13,
            Self::Aurora => 12,
            Self::Stars => 11,
            Self::Wave => 10,
            Self::Wind => 9,
            Self::City => 8,
            Self::Smoke => 7,
            Self::Rain => 6,
            Self::Snow => 5,
            Self::Ghost => 4,
            Self::Sleep => 3,
            Self::Float => 2,
            Self::Abyss => 1,
            Self::Disintegrate => 0,
        }
    }

    /// Unique small tag used to isolate effect glow cache keys from normal karaoke glows.
    pub const fn glow_tag(self) -> u32 {
        match self {
            Self::Heart => 1,
            Self::Sun => 2,
            Self::World => 3,
            Self::Stars => 4,
            Self::Wave => 5,
            Self::Float => 6,
            Self::Disintegrate => 7,
            Self::Fire => 8,
            Self::Lightning => 9,
            Self::Rain => 10,
            Self::Snow => 11,
            Self::Moon => 12,
            Self::Glitch => 13,
            Self::Crimson => 14,
            Self::Crown => 15,
            Self::Aurora => 16,
            Self::Ghost => 17,
            Self::Wind => 18,
            Self::Shatter => 19,
            Self::Time => 20,
            Self::Bloom => 21,
            Self::Abyss => 22,
            Self::Galaxy => 23,
            Self::Bass => 24,
            Self::Speed => 25,
            Self::Slash => 26,
            Self::Smoke => 27,
            Self::Fortune => 28,
            Self::Halo => 29,
            Self::Arcane => 30,
            Self::Sunset => 31,
            Self::City => 32,
            Self::Portal => 33,
            Self::Toxic => 34,
            Self::Party => 35,
            Self::Blackhole => 36,
            Self::Phoenix => 37,
            Self::Firework => 38,
            Self::Butterfly => 39,
            Self::Vinyl => 40,
            Self::Compass => 41,
            Self::Euphoria => 42,
            Self::Chains => 43,
            Self::Mercury => 44,
            Self::Code => 45,
            Self::Forest => 46,
            Self::Ink => 47,
            Self::Velvet => 48,
            Self::Sandstorm => 49,
            Self::Sleep => 50,
        }
    }

    /// Split-gap sentence breaking is disabled so lyric lines stay unbroken.
    pub const fn uses_split_gap(self) -> bool {
        false
    }

    /// Re-staged placement for each effect motif.
    pub const fn staging(self) -> MotifStaging {
        match self {
            Self::Time | Self::Vinyl | Self::Compass | Self::Crown | Self::Moon | Self::Blackhole => {
                MotifStaging::BackdropRight
            }
            Self::Phoenix
            | Self::Butterfly
            | Self::Portal
            | Self::Sun
            | Self::Heart
            | Self::Halo
            | Self::Arcane => MotifStaging::WordAnchored,
            Self::Aurora | Self::Galaxy | Self::Firework | Self::Bloom | Self::World | Self::Euphoria => {
                MotifStaging::FullBarSweep
            }
            _ => MotifStaging::Standard,
        }
    }

    /// Authoritative lowercase keyword list for this effect (strictly disjoint across all 50 effects).
    pub const fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Heart => &[
                "love", "loves", "loved", "loving", "lover", "lovers", "heart", "hearts", "heartbeat",
                "heartbeats", "darling", "kiss", "kisses", "kissing", "kissed", "romance", "romantic",
                "sweet", "sweetheart", "babe", "baby", "honey", "adore", "adored", "adoring", "beloved",
                "crush", "cupid", "passion", "passionate", "valentine", "embrace",
            ],
            Self::Sun => &[
                "sun", "suns", "sunny", "shine", "shines", "shined", "shining", "shiny", "sunlight",
                "sunshine", "golden", "bright", "brighter", "brightest", "solar", "radiant", "radiance",
                "beaming", "gleam", "gleaming", "dazzle", "dazzling", "solstice",
            ],
            Self::World => &[
                "world", "worlds", "earth", "globe", "global", "blue", "cold", "colder", "coldest",
                "ice", "icy", "glacier", "glaciers", "glacial", "arctic", "polar", "iceberg", "frigid",
                "cobalt", "azure",
            ],
            Self::Moon => &[
                "moon", "moons", "moonlight", "moonlit", "moonbeam", "moonbeams", "lunar", "crescent",
                "crescents", "midnight", "eclipse", "eclipses", "eclipsed", "nocturnal", "silvery",
                "fullmoon",
            ],
            Self::Crown => &[
                "crown", "crowns", "crowned", "crowning", "king", "kings", "queen", "queens", "throne",
                "thrones", "royal", "royalty", "kingdom", "kingdoms", "diamond", "diamonds", "prince",
                "princess", "empire", "emperor", "empress", "majesty", "majestic", "reign", "reigning",
                "sovereign", "tiara", "palace",
            ],
            Self::Time => &[
                "time", "times", "timeless", "clock", "clocks", "hour", "hours", "minute", "minutes",
                "second", "seconds", "forever", "eternal", "eternity", "ticking", "ticktock",
                "pendulum", "century", "centuries", "decade", "decades", "moment", "moments",
                "timeline", "stopwatch", "tomorrow", "epoch",
            ],
            Self::Bloom => &[
                "bloom", "blooms", "bloomed", "blooming", "blossom", "blossoms", "blossomed",
                "blossoming", "flower", "flowers", "floral", "rose", "roses", "petal", "petals",
                "spring", "springtime", "garden", "gardens", "lily", "lilies", "lotus", "tulip",
                "tulips", "daisy", "daisies", "orchid", "orchids", "jasmine", "meadows", "bouquet",
                "blush",
            ],
            Self::Galaxy => &[
                "galaxy", "galaxies", "universe", "universal", "cosmos", "cosmic", "nebula", "nebulae",
                "orbit", "orbits", "orbiting", "orbital", "planet", "planets", "planetary", "comet",
                "comets", "meteor", "meteors", "meteorite", "asteroid", "asteroids", "supernova",
                "interstellar", "astral", "astronaut", "constellation", "constellations", "spaceship",
            ],
            Self::Halo => &[
                "angel", "angels", "angelic", "heaven", "heavenly", "paradise", "halo", "halos",
                "divine", "divinity", "holy", "sacred", "grace", "graceful", "blessed", "bless",
                "blessing", "miracle", "miracles", "pure", "purity", "soul", "souls", "prayer",
                "prayers", "pray", "praying", "prayed", "god", "gods", "goddess", "saint", "saints",
                "hymn", "choir", "cathedral", "altar", "mercy", "forgiveness", "celestial", "seraph",
                "cherub",
            ],
            Self::Arcane => &[
                "magic", "magical", "spell", "spells", "curse", "cursed", "curses", "witch", "witches",
                "wizard", "wizards", "enchant", "enchanted", "enchantment", "mystic", "mystical",
                "arcane", "potion", "potions", "charm", "charmed", "ritual", "rituals", "hex", "voodoo",
                "fate", "destiny", "dream", "dreams", "dreaming", "dreamed", "dreamt", "nightmare",
                "nightmares", "illusion", "illusions", "tarot", "rune", "runes", "sigil", "alchemy",
                "sorcery", "sorcerer", "fantasy", "trance",
            ],
            Self::Portal => &[
                "portal", "portals", "vortex", "spiral", "spirals", "swirl", "swirling", "dimension",
                "dimensions", "dimensional", "warp", "warped", "warping", "tunnel", "tunnels", "maze",
                "spin", "spins", "spinning", "spun", "dizzy", "loop", "loops", "looping", "lost",
                "infinite", "infinity", "wormhole", "hyper", "hyperspace", "teleport", "spacetime",
                "parallel", "rewind", "fastforward", "vertigo", "limbo", "nowhere",
            ],
            Self::Slash => &[
                "blade", "blades", "sword", "swords", "knife", "knives", "cut", "cuts", "cutting",
                "slash", "slashes", "slashing", "slice", "slices", "slicing", "sharp", "sharper",
                "dagger", "daggers", "katana", "edge", "edges", "steel", "strike", "strikes",
                "striking", "pierce", "piercing", "pierced", "razor", "scythe", "cleave", "slasher",
            ],
            Self::Bass => &[
                "bass", "beat", "beats", "drop", "drops", "boom", "booming", "bang", "banger", "slam",
                "slams", "crash", "crashing", "crashed", "knock", "knocks", "thump", "loud", "louder",
                "sub", "808", "reverb", "speaker", "speakers", "drum", "drums", "kick", "kicks",
                "snare", "snares", "tempo", "rhythm", "bounce", "bouncing", "pump", "pumping",
            ],
            Self::Speed => &[
                "fast", "faster", "fastest", "speed", "speeding", "speedy", "race", "racing", "racer",
                "sprint", "sprinting", "run", "running", "runner", "runs", "dash", "dashing", "drive",
                "driving", "driver", "drives", "ride", "riding", "rider", "car", "cars", "turbo",
                "nitro", "zoom", "vroom", "highway", "freeway", "wheel", "wheels", "engine", "throttle",
                "accel", "velocity", "chase", "chasing", "chased", "whip", "pedal", "gear", "mph",
                "kmh",
            ],
            Self::Lightning => &[
                "lightning", "thunder", "thundering", "thunderbolt", "thunderstorm", "storm", "storms",
                "stormy", "electric", "electricity", "electrical", "bolt", "bolts", "shock", "shocks",
                "shocking", "shocked", "voltage", "volt", "volts", "spark", "sparks", "sparking", "zap",
                "zapped", "surge", "surging", "flash", "flashing",
            ],
            Self::Fire => &[
                "fire", "fires", "fiery", "flame", "flames", "flaming", "blaze", "blazes", "blazing",
                "blazed", "ignite", "ignites", "ignited", "igniting", "inferno", "ember", "embers",
                "wildfire", "wildfires", "bonfire", "campfire", "torch", "torches", "scorched", "lava",
                "magma", "volcano", "pyro",
            ],
            Self::Glitch => &[
                "neon", "glitch", "glitches", "glitched", "glitching", "static", "cyber", "cyberpunk",
                "cybernetic", "laser", "lasers", "pulse", "pulses", "pulsing", "pulsed", "synth",
                "synths", "echo", "echoes", "echoing", "echoed", "hologram", "frequency", "arcade",
            ],
            Self::Shatter => &[
                "shatter", "shatters", "shattered", "shattering", "glass", "glasses", "mirror",
                "mirrors", "mirrored", "crystal", "crystals", "crystalline", "crack", "cracks",
                "cracked", "cracking", "fracture", "fractures", "fractured", "shard", "shards",
                "splinter", "splinters", "fragile",
            ],
            Self::Toxic => &[
                "toxic", "toxicity", "acid", "acidic", "radioactive", "slime", "mutant", "hazard",
                "hazardous", "virus", "viral", "sick", "fever", "crazy", "psycho", "mad", "insane",
                "wild", "chaos", "chaotic", "riot", "rebel", "danger", "dangerous", "warning", "alert",
                "alarm", "biohazard", "chemical", "nuke", "nuclear", "meltdown",
            ],
            Self::Crimson => &[
                "blood", "bloody", "crimson", "bleed", "bleeds", "bleeding", "bled", "scar", "scars",
                "scarred", "scarring", "venom", "venomous", "poison", "poisons", "poisoned",
                "poisonous", "scarlet", "wound", "wounds", "wounded", "fang", "fangs", "vampire",
            ],
            Self::Fortune => &[
                "money", "cash", "gold", "rich", "riches", "wealth", "wealthy", "bands", "stack",
                "stacks", "rack", "racks", "million", "millions", "millionaire", "billion", "billions",
                "billionaire", "bag", "bags", "bling", "flex", "flexing", "iced", "icey", "drip",
                "dripping", "luxury", "luxurious", "treasure", "treasures", "coin", "coins", "dollar",
                "dollars", "euro", "euros", "fortune", "paid", "pay", "payday", "bank", "banks",
                "vault", "check", "checks", "carat", "bullion", "profit", "spend", "spending",
            ],
            Self::Party => &[
                "party", "parties", "dance", "dancing", "danced", "dancer", "club", "clubs", "disco",
                "confetti", "celebrate", "celebration", "champagne", "toast", "cheers", "tonight",
                "weekend", "fiesta", "rave", "groove", "groovy", "festival", "vibe", "vibes", "vibing",
                "jump", "jumping", "hype", "hyped", "turnup", "encore", "stage", "spotlight", "strobe",
            ],
            Self::Sunset => &[
                "sunset", "sunsets", "sunrise", "sunrises", "dawn", "twilight", "evening", "afternoon",
                "afternoons", "dusk", "amber", "peach", "summer", "summertime", "warm", "warmer",
                "warmth", "heat", "daytime", "daylight", "morning", "mornings", "noon", "sundown",
                "goldenhour", "daybreak", "ray", "rays", "sunray", "sunrays", "sunbeam", "sunbeams",
                "orange", "coral", "dusklight",
            ],
            Self::Aurora => &[
                "aurora", "auroras", "borealis", "horizon", "horizons", "prism", "prisms", "prismatic",
                "rainbow", "rainbows", "iridescent", "iridescence", "vivid", "spectrum", "spectral",
                "kaleidoscope", "chromatic", "technicolor",
            ],
            Self::Stars => &[
                "star", "stars", "starlight", "starry", "starlit", "stargaze", "stargazing", "glow",
                "glows", "glowing", "glowed", "sparkle", "sparkles", "sparkled", "twinkle", "twinkles",
                "twinkling", "shimmers", "glimmer", "glimmering", "night", "nights", "nightly", "sky",
                "skies",
            ],
            Self::Wave => &[
                "sea", "seas", "ocean", "oceans", "oceanic", "wave", "waves", "wavy", "shore", "shores",
                "shoreline", "tide", "tides", "tidal", "rush", "rushes", "rushing", "rushed", "water",
                "waters", "watery", "surf", "surfing", "rippling", "beach", "beaches", "coast",
                "coastal", "tsunami", "splashing", "lagoon",
            ],
            Self::Wind => &[
                "wind", "winds", "windy", "breeze", "breezes", "breezy", "gust", "gusts", "gusty",
                "gusting", "gale", "gales", "hurricane", "hurricanes", "tornado", "tornadoes",
                "whirlwind", "whirlwinds", "drift", "drifts", "drifting", "drifted", "blow", "blowing",
                "blew", "cyclone", "typhoon", "zephyr",
            ],
            Self::City => &[
                "city", "cities", "street", "streets", "road", "roads", "light", "lights", "lighting",
                "traffic", "window", "windows", "rooftop", "rooftops", "skyline", "tower", "towers",
                "town", "towns", "alley", "alleys", "downtown", "uptown", "bridge", "bridges",
                "building", "buildings", "subway", "metro", "sidewalk", "avenue", "boulevard",
                "streetlight", "headlights", "taillights", "urban", "block", "neighborhood",
                "penthouse", "balcony", "lamp", "lamps", "lantern", "lanterns", "bulb",
            ],
            Self::Smoke => &[
                "smoke", "smokes", "smoking", "smoked", "haze", "hazy", "fog", "foggy", "mist", "misty",
                "cloud", "clouds", "cloudy", "vapor", "vapours", "steam", "steaming", "fume", "fumes",
                "smog", "blurry", "cloudnine", "puff", "puffs", "exhale", "inhale", "cigar", "blunt",
            ],
            Self::Rain => &[
                "rain", "rains", "rained", "raining", "rainy", "raindrop", "raindrops", "drizzle",
                "drizzles", "drizzling", "drizzled", "downpour", "downpours", "cry", "cries", "cried",
                "crying", "tear", "tears", "teardrop", "teardrops", "weep", "weeping", "wept", "sob",
                "sobbing", "monsoon", "puddle", "puddles", "umbrella", "drenched", "soaked",
            ],
            Self::Snow => &[
                "snow", "snows", "snowed", "snowing", "snowy", "snowfall", "snowflake", "snowflakes",
                "blizzard", "blizzards", "winter", "winters", "wintry", "frost", "frosts", "frosty",
                "frostbite", "frozen", "freeze", "freezes", "freezing", "froze", "chill", "chills",
                "chilly", "chilling", "chilled", "icicle", "icicles", "sleet", "shiver", "shivering",
            ],
            Self::Ghost => &[
                "ghost", "ghosts", "ghostly", "phantom", "phantoms", "shadow", "shadows", "shadowy",
                "shadowed", "haunt", "haunts", "haunted", "haunting", "whisper", "whispers",
                "whispered", "whispering", "spirit", "spirits", "spiritual", "specter", "spectre",
                "wraith", "apparition", "eerie", "silhouette", "silhouettes", "invisible",
            ],
            Self::Float => &[
                "bird", "birds", "fly", "flies", "flying", "flew", "flown", "flight", "wing", "wings",
                "winged", "sing", "sings", "singing", "sang", "sung", "float", "floats", "floating",
                "floated", "soared", "glide", "gliding", "hover", "hovering", "levitate", "levitating",
                "dove", "doves",
            ],
            Self::Abyss => &[
                "void", "voids", "abyss", "gravity", "weightless", "fall", "falls", "falling", "fell",
                "fallen", "sink", "sinks", "sinking", "sank", "sunk", "drown", "drowns", "drowning",
                "drowned", "plunge", "plunging", "plunged", "plummet", "plummeting", "depths",
                "bottomless", "undertow", "submerge", "submerged", "descend", "descending",
            ],
            Self::Disintegrate => &[
                "end", "ends", "ending", "ended", "fade", "fades", "faded", "fading", "ash", "ashes",
                "ashy", "burn", "burns", "burned", "burning", "burnt", "dust", "dusty", "break",
                "breaks", "breaking", "broke", "broken", "gone", "disappear", "disappears",
                "disappeared", "disappearing", "vanish", "vanishes", "vanished", "vanishing",
                "dissolve", "dissolves", "dissolved", "dissolving", "decay", "decays", "decayed",
                "decaying", "erase", "erased", "erasing", "dead", "die", "dies", "dying", "died",
                "goodbye", "farewell", "crumble", "crumbling", "crumbled", "ruin", "ruins",
            ],
            // Pack 5 effects (15 new, strictly zero overlap across all 50)
            Self::Blackhole => &[
                "blackhole", "singularity", "darkmatter", "eventhorizon", "implode", "implosion",
                "collapse", "collapsing", "collapsed", "swallow", "swallowed", "devour", "devoured",
                "consume", "consumed", "emptiness", "empty", "hollow", "nothing", "nothingness",
                "zero", "oblivion", "chasm", "vacuum", "abyssal",
            ],
            Self::Phoenix => &[
                "phoenix", "rebirth", "reborn", "rise", "rises", "rising", "risen", "revive",
                "revived", "soar", "soaring", "ascent", "ascend", "ascending", "feather", "feathers",
                "immortal", "immortality", "legend", "legends", "legendary", "myth", "mythic",
                "mythical", "fable", "titan", "titans", "apex", "unstoppable", "invincible", "warrior",
                "warriors", "fighter", "fighters", "champion", "conquer", "victory", "triumph",
                "undefeated", "emberborn",
            ],
            Self::Firework => &[
                "firework", "fireworks", "rocket", "rockets", "explode", "exploded", "exploding",
                "explosion", "blast", "blasting", "erupt", "erupting", "eruption", "burst", "bursting",
                "pop", "popping", "cannon", "dynamite", "bomb", "bombs", "grenade", "detonation",
                "sparkler", "sparklers", "flare", "flares", "kaboom", "crackle", "finale", "salute",
                "skyburst", "pyrotechnic",
            ],
            Self::Butterfly => &[
                "butterfly", "butterflies", "moth", "moths", "cocoon", "chrysalis", "flutter",
                "fluttering", "delicate", "metamorph", "metamorphosis", "transform", "transformation",
                "evolve", "evolved", "evolution", "freedom", "free", "freed", "release", "released",
                "escape", "escaping", "escaped", "unwind", "untamed", "unbound", "monarch",
                "dragonfly", "ladybug",
            ],
            Self::Vinyl => &[
                "vinyl", "record", "records", "turntable", "cassette", "tape", "tapes", "stereo",
                "radio", "audio", "sound", "sounds", "song", "songs", "melody", "melodies", "harmony",
                "chord", "chords", "guitar", "piano", "violin", "cello", "flute", "trumpet", "sax",
                "saxophone", "symphony", "orchestra", "tune", "tunes", "playlist", "mixtape", "track",
                "tracks", "album", "chorus", "hook", "outro", "intro", "analog", "retro", "vintage",
                "classic", "nostalgic", "nostalgia", "memory", "memories", "remember", "remembering",
                "remembered", "past", "yesterday", "throwback", "acoustic", "ballad", "lyric",
            ],
            Self::Compass => &[
                "north", "south", "east", "west", "compass", "map", "maps", "journey", "voyage",
                "sail", "sailing", "sailor", "ship", "ships", "boat", "boats", "anchor", "anchors",
                "island", "islands", "harbor", "harbour", "port", "path", "paths", "direction",
                "directions", "navigate", "trail", "trails", "roam", "roaming", "explorer", "explore",
                "adventure", "mountain", "mountains", "peak", "peaks", "summit", "valley", "hill",
                "hills", "cliff", "cliffs", "climb", "climbing", "climbed", "wander", "wandering",
                "wanderer", "traveler", "horizonless", "waypoint", "latitude", "longitude", "odyssey",
            ],
            Self::Euphoria => &[
                "happy", "happiness", "smile", "smiles", "smiling", "smiled", "laugh", "laughs",
                "laughing", "laughed", "laughter", "joy", "joyful", "bliss", "blissful", "euphoria",
                "euphoric", "ecstatic", "ecstasy", "glad", "cheerful", "delight", "glee", "grin",
                "grinning", "chuckle", "yay", "hooray", "thrive", "thriving", "wonderful", "awesome",
                "amazing", "perfection", "flawless", "giggle", "giggling",
            ],
            Self::Chains => &[
                "chain", "chains", "chained", "unchained", "lock", "locks", "locked", "unlock",
                "unlocked", "key", "keys", "prison", "prisoner", "cage", "caged", "trap", "trapped",
                "handcuff", "handcuffs", "cuffs", "cuffed", "knot", "knots", "bound", "jail", "cell",
                "bars", "shackle", "shackles", "shackled", "leash", "collar", "wire", "wires",
                "barbed", "iron", "padlock", "captive", "captivity", "bondage", "tether", "tethered",
                "chainedup",
            ],
            Self::Mercury => &[
                "liquid", "fluid", "mercury", "silver", "chrome", "platinum", "metallic", "metal",
                "titanium", "alloy", "melt", "melting", "melted", "molten", "pour", "pouring",
                "poured", "flow", "flowing", "flows", "spill", "spilling", "spilled", "pool",
                "pooling", "river", "rivers", "stream", "streams", "waterfall", "ripple", "ripples",
                "lake", "lakes", "pond", "brook", "creek", "flood", "flooding", "flooded", "swim",
                "swimming", "dive", "diving", "splash", "quicksilver", "sleek",
            ],
            Self::Code => &[
                "code", "coding", "binary", "matrix", "hack", "hacker", "hacked", "hacking", "pixel",
                "pixels", "pixelated", "data", "byte", "bytes", "bit", "bits", "system", "systems",
                "server", "network", "signal", "signals", "radar", "sonar", "wifi", "online",
                "offline", "circuit", "circuits", "chip", "microchip", "robot", "robots", "robotic",
                "android", "machine", "machines", "terminal", "console", "screen", "screens",
                "monitor", "digital", "error", "bug", "reboot", "upload", "download", "loading",
                "encrypt", "decrypt", "password", "virtual", "mainframe", "protocol", "algorithm",
                "syntax", "firewall",
            ],
            Self::Forest => &[
                "forest", "woods", "woodland", "tree", "trees", "branch", "branches", "root", "roots",
                "leaf", "leaves", "leafy", "foliage", "vine", "vines", "ivy", "moss", "fern", "jungle",
                "wildwood", "oak", "pine", "willow", "cedar", "grove", "canopy", "meadow", "grass",
                "green", "emerald", "jade", "nature", "seed", "seeds", "sprout", "grow", "growing",
                "grown", "growth", "alive", "breathe", "breathing", "breath", "firefly", "fireflies",
                "wilderness", "timber", "clover", "mossgreen",
            ],
            Self::Ink => &[
                "ink", "inked", "brush", "paint", "painted", "painting", "canvas", "art", "artist",
                "draw", "drawing", "sketch", "sketched", "write", "writing", "written", "wrote", "pen",
                "inkwell", "page", "pages", "paper", "story", "stories", "tale", "tales", "verse",
                "verses", "poem", "poems", "poetry", "poet", "letter", "letters", "diary", "book",
                "books", "chapter", "chapters", "novel", "word", "words", "script", "signature",
                "graffiti", "mural", "splatter", "stain", "stained", "inkblot", "calligraphy",
                "charcoal", "easel", "palette", "inkdrop",
            ],
            Self::Velvet => &[
                "glitter", "shimmer", "shimmering", "sequins", "pearl", "pearls", "silk", "silky",
                "satin", "velvet", "glossy", "gloss", "perfume", "lipstick", "jewel", "jewels",
                "jewelry", "gem", "gems", "ruby", "rubies", "sapphire", "opal", "amethyst", "pastel",
                "bubblegum", "soda", "fizz", "fizzy", "candy", "sugar", "strawberry", "cherry",
                "cherries", "caramel", "vanilla", "couture", "glamorous", "glamour", "sparkling",
                "stardust", "chiffon", "lace", "cashmere", "rosette",
            ],
            Self::Sandstorm => &[
                "desert", "sand", "sands", "sandy", "dune", "dunes", "canyon", "drought", "dry",
                "arid", "oasis", "mirage", "pyramid", "pyramids", "sphinx", "pharaoh", "egypt",
                "cactus", "nomad", "scorch", "scorching", "sunbaked", "wasteland", "barren",
                "duststorm", "sandstorm", "safari", "sahara", "terracotta", "sandstone", "hourglass",
                "grit", "gritty",
            ],
            Self::Sleep => &[
                "sleep", "sleeping", "asleep", "sleepy", "slumber", "nap", "bed", "pillow", "blanket",
                "lullaby", "yawn", "tired", "exhausted", "weary", "awake", "wake", "waking", "woke",
                "woken", "insomnia", "restless", "late", "lately", "quiet", "silence", "silent",
                "hush", "hushed", "calm", "calmer", "peace", "peaceful", "still", "stillness", "soft",
                "softly", "cozy", "rest", "resting", "rested", "snooze", "snoozing", "bedtime", "doze",
                "dozing", "drowsy", "tranquil", "serenity", "serene",
            ],
        }
    }

    /// Subtle tint blended into the dark readability scrim behind the active effect line.
    const fn scrim_hue(self) -> Color32 {
        match self {
            Self::Sun => Color32::from_rgb(255, 190, 80),
            Self::Wave => Color32::from_rgb(76, 224, 238),
            Self::Stars => Color32::from_rgb(255, 228, 138),
            Self::Heart => Color32::from_rgb(255, 108, 162),
            Self::Disintegrate => Color32::from_rgb(160, 168, 184),
            Self::Float => Color32::from_rgb(138, 214, 248),
            Self::World => Color32::from_rgb(96, 186, 255),
            Self::Fire => Color32::from_rgb(255, 128, 36),
            Self::Lightning => Color32::from_rgb(112, 228, 255),
            Self::Rain => Color32::from_rgb(112, 164, 212),
            Self::Snow => Color32::from_rgb(196, 232, 255),
            Self::Moon => Color32::from_rgb(192, 184, 252),
            Self::Glitch => Color32::from_rgb(212, 82, 232),
            Self::Crimson => Color32::from_rgb(196, 28, 52),
            Self::Crown => Color32::from_rgb(246, 212, 128),
            Self::Aurora => Color32::from_rgb(84, 236, 196),
            Self::Ghost => Color32::from_rgb(174, 192, 214),
            Self::Wind => Color32::from_rgb(156, 226, 240),
            Self::Shatter => Color32::from_rgb(196, 238, 255),
            Self::Time => Color32::from_rgb(236, 204, 134),
            Self::Bloom => Color32::from_rgb(255, 168, 202),
            Self::Abyss => Color32::from_rgb(76, 62, 178),
            Self::Galaxy => Color32::from_rgb(152, 118, 248),
            Self::Bass => Color32::from_rgb(255, 154, 48),
            Self::Speed => Color32::from_rgb(255, 92, 62),
            Self::Slash => Color32::from_rgb(168, 228, 255),
            Self::Smoke => Color32::from_rgb(178, 172, 198),
            Self::Fortune => Color32::from_rgb(248, 202, 74),
            Self::Halo => Color32::from_rgb(255, 236, 176),
            Self::Arcane => Color32::from_rgb(184, 102, 255),
            Self::Sunset => Color32::from_rgb(255, 128, 86),
            Self::City => Color32::from_rgb(56, 78, 116),
            Self::Portal => Color32::from_rgb(112, 192, 255),
            Self::Toxic => Color32::from_rgb(122, 244, 52),
            Self::Party => Color32::from_rgb(238, 124, 226),
            Self::Blackhole => Color32::from_rgb(142, 92, 226),
            Self::Phoenix => Color32::from_rgb(255, 122, 42),
            Self::Firework => Color32::from_rgb(255, 204, 92),
            Self::Butterfly => Color32::from_rgb(138, 224, 236),
            Self::Vinyl => Color32::from_rgb(228, 162, 118),
            Self::Compass => Color32::from_rgb(232, 194, 116),
            Self::Euphoria => Color32::from_rgb(255, 206, 168),
            Self::Chains => Color32::from_rgb(154, 168, 192),
            Self::Mercury => Color32::from_rgb(198, 214, 238),
            Self::Code => Color32::from_rgb(76, 236, 152),
            Self::Forest => Color32::from_rgb(88, 216, 124),
            Self::Ink => Color32::from_rgb(228, 186, 92),
            Self::Velvet => Color32::from_rgb(244, 164, 212),
            Self::Sandstorm => Color32::from_rgb(236, 166, 92),
            Self::Sleep => Color32::from_rgb(138, 142, 208),
        }
    }
}

/// Normalizes a raw word token: strips surrounding punctuation, lowercases, and strips
/// apostrophe suffixes (`'s`, `'ll`, trailing `'`, curly `â€™`).
pub fn normalize_word(raw: &str) -> String {
    let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric());
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    let stem = match lower.find(['\'', '\u{2019}']) {
        Some(idx) => &lower[..idx],
        None => lower.as_str(),
    };
    stem.trim_matches(|c: char| !c.is_alphanumeric()).to_owned()
}

/// Exact English keyword classification after normalization. Never performs substring matching.
pub fn classify_word(raw: &str) -> Option<EffectKind> {
    static INDEX: OnceLock<HashMap<&'static str, EffectKind>> = OnceLock::new();
    let map = INDEX.get_or_init(|| {
        let mut m = HashMap::with_capacity(1850);
        for kind in EffectKind::ALL {
            for &kw in kind.keywords() {
                m.insert(kw, kind);
            }
        }
        m
    });
    let norm = normalize_word(raw);
    map.get(norm.as_str()).copied()
}

/// Returns `true` when lyric language metadata is absent or English (`"en"`, `"en-US"`, etc.).
/// When a source explicitly tags a non-English language (e.g. `"ja"`, `"fr"`), skip matching.
pub fn language_allows_english(language: Option<&str>) -> bool {
    match language.map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(lang) => {
            let lower = lang.to_ascii_lowercase();
            lower == "en" || lower.starts_with("en-") || lower.starts_with("en_")
        }
    }
}

/// Maximum distinct effect kinds allowed to fire concurrently on a single lyric line.
const MAX_EFFECTS_PER_LINE: usize = 3;

/// Picks up to `max_kinds` distinct effects for a line in chronological order of first
/// appearance, returning each effect and all matching word indices. When more than `max_kinds`
/// distinct kinds match, keeps the highest-priority `max_kinds` while preserving chronological order.
pub fn select_line_effects(words: &[&str], max_kinds: usize) -> Vec<(EffectKind, Vec<usize>)> {
    if max_kinds == 0 {
        return Vec::new();
    }
    let mut found: Vec<(EffectKind, Vec<usize>)> = Vec::new();
    for (i, &w) in words.iter().enumerate() {
        let Some(k) = classify_word(w) else { continue };
        if let Some((_, idxs)) = found.iter_mut().find(|(ek, _)| *ek == k) {
            idxs.push(i);
        } else {
            found.push((k, vec![i]));
        }
    }
    if found.len() > max_kinds {
        let mut by_prio: Vec<(usize, u8)> = found.iter().enumerate().map(|(i, (k, _))| (i, k.priority())).collect();
        by_prio.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let mut keep = vec![false; found.len()];
        for (idx, _) in by_prio.into_iter().take(max_kinds) {
            keep[idx] = true;
        }
        let mut ki = 0usize;
        found.retain(|_| {
            let v = keep[ki];
            ki += 1;
            v
        });
    }
    found
}

/// Picks at most one effect for a line by fixed priority, returning the winning effect and
/// the indices of all words matching that effect (words of other kinds are ignored).
#[cfg(test)]
pub fn select_line_effect(words: &[&str]) -> Option<(EffectKind, Vec<usize>)> {
    let mut best: Option<EffectKind> = None;
    let mut classified: Vec<Option<EffectKind>> = Vec::with_capacity(words.len());
    for &w in words {
        let kind = classify_word(w);
        if let Some(k) = kind
            && best.is_none_or(|b| k.priority() > b.priority())
        {
            best = Some(k);
        }
        classified.push(kind);
    }
    let chosen = best?;
    let indices = classified.iter().enumerate().filter_map(|(i, k)| (*k == Some(chosen)).then_some(i)).collect();
    Some((chosen, indices))
}

/// Tracks line-count and song-time cooldown between effect lines.
#[derive(Clone, Copy, Debug)]
pub struct Cooldown {
    lines_since: usize,
    last_song_t: Option<f64>,
    min_lines: usize,
    min_secs: f64,
}

impl Default for Cooldown {
    fn default() -> Self {
        Self { lines_since: COOLDOWN_LINES, last_song_t: None, min_lines: COOLDOWN_LINES, min_secs: COOLDOWN_SECS }
    }
}

impl Cooldown {
    pub fn with_intensity(intensity: FxIntensity) -> Self {
        let (min_lines, min_secs) = intensity.cooldown();
        Self { lines_since: min_lines, last_song_t: None, min_lines, min_secs }
    }

    pub fn set_intensity(&mut self, intensity: FxIntensity) {
        let (min_lines, min_secs) = intensity.cooldown();
        self.min_lines = min_lines;
        self.min_secs = min_secs;
        if self.last_song_t.is_none() {
            self.lines_since = self.lines_since.max(min_lines);
        }
    }

    pub fn reset(&mut self) {
        self.lines_since = self.min_lines;
        self.last_song_t = None;
    }

    /// Evaluates whether a newly active lyric line with `candidate` effect may trigger.
    /// Updates internal counters accordingly (suppressed keyword lines still count toward `min_lines`).
    #[cfg(test)]
    pub fn decide(&mut self, candidate: Option<EffectKind>, song_t: f64, bypass: bool) -> Option<EffectKind> {
        self.decide_with_reason(candidate, song_t, bypass).0
    }

    fn decide_with_reason(&mut self, candidate: Option<EffectKind>, song_t: f64, bypass: bool) -> (Option<EffectKind>, &'static str) {
        let lines_ok = self.lines_since >= self.min_lines;
        let secs_ok = self.last_song_t.is_none_or(|prev| (song_t - prev).abs() >= self.min_secs);
        let ready = bypass || (lines_ok && secs_ok);
        if ready && let Some(kind) = candidate {
            self.lines_since = 0;
            self.last_song_t = Some(song_t);
            (Some(kind), "")
        } else {
            self.lines_since = self.lines_since.saturating_add(1);
            let reason = if candidate.is_none() {
                "no_keyword"
            } else if !lines_ok && !secs_ok {
                "cooldown_lines+secs"
            } else if !lines_ok {
                "cooldown_lines"
            } else {
                "cooldown_secs"
            };
            (None, reason)
        }
    }
}

#[cfg(debug_assertions)]
fn log_transition(line_idx: usize, song_t: f64, matched: Option<(EffectKind, &str)>, fired: bool, reason: &str) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var("YTM_LYRIC_FX_LOG").is_ok_and(|v| v == "1")) {
        return;
    }
    match (matched, fired) {
        (Some((kind, word)), true) => eprintln!("line={line_idx} t={song_t:.2} matched={kind:?}:{word} -> FIRED"),
        (Some((kind, word)), false) => eprintln!("line={line_idx} t={song_t:.2} matched={kind:?}:{word} -> SUPPRESSED({reason})"),
        (None, _) => eprintln!("line={line_idx} t={song_t:.2} matched=none -> SUPPRESSED({reason})"),
    }
}

/// Result of computing a mid-line split gap for a single visual row.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitGapPlan {
    /// Index of the first word shifted right (`None` if no split).
    pub split_index: Option<usize>,
    /// Opened gap width in points (`0.0` when skipped).
    pub gap_width: f32,
    /// Per-word horizontal offset (`0.0` before gap, `gap_width` from `split_index` onward).
    pub offsets: Vec<f32>,
    /// Center X of the opened gap relative to the row's left edge (`0.0` when skipped).
    pub gap_center_x: f32,
}

/// Computes the split-gap layout for a row of words.
///
/// Chooses the word boundary nearest the row's own horizontal midpoint. If the row plus
/// `desired_gap` exceeds `bar_width`, the gap shrinks down to `min_gap`; if even `min_gap`
/// does not fit, the split is skipped (offsets stay zero).
pub fn plan_split_gap(word_widths: &[f32], space_w: f32, bar_width: f32, desired_gap: f32, min_gap: f32) -> SplitGapPlan {
    let n = word_widths.len();
    let empty = || SplitGapPlan { split_index: None, gap_width: 0.0, offsets: vec![0.0; n], gap_center_x: 0.0 };
    if n < 2 || desired_gap <= 0.0 || bar_width <= 0.0 {
        return empty();
    }
    let space = space_w.max(0.0);
    let mut right_edges = Vec::with_capacity(n);
    let mut cursor = 0.0f32;
    for (i, &w) in word_widths.iter().enumerate() {
        if i > 0 {
            cursor += space;
        }
        cursor += w.max(0.0);
        right_edges.push(cursor);
    }
    let total_w = cursor;
    let avail = (bar_width - total_w).max(0.0);
    let min_g = min_gap.max(0.0).min(desired_gap);
    let gap_width = if avail >= desired_gap {
        desired_gap
    } else if avail >= min_g && min_g > 0.0 {
        avail
    } else {
        return empty();
    };

    let midpoint = total_w * 0.5;
    let mut best_idx = 1usize;
    let mut best_dist = f32::INFINITY;
    for i in 1..n {
        let boundary_x = right_edges[i - 1] + space * 0.5;
        let dist = (boundary_x - midpoint).abs();
        if dist < best_dist - 1e-4 {
            best_dist = dist;
            best_idx = i;
        }
    }
    let mut offsets = vec![0.0; n];
    for off in &mut offsets[best_idx..] {
        *off = gap_width;
    }
    let gap_center_x = right_edges[best_idx - 1] + (space + gap_width) * 0.5;
    SplitGapPlan { split_index: Some(best_idx), gap_width, offsets, gap_center_x }
}

/// Visual shape of a pooled particle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParticleShape {
    Dot,
    Sparkle4,
    Heart,
    Dust,
    Ember,
    Raindrop,
    Ripple,
    Snowflake6,
    Droplet,
    Bokeh,
    WispyMist,
    WindFleck,
    Shard,
    Petal,
    Comet,
    BassDash,
    SpeedNeedle,
    SlashSpark,
    SmokePlume,
    CoinQuad,
    AcidBubble,
    AcidPop,
    Confetti,
    PortalSpark,
    FireworkSpark,
    CracklePop,
    BlackholeStreak,
    Note,
    Pixel,
    InkSplatter,
    SleepZ,
}

/// One live particle inside [`ParticlePool`].
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: Pos2,
    pub vel: Vec2,
    pub accel: Vec2,
    pub age: f32,
    pub life: f32,
    pub size: f32,
    pub color: Color32,
    pub shape: ParticleShape,
    pub phase: f32,
    pub twinkle: f32,
    pub sway: f32,
}

/// Fixed-capacity particle pool (`MAX_PARTICLES`) with zero per-frame allocations.
#[derive(Clone, Debug)]
pub struct ParticlePool {
    items: Vec<Particle>,
    rng: u64,
    emission_scale: f32,
    emit_accum: f32,
}

impl Default for ParticlePool {
    fn default() -> Self {
        Self { items: Vec::with_capacity(MAX_PARTICLES), rng: 0x9E37_79B9_7F4A_7C15, emission_scale: 1.0, emit_accum: 0.0 }
    }
}

impl ParticlePool {
    pub fn set_emission_scale(&mut self, scale: f32) {
        self.emission_scale = scale.clamp(0.1, 1.0);
        if self.emission_scale >= 0.999 {
            self.emit_accum = 0.0;
        }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.emit_accum = 0.0;
    }

    pub fn items(&self) -> &[Particle] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [Particle] {
        &mut self.items
    }

    /// Attempts to add a particle; throttles gently when `emission_scale < 1.0` and silently drops
    /// if at [`MAX_PARTICLES`] cap.
    pub fn spawn(&mut self, p: Particle) -> bool {
        if self.items.len() >= MAX_PARTICLES {
            return false;
        }
        if self.emission_scale < 0.999 {
            self.emit_accum += self.emission_scale;
            if self.emit_accum < 1.0 {
                return false;
            }
            self.emit_accum -= 1.0;
        }
        self.items.push(p);
        true
    }

    /// Advances particles by `dt` seconds. When `playing` is false, positions freeze and
    /// particles fade cleanly out over ~0.35 s with no new movement.
    pub fn step(&mut self, dt: f32, playing: bool) {
        let dt = dt.clamp(0.0, 0.05);
        if dt <= 0.0 || self.items.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.items.len() {
            let p = &mut self.items[i];
            if playing {
                p.age += dt;
                p.vel += p.accel * dt;
                p.pos += p.vel * dt;
                if p.sway != 0.0 {
                    p.pos.x += (p.age * 3.2 + p.phase).sin() * p.sway * dt;
                }
            } else {
                // Freeze position and fade cleanly away while paused.
                p.age += dt * (p.life / 0.35).max(1.0);
            }
            if p.age >= p.life {
                let expired = self.items.swap_remove(i);
                if playing {
                    self.spawn_secondary_on_expire(expired);
                }
            } else {
                i += 1;
            }
        }
    }

    /// Spawns secondary expiry particles (e.g. firework apex crackle pops) when the pool has room.
    /// Safely drops when at [`MAX_PARTICLES`] and never runs while paused.
    fn spawn_secondary_on_expire(&mut self, p: Particle) {
        if p.shape == ParticleShape::FireworkSpark && self.items.len() < MAX_PARTICLES {
            let count = 2usize.min(MAX_PARTICLES - self.items.len());
            for k in 0..count {
                let ang = p.phase + k as f32 * std::f32::consts::PI + self.range(-0.6, 0.6);
                let spd = self.range(16.0, 34.0);
                let child = Particle {
                    pos: p.pos,
                    vel: vec2(ang.cos() * spd, ang.sin() * spd),
                    accel: vec2(0.0, 28.0),
                    age: 0.0,
                    life: self.range(0.18, 0.32),
                    size: self.range(1.6, 2.8),
                    color: Color32::from_rgb(255, 250, 224),
                    shape: ParticleShape::CracklePop,
                    phase: ang,
                    twinkle: 14.0,
                    sway: 0.0,
                };
                self.spawn(child);
            }
        }
    }

    fn next_f32(&mut self) -> f32 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        (bits as f32) / ((1u32 << 24) as f32)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
}

/// One-shot trigger tracker for `(line_index, word_index)` pairs.
#[derive(Clone, Debug, Default)]
pub struct BurstGate {
    line: Option<usize>,
    fired: Vec<usize>,
}

impl BurstGate {
    pub fn reset(&mut self) {
        self.line = None;
        self.fired.clear();
    }

    /// Prepares the gate for `line_index`. Clears previous line entries when the line changes.
    pub fn enter_line(&mut self, line_index: usize) {
        if self.line != Some(line_index) {
            self.line = Some(line_index);
            self.fired.clear();
        }
    }

    /// Marks words already passed by a seek so they never fire retroactive bursts.
    pub fn mark_skipped(&mut self, line_index: usize, skipped_words: impl IntoIterator<Item = usize>) {
        self.enter_line(line_index);
        for w in skipped_words {
            if !self.fired.contains(&w) {
                self.fired.push(w);
            }
        }
    }

    /// Returns `true` at most once per `(line_index, word_index)` until reset.
    pub fn try_fire(&mut self, line_index: usize, word_index: usize) -> bool {
        self.enter_line(line_index);
        if self.fired.contains(&word_index) {
            return false;
        }
        self.fired.push(word_index);
        true
    }
}

/// Per-word visual overrides consumed by `karaoke.rs`'s `word_glyphs` and `paint_words`.
#[derive(Clone, Copy, Debug, Default)]
pub struct WordOverride {
    /// Horizontal offset from the active split gap (px, content coordinates).
    pub gap_dx: f32,
    /// Vertical lift above baseline (negative moves up, px, content coordinates).
    pub lift_y: f32,
    /// Additional horizontal separation per letter relative to word center (px).
    pub letter_spread: f32,
    /// Gentle downward letter drift for Disintegrate (px).
    pub letter_drop: f32,
    /// Horizontal shear tangent (`dx / dy`) for italicizing `"rush"`, Wind, and Speed.
    pub skew_tan: f32,
    /// Leftward motion smear intensity (`0..=1.5`; `> 1.0` adds a 4th stretched afterimage copy).
    pub smear_alpha: f32,
    /// Optional tint color for the leftward motion smear (None = pale cyan-white default).
    pub smear_color: Option<Color32>,
    /// Horizontal RGB-split offset (px) for Glitch chromatic copies behind the lit word.
    pub rgb_split: f32,
    /// Horizontal band slice-shift amplitude (px) for Glitch trigger flicker (0 = off).
    pub glitch_slice: f32,
    /// Upper/lower horizontal split recoil (px) for Slash trigger impact (0 = off).
    pub slash_split: f32,
    /// Per-glyph smooth vertical wave `(amp_y, freq_x, phase)` for Float/Aurora/Wave/Sleep/Butterfly.
    pub glyph_wave: Option<(f32, f32, f32)>,
    /// Per-glyph staggered cascade bounce `(elapsed, amp_y)` on word entry (Bass/Party/Firework/Phoenix).
    pub glyph_pop: Option<(f32, f32)>,
    /// Capped per-letter crumble drop + micro-tilt (`0..=1`) for Disintegrate.
    pub glyph_crumble: f32,
    /// Diagonal metallic/pearl specular foil glint sweep `(pos_01, width, color)`.
    pub foil_sweep: Option<(f32, f32, Color32)>,
    /// Optional horizontal prismatic phase (`0..1`) for Aurora multi-stop word shimmer.
    pub prism_phase: Option<f32>,
    /// Optional normalized (`0..1`) echo progress for Ghost translucent rising/fading copies.
    pub ghost_echo: Option<f32>,
    /// Replacement lit color for the word (None = keep theme color).
    pub lit_color: Option<Color32>,
    /// Optional bottom gradient color for vertical gradient words (Float).
    pub grad_bottom: Option<Color32>,
    /// Alpha multiplier applied to lit & dim text (e.g. Disintegrate softening).
    pub alpha_mul: f32,
    /// Blend toward muted gray on unsung/dim layer (Disintegrate).
    pub gray_mix: f32,
    /// Effect-colored Gaussian glow: `(color, radius_px, alpha, cache_tag)`.
    pub glow: Option<(Color32, f32, f32, u32)>,
}

impl WordOverride {
    fn plain_offset(gap_dx: f32) -> Self {
        Self { gap_dx, alpha_mul: 1.0, ..Default::default() }
    }
}

/// Input descriptor for one logical word group on the active visual row.
pub struct RowGroup<'a> {
    /// Concatenated text of the group's tokens.
    pub text: &'a str,
    /// First token index in `block.words`.
    pub first_word: usize,
    /// Exclusive end token index in `block.words`.
    pub end_word: usize,
    /// Group start time (seconds).
    pub start: f64,
    /// Group duration (seconds).
    pub dur: f64,
    /// Whether this group is line-synced (no per-word timing).
    pub line_synced: bool,
    /// Left X coordinate in block content space.
    pub left: f32,
    /// Width in block content space.
    pub width: f32,
}

#[derive(Clone, Debug)]
struct ActiveLineFx {
    line_index: usize,
    kind: EffectKind,
    line_synced: bool,
    /// Matched logical group indices within the active row.
    matched_groups: Vec<usize>,
    /// Logical group indices already passed when landing via seek (never anticipate or burst).
    skipped_groups: Vec<usize>,
    /// Which matched group indices correspond to `"rush"` (Wave effect).
    rush_groups: Vec<usize>,
    /// Mapping from token index (`block.words` index) -> row group index.
    word_to_group: Vec<Option<usize>>,
    /// Per-group start & dur for timing calculations.
    group_times: Vec<(f64, f64)>,
    /// Per-group character counts (for capping Disintegrate spread).
    group_chars: Vec<usize>,
    /// Per-group measured widths and row metrics so split gaps re-plan cleanly on bar resize.
    group_widths: Vec<f32>,
    space_w: f32,
    bar_width: f32,
    planned_bar_h: f32,
    /// Split-gap plan for this row (populated for split-gap centerpiece effects).
    gap_plan: SplitGapPlan,
    /// Screen-space bounding boxes of matched groups captured during `paint_words`.
    keyword_rects: Vec<Option<Rect>>,
    /// First time (song time) any matched keyword in this line became sung.
    ignited_at: Option<f64>,
    /// Cached row geometry captured during `paint_words` (left, right, baseline_y, row_top, row_bottom).
    row_bounds: Option<(f32, f32, f32, f32, f32)>,
    /// Screen-space center of the opened split gap captured during `paint_words`.
    gap_screen_center: Option<Pos2>,
    /// Per-effect eased ignition `0.0..=1.0` (rises when any matched keyword of this effect is sung).
    ignite: f32,
    /// True when a later same-line effect took ownership of a single-owner lane (`BackdropRight` /
    /// `FullBarSweep` / full-bar wash). Word-level tint/glow still renders on this effect's words.
    lane_suppressed: bool,
    /// True once this effect has ignited and claimed its lane (running conflict resolution once).
    lane_claimed: bool,
}

impl ActiveLineFx {
    /// Returns the screen rect of the first matched group that has already been sung
    /// (or any recorded group when `is_retained`), preventing unsung ambient leakage.
    fn sung_keyword_rect(&self, last_song_t: f64, is_retained: bool) -> Option<Rect> {
        self.matched_groups
            .iter()
            .filter(|&&gi| is_retained || self.line_synced || last_song_t >= self.group_times[gi].0)
            .filter_map(|&gi| self.keyword_rects.get(gi).copied().flatten())
            .next()
    }

    /// Returns the exact screen-space anchor for this effect's ambient particles without
    /// drifting to `bar.center()`.
    fn ambient_anchor(&self, last_song_t: f64, bar: Rect, is_retained: bool) -> Option<Pos2> {
        match self.kind.staging() {
            MotifStaging::BackdropRight => Some(backdrop_right_center(bar)),
            MotifStaging::WordAnchored => self
                .sung_keyword_rect(last_song_t, is_retained)
                .map(|r| r.center()),
            _ => self.gap_screen_center.or_else(|| {
                self.sung_keyword_rect(last_song_t, is_retained).map(|r| r.center())
            }),
        }
    }
}

/// Per-`karaoke::View` reactive effects runtime state.
const PAGE_CLEAR_FADE_SECS: f32 = 0.34;
const PAGE_OLDER_SLOT_ALPHA: f32 = 0.60;

/// Current 3-line Canvas Stage page state passed from `karaoke::View`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageContext {
    pub active_slot: Option<usize>,
    pub page_cleared: bool,
}

struct PageLayerFx {
    fx: ActiveLineFx,
    alpha: f32,
    target_alpha: f32,
}

fn is_full_bar_wash(kind: EffectKind) -> bool {
    kind.staging() == MotifStaging::FullBarSweep
        || matches!(
            kind,
            EffectKind::Rain
                | EffectKind::Ghost
                | EffectKind::Aurora
                | EffectKind::Smoke
                | EffectKind::Sunset
                | EffectKind::Party
                | EffectKind::Speed
                | EffectKind::Code
                | EffectKind::Velvet
                | EffectKind::Sandstorm
                | EffectKind::Sleep
        )
}

pub struct State {
    cooldown: Cooldown,
    gate: BurstGate,
    particles: ParticlePool,
    /// Active keyword triggers on the current line (up to `MAX_EFFECTS_PER_LINE` distinct kinds).
    active: Vec<ActiveLineFx>,
    /// Earlier-slot effects kept alive until the current 3-line page clears.
    page_layers: Vec<PageLayerFx>,
    /// Outgoing effects fading smoothly across ~0.34 s (page clear or lane cross-fade).
    dying: Vec<PageLayerFx>,
    /// Current 3-line page context supplied by `karaoke::View` (`None` in single-line mode).
    page_ctx: Option<PageContext>,
    /// Round-robin cursor for ambient particle emission across active + retained page layers.
    ambient_rr: usize,
    /// Last scanned `(line_index, row_key)` so we classify each active line/row once.
    scanned: Option<(usize, i32)>,
    /// Current eased split-gap progress `0.0..=1.0`.
    gap_eased: f32,
    /// Current eased scrim visibility `0.0..=1.0`.
    scrim_alpha: f32,
    /// Last active effect hue for scrim fade-out tail.
    scrim_hue: Color32,
    /// Last active effect kind for scrim tint washes (Rain mist, Crimson wash).
    scrim_kind: Option<EffectKind>,
    /// Running phase clock (seconds, advances only while playing & motion enabled).
    phase: f32,
    /// Latest song time passed to `tick`, used by short-window foreground accents (Lightning).
    last_song_t: f64,
    /// Wall clock of the last `tick` for `dt` calculation.
    last_wall: f64,
    /// Set on `on_seek`; consumed on the next active-line evaluation to suppress retroactive bursts.
    pending_seek_t: Option<f64>,
    /// Active `(line_index, kind)` right before `on_seek`, so same-line seeks preserve the line's effect.
    pre_seek_active: Option<(usize, EffectKind)>,
    /// Whether playback was active this frame.
    playing: bool,
    /// Whether `theme::anim_off()` was active this frame.
    reduced_motion: bool,
    /// Whether the window is temporarily hidden/minimized (draw nothing without resetting cooldown).
    hidden: bool,
    /// Debug preview bypasses cooldown.
    bypass_cooldown: bool,
    /// Ambient star/wave respawn accumulator.
    ambient_accum: f32,
    /// Screen-space row baseline Y from last paint, for foreground overlays.
    last_bar_rect: Option<Rect>,
    /// Pending one-shot bursts queued during `tick` and spawned once screen rects are known.
    pending_bursts: Vec<usize>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            cooldown: Cooldown::with_intensity(FxIntensity::default()),
            gate: BurstGate::default(),
            particles: ParticlePool::default(),
            active: Vec::new(),
            page_layers: Vec::new(),
            dying: Vec::new(),
            page_ctx: None,
            ambient_rr: 0,
            scanned: None,
            gap_eased: 0.0,
            scrim_alpha: 0.0,
            scrim_hue: Color32::TRANSPARENT,
            scrim_kind: None,
            phase: 0.0,
            last_song_t: 0.0,
            last_wall: 0.0,
            pending_seek_t: None,
            pre_seek_active: None,
            playing: false,
            reduced_motion: false,
            hidden: false,
            bypass_cooldown: false,
            ambient_accum: 0.0,
            last_bar_rect: None,
            pending_bursts: Vec::new(),
        }
    }
}

impl State {
    /// Updates the cooldown intensity preset.
    pub fn set_intensity(&mut self, intensity: FxIntensity) {
        self.cooldown.set_intensity(intensity);
    }

    /// Sets the current 3-line Canvas Stage page context (`None` for single-line mode).
    pub fn set_page_context(&mut self, ctx: Option<PageContext>) {
        self.page_ctx = ctx;
    }

    /// Marks whether the window is temporarily hidden/minimized without wiping cooldown or gate state.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.particles.clear();
            self.pending_bursts.clear();
        }
    }

    /// Clears all visual state immediately on track change.
    pub fn on_track_change(&mut self) {
        self.cooldown.reset();
        self.gate.reset();
        self.particles.clear();
        self.particles.set_emission_scale(1.0);
        self.active.clear();
        self.page_layers.clear();
        self.dying.clear();
        self.ambient_rr = 0;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.scrim_kind = None;
        self.pending_seek_t = None;
        self.pre_seek_active = None;
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Snaps the gap closed, clears all particles, resets one-shot gating, and records
    /// `song_t` so words skipped over by the seek will not trigger bursts.
    pub fn on_seek(&mut self, song_t: f64) {
        self.pre_seek_active = self.active.first().map(|a| (a.line_index, a.kind));
        self.gate.reset();
        self.particles.clear();
        self.particles.set_emission_scale(1.0);
        self.active.clear();
        self.page_layers.clear();
        self.dying.clear();
        self.ambient_rr = 0;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.scrim_kind = None;
        self.pending_seek_t = Some(song_t);
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Enables or disables cooldown bypass (used only by the debug preview).
    #[cfg(debug_assertions)]
    pub fn set_bypass_cooldown(&mut self, bypass: bool) {
        self.bypass_cooldown = bypass;
    }

    /// True whenever particles, gap transitions, scrim transitions, dying tails, page layers,
    /// or an active effect animation needs another frame. Returns `false` when inert or under `anim_off`.
    pub fn is_animating(&self) -> bool {
        if self.hidden || self.reduced_motion {
            return false;
        }
        if !self.particles.is_empty() || !self.dying.is_empty() {
            return true;
        }
        if self.page_layers.iter().any(|l| (l.alpha - l.target_alpha).abs() > 0.005) {
            return true;
        }
        let target_gap = self.target_gap_open();
        if (self.gap_eased - target_gap).abs() > 0.005 {
            return true;
        }
        let target_scrim = self.target_scrim_alpha();
        if (self.scrim_alpha - target_scrim).abs() > 0.005 {
            return true;
        }
        if self.playing && (!self.active.is_empty() || !self.page_layers.is_empty()) {
            return true;
        }
        false
    }

    /// Returns `0.0..=1.0` visual occupancy while a `BackdropRight` motif (such as `Time`) is
    /// visible, retained on the current page, or decaying on the right side of the bar.
    pub fn backdrop_right_occupancy(&self) -> f32 {
        if self.hidden {
            return 0.0;
        }
        let active_occ = self
            .active
            .iter()
            .filter(|a| !a.lane_suppressed && a.kind.staging() == MotifStaging::BackdropRight)
            .map(|a| ease_out_cubic(a.ignite))
            .fold(0.0_f32, f32::max);
        let retained_occ = self
            .page_layers
            .iter()
            .filter(|l| l.fx.kind.staging() == MotifStaging::BackdropRight)
            .map(|l| ease_out_cubic(l.alpha))
            .fold(0.0_f32, f32::max);
        let dying_occ = self
            .dying
            .iter()
            .filter(|d| d.fx.kind.staging() == MotifStaging::BackdropRight)
            .map(|d| ease_out_cubic(d.alpha))
            .fold(0.0_f32, f32::max);
        active_occ.max(retained_occ).max(dying_occ).clamp(0.0, 1.0)
    }

    fn target_scrim_alpha(&self) -> f32 {
        if !self.active.is_empty() {
            1.0
        } else if !self.page_layers.is_empty() {
            0.62
        } else {
            0.0
        }
    }

    fn retire_active_to_dying(&mut self) {
        let reduced = self.reduced_motion;
        for fx in self.active.drain(..) {
            if !reduced && fx.ignite > 0.01 && !fx.lane_suppressed {
                self.dying.push(PageLayerFx {
                    alpha: fx.ignite,
                    fx,
                    target_alpha: 0.0,
                });
            }
        }
    }

    fn retire_all_page_fx_to_dying(&mut self) {
        self.retire_active_to_dying();
        if self.reduced_motion {
            self.page_layers.clear();
        } else {
            for mut layer in self.page_layers.drain(..) {
                if layer.alpha > 0.01 {
                    layer.target_alpha = 0.0;
                    self.dying.push(layer);
                }
            }
        }
    }

    fn promote_active_to_page_layer(&mut self) {
        for fx in self.active.drain(..) {
            if fx.ignite > 0.01 && (!fx.lane_suppressed || fx.kind.staging() == MotifStaging::WordAnchored) {
                self.page_layers.push(PageLayerFx {
                    alpha: fx.ignite,
                    fx,
                    target_alpha: PAGE_OLDER_SLOT_ALPHA,
                });
            }
        }
    }

    fn resolve_lane_conflicts(&mut self, new_kind: EffectKind) {
        let new_staging = new_kind.staging();
        let new_is_wash = is_full_bar_wash(new_kind);
        let reduced = self.reduced_motion;
        let mut i = 0;
        while i < self.page_layers.len() {
            let existing_kind = self.page_layers[i].fx.kind;
            let conflict_right = new_staging == MotifStaging::BackdropRight
                && existing_kind.staging() == MotifStaging::BackdropRight;
            let conflict_sweep = new_is_wash && is_full_bar_wash(existing_kind);
            if conflict_right || conflict_sweep {
                let mut removed = self.page_layers.remove(i);
                if !reduced && removed.alpha > 0.01 {
                    removed.target_alpha = 0.0;
                    self.dying.push(removed);
                }
            } else {
                i += 1;
            }
        }
    }

    fn target_gap_open(&self) -> f32 {
        if self.active.iter().any(|a| a.gap_plan.split_index.is_some()) { 1.0 } else { 0.0 }
    }

    /// Updates state for the current frame. Call once per frame from `View::show` when
    /// `self.effects && cfg.single_line`.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        now: f64,
        song_t: f64,
        playing: bool,
        reduced_motion: bool,
        language: Option<&str>,
        active_line: Option<(usize, i32, usize, &[RowGroup<'_>], f32)>,
        is_instrumental: bool,
    ) {
        let dt = if self.last_wall == 0.0 { 0.0 } else { ((now - self.last_wall) as f32).clamp(0.0, 0.05) };
        self.last_wall = now;
        self.last_song_t = song_t;
        self.playing = playing;
        self.reduced_motion = reduced_motion;

        if reduced_motion {
            self.particles.clear();
            self.pending_bursts.clear();
            self.page_layers.clear();
            self.dying.clear();
        } else {
            self.particles.step(dt, playing);
            for d in &mut self.dying {
                d.alpha = move_toward(d.alpha, 0.0, dt / PAGE_CLEAR_FADE_SECS);
            }
            self.dying.retain(|d| d.alpha > 0.004);
            for l in &mut self.page_layers {
                l.alpha = move_toward(l.alpha, l.target_alpha, dt / 0.28);
            }
            if playing {
                let vortex_target = self.last_bar_rect.and_then(|bar| {
                    self.active.iter().find_map(|a| {
                        matches!(a.kind, EffectKind::Portal | EffectKind::Blackhole)
                            .then(|| a.ambient_anchor(self.last_song_t, bar, false))
                            .flatten()
                    })
                });
                if let Some(target) = vortex_target {
                    let step_dt = dt.clamp(0.0, 0.05);
                    for p in self.particles.items_mut() {
                        if matches!(p.shape, ParticleShape::PortalSpark | ParticleShape::BlackholeStreak) {
                            let to_c = target - p.pos;
                            let dist = to_c.length();
                            let kill_r = if p.shape == ParticleShape::BlackholeStreak { 5.5 } else { 2.4 };
                            if dist <= kill_r {
                                p.age = p.life;
                            } else {
                                let inward = to_c / dist;
                                let tang = vec2(-inward.y, inward.x);
                                let pull = if p.shape == ParticleShape::BlackholeStreak {
                                    32.0 + (85.0 - dist).clamp(0.0, 85.0) * 0.95
                                } else {
                                    28.0 + (24.0 - dist).max(0.0) * 1.4
                                };
                                let swirl = if p.shape == ParticleShape::BlackholeStreak { 46.0 } else { 36.0 };
                                p.vel = inward * pull + tang * swirl;
                                p.pos += p.vel * step_dt * 0.42;
                            }
                        }
                    }
                }
                self.phase = (self.phase + dt) % std::f32::consts::TAU.mul_add(16.0, 0.0);
            }
        }

        if self.page_ctx.is_some_and(|p| p.page_cleared) {
            self.retire_all_page_fx_to_dying();
            self.scanned = None;
        }

        let lang_ok = language_allows_english(language);
        match active_line {
            Some((line_idx, row_key, total_words, groups, bar_width)) if !is_instrumental && lang_ok => {
                if self.scanned != Some((line_idx, row_key)) {
                    let prev_line = self.scanned.map(|(l, _)| l);
                    self.scanned = Some((line_idx, row_key));
                    self.activate_row(line_idx, total_words, groups, bar_width, song_t, prev_line != Some(line_idx));
                }
            }
            _ => {
                self.retire_all_page_fx_to_dying();
                self.scanned = None;
                self.pending_seek_t = None;
            }
        }

        // Gently throttle particle emission when 2+ effects coexist on the current page.
        let concurrent = self.active.len() + self.page_layers.len();
        let emit_scale = match concurrent {
            0 | 1 => 1.0,
            2 => 0.68,
            _ => 0.50,
        };
        self.particles.set_emission_scale(emit_scale);

        // Advance eased scrim, split-gap, and motif ignition.
        let target_scrim = self.target_scrim_alpha();
        let target_gap = self.target_gap_open();
        if reduced_motion {
            self.scrim_alpha = target_scrim;
            self.gap_eased = target_gap;
        } else {
            let scrim_rate = if target_scrim > self.scrim_alpha { 1.0 / 0.28 } else { 1.0 / PAGE_CLEAR_FADE_SECS };
            self.scrim_alpha = move_toward(self.scrim_alpha, target_scrim, dt * scrim_rate);
            let gap_rate = if target_gap > self.gap_eased { 1.0 / 0.34 } else { 1.0 / 0.22 };
            self.gap_eased = move_toward(self.gap_eased, target_gap, dt * gap_rate);
        }

        // Evaluate keyword triggers, ignition, and chronological lane hand-off for each active effect.
        let mut active_any_sung = false;
        let active_len = self.active.len();
        for idx in 0..active_len {
            let mut fx_any_sung = false;
            let (line_index, line_synced) = (self.active[idx].line_index, self.active[idx].line_synced);
            let matched_len = self.active[idx].matched_groups.len();
            for mi in 0..matched_len {
                let gi = self.active[idx].matched_groups[mi];
                let (w_start, _) = self.active[idx].group_times[gi];
                let sung = line_synced || song_t >= w_start;
                if sung {
                    fx_any_sung = true;
                    active_any_sung = true;
                    if self.active[idx].ignited_at.is_none() {
                        self.active[idx].ignited_at = Some(song_t);
                    }
                    if playing && !reduced_motion && self.gate.try_fire(line_index, gi) {
                        self.pending_bursts.push(gi);
                    }
                }
            }
            let target_ignite = if fx_any_sung { 1.0 } else { 0.0 };
            if reduced_motion {
                self.active[idx].ignite = target_ignite;
            } else {
                let rate = if target_ignite > self.active[idx].ignite { 1.0 / 0.22 } else { 1.0 / 0.20 };
                self.active[idx].ignite = move_toward(self.active[idx].ignite, target_ignite, dt * rate);
            }
            if fx_any_sung && !self.active[idx].lane_claimed && !self.active[idx].lane_suppressed {
                self.active[idx].lane_claimed = true;
                let claimed_kind = self.active[idx].kind;
                let claimed_staging = claimed_kind.staging();
                let claimed_is_wash = is_full_bar_wash(claimed_kind);
                self.resolve_lane_conflicts(claimed_kind);
                for j in 0..active_len {
                    if j == idx || !self.active[j].lane_claimed || self.active[j].lane_suppressed {
                        continue;
                    }
                    let other_kind = self.active[j].kind;
                    let conflict_right = claimed_staging == MotifStaging::BackdropRight
                        && other_kind.staging() == MotifStaging::BackdropRight;
                    let conflict_sweep = claimed_is_wash && is_full_bar_wash(other_kind);
                    if conflict_right || conflict_sweep {
                        self.active[j].lane_suppressed = true;
                        if !reduced_motion && self.active[j].ignite > 0.01 {
                            let dying_fx = self.active[j].clone();
                            let dying_alpha = dying_fx.ignite;
                            self.dying.push(PageLayerFx {
                                fx: dying_fx,
                                alpha: dying_alpha,
                                target_alpha: 0.0,
                            });
                        }
                    }
                }
                self.scrim_hue = claimed_kind.scrim_hue();
                if claimed_is_wash || self.scrim_kind.is_none() {
                    self.scrim_kind = Some(claimed_kind);
                }
            }
        }
        if playing && !reduced_motion && (active_any_sung || !self.page_layers.is_empty()) {
            self.ambient_accum += dt;
        } else if self.active.is_empty() && self.page_layers.is_empty() {
            self.ambient_accum = 0.0;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn activate_row(
        &mut self,
        line_idx: usize,
        total_words: usize,
        groups: &[RowGroup<'_>],
        bar_width: f32,
        song_t: f64,
        is_new_line: bool,
    ) {
        let seek_t = self.pending_seek_t.take();
        let texts: Vec<&str> = groups.iter().map(|g| g.text).collect();
        let selected = select_line_effects(&texts, MAX_EFFECTS_PER_LINE);
        let keep_page = self.page_ctx.is_some_and(|p| !p.page_cleared);

        let chosen_list: Vec<(EffectKind, Vec<usize>)> = if is_new_line {
            if keep_page {
                self.promote_active_to_page_layer();
            } else {
                self.retire_active_to_dying();
            }
            let primary_cand = selected.iter().max_by_key(|(k, _)| k.priority()).map(|(k, _)| *k);
            let same_line_seek = seek_t.is_some()
                && self.pre_seek_active.take().is_some_and(|(prev_line, prev_kind)| prev_line == line_idx && selected.iter().any(|(k, _)| *k == prev_kind));
            let echoes_page = keep_page && selected.iter().any(|(k, _)| self.page_layers.iter().any(|l| l.fx.kind == *k));
            let (picked, reason) = if same_line_seek || (echoes_page && primary_cand.is_some()) {
                (primary_cand, "")
            } else {
                self.cooldown.decide_with_reason(primary_cand, song_t, self.bypass_cooldown)
            };
            #[cfg(debug_assertions)]
            log_transition(
                line_idx,
                song_t,
                selected.first().and_then(|(k, idxs)| idxs.first().map(|&gi| (*k, groups[gi].text))),
                picked.is_some(),
                reason,
            );
            let _ = reason;
            if picked.is_some() { selected } else { Vec::new() }
        } else {
            // Wrapped to a subsequent row of the same line: keep only effects already active on this line.
            let existing: Vec<EffectKind> = self.active.iter().map(|a| a.kind).collect();
            self.active.clear();
            selected.into_iter().filter(|(k, _)| existing.contains(k)).collect()
        };

        if chosen_list.is_empty() {
            return;
        }

        let line_synced = groups.iter().all(|g| g.line_synced);
        let mut word_to_group = vec![None; total_words];
        let mut group_times = Vec::with_capacity(groups.len());
        let mut group_chars = Vec::with_capacity(groups.len());
        for (gi, g) in groups.iter().enumerate() {
            for slot in word_to_group.iter_mut().take(g.end_word.min(total_words)).skip(g.first_word) {
                *slot = Some(gi);
            }
            group_times.push((g.start, g.dur));
            group_chars.push(g.text.chars().count().max(1));
        }

        let planned_bar_h = self.last_bar_rect.map_or(38.0, |r| r.height());
        let group_widths: Vec<f32> = groups.iter().map(|g| g.width).collect();
        let space_w = estimate_space_width(groups);

        // If we just landed here via seek, suppress retroactive bursts & anticipation for skipped words.
        let mut skipped_groups = Vec::new();
        if let Some(st) = seek_t {
            for (gi, g) in groups.iter().enumerate() {
                if !g.line_synced && g.start < st {
                    skipped_groups.push(gi);
                }
            }
            self.gate.mark_skipped(line_idx, skipped_groups.iter().copied());
        } else {
            self.gate.enter_line(line_idx);
        }

        // For line-synced tracks where all keywords ignite simultaneously, pre-pick the highest-priority
        // owner for single-owner lanes (`BackdropRight` / full-bar wash).
        let right_winner = line_synced
            .then(|| {
                chosen_list
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| k.staging() == MotifStaging::BackdropRight)
                    .max_by_key(|(_, (k, _))| k.priority())
                    .map(|(i, _)| i)
            })
            .flatten();
        let wash_winner = line_synced
            .then(|| {
                chosen_list
                    .iter()
                    .enumerate()
                    .filter(|(_, (k, _))| is_full_bar_wash(*k))
                    .max_by_key(|(_, (k, _))| k.priority())
                    .map(|(i, _)| i)
            })
            .flatten();

        if let Some((first_kind, _)) = chosen_list.first() {
            self.scrim_hue = first_kind.scrim_hue();
            self.scrim_kind = Some(*first_kind);
        }
        self.ambient_accum = 0.0;
        if is_new_line {
            self.gap_eased = 0.0;
        }
        for (ci, (kind, matched_groups)) in chosen_list.into_iter().enumerate() {
            let rush_groups: Vec<usize> = if kind == EffectKind::Wave {
                matched_groups
                    .iter()
                    .copied()
                    .filter(|&gi| matches!(normalize_word(groups[gi].text).as_str(), "rush" | "rushes" | "rushing" | "rushed"))
                    .collect()
            } else {
                Vec::new()
            };
            let gap_plan = if kind.uses_split_gap() {
                let (desired_gap, min_gap) = split_gap_bounds(planned_bar_h);
                plan_split_gap(&group_widths, space_w, bar_width, desired_gap, min_gap)
            } else {
                SplitGapPlan { split_index: None, gap_width: 0.0, offsets: vec![0.0; groups.len()], gap_center_x: 0.0 }
            };
            let lane_suppressed = (line_synced && kind.staging() == MotifStaging::BackdropRight && right_winner != Some(ci))
                || (line_synced && is_full_bar_wash(kind) && wash_winner != Some(ci));
            self.active.push(ActiveLineFx {
                line_index: line_idx,
                kind,
                line_synced,
                matched_groups,
                skipped_groups: skipped_groups.clone(),
                rush_groups,
                word_to_group: word_to_group.clone(),
                group_times: group_times.clone(),
                group_chars: group_chars.clone(),
                group_widths: group_widths.clone(),
                space_w,
                bar_width,
                planned_bar_h,
                gap_plan,
                keyword_rects: vec![None; groups.len()],
                ignited_at: None,
                row_bounds: None,
                gap_screen_center: None,
                ignite: 0.0,
                lane_suppressed,
                lane_claimed: false,
            });
        }
    }

    /// Computes the per-word visual override for token index `word_idx` on the active line.
    /// Returns `None` if no effect is active on this line.
    pub fn word_override(&self, word_idx: usize, song_t: f64) -> Option<WordOverride> {
        let first = self.active.first()?;
        let gi = first.word_to_group.get(word_idx).copied().flatten()?;
        let active = self.active.iter().find(|a| a.matched_groups.contains(&gi)).unwrap_or(first);
        let gap_scale = ease_out_cubic(self.gap_eased);
        let gap_dx = active.gap_plan.offsets.get(gi).copied().unwrap_or(0.0) * gap_scale;

        if !active.matched_groups.contains(&gi) {
            return if gap_dx.abs() > 1e-3 { Some(WordOverride::plain_offset(gap_dx)) } else { None };
        }

        let (w_start, w_dur) = active.group_times[gi];
        let sung = active.line_synced || song_t >= w_start;
        if !sung {
            // Word-synced pre-word anticipation (-0.08 s..0.00 s): gentle pre-charge tint + quiet glow.
            let skipped = active.skipped_groups.contains(&gi);
            let pre = anticipation_ramp(song_t, w_start, active.line_synced, skipped, self.reduced_motion);
            if pre > 0.01 {
                let hue = active.kind.scrim_hue();
                let pre_tint = theme::lerp_color(Color32::WHITE, hue, 0.28 * pre);
                return Some(WordOverride {
                    gap_dx,
                    lit_color: Some(pre_tint),
                    alpha_mul: 1.0,
                    glow: Some((hue, 5.2 + 1.6 * pre, 0.34 * pre, active.kind.glow_tag())),
                    ..Default::default()
                });
            }
            return if gap_dx.abs() > 1e-3 { Some(WordOverride::plain_offset(gap_dx)) } else { None };
        }

        let elapsed = if active.line_synced { 0.4 } else { (song_t - w_start).max(0.0) as f32 };
        let flash = hit_flash_mix(elapsed, self.reduced_motion);
        let drift = drift_scale(self.last_bar_rect.map_or(38.0, |r| r.height()));
        let is_first_kw = active.matched_groups.first() == Some(&gi);
        let tag = active.kind.glow_tag();

        let mut ov = match active.kind {
            EffectKind::Sun => {
                let tint = if is_first_kw { Color32::from_rgb(255, 200, 87) } else { Color32::from_rgb(255, 226, 138) };
                let glow = Color32::from_rgb(255, 174, 52);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.6 + 1.8 * flash, (0.78 + 0.18 * flash).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Wave => {
                let is_rush = active.rush_groups.contains(&gi);
                let tint = if is_rush { Color32::from_rgb(208, 248, 255) } else { Color32::from_rgb(108, 238, 246) };
                let glow = Color32::from_rgb(64, 214, 236);
                let wave_fx = if !is_rush && !self.reduced_motion {
                    Some((1.35, 0.82, -self.phase * 5.2 + gi as f32))
                } else {
                    None
                };
                WordOverride {
                    gap_dx,
                    skew_tan: if is_rush { RUSH_SKEW_TAN } else { 0.0 },
                    smear_alpha: if is_rush && !self.reduced_motion { 1.0 } else { 0.0 },
                    glyph_wave: wave_fx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.0, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Stars => {
                let shimmer = if self.reduced_motion { 1.0 } else { 0.88 + 0.12 * (self.phase * 5.2 + gi as f32 * 1.3).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(255, 228, 146), Color32::from_rgb(255, 248, 214), (shimmer - 0.88) / 0.12);
                let glow = Color32::from_rgb(255, 220, 120);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.6 + 1.2 * flash, (0.66 * shimmer + 0.20 * flash).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Heart => {
                let beat = if self.reduced_motion { 0.35 } else { heartbeat_pulse(self.phase) };
                let tint = theme::lerp_color(Color32::from_rgb(255, 112, 162), Color32::from_rgb(255, 168, 202), beat * 0.38);
                let glow = Color32::from_rgb(255, 84, 148);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.4 + 1.6 * beat, (0.76 + 0.16 * beat).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Disintegrate => {
                let dur = (w_dur as f32).clamp(0.45, 1.3);
                let p = if self.reduced_motion { 0.65 } else { ease_out_cubic((elapsed / dur).clamp(0.0, 1.0)) };
                let chars = active.group_chars[gi].saturating_sub(1).max(1) as f32;
                let max_step = (DISINTEGRATE_MAX_TOTAL_SPREAD_PX / chars).min(DISINTEGRATE_MAX_STEP_PX);
                let spread = if self.reduced_motion { 0.0 } else { p * max_step * 0.65 };
                let drop = if self.reduced_motion { 0.0 } else { p * 0.75 };
                let crumble = if self.reduced_motion { 0.0 } else { p };
                let gray = Color32::from_rgb(174, 180, 192);
                WordOverride {
                    gap_dx,
                    letter_spread: spread,
                    letter_drop: drop,
                    glyph_crumble: crumble,
                    lit_color: Some(theme::lerp_color(Color32::WHITE, gray, p * 0.88)),
                    alpha_mul: 1.0 - 0.42 * p,
                    gray_mix: p * 0.85,
                    glow: None,
                    ..Default::default()
                }
            }
            EffectKind::Float => {
                let rise = if self.reduced_motion { 1.0 } else { spring_overshoot((elapsed / 0.42).clamp(0.0, 1.0)) };
                let bob = if self.reduced_motion { 0.0 } else { (self.phase * 2.2 + gi as f32).sin() * 0.55 * drift * rise.min(1.0) };
                let lift_y = -(5.2 * drift * rise) + bob;
                let wave_fx = if self.reduced_motion {
                    None
                } else {
                    Some((1.15 * rise.min(1.0), 0.78, self.phase * 3.2 + gi as f32 * 0.9))
                };
                WordOverride {
                    gap_dx,
                    lift_y,
                    glyph_wave: wave_fx,
                    lit_color: Some(Color32::from_rgb(238, 250, 255)),
                    grad_bottom: Some(Color32::from_rgb(154, 224, 246)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(136, 212, 248), 5.8, 0.56, tag)),
                    ..Default::default()
                }
            }
            EffectKind::World => {
                let tint = Color32::from_rgb(124, 202, 255);
                let glow = Color32::from_rgb(76, 176, 255);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 8.0, 0.80, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Fire => {
                let n = if self.reduced_motion { 0.5 } else { fbm_1d(self.phase * 2.8 + gi as f32 * 1.7, 0xF12E, 3) };
                let breath = 0.72 + 0.28 * n;
                let shimmer_y = if self.reduced_motion { 0.0 } else { -(0.4 + 0.85 * n) };
                let shimmer_x = if self.reduced_motion { 0.0 } else { (noise_1d(self.phase * 6.5 + gi as f32 * 2.1, 0xF12F) - 0.5) * 0.9 };
                WordOverride {
                    gap_dx: gap_dx + shimmer_x,
                    lift_y: shimmer_y,
                    lit_color: Some(Color32::from_rgb(255, 242, 134)),
                    grad_bottom: Some(Color32::from_rgb(255, 102, 24)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 112, 24), 7.4 + 1.5 * breath, 0.74 + 0.16 * breath, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Lightning => {
                let env = if self.reduced_motion { 0.0 } else { envelope_3phase(elapsed, 0.07, 0.05, 0.22) };
                let (jx, jy) = lightning_jolt(elapsed, gi, self.reduced_motion);
                let base_cyan = Color32::from_rgb(162, 238, 255);
                let tint = theme::lerp_color(base_cyan, Color32::WHITE, (env * 0.95).min(1.0));
                let glow_col = theme::lerp_color(Color32::from_rgb(76, 212, 255), Color32::from_rgb(236, 252, 255), env * 0.75);
                WordOverride {
                    gap_dx: gap_dx + jx,
                    lift_y: jy,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow_col, 7.2 + 3.6 * env, (0.74 + 0.24 * env).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Rain => {
                let tint = Color32::from_rgb(150, 198, 236);
                let glow = Color32::from_rgb(92, 154, 212);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.8, 0.66, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Snow => {
                let shimmer = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 4.6 + gi as f32 * 1.4).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(196, 234, 255), Color32::from_rgb(246, 252, 255), shimmer);
                let glow = Color32::from_rgb(174, 224, 255);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.8 + 1.0 * shimmer, 0.64 + 0.16 * shimmer, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Moon => {
                let tint = Color32::from_rgb(232, 228, 255);
                let glow = Color32::from_rgb(178, 170, 250);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.8, 0.76, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Glitch => {
                let env = if self.reduced_motion { 0.0 } else { envelope_3phase(elapsed, 0.06, 0.06, 0.24) };
                let st = stepped_time(elapsed, 22.0);
                let slice_amp = if !self.reduced_motion && elapsed < 0.30 {
                    let s = noise_1d(st * 19.0 + gi as f32 * 3.7, 0x61C4) * 2.0 - 1.0;
                    s * (1.4 + 2.0 * env)
                } else {
                    0.0
                };
                let rest_pulse = if self.reduced_motion { 0.0 } else { 0.24 * noise_1d(stepped_time(self.phase, 18.0) * 8.0 + gi as f32, 0x61C5) };
                let split = if self.reduced_motion { 1.35 } else { 1.45 + 1.45 * env + rest_pulse };
                WordOverride {
                    gap_dx,
                    rgb_split: split,
                    glitch_slice: slice_amp,
                    lit_color: Some(Color32::from_rgb(238, 252, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(174, 88, 255), 6.6 + 1.4 * env, 0.64 + 0.16 * env, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Crimson => {
                let beat = if self.reduced_motion { 0.35 } else { heartbeat_pulse(self.phase + gi as f32 * 0.15) };
                let tint = theme::lerp_color(Color32::from_rgb(212, 42, 66), Color32::from_rgb(246, 78, 98), beat * 0.55);
                let glow = Color32::from_rgb(176, 16, 38);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 6.8 + 2.6 * beat, 0.64 + 0.28 * beat, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Crown => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.65 + gi as f32 * 0.25).fract() * 1.4 - 0.2).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.22, Color32::from_rgb(255, 250, 218)))
                };
                let glint = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 4.0 + gi as f32).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(242, 212, 132), Color32::from_rgb(255, 242, 196), glint * 0.65);
                let glow = Color32::from_rgb(240, 190, 76);
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.4, 0.72 + 0.12 * glint, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Aurora => {
                let p = if self.reduced_motion { 0.25 } else { (self.phase * 0.24 + gi as f32 * 0.19).rem_euclid(1.0) };
                let tint = aurora_palette(p);
                let glow = aurora_palette((p + 0.18).rem_euclid(1.0));
                let wave_fx = if self.reduced_motion { None } else { Some((1.1, 0.62, self.phase * 2.8 + gi as f32)) };
                WordOverride {
                    gap_dx,
                    glyph_wave: wave_fx,
                    prism_phase: Some(p),
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((glow, 7.4, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Ghost => {
                let breathe = if self.reduced_motion { 0.90 } else { 0.80 + 0.16 * (self.phase * 2.2 + gi as f32).sin().abs() };
                let echo = if !self.reduced_motion && elapsed < 0.62 { Some((elapsed / 0.62).clamp(0.0, 1.0)) } else { None };
                WordOverride {
                    gap_dx,
                    ghost_echo: echo,
                    lit_color: Some(Color32::from_rgb(218, 228, 242)),
                    alpha_mul: breathe,
                    glow: Some((Color32::from_rgb(172, 192, 218), 7.0, 0.62 * breathe, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Wind => {
                let gust = if self.reduced_motion { 0.4 } else { (1.0 - ease_out_expo((elapsed / 0.72).clamp(0.0, 1.0))) * 0.75 + 0.25 };
                let skew = 0.04 + 0.12 * gust;
                WordOverride {
                    gap_dx,
                    skew_tan: skew,
                    lit_color: Some(Color32::from_rgb(198, 240, 248)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(126, 218, 238), 6.2, 0.62, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Shatter => {
                let (jx, jy) = if !self.reduced_motion && elapsed < 0.08 {
                    let env = 1.0 - elapsed / 0.08;
                    let s = noise_1d(stepped_time(elapsed, 24.0) * 31.0 + gi as f32, 0x54A7) * 2.0 - 1.0;
                    (s * 1.5 * env, -0.75 * env)
                } else {
                    (0.0, 0.0)
                };
                let glint_sweep = if !self.reduced_motion && elapsed < 0.30 {
                    Some(((elapsed / 0.30).clamp(0.0, 1.0), 0.18, Color32::WHITE))
                } else {
                    None
                };
                WordOverride {
                    gap_dx: gap_dx + jx,
                    lift_y: jy,
                    foil_sweep: glint_sweep,
                    lit_color: Some(Color32::from_rgb(242, 250, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(168, 234, 255), 4.8, 0.62, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Time => {
                let tick_pulse = if self.reduced_motion {
                    0.5
                } else {
                    let f = self.phase.rem_euclid(1.0);
                    (-((f - 0.08) / 0.09).powi(2)).exp()
                };
                let tint = theme::lerp_color(Color32::from_rgb(238, 218, 170), Color32::from_rgb(255, 244, 212), tick_pulse * 0.45);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(228, 186, 104), 6.8 + 1.4 * tick_pulse, 0.66 + 0.18 * tick_pulse, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Bloom => WordOverride {
                gap_dx,
                lit_color: Some(Color32::from_rgb(255, 246, 232)),
                grad_bottom: Some(Color32::from_rgb(255, 174, 206)),
                alpha_mul: 1.0,
                glow: Some((Color32::from_rgb(255, 148, 188), 7.0, 0.68, tag)),
                ..Default::default()
            },
            EffectKind::Abyss => {
                let sink = if self.reduced_motion { 1.0 } else { ease_out_expo((elapsed / 0.44).clamp(0.0, 1.0)) };
                let lift_y = 3.0 * drift * sink;
                WordOverride {
                    gap_dx,
                    lift_y,
                    lit_color: Some(Color32::from_rgb(154, 140, 250)),
                    grad_bottom: Some(Color32::from_rgb(84, 72, 168)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(92, 74, 212), 7.4, 0.74, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Galaxy => {
                let shimmer = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 4.4 + gi as f32 * 1.1).sin() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(208, 174, 255)),
                    grad_bottom: Some(Color32::from_rgb(136, 228, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(154, 118, 255), 7.6 + 0.9 * shimmer, 0.70 + 0.14 * shimmer, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Bass => {
                let env = if self.reduced_motion { 0.0 } else { envelope_3phase(elapsed, 0.08, 0.05, 0.24) };
                let jx = if !self.reduced_motion && elapsed < 0.10 {
                    let s = noise_1d(stepped_time(elapsed, 24.0) * 29.0 + gi as f32, 0xBA55) * 2.0 - 1.0;
                    s * 1.4 * (1.0 - elapsed / 0.10)
                } else {
                    0.0
                };
                let tint = theme::lerp_color(Color32::from_rgb(246, 206, 255), Color32::WHITE, env * 0.72);
                WordOverride {
                    gap_dx: gap_dx + jx,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.6)),
                    lit_color: Some(tint),
                    grad_bottom: Some(Color32::from_rgb(232, 92, 204)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(196, 56, 224), 7.4 + 2.8 * env, (0.70 + 0.22 * env).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Speed => {
                let burst = if self.reduced_motion { 0.0 } else { 1.0 - ease_out_expo((elapsed / 0.45).clamp(0.0, 1.0)) };
                let skew = 0.20 + 0.07 * burst;
                WordOverride {
                    gap_dx,
                    skew_tan: skew,
                    smear_alpha: if self.reduced_motion { 0.0 } else { 1.15 },
                    smear_color: Some(Color32::from_rgb(76, 218, 255)),
                    lit_color: Some(Color32::from_rgb(236, 252, 255)),
                    grad_bottom: Some(Color32::from_rgb(138, 232, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(56, 198, 255), 7.2 + 1.4 * burst, 0.74, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Slash => {
                let hit = if self.reduced_motion { 0.0 } else { envelope_3phase(elapsed, 0.04, 0.03, 0.11) };
                let split = if !self.reduced_motion && elapsed < 0.18 { 2.4 * hit } else { 0.0 };
                let foil = if !self.reduced_motion && elapsed < 0.24 {
                    Some(((elapsed / 0.24).clamp(0.0, 1.0), 0.18, Color32::WHITE))
                } else {
                    None
                };
                let tint = theme::lerp_color(Color32::from_rgb(220, 240, 252), Color32::WHITE, hit);
                WordOverride {
                    gap_dx,
                    slash_split: split,
                    foil_sweep: foil,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(138, 226, 255), 5.8 + 2.6 * hit, (0.70 + 0.25 * hit).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Smoke => {
                let breathe = if self.reduced_motion { 0.90 } else { 0.84 + 0.14 * (self.phase * 1.9 + gi as f32).sin().abs() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(220, 216, 236)),
                    alpha_mul: breathe,
                    glow: Some((Color32::from_rgb(168, 162, 198), 9.2, 0.50 * breathe, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Fortune => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.72 + gi as f32 * 0.27).fract() * 1.35 - 0.15).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.22, Color32::from_rgb(255, 252, 218)))
                };
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(255, 246, 188)),
                    grad_bottom: Some(Color32::from_rgb(230, 170, 44)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(246, 188, 52), 7.6, 0.78, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Halo => {
                let rise = if self.reduced_motion { 1.0 } else { ease_out_expo((elapsed / 0.40).clamp(0.0, 1.0)) };
                let bob = if self.reduced_motion { 0.0 } else { (self.phase * 2.1 + gi as f32).sin() * 0.35 * drift * rise };
                WordOverride {
                    gap_dx,
                    lift_y: -2.0 * drift * rise + bob,
                    lit_color: Some(Color32::from_rgb(255, 253, 242)),
                    grad_bottom: Some(Color32::from_rgb(246, 224, 162)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 232, 166), 8.2, 0.80, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Arcane => {
                let shimmer = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 4.8 + gi as f32 * 1.2).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(228, 178, 255), Color32::from_rgb(255, 226, 255), shimmer * 0.65);
                WordOverride {
                    gap_dx,
                    lit_color: Some(tint),
                    grad_bottom: Some(Color32::from_rgb(174, 96, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(174, 84, 255), 7.6 + 1.2 * shimmer, 0.72 + 0.14 * shimmer, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Sunset => {
                let glow_warm = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 2.4 + gi as f32).sin() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(255, 232, 126)),
                    grad_bottom: Some(Color32::from_rgb(255, 108, 126)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 132, 68), 7.4 + 0.8 * glow_warm, 0.74, tag)),
                    ..Default::default()
                }
            }
            EffectKind::City => {
                let mix = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 2.0 + gi as f32 * 1.3).sin() };
                let rim = theme::lerp_color(Color32::from_rgb(255, 176, 86), Color32::from_rgb(92, 214, 255), mix);
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(244, 248, 255)),
                    alpha_mul: 1.0,
                    glow: Some((rim, 7.2, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Portal => {
                let pulse = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 3.8 + gi as f32).sin() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(134, 244, 255)),
                    grad_bottom: Some(Color32::from_rgb(168, 104, 255)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(112, 182, 255), 7.4 + 1.8 * pulse, 0.70 + 0.16 * pulse, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Toxic => {
                let jx = if !self.reduced_motion && elapsed < 0.24 {
                    let env = 1.0 - elapsed / 0.24;
                    let s = noise_1d(stepped_time(elapsed, 22.0) * 23.0 + gi as f32, 0x70C1) * 2.0 - 1.0;
                    s * 1.4 * env
                } else {
                    0.0
                };
                let pulse = if self.reduced_motion { 0.6 } else { 0.5 + 0.5 * (self.phase * 4.2 + gi as f32).sin() };
                let tint = theme::lerp_color(Color32::from_rgb(184, 252, 62), Color32::from_rgb(226, 255, 118), pulse * 0.7);
                WordOverride {
                    gap_dx: gap_dx + jx,
                    lit_color: Some(tint),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(104, 246, 36), 7.2 + 1.6 * pulse, 0.72 + 0.18 * pulse, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Party => {
                let cycle = if self.reduced_motion { 0 } else { ((self.phase * 2.8 + gi as f32 * 0.7) as usize) % 3 };
                let pulse = if self.reduced_motion { 0.6 } else { 0.5 + 0.5 * (self.phase * 6.0 + gi as f32).sin() };
                let glow_col = match cycle {
                    0 => Color32::from_rgb(255, 92, 206),
                    1 => Color32::from_rgb(66, 234, 255),
                    _ => Color32::from_rgb(255, 214, 78),
                };
                WordOverride {
                    gap_dx,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.2)),
                    lit_color: Some(Color32::from_rgb(255, 250, 238)),
                    alpha_mul: 1.0,
                    glow: Some((glow_col, 7.2 + 1.4 * pulse, 0.70 + 0.16 * pulse, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Blackhole => {
                let pulse = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 3.0 + gi as f32).sin() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(214, 218, 238)),
                    grad_bottom: Some(Color32::from_rgb(122, 118, 158)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(214, 178, 255), 7.8 + 1.4 * pulse, 0.76 + 0.14 * pulse, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Phoenix => {
                let lift = if self.reduced_motion { -1.8 * drift } else { -2.2 * drift * ease_out_expo((elapsed / 0.36).clamp(0.0, 1.0)) };
                WordOverride {
                    gap_dx,
                    lift_y: lift,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.8)),
                    lit_color: Some(Color32::from_rgb(255, 242, 152)),
                    grad_bottom: Some(Color32::from_rgb(232, 54, 28)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 118, 32), 8.2, 0.84, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Firework => {
                let hit = if self.reduced_motion { 0.0 } else { envelope_3phase(elapsed, 0.06, 0.06, 0.24) };
                WordOverride {
                    gap_dx,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.8)),
                    lit_color: Some(theme::lerp_color(Color32::from_rgb(255, 232, 146), Color32::WHITE, hit * 0.8)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 198, 76), 7.4 + 2.4 * hit, (0.74 + 0.22 * hit).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Butterfly => {
                let wave = if self.reduced_motion { None } else { Some((1.25, 0.80, self.phase * 3.4 + gi as f32)) };
                WordOverride {
                    gap_dx,
                    glyph_wave: wave,
                    lit_color: Some(Color32::from_rgb(222, 208, 255)),
                    grad_bottom: Some(Color32::from_rgb(122, 238, 232)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(168, 214, 255), 7.2, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Vinyl => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.55 + gi as f32 * 0.24).fract() * 1.4 - 0.2).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.24, Color32::from_rgb(255, 244, 214)))
                };
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(248, 226, 186)),
                    grad_bottom: Some(Color32::from_rgb(224, 168, 128)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(232, 152, 112), 7.2, 0.70, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Compass => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.58 + gi as f32 * 0.22).fract() * 1.35 - 0.15).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.20, Color32::from_rgb(255, 248, 218)))
                };
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(255, 248, 228)),
                    grad_bottom: Some(Color32::from_rgb(222, 184, 108)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(232, 192, 106), 7.2, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Euphoria => {
                let wave = if self.reduced_motion { None } else { Some((1.1, 0.72, self.phase * 3.6 + gi as f32)) };
                WordOverride {
                    gap_dx,
                    glyph_wave: wave,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.0)),
                    lit_color: Some(Color32::from_rgb(255, 250, 240)),
                    grad_bottom: Some(Color32::from_rgb(255, 196, 162)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 206, 148), 7.8, 0.78, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Chains => {
                // Heavy 0.10 s clank slam + damped vertical recoil.
                let clank = if !self.reduced_motion && elapsed < 0.24 {
                    let env = envelope_3phase(elapsed, 0.03, 0.04, 0.17);
                    2.6 * env * (elapsed * 32.0).cos()
                } else {
                    0.0
                };
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.68 + gi as f32 * 0.28).fract() * 1.4 - 0.2).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.20, Color32::from_rgb(242, 248, 255)))
                };
                WordOverride {
                    gap_dx,
                    lift_y: clank,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(224, 232, 244)),
                    grad_bottom: Some(Color32::from_rgb(138, 152, 174)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(154, 174, 204), 6.2, 0.66, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Mercury => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.85 + gi as f32 * 0.23).fract() * 1.3 - 0.15).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.16, Color32::WHITE))
                };
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(248, 252, 255)),
                    grad_bottom: Some(Color32::from_rgb(148, 164, 192)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(198, 218, 246), 7.0, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Code => {
                let jx = if !self.reduced_motion && elapsed < 0.22 {
                    let env = 1.0 - elapsed / 0.22;
                    let s = noise_1d(stepped_time(elapsed, 22.0) * 29.0 + gi as f32, 0xC0DE) * 2.0 - 1.0;
                    s * 1.4 * env
                } else {
                    0.0
                };
                WordOverride {
                    gap_dx: gap_dx + jx,
                    lit_color: Some(Color32::from_rgb(152, 255, 198)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(56, 236, 144), 6.8, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Forest => {
                let sheen = if self.reduced_motion { 0.5 } else { 0.5 + 0.5 * (self.phase * 2.4 + gi as f32).sin() };
                WordOverride {
                    gap_dx,
                    lit_color: Some(Color32::from_rgb(236, 255, 232)),
                    grad_bottom: Some(Color32::from_rgb(92, 224, 134)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(104, 228, 128), 7.2 + 0.8 * sheen, 0.70, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Ink => WordOverride {
                gap_dx,
                lit_color: Some(Color32::from_rgb(252, 244, 226)),
                alpha_mul: 1.0,
                glow: Some((Color32::from_rgb(236, 194, 92), 6.4, 0.74, tag)),
                ..Default::default()
            },
            EffectKind::Velvet => {
                let sweep = if self.reduced_motion {
                    None
                } else {
                    let u = ((self.phase * 0.62 + gi as f32 * 0.26).fract() * 1.35 - 0.15).clamp(-0.2, 1.2);
                    (0.0..=1.0).contains(&u).then_some((u, 0.24, Color32::from_rgb(255, 244, 252)))
                };
                WordOverride {
                    gap_dx,
                    foil_sweep: sweep,
                    lit_color: Some(Color32::from_rgb(255, 244, 248)),
                    grad_bottom: Some(Color32::from_rgb(242, 168, 208)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(244, 154, 206), 7.6, 0.74, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Sandstorm => {
                let mirage = if self.reduced_motion { None } else { Some((0.95, 0.92, self.phase * 4.5 + gi as f32)) };
                WordOverride {
                    gap_dx,
                    glyph_wave: mirage,
                    lit_color: Some(Color32::from_rgb(255, 234, 174)),
                    grad_bottom: Some(Color32::from_rgb(228, 136, 72)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(236, 152, 74), 7.0, 0.72, tag)),
                    ..Default::default()
                }
            }
            EffectKind::Sleep => {
                let rock = if self.reduced_motion { None } else { Some((1.05, 0.55, self.phase * 1.5 + gi as f32)) };
                WordOverride {
                    gap_dx,
                    glyph_wave: rock,
                    lit_color: Some(Color32::from_rgb(226, 224, 248)),
                    grad_bottom: Some(Color32::from_rgb(174, 172, 224)),
                    alpha_mul: 0.94,
                    glow: Some((Color32::from_rgb(148, 146, 218), 7.4, 0.64, tag)),
                    ..Default::default()
                }
            }
        };

        // Dual-stage hit flash (0.00..0.09 s): crisp flare toward near-white before settling
        // into the saturated palette (skipped on Disintegrate so it decays naturally).
        if flash > 0.01 && active.kind != EffectKind::Disintegrate {
            if let Some(c) = ov.lit_color {
                ov.lit_color = Some(theme::lerp_color(c, Color32::WHITE, flash));
            }
            if let Some(gb) = ov.grad_bottom {
                ov.grad_bottom = Some(theme::lerp_color(gb, Color32::WHITE, flash * 0.65));
            }
        }
        Some(ov)
    }

    /// Resets per-frame screen geometry before `paint_words` runs.
    pub fn begin_paint(&mut self) {
        for active in &mut self.active {
            active.keyword_rects.fill(None);
            active.row_bounds = None;
            active.gap_screen_center = None;
        }
    }

    /// Records a rendered token's screen rect during `paint_words`.
    pub fn record_word_rect(&mut self, word_idx: usize, screen_rect: Rect) {
        for active in &mut self.active {
            let Some(gi) = active.word_to_group.get(word_idx).copied().flatten() else { continue };
            active.row_bounds = Some(match active.row_bounds {
                None => (screen_rect.left(), screen_rect.right(), screen_rect.bottom(), screen_rect.top(), screen_rect.bottom()),
                Some((l, r, base, top, bot)) => (l.min(screen_rect.left()), r.max(screen_rect.right()), base.max(screen_rect.bottom()), top.min(screen_rect.top()), bot.max(screen_rect.bottom())),
            });
            if active.matched_groups.contains(&gi) {
                active.keyword_rects[gi] = Some(match active.keyword_rects[gi] {
                    None => screen_rect,
                    Some(prev) => prev.union(screen_rect),
                });
            }
        }
    }

    /// Records the gap center position in screen space from `paint_words`.
    pub fn record_gap_center(&mut self, content_to_screen: impl Fn(Pos2) -> Pos2, row_center_y: f32) {
        for active in &mut self.active {
            if active.gap_plan.split_index.is_some() {
                let gx = active.gap_plan.gap_center_x;
                active.gap_screen_center = Some(content_to_screen(pos2(gx, row_center_y)));
            }
        }
    }

    /// Resets cached screen rects for any retained `page_layers` belonging to `line_index`
    /// right before re-recording their current slot coordinates.
    pub fn begin_page_layer_paint(&mut self, line_index: usize) {
        for layer in &mut self.page_layers {
            if layer.fx.line_index == line_index {
                layer.fx.keyword_rects.fill(None);
                layer.fx.row_bounds = None;
            }
        }
    }

    /// Updates a retained page layer's screen-space word rect so older-slot FX stay locked
    /// to their exact slot even across layout updates or resizes.
    pub fn record_page_layer_word_rect(&mut self, line_index: usize, word_idx: usize, screen_rect: Rect) {
        for layer in &mut self.page_layers {
            if layer.fx.line_index != line_index {
                continue;
            }
            let Some(gi) = layer.fx.word_to_group.get(word_idx).copied().flatten() else { continue };
            layer.fx.row_bounds = Some(match layer.fx.row_bounds {
                None => (screen_rect.left(), screen_rect.right(), screen_rect.bottom(), screen_rect.top(), screen_rect.bottom()),
                Some((l, r, base, top, bot)) => (l.min(screen_rect.left()), r.max(screen_rect.right()), base.max(screen_rect.bottom()), top.min(screen_rect.top()), bot.max(screen_rect.bottom())),
            });
            if layer.fx.matched_groups.contains(&gi) {
                layer.fx.keyword_rects[gi] = Some(match layer.fx.keyword_rects[gi] {
                    None => screen_rect,
                    Some(prev) => prev.union(screen_rect),
                });
            }
        }
    }

    /// Paints the subtle feathered dark readability scrim behind `bar` when an effect line is active.
    pub fn paint_scrim(&self, painter: &egui::Painter, bar: Rect) -> Shape {
        if self.hidden || self.scrim_alpha <= 0.004 {
            return Shape::Noop;
        }
        let a = ease_out_cubic(self.scrim_alpha);
        let wash = match self.scrim_kind {
            Some(EffectKind::Crimson) => {
                let beat = if self.reduced_motion { 0.35 } else { heartbeat_pulse(self.phase) };
                theme::lerp_color(Color32::from_rgb(16, 8, 12), Color32::from_rgb(122, 16, 32), 0.18 + 0.08 * beat)
            }
            Some(EffectKind::City) => Color32::from_rgb(10, 14, 24),
            _ => theme::lerp_color(Color32::from_rgb(8, 10, 16), self.scrim_hue, 0.06),
        };
        let mid = theme::with_alpha(wash, 0.16 * a);
        let edge = Color32::TRANSPARENT;
        // Whisper-light feathered strip so the glass surface stays airy over bright video.
        let feather = (bar.width() * 0.12).clamp(22.0, 48.0);
        let v_feather = (bar.height() * 0.22).clamp(10.0, 22.0);
        let xs = [bar.left(), bar.left() + feather, bar.right() - feather, bar.right()];
        let ys = [bar.top(), bar.top() + v_feather, bar.bottom() - v_feather, bar.bottom()];
        let mut mesh = Mesh::default();
        for (yi, &y) in ys.iter().enumerate() {
            let vy = if yi == 0 || yi == 3 { 0.0 } else { 1.0 };
            for (xi, &x) in xs.iter().enumerate() {
                let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
                let c = if vx * vy > 0.0 { mid } else { edge };
                mesh.colored_vertex(pos2(x, y), c);
            }
        }
        for yi in 0..3u32 {
            for xi in 0..3u32 {
                let i0 = yi * 4 + xi;
                let i1 = i0 + 1;
                let i2 = i0 + 4;
                let i3 = i2 + 1;
                mesh.add_triangle(i0, i1, i3);
                mesh.add_triangle(i0, i3, i2);
            }
        }
        let _ = painter;
        Shape::mesh(mesh)
    }

    /// Paints the `mid_back` depth layer directly above the readability scrim and *behind*
    /// the crisp lyric glyphs (clipped to `fx_clip`): atmospheric halos, rays, aurora curtains,
    /// wave & wind ribbons, shockwave fills, nebula washes, anticipation blooms, and tether arcs.
    pub fn paint_mid_back(&self, painter: &egui::Painter, bar: Rect, fx_clip: Rect) -> Shape {
        if self.hidden
            || (self.scrim_alpha <= 0.004 && self.active.is_empty() && self.page_layers.is_empty() && self.dying.is_empty())
        {
            return Shape::Noop;
        }
        let a = ease_out_cubic(self.scrim_alpha).min(1.0);
        let mut shapes = Vec::new();
        let feather = if self.scrim_kind == Some(EffectKind::Rain) {
            (bar.width() * 0.22).clamp(36.0, 72.0)
        } else {
            (bar.width() * 0.14).clamp(24.0, 52.0)
        };
        let _ = feather;

        // Full-bar atmospheric layers behind text.
        match self.scrim_kind {
            Some(EffectKind::Rain) => {
                paint_rain_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion);
            }
            Some(EffectKind::Ghost) => paint_ghost_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Smoke) => paint_smoke_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sunset) => paint_sunset_scrim(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Party) => paint_party_spotlights(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Speed) => {
                let f_w = (bar.width() * 0.16).clamp(24.0, 56.0);
                shapes.push(feathered_bar_band(
                    bar,
                    bar.bottom() - bar.height() * 0.34,
                    bar.bottom() - 5.0,
                    bar.bottom(),
                    f_w,
                    theme::with_alpha(Color32::from_rgb(48, 206, 255), 0.10 * a),
                ));
            }
            Some(EffectKind::Code) => paint_code_rain_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Velvet) => paint_velvet_ribbon_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sandstorm) => paint_sandstorm_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::City) => paint_city_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sleep) => paint_sleep_mid_back(&mut shapes, bar, fx_clip, a, self.phase, self.reduced_motion),
            _ => {}
        }

        let active_sweep_ignite = self
            .active
            .iter()
            .filter(|fx| !fx.lane_suppressed && is_full_bar_wash(fx.kind))
            .map(|fx| ease_out_cubic(fx.ignite))
            .fold(0.0_f32, f32::max);

        for dying in &self.dying {
            let mut d_ignite = ease_out_cubic(dying.alpha);
            if is_full_bar_wash(dying.fx.kind) {
                d_ignite *= 1.0 - active_sweep_ignite * 0.75;
            }
            if d_ignite > 0.01 {
                self.paint_active_motifs(&mut shapes, &dying.fx, bar, fx_clip, d_ignite, a * d_ignite, true);
            }
        }

        for layer in &self.page_layers {
            let l_ignite = ease_out_cubic(layer.alpha);
            if l_ignite > 0.01 {
                self.paint_active_motifs(&mut shapes, &layer.fx, bar, fx_clip, l_ignite, a * l_ignite, true);
            }
        }

        for active in &self.active {
            let ignite = ease_out_cubic(active.ignite);
            let phase = self.phase;
            let reduced = self.reduced_motion;

            // Pre-word anticipation gather bloom (-0.08 s..0.00 s) on non-skipped word-synced keywords.
            // Suppressed for Sun and Arcane so unsung gray words never flare before they are reached.
            if !active.line_synced && !reduced && !matches!(active.kind, EffectKind::Sun | EffectKind::Arcane) {
                let hue = active.kind.scrim_hue();
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    let pre = anticipation_ramp(self.last_song_t, w_start, active.line_synced, active.skipped_groups.contains(&gi), reduced);
                    if pre > 0.01 {
                        let rx = (kw_rect.width() * 0.55).max(16.0) * (1.25 - 0.35 * pre);
                        let ry = 10.5 * (1.25 - 0.35 * pre);
                        shapes.push(radial_glow_shape(kw_rect.center(), rx, ry, glow_color(hue, 0.22 * pre), Color32::TRANSPARENT, 20));
                    }
                }
            }

            // Cross-word luminous tether arc jumping from keyword A -> B when a line has 2+ keywords.
            // Skip bright horizontal streaks for Rain so nothing cuts across "rain" when "tears" hits.
            if active.matched_groups.len() >= 2 && !reduced && active.kind != EffectKind::Rain {
                let tether_col = active.kind.scrim_hue();
                for pair in active.matched_groups.windows(2) {
                    let (ga, gb) = (pair[0], pair[1]);
                    let (Some(ra), Some(rb)) = (
                        active.keyword_rects.get(ga).copied().flatten(),
                        active.keyword_rects.get(gb).copied().flatten(),
                    ) else {
                        continue;
                    };
                    let (wb_start, _) = active.group_times[gb];
                    let elapsed_b = if active.line_synced {
                        active.ignited_at.map_or(-1.0, |t0| (self.last_song_t - t0) as f32)
                    } else {
                        (self.last_song_t - wb_start) as f32
                    };
                    if (0.0..=0.58).contains(&elapsed_b) {
                        let prog = (elapsed_b / 0.58).clamp(0.0, 1.0);
                        shapes.push(tether_arc_shape(ra.center(), rb.center(), fx_clip, prog, tether_col));
                    }
                }
            }

            if ignite > 0.01 {
                self.paint_active_motifs(&mut shapes, active, bar, fx_clip, ignite, a, false);
            }
            let _ = phase;
        }
        let _ = painter;
        if shapes.is_empty() { Shape::Noop } else { Shape::Vec(shapes) }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_active_motifs(&self, shapes: &mut Vec<Shape>, active: &ActiveLineFx, bar: Rect, fx_clip: Rect, ignite: f32, a: f32, is_retained: bool) {
        let phase = self.phase;
        let reduced = self.reduced_motion;
        if ignite > 0.01 {
                let retain_mul = if is_retained { 0.62 } else { 1.0 };
                let elapsed_fx = if is_retained || active.line_synced {
                    0.30
                } else {
                    active.ignited_at.map_or(0.30, |t0| (self.last_song_t - t0).max(0.0) as f32)
                };
                match active.kind {
                    EffectKind::Wave => {
                        let base_y = active.row_bounds.map_or(bar.bottom() - 4.0, |(_, _, b, _, _)| b + 2.5);
                        paint_wave_mid_back(shapes, bar, fx_clip, base_y, ignite, phase, reduced);
                    }
                    EffectKind::Wind => {
                        paint_wind_mid_back(shapes, bar, fx_clip, ignite, phase, reduced);
                    }
                    EffectKind::Snow => {
                        paint_snow_mid_back(shapes, bar, fx_clip, ignite, phase, reduced);
                    }
                    EffectKind::Stars => {
                        paint_stars_mid_back(shapes, bar, fx_clip, ignite, phase, reduced);
                    }
                    EffectKind::Speed => {
                        paint_speed_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Fire => {
                        paint_fire_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Lightning => {
                        paint_lightning_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, elapsed_fx, reduced);
                    }
                    EffectKind::Bass => {
                        paint_bass_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, elapsed_fx, reduced);
                    }
                    EffectKind::Slash => {
                        paint_slash_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, elapsed_fx, reduced);
                    }
                    EffectKind::Shatter => {
                        paint_shatter_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, elapsed_fx, reduced);
                    }
                    EffectKind::Glitch => {
                        paint_glitch_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Crimson => {
                        paint_crimson_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Chains => {
                        paint_chains_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Fortune => {
                        paint_fortune_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Toxic => {
                        paint_toxic_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Mercury => {
                        paint_mercury_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Ink => {
                        paint_ink_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Forest => {
                        paint_forest_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Float => {
                        paint_float_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Abyss => {
                        paint_abyss_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    EffectKind::Disintegrate => {
                        paint_disintegrate_mid_back(shapes, bar, fx_clip, ignite * retain_mul, phase, reduced);
                    }
                    _ => {}
                }

                // Re-staged former split-gap motifs placed strictly behind glyphs (zero text split).
                match active.kind.staging() {
                    MotifStaging::BackdropRight if !active.lane_suppressed => {
                        let rc = backdrop_right_center(bar);
                        let r_big = (bar.height() * 0.42).clamp(22.0, 40.0);
                        let alpha = ignite * (0.58 + 0.42 * a);
                        match active.kind {
                            EffectKind::Time => {
                                paint_time_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            EffectKind::Vinyl => {
                                paint_vinyl_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            EffectKind::Compass => {
                                paint_compass_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            EffectKind::Crown => {
                                paint_crown_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            EffectKind::Moon => {
                                paint_moon_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            EffectKind::Blackhole => {
                                paint_blackhole_backdrop(shapes, bar, fx_clip, rc, r_big, ignite, alpha, phase, reduced);
                            }
                            _ => {}
                        }
                    }
                    MotifStaging::WordAnchored => {
                        let anchors: Vec<(Rect, f32)> = active
                            .matched_groups
                            .iter()
                            .filter_map(|&gi| {
                                let (w_start, _) = active.group_times[gi];
                                if !is_retained && !active.line_synced && self.last_song_t < w_start {
                                    return None;
                                }
                                let r = active.keyword_rects.get(gi).copied().flatten()?;
                                let kw_ignite = if is_retained || active.line_synced || reduced {
                                    ignite
                                } else {
                                    ease_out_cubic(((self.last_song_t - w_start) / 0.22).clamp(0.0, 1.0) as f32) * ignite
                                };
                                Some((r, kw_ignite))
                            })
                            .collect();
                        let max_kw_ignite = anchors.iter().map(|&(_, k)| k).fold(0.0_f32, f32::max);
                        let retain_mul = if is_retained { 0.65 } else { 1.0 };
                        let wash_a = max_kw_ignite * retain_mul;
                        if wash_a > 0.01 {
                            match active.kind {
                                EffectKind::Heart => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(255, 118, 168), Color32::from_rgb(255, 152, 186), 0.48 * wash_a);
                                }
                                EffectKind::Sun => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(255, 194, 72), Color32::from_rgb(255, 214, 118), 0.55 * wash_a);
                                    let f_w = (bar.width() * 0.16).clamp(24.0, 56.0);
                                    shapes.push(feathered_bar_band(
                                        bar,
                                        bar.top() + 2.0,
                                        bar.center().y - 2.0,
                                        bar.bottom() - 2.0,
                                        f_w,
                                        theme::with_alpha(Color32::from_rgb(255, 206, 98), 0.055 * wash_a),
                                    ));
                                }
                                EffectKind::Halo => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(255, 234, 168), Color32::from_rgb(255, 244, 206), 0.48 * wash_a);
                                }
                                EffectKind::Arcane => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(126, 68, 228), Color32::from_rgb(184, 108, 255), 0.50 * wash_a);
                                }
                                EffectKind::Portal => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(48, 206, 255), Color32::from_rgb(144, 72, 255), 0.50 * wash_a);
                                }
                                EffectKind::Phoenix => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(232, 62, 24), Color32::from_rgb(255, 168, 48), 0.52 * wash_a);
                                }
                                EffectKind::Butterfly => {
                                    full_bar_wash_dual(shapes, bar, Color32::from_rgb(92, 224, 232), Color32::from_rgb(222, 168, 242), 0.48 * wash_a);
                                }
                                _ => {}
                            }
                        }
                        for (idx, (kw_rect, kw_ignite)) in anchors.into_iter().enumerate() {
                            if kw_ignite <= 0.01 {
                                continue;
                            }
                            match active.kind {
                                EffectKind::Sun => {
                                    paint_sun_mid_back(shapes, kw_rect, bar, fx_clip, 1.0, kw_ignite * 0.85, phase, reduced, idx == 0);
                                }
                                EffectKind::Heart => {
                                    paint_heart_mid_back(shapes, kw_rect, bar, fx_clip, kw_ignite, phase, reduced, idx == 0);
                                }
                                EffectKind::Halo => {
                                    paint_halo_mid_back(shapes, kw_rect, bar, fx_clip, a.max(0.45) * kw_ignite, phase, reduced, idx == 0);
                                }
                                EffectKind::Arcane => {
                                    paint_arcane_mid_back(shapes, kw_rect, bar, fx_clip, kw_ignite, phase, reduced, idx == 0);
                                }
                                EffectKind::Portal => {
                                    paint_portal_mid_back(shapes, kw_rect, bar, fx_clip, kw_ignite, phase, reduced, idx == 0);
                                }
                                EffectKind::Phoenix => {
                                    paint_phoenix_wings_mid_back(shapes, kw_rect, bar, fx_clip, 1.0, kw_ignite * 0.88, phase, reduced, idx == 0);
                                }
                                EffectKind::Butterfly => {
                                    paint_butterfly_wings_mid_back(shapes, kw_rect, bar, fx_clip, 1.0, kw_ignite * 0.88, phase, reduced, idx);
                                }
                                _ => {}
                            }
                        }
                    }
                    MotifStaging::FullBarSweep if !active.lane_suppressed => {
                        let sweep_c = bar.center();
                        match active.kind {
                            EffectKind::Galaxy => {
                                paint_galaxy_sweep(shapes, bar, fx_clip, ignite, phase, reduced);
                            }
                            EffectKind::Firework => {
                                let elapsed_fw = active.ignited_at.map_or(0.3, |t0| (self.last_song_t - t0).max(0.0) as f32);
                                paint_firework_mid_back(shapes, bar, fx_clip, ignite, phase, elapsed_fw, reduced);
                            }
                            EffectKind::Bloom => {
                                paint_bloom_sweep(shapes, bar, fx_clip, ignite, phase, reduced);
                            }
                            EffectKind::World => {
                                paint_world_sweep(shapes, bar, fx_clip, ignite, phase, reduced);
                            }
                            EffectKind::Euphoria => {
                                paint_euphoria_mid_back(shapes, sweep_c, bar, fx_clip, 1.0, ignite * 0.88, phase, reduced);
                            }
                            EffectKind::Aurora => {
                                paint_aurora_curtains(shapes, bar, fx_clip, ignite, phase, reduced);
                            }
                            _ => {}
                        }
                    }
                    MotifStaging::Standard | MotifStaging::BackdropRight | MotifStaging::FullBarSweep => {}
                }

                // Per-keyword behind-glyph environmental anchors & shockwave fills.
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    let elapsed = if is_retained || active.line_synced { 0.3 } else { (self.last_song_t - w_start).max(0.0) as f32 };
                    match active.kind {
                        EffectKind::Stars => {
                            let tw = if reduced { 0.85 } else { 0.7 + 0.3 * (phase * 4.2 + gi as f32).sin().abs() };
                            let c = kw_rect.center();
                            shapes.push(radial_glow_shape(c, (kw_rect.width() * 0.72).max(24.0), 11.0, glow_color(Color32::from_rgb(255, 224, 134), 0.20 * ignite * tw), Color32::TRANSPARENT, 20));
                            // Subtle long horizontal cross-flare behind the keyword.
                            let hw = (kw_rect.width() * 0.95).max(34.0);
                            let pts = [pos2(c.x - hw, c.y), c, pos2(c.x + hw, c.y)];
                            shapes.push(feathered_ribbon_shape(&pts, |t| 2.2 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(255, 244, 198), 0.28 * ignite * tw), Color32::TRANSPARENT));
                        }
                        EffectKind::Fire => {
                            let n0 = if reduced { 0.6 } else { fbm_1d(phase * 3.0 + gi as f32 * 1.4, 0xF120, 3) };
                            let n1 = if reduced { 0.5 } else { fbm_1d(phase * 3.6 + gi as f32 * 2.1 + 3.0, 0xF121, 3) };
                            let c = pos2(kw_rect.center().x, kw_rect.bottom() - 1.5);
                            let rx = (kw_rect.width() * 0.68).max(22.0);
                            let ry = 12.5 + 3.5 * n0;
                            shapes.push(radial_glow_shape(c, rx * 1.4, ry * 1.3, theme::with_alpha(Color32::from_rgb(232, 64, 16), 0.24 * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(c + vec2(-rx * 0.24, -1.5 * n1), rx * 0.78, ry * 0.95, glow_color(Color32::from_rgb(255, 128, 26), 0.30 * ignite * (0.7 + 0.3 * n0)), Color32::TRANSPARENT, 20));
                            shapes.push(radial_glow_shape(c + vec2(rx * 0.22, -2.0 * n0), rx * 0.64, ry * 0.72, glow_color(Color32::from_rgb(255, 214, 82), 0.28 * ignite * (0.7 + 0.3 * n1)), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Crimson => {
                            let beat = if reduced { 0.35 } else { heartbeat_pulse(phase + gi as f32 * 0.15) };
                            let c = kw_rect.center();
                            let rx = (kw_rect.width() * 0.70).max(22.0) * (1.0 + 0.16 * beat);
                            let ry = 11.5 + 3.5 * beat;
                            shapes.push(radial_glow_shape(c, rx * 1.35, ry * 1.25, theme::with_alpha(Color32::from_rgb(148, 12, 30), (0.24 + 0.22 * beat) * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(c, rx * 0.80, ry * 0.78, theme::with_alpha(Color32::from_rgb(220, 28, 54), (0.18 + 0.24 * beat) * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Abyss => {
                            let c = pos2(kw_rect.center().x, kw_rect.bottom() + 2.0);
                            let rx = (kw_rect.width() * 0.78).max(24.0);
                            shapes.push(radial_glow_shape(c, rx * 1.35, 13.5, theme::with_alpha(Color32::from_rgb(10, 8, 28), 0.50 * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(c, rx * 0.88, 8.8, theme::with_alpha(Color32::from_rgb(66, 48, 168), 0.28 * ignite), Color32::TRANSPARENT, 20));
                            shapes.push(radial_glow_shape(c + vec2(0.0, 1.0), rx * 0.45, 4.2, glow_color(Color32::from_rgb(84, 198, 232), 0.22 * ignite), Color32::TRANSPARENT, 16));
                        }
                        EffectKind::Lightning if !reduced && elapsed < 0.22 => {
                            let flash = 1.0 - elapsed / 0.22;
                            let c = kw_rect.center();
                            let rx = (kw_rect.width() * 0.90).max(28.0);
                            shapes.push(radial_glow_shape(c, rx, 15.0, glow_color(Color32::from_rgb(148, 236, 255), 0.36 * flash), Color32::TRANSPARENT, 22));
                            shapes.push(radial_glow_shape(c, rx * 0.55, 9.5, glow_color(Color32::WHITE, 0.38 * flash), Color32::TRANSPARENT, 18));
                        }
                        EffectKind::Bass => {
                            let hit = if reduced { 0.45 } else { envelope_3phase(elapsed, 0.08, 0.08, 0.45) };
                            let c = kw_rect.center();
                            let rx = (kw_rect.width() * 0.72).max(24.0) * (1.0 + 0.25 * hit);
                            let ry = 10.5 + 3.5 * hit;
                            shapes.push(radial_glow_shape(c, rx * 1.35, ry * 1.25, theme::with_alpha(Color32::from_rgb(138, 42, 224), (0.18 + 0.22 * hit) * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(c, rx * 0.78, ry * 0.76, glow_color(Color32::from_rgb(232, 68, 196), (0.16 + 0.20 * hit) * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Speed => {
                            // Slot-locked horizontal motion-echo trails extending left behind the active keyword.
                            let base_l = kw_rect.left() - 2.0;
                            for ei in 0..3usize {
                                let y = kw_rect.top() + kw_rect.height() * (0.28 + ei as f32 * 0.24);
                                let len = (24.0 + ei as f32 * 12.0).min((base_l - bar.left() - 8.0).max(8.0));
                                if len < 10.0 {
                                    continue;
                                }
                                let pts = [pos2(base_l - len, y), pos2(base_l - len * 0.42, y), pos2(base_l, y)];
                                let col = if ei == 1 {
                                    glow_color(Color32::from_rgb(220, 250, 255), 0.34 * ignite)
                                } else {
                                    glow_color(Color32::from_rgb(76, 218, 255), 0.24 * ignite)
                                };
                                shapes.push(feathered_ribbon_shape(&pts, |t| 1.5 * t.max(0.0).powf(0.8), col, Color32::TRANSPARENT));
                            }
                        }
                        EffectKind::Shatter => {
                            let c = kw_rect.center();
                            let rx = (kw_rect.width() * 0.72).max(24.0);
                            shapes.push(radial_glow_shape(c, rx * 1.15, 11.5, glow_color(Color32::from_rgb(168, 234, 255), 0.22 * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Glitch => {
                            // Subtle slot-locked RGB echo micro-strips beside the keyword.
                            let st = if reduced { 0.0 } else { stepped_time(phase, 14.0) };
                            let shift = (noise_1d(st * 11.0 + gi as f32 * 2.3, 0x61C9) - 0.5) * 8.0;
                            let y_top = kw_rect.top() + kw_rect.height() * 0.30;
                            let y_bot = kw_rect.top() + kw_rect.height() * 0.72;
                            let l_end = (kw_rect.left() - 4.0 + shift).max(bar.left() + 8.0);
                            let l_start = (l_end - 22.0).max(bar.left() + 4.0);
                            let r_start = (kw_rect.right() + 4.0 - shift).min(bar.right() - 28.0);
                            let r_end = (r_start + 24.0).min(bar.right() - 24.0);
                            if l_end > l_start + 4.0 {
                                let pts = [pos2(l_start, y_top), pos2((l_start + l_end) * 0.5, y_top), pos2(l_end, y_top)];
                                shapes.push(feathered_ribbon_shape(&pts, |t| 1.2 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(255, 68, 204), 0.34 * ignite), Color32::TRANSPARENT));
                            }
                            if r_end > r_start + 4.0 {
                                let pts = [pos2(r_start, y_bot), pos2((r_start + r_end) * 0.5, y_bot), pos2(r_end, y_bot)];
                                shapes.push(feathered_ribbon_shape(&pts, |t| 1.2 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(64, 240, 255), 0.34 * ignite), Color32::TRANSPARENT));
                            }
                        }
                        EffectKind::Slash if !reduced && elapsed < 0.18 => {
                            let flash = 1.0 - elapsed / 0.18;
                            shapes.push(radial_glow_shape(kw_rect.center(), (kw_rect.width() * 0.80).max(26.0), 11.0, glow_color(Color32::from_rgb(206, 244, 255), 0.38 * flash), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Fortune => {
                            let base_y = (kw_rect.bottom() + 1.0).min(bar.bottom() - 2.0);
                            let rx = (kw_rect.width() * 0.65).max(22.0);
                            shapes.push(radial_glow_shape(pos2(kw_rect.center().x, base_y), rx, 3.6, theme::with_alpha(Color32::from_rgb(248, 198, 62), 0.30 * ignite), Color32::TRANSPARENT, 20));
                            let sweep = if reduced { 0.5 } else { (phase * 0.72 + gi as f32 * 0.27).fract() };
                            let gx = kw_rect.left() + kw_rect.width() * sweep;
                            shapes.push(radial_glow_shape(pos2(gx, base_y), 12.0, 2.4, glow_color(Color32::from_rgb(255, 250, 212), 0.46 * ignite), Color32::TRANSPARENT, 16));
                        }
                        EffectKind::City => {
                            let base_y = (kw_rect.bottom() + 0.5).min(bar.bottom() - 2.0);
                            let slide = if reduced { 0.0 } else { (phase * 1.1 + gi as f32).sin() * 14.0 };
                            let cx = kw_rect.center().x + slide;
                            let hw = (kw_rect.width() * 1.05).max(52.0);
                            let pts = [pos2(cx - hw, base_y), pos2(cx, base_y), pos2(cx + hw, base_y)];
                            shapes.push(feathered_ribbon_shape(&pts, |t| 2.6 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(92, 214, 255), 0.32 * ignite), Color32::TRANSPARENT));
                            shapes.push(radial_glow_shape(pos2(cx, base_y), hw * 0.40, 2.2, glow_color(Color32::from_rgb(255, 210, 128), 0.36 * ignite), Color32::TRANSPARENT, 18));
                            shapes.push(radial_glow_shape(pos2(cx, base_y), 10.0, 1.8, glow_color(Color32::WHITE, 0.42 * ignite), Color32::TRANSPARENT, 14));
                        }
                        EffectKind::Toxic => {
                            let base_y = (kw_rect.bottom() + 1.0).min(bar.bottom() - 1.5);
                            let pulse = if reduced { 0.65 } else { 0.60 + 0.40 * (phase * 4.2 + gi as f32).sin().abs() };
                            let rx = (kw_rect.width() * 0.70).max(22.0);
                            shapes.push(radial_glow_shape(pos2(kw_rect.center().x, base_y), rx * 1.18, 5.4, theme::with_alpha(Color32::from_rgb(76, 224, 32), 0.28 * ignite * pulse), Color32::TRANSPARENT, 20));
                            shapes.push(radial_glow_shape(pos2(kw_rect.center().x, base_y), rx * 0.62, 2.8, glow_color(Color32::from_rgb(206, 255, 86), 0.32 * ignite * pulse), Color32::TRANSPARENT, 18));
                        }
                        EffectKind::Chains => {
                            let base_y = (kw_rect.bottom() + 1.5).min(bar.bottom() - 1.5);
                            shapes.push(radial_glow_shape(pos2(kw_rect.center().x, base_y), (kw_rect.width() * 0.72).max(24.0), 6.0, theme::with_alpha(Color32::from_rgb(22, 28, 42), 0.44 * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Mercury => {
                            paint_mercury_wave_mid_back(shapes, kw_rect, bar, ignite, phase, reduced);
                        }
                        EffectKind::Code => {
                            // Horizontal phosphor scan-bar sweeping cleanly across the word.
                            let scan_u = if reduced { 0.5 } else { (phase * 1.4 + gi as f32 * 0.31).fract() };
                            let y = kw_rect.top() + kw_rect.height() * scan_u;
                            let pts = [pos2(kw_rect.left() - 6.0, y), pos2(kw_rect.center().x, y), pos2(kw_rect.right() + 6.0, y)];
                            shapes.push(feathered_ribbon_shape(&pts, |_| 2.0, glow_color(Color32::from_rgb(104, 255, 178), 0.42 * ignite), Color32::TRANSPARENT));
                        }
                        EffectKind::Forest => {
                            paint_forest_vines_mid_back(shapes, kw_rect, bar, fx_clip, elapsed, ignite, phase, reduced);
                        }
                        EffectKind::Disintegrate => {
                            paint_disintegrate_peel_mid_back(shapes, kw_rect, bar, fx_clip, elapsed, ignite, phase, gi, reduced);
                        }
                        EffectKind::Ink => {
                            paint_ink_brush_mid_back(shapes, kw_rect, elapsed, ignite, gi, reduced);
                        }
                        _ => {}
                    }
                }
            }
    }

    /// Spawns queued one-shot bursts & subtle ambient particles, then paints motifs,
    /// wave lines, speed lines, and particles on `painter` clipped to `fx_clip`.
    pub fn paint_foreground(&mut self, painter: &egui::Painter, bar: Rect, fx_clip: Rect) {
        self.last_bar_rect = Some(bar);
        if self.hidden {
            self.pending_bursts.clear();
            return;
        }
        // Re-plan active split gap cleanly if bar height changed (initial frame or window resize/fullscreen).
        for active in &mut self.active {
            if active.kind.uses_split_gap() && (bar.height() - active.planned_bar_h).abs() > 1.5 {
                active.planned_bar_h = bar.height();
                let (desired_gap, min_gap) = split_gap_bounds(bar.height());
                active.gap_plan = plan_split_gap(&active.group_widths, active.space_w, active.bar_width, desired_gap, min_gap);
            }
        }
        let clipped = painter.with_clip_rect(fx_clip.intersect(painter.clip_rect()));

        // Drain queued one-shot bursts once their exact word rects are recorded (defer 1 frame if
        // missing so bursts never fall back to `bar.center()`).
        if !self.pending_bursts.is_empty() {
            let bursts = std::mem::take(&mut self.pending_bursts);
            let mut deferred = Vec::new();
            for gi in bursts {
                let ready = self
                    .active
                    .iter()
                    .find(|a| a.matched_groups.contains(&gi))
                    .is_some_and(|a| a.keyword_rects.get(gi).copied().flatten().is_some());
                if ready {
                    self.spawn_burst(gi, bar);
                } else if self.active.iter().any(|a| a.matched_groups.contains(&gi)) {
                    deferred.push(gi);
                }
            }
            self.pending_bursts = deferred;
        }

        // Gentle ambient particle top-up while effects are active or retained on the page.
        let concurrent = self.active.len() + self.page_layers.len();
        let ambient_interval = 0.16 * (1.0 + 0.45 * concurrent.saturating_sub(1) as f32);
        if self.playing && !self.reduced_motion && concurrent > 0 && self.ambient_accum >= ambient_interval {
            self.ambient_accum -= ambient_interval;
            let pick = self.ambient_rr % concurrent;
            self.ambient_rr = self.ambient_rr.wrapping_add(1);
            let active_n = self.active.len();
            let layer_idx = if pick < active_n {
                (true, pick)
            } else {
                (false, pick - active_n)
            };
            self.spawn_ambient_for(layer_idx, bar, fx_clip);
        }

        // Paint effect-specific foreground motifs & lines for retained page layers and active effects.
        for layer in &self.page_layers {
            let l_ignite = ease_out_cubic(layer.alpha);
            if l_ignite > 0.01 {
                self.paint_foreground_motifs(&clipped, &layer.fx, fx_clip, l_ignite, true);
            }
        }
        for active in &self.active {
            let ignite = ease_out_cubic(active.ignite);
            if ignite > 0.01 {
                self.paint_foreground_motifs(&clipped, active, fx_clip, ignite, false);
            }
        }

        // Rain / Toxic: morph landing raindrops into baseline ripples and rising acid bubbles
        // into popping splash rings in-place (zero extra particle slots consumed).
        if self.playing && !self.reduced_motion {
            let base_y = self
                .active
                .iter()
                .find_map(|a| a.row_bounds)
                .map_or(bar.bottom() - 4.0, |(_, _, b, _, _)| b + 1.5)
                .min(fx_clip.bottom() - 4.0);
            let top_pop_y = fx_clip.top() + 8.5;
            for p in self.particles.items_mut() {
                if p.shape == ParticleShape::Raindrop && p.pos.y >= base_y && p.age > 0.04 {
                    morph_raindrop_to_ripple(p, base_y);
                } else if p.shape == ParticleShape::AcidBubble
                    && (p.pos.y <= top_pop_y || p.age >= p.life * 0.72)
                    && p.age > 0.08
                {
                    morph_bubble_to_pop(p);
                }
            }
        }

        // Paint live particles with generous 4-edge soft fade inside the outer-bleed `fx_clip`.
        let v_fade_band = (8.0 + (bar.height() - 84.0).max(0.0) * 0.08).clamp(8.0, 12.0);
        let h_fade_band = (26.0 + bar.width() * 0.02).clamp(26.0, 34.0);
        for p in self.particles.items() {
            let life_t = (p.age / p.life.max(0.001)).clamp(0.0, 1.0);
            let env = if life_t < 0.15 { life_t / 0.15 } else { 1.0 - (life_t - 0.15) / 0.85 };
            let twinkle = if p.twinkle > 0.0 {
                let s = (p.age * p.twinkle + p.phase).sin();
                0.35 + 0.65 * s * s
            } else {
                1.0
            };
            let fade_bounds = if matches!(p.shape, ParticleShape::Raindrop | ParticleShape::Snowflake6) {
                Rect::from_min_max(pos2(bar.left(), bar.top() + 12.0), pos2(bar.right(), bar.bottom() - 2.0))
            } else {
                fx_clip
            };
            let edge_mul = edge_fade_4(p.pos, fade_bounds, h_fade_band, v_fade_band);
            let alpha = (env * twinkle * edge_mul).clamp(0.0, 1.0);
            if alpha <= 0.01 {
                continue;
            }
            let col = p.color.gamma_multiply(alpha);
            match p.shape {
                ParticleShape::Dot => {
                    draw_radial_glow_mesh(&clipped, p.pos, p.size * 1.55, p.size * 1.55, glow_color(p.color, alpha * 0.45), Color32::TRANSPARENT, 10);
                    clipped.circle_filled(p.pos, p.size * 0.85, col);
                }
                ParticleShape::Dust => {
                    draw_radial_glow_mesh(&clipped, p.pos, p.size * 1.85, p.size * 1.85, col.gamma_multiply(0.45), Color32::TRANSPARENT, 12);
                    clipped.circle_filled(p.pos, p.size * 0.72, col);
                }
                ParticleShape::Ember => {
                    let ember_col = ember_stage_color(life_t);
                    draw_velocity_streak(
                        &clipped,
                        p.pos,
                        p.vel,
                        0.16,
                        (p.size * 0.95).max(0.9),
                        ember_col.gamma_multiply(alpha),
                        Color32::TRANSPARENT,
                    );
                    draw_radial_glow_mesh(&clipped, p.pos, p.size * 2.2, p.size * 2.2, glow_color(ember_col, alpha * 0.55), Color32::TRANSPARENT, 12);
                    if life_t < 0.38 {
                        let hot = (1.0 - life_t / 0.38) * alpha;
                        clipped.circle_filled(p.pos, p.size * 0.55, Color32::from_rgb(255, 250, 214).gamma_multiply(hot));
                    }
                }
                ParticleShape::Sparkle4 => {
                    draw_diamond_glint_bloom(&clipped, p.pos, p.size, col);
                }
                ParticleShape::Heart => {
                    paint_mini_heart(&clipped, p.pos, p.size, col);
                }
                ParticleShape::Raindrop => {
                    let width = (1.1 + (p.size - 4.0) * 0.11).clamp(1.1, 1.85);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.15, width, col, Color32::TRANSPARENT);
                }
                ParticleShape::Ripple => {
                    paint_ripple_arc(&clipped, p.pos, life_t, p.size, col);
                }
                ParticleShape::Snowflake6 => {
                    let ang = p.phase + p.age * 0.95;
                    paint_snowflake6(&clipped, p.pos, p.size, ang, col);
                }
                ParticleShape::Droplet => {
                    paint_droplet(&clipped, p.pos, p.size, col);
                }
                ParticleShape::Bokeh => {
                    let r = p.size.max(1.2);
                    draw_radial_glow_mesh(&clipped, p.pos, r * 1.75, r * 1.75, col.gamma_multiply(0.45), Color32::TRANSPARENT, 16);
                    clipped.circle_stroke(p.pos, r, Stroke::new(0.7, col.gamma_multiply(0.75)));
                }
                ParticleShape::WispyMist => {
                    let r = p.size * (1.0 + 1.2 * life_t);
                    draw_radial_glow_mesh(&clipped, p.pos, r * 1.25, r, col.gamma_multiply(0.32), Color32::TRANSPARENT, 16);
                }
                ParticleShape::WindFleck => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.13, 1.0, col, Color32::TRANSPARENT);
                }
                ParticleShape::Shard => {
                    let spin = p.phase + p.age * 7.2;
                    let tilt = p.phase * 0.5 + p.age * 3.1;
                    draw_3d_flip_quad(&clipped, p.pos, p.size, spin, tilt, col, true);
                }
                ParticleShape::Petal => {
                    let ang = p.phase + p.age * 1.9;
                    paint_petal(&clipped, p.pos, p.size, ang, col);
                }
                ParticleShape::Comet => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.13, 2.2, glow_color(p.color, alpha * 0.85), Color32::TRANSPARENT);
                    draw_radial_glow_mesh(&clipped, p.pos, 4.2, 4.2, glow_color(Color32::WHITE, alpha * 0.7), Color32::TRANSPARENT, 12);
                    clipped.circle_filled(p.pos, 1.5, Color32::WHITE.gamma_multiply(alpha));
                }
                ParticleShape::BassDash => {
                    let cool = theme::lerp_color(Color32::from_rgb(255, 224, 255), Color32::from_rgb(186, 56, 232), life_t);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.12, 1.45, cool.gamma_multiply(alpha), Color32::TRANSPARENT);
                }
                ParticleShape::SpeedNeedle => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.11, 1.25, col, Color32::TRANSPARENT);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.06, 0.65, Color32::WHITE.gamma_multiply(alpha * 0.88), Color32::TRANSPARENT);
                }
                ParticleShape::SlashSpark => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.10, 1.35, col, Color32::TRANSPARENT);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.06, 0.70, Color32::WHITE.gamma_multiply(alpha * 0.94), Color32::TRANSPARENT);
                }
                ParticleShape::SmokePlume => {
                    let r = p.size * (1.0 + 1.35 * life_t);
                    draw_radial_glow_mesh(&clipped, p.pos, r * 1.35, r * 1.05, col.gamma_multiply(0.24), Color32::TRANSPARENT, 16);
                    draw_radial_glow_mesh(&clipped, p.pos + vec2(r * 0.25, -r * 0.12), r * 0.85, r * 0.75, col.gamma_multiply(0.22), Color32::TRANSPARENT, 14);
                }
                ParticleShape::CoinQuad => {
                    draw_3d_flip_quad(&clipped, p.pos, p.size, p.phase + p.age * 7.5, p.phase * 0.5 + p.age * 1.4, col, true);
                }
                ParticleShape::AcidBubble => {
                    let r = p.size * (0.90 + 0.45 * life_t);
                    draw_radial_glow_mesh(&clipped, p.pos, r * 1.55, r * 1.55, theme::with_alpha(col, 0.24 * alpha), Color32::TRANSPARENT, 14);
                    clipped.circle_filled(p.pos, (r - 0.5).max(0.8), theme::with_alpha(Color32::from_rgb(12, 34, 14), 0.72 * alpha));
                    clipped.circle_stroke(p.pos, r, Stroke::new(1.0, col.gamma_multiply(0.92)));
                    clipped.circle_filled(p.pos + vec2(-r * 0.34, -r * 0.34), (r * 0.24).max(0.6), Color32::from_rgb(236, 255, 198).gamma_multiply(alpha * 0.85));
                }
                ParticleShape::AcidPop => {
                    let r = p.size * (0.8 + 2.2 * ease_out_expo(life_t));
                    let fade = (1.0 - life_t) * alpha;
                    clipped.circle_stroke(p.pos, r, Stroke::new(1.1, p.color.gamma_multiply(fade * 0.85)));
                    for k in 0..4 {
                        let a = p.phase + k as f32 * std::f32::consts::FRAC_PI_2;
                        let d = vec2(a.cos(), a.sin());
                        clipped.circle_filled(p.pos + d * (r + 1.2), 0.75, Color32::from_rgb(218, 255, 118).gamma_multiply(fade));
                    }
                }
                ParticleShape::Confetti => {
                    draw_3d_flip_quad(&clipped, p.pos, p.size, p.phase + p.age * 6.5, p.phase + p.age * 2.2, col, false);
                }
                ParticleShape::PortalSpark => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.14, 1.35, glow_color(p.color, alpha * 0.85), Color32::TRANSPARENT);
                    clipped.circle_filled(p.pos, 1.15, Color32::WHITE.gamma_multiply(alpha * 0.85));
                }
                ParticleShape::FireworkSpark => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.15, 1.5, col, Color32::TRANSPARENT);
                    draw_radial_glow_mesh(&clipped, p.pos, 3.2, 3.2, glow_color(p.color, alpha * 0.65), Color32::TRANSPARENT, 10);
                }
                ParticleShape::CracklePop => {
                    draw_diamond_glint_bloom(&clipped, p.pos, p.size, col);
                }
                ParticleShape::BlackholeStreak => {
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.16, 1.45, glow_color(p.color, alpha * 0.90), Color32::TRANSPARENT);
                    clipped.circle_filled(p.pos, 1.1, Color32::WHITE.gamma_multiply(alpha * 0.85));
                }
                ParticleShape::Note => {
                    let tilt = (p.age * 2.2 + p.phase).sin() * 0.18;
                    draw_note_glyph(&clipped, p.pos, p.size, tilt, col);
                }
                ParticleShape::Pixel => {
                    draw_rotated_quad(&clipped, p.pos, vec2(p.size, p.size), 0.0, col);
                }
                ParticleShape::InkSplatter => {
                    let r = p.size.max(1.2);
                    clipped.circle_filled(p.pos, r, col);
                    if p.twinkle > 1.0 {
                        clipped.circle_stroke(p.pos, r * 1.15, Stroke::new(0.7, Color32::from_rgb(246, 206, 102).gamma_multiply(alpha * 0.85)));
                    }
                }
                ParticleShape::SleepZ => {
                    paint_sleep_z(&clipped, p.pos, p.size, col);
                }
            }
        }
    }

    fn paint_foreground_motifs(&self, clipped: &egui::Painter, active: &ActiveLineFx, fx_clip: Rect, ignite: f32, is_retained: bool) {
        let phase = self.phase;
        let reduced = self.reduced_motion;
        match active.kind {
            EffectKind::Chains => {
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    let elapsed = if is_retained || active.line_synced { 0.35 } else { (self.last_song_t - w_start).max(0.0) as f32 };
                    paint_chains_baseline(clipped, kw_rect, fx_clip, elapsed, ignite, reduced);
                }
            }
            EffectKind::Mercury => {
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    paint_mercury_beads(clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                }
            }
            EffectKind::Bass => {
                if is_retained { return; }
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    let elapsed = if active.line_synced {
                        active.ignited_at.map_or(1.0, |t0| (self.last_song_t - t0).max(0.0) as f32)
                    } else if self.last_song_t >= w_start {
                        (self.last_song_t - w_start) as f32
                    } else {
                        continue;
                    };
                    if elapsed <= 0.52 || reduced {
                        paint_bass_shockwaves(clipped, kw_rect, fx_clip, elapsed, reduced);
                    }
                }
            }
            EffectKind::Slash => {
                if is_retained { return; }
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    let elapsed = if active.line_synced {
                        active.ignited_at.map_or(1.0, |t0| (self.last_song_t - t0).max(0.0) as f32)
                    } else if self.last_song_t >= w_start {
                        (self.last_song_t - w_start) as f32
                    } else {
                        continue;
                    };
                    if elapsed <= 0.40 || reduced {
                        paint_slash_arc(clipped, kw_rect, elapsed, gi, reduced);
                    }
                }
            }
            EffectKind::Shatter => {
                if is_retained { return; }
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    let elapsed = if active.line_synced {
                        active.ignited_at.map_or(1.0, |t0| (self.last_song_t - t0).max(0.0) as f32)
                    } else if self.last_song_t >= w_start {
                        (self.last_song_t - w_start) as f32
                    } else {
                        continue;
                    };
                    if elapsed <= 0.50 || reduced {
                        paint_shatter_fractures(clipped, kw_rect, fx_clip, elapsed, gi, reduced);
                    }
                }
            }
            EffectKind::Abyss => {
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    paint_abyss_ripples(clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                }
            }
            EffectKind::Lightning => {
                if is_retained { return; }
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    let elapsed = if active.line_synced {
                        active.ignited_at.map_or(1.0, |t0| (self.last_song_t - t0).max(0.0) as f32)
                    } else if self.last_song_t >= w_start {
                        (self.last_song_t - w_start) as f32
                    } else {
                        continue;
                    };
                    if elapsed <= 0.44 || reduced {
                        paint_lightning_arc(clipped, kw_rect, fx_clip, elapsed, gi, reduced);
                    }
                }
            }
            EffectKind::Glitch => {
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    let elapsed = if is_retained || active.line_synced { 0.35 } else { (self.last_song_t - w_start).max(0.0) as f32 };
                    paint_glitch_scanlines(clipped, kw_rect, elapsed, phase, gi, ignite, reduced);
                }
            }
            EffectKind::Crimson => {
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !is_retained && !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    paint_crimson_beads(clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                }
            }
            _ => {}
        }
    }

    fn spawn_burst(&mut self, gi: usize, bar: Rect) {
        let Some(active) = self.active.iter().find(|a| a.matched_groups.contains(&gi)) else { return };
        let kind = active.kind;
        let kw_rect = match active.keyword_rects.get(gi).copied().flatten() {
            Some(r) => r,
            None if kind.staging() == MotifStaging::BackdropRight => {
                Rect::from_center_size(backdrop_right_center(bar), vec2(48.0, 18.0))
            }
            None => return,
        };
        let gap_c = match kind.staging() {
            MotifStaging::BackdropRight => backdrop_right_center(bar),
            MotifStaging::WordAnchored => kw_rect.center(),
            _ => active.gap_screen_center.unwrap_or_else(|| kw_rect.center()),
        };

        match kind {
            EffectKind::Sun => {
                for i in 0..24 {
                    let is_wide = i >= 16;
                    let (pos, vel, size, life, shape) = if is_wide {
                        let p = full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 6.0);
                        let v = vec2(self.particles.range(-8.0, 10.0), self.particles.range(-10.0, -2.0));
                        let s = self.particles.range(2.2, 4.2);
                        let l = self.particles.range(1.0, 1.65);
                        let sh = if i % 2 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dot };
                        (p, v, s, l, sh)
                    } else {
                        // Favor upper hemisphere so golden sparkles rise cleanly into upper dark space.
                        let ang = self.particles.range(-std::f32::consts::PI * 0.92, -std::f32::consts::PI * 0.08);
                        let outer = i >= 9;
                        let offset = if outer {
                            self.particles.range(bar.height() * 0.30, bar.height() * 0.54)
                        } else {
                            self.particles.range(8.0, 18.0)
                        };
                        let spd = if outer { self.particles.range(16.0, 32.0) } else { self.particles.range(10.0, 22.0) };
                        let p = kw_rect.center() + vec2(ang.cos(), ang.sin()) * offset;
                        let v = vec2(ang.cos() * spd, ang.sin() * spd * 0.72 - 4.0);
                        let s = if outer { self.particles.range(2.6, 4.8) } else { self.particles.range(2.0, 3.8) };
                        let l = if outer { self.particles.range(1.0, 1.65) } else { self.particles.range(0.75, 1.30) };
                        let sh = if self.particles.next_f32() < 0.70 { ParticleShape::Sparkle4 } else { ParticleShape::Dot };
                        (p, v, s, l, sh)
                    };
                    let p = Particle {
                        pos,
                        vel,
                        accel: vec2(0.0, -2.0),
                        age: 0.0,
                        life,
                        size,
                        color: theme::with_alpha(Color32::from_rgb(255, 226, 134), if is_wide { 0.82 } else { 0.92 }),
                        shape,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wave => {
                for _ in 0..14 {
                    let x = full_bar_ambient_x(&mut self.particles, bar, 12.0, 26.0);
                    let y = self.particles.range(bar.center().y + 2.0, bar.bottom() - 6.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-8.0, 14.0), self.particles.range(-14.0, -5.0)),
                        accel: vec2(0.0, 6.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(1.1, 2.1),
                        color: Color32::from_rgb(176, 248, 255),
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Stars => {
                for _ in 0..20 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 28.0);
                    let y = self.particles.range(bar.top() + 5.0, bar.bottom() - 5.0);
                    let warm = self.particles.next_f32() < 0.55;
                    let color = if warm { Color32::from_rgb(255, 240, 184) } else { Color32::from_rgb(240, 246, 255) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-2.5, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 2.1),
                        size: self.particles.range(2.6, 5.2),
                        color,
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(4.5, 8.5),
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Heart => {
                // Spawn 12 varied-size translucent hearts cleanly outside `kw_rect` (left/right flanks
                // fanning outward with gentle upward drift) so letters on slot 0/1/2 stay crisp.
                // Alternate pair polarity so `emission_scale` (~0.5) never drops one whole side.
                let half_w = kw_rect.width() * 0.56;
                for i in 0..12 {
                    let side = if (i % 2 == 1) ^ ((i / 2) % 2 == 1) { 1.0 } else { -1.0 };
                    let spread = self.particles.range(8.0, 22.0) + (i / 2) as f32 * 4.0;
                    let x = kw_rect.center().x + side * (half_w + spread);
                    let y = kw_rect.center().y + self.particles.range(-6.0, 6.0);
                    let vx = side * self.particles.range(10.0, 22.0) + 6.0;
                    let vy = self.particles.range(-10.0, -4.0);
                    let tint = match i % 3 {
                        0 => Color32::from_rgb(255, 134, 182),
                        1 => Color32::from_rgb(255, 166, 204),
                        _ => Color32::from_rgb(255, 118, 166),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(vx, vy),
                        accel: vec2(0.0, -1.8),
                        age: 0.0,
                        life: self.particles.range(0.85, 1.45),
                        size: self.particles.range(2.1, 3.8),
                        color: theme::with_alpha(tint, self.particles.range(0.68, 0.86)),
                        shape: ParticleShape::Heart,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: self.particles.range(7.0, 12.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Disintegrate => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..22 {
                    let is_ember = i % 4 == 0;
                    let is_shard = i % 3 == 1;
                    let x = (kw_rect.right() + self.particles.range(0.0, 26.0)).clamp(spawn_bounds.left(), spawn_bounds.right());
                    let y = self.particles.range(kw_rect.top() + 1.0, kw_rect.bottom() - 1.0).clamp(spawn_bounds.top(), spawn_bounds.bottom());
                    let color = if is_ember {
                        Color32::from_rgb(255, 168, 86)
                    } else if is_shard {
                        Color32::from_rgb(196, 198, 210)
                    } else {
                        Color32::from_rgb(162, 166, 178)
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(14.0, 42.0), self.particles.range(-18.0, -3.0)),
                        accel: vec2(self.particles.range(2.0, 8.0), -2.5),
                        age: 0.0,
                        life: self.particles.range(0.65, 1.35),
                        size: if is_shard { self.particles.range(1.6, 2.8) } else if is_ember { self.particles.range(1.1, 2.0) } else { self.particles.range(0.9, 1.8) },
                        color,
                        shape: if is_ember { ParticleShape::Ember } else if is_shard { ParticleShape::Shard } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_ember { 7.0 } else { 4.0 },
                        sway: 3.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Float => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..18 {
                    let is_bubble = i % 3 == 0;
                    let pos = if i < 10 {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            self.particles.range(kw_rect.top(), kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let color = match i % 3 {
                        0 => Color32::from_rgb(156, 224, 252),
                        1 => Color32::from_rgb(168, 240, 218),
                        _ => Color32::from_rgb(208, 198, 248),
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-4.5, 4.5), self.particles.range(-12.0, -4.5)),
                        accel: vec2(0.0, -1.8),
                        age: 0.0,
                        life: self.particles.range(0.95, 1.7),
                        size: if is_bubble { self.particles.range(2.6, 4.4) } else { self.particles.range(1.1, 2.1) },
                        color,
                        shape: if is_bubble { ParticleShape::Bokeh } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_bubble { 2.0 } else { 4.2 },
                        sway: 6.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::World => {
                for i in 0..18 {
                    let pos = if i < 10 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 5.0)
                    } else {
                        let ang = self.particles.range(0.0, std::f32::consts::TAU);
                        let origin = if self.particles.next_f32() < 0.55 { gap_c } else { kw_rect.center() };
                        origin + vec2(ang.cos(), ang.sin()) * self.particles.range(6.0, 16.0)
                    };
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(3.0, 11.0);
                    let p = Particle {
                        pos,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.45),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if i % 3 == 0 { self.particles.range(2.2, 3.4) } else { self.particles.range(1.1, 2.0) },
                        color: if i % 4 == 0 { Color32::from_rgb(232, 248, 255) } else { Color32::from_rgb(142, 216, 255) },
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Fire => {
                for i in 0..24 {
                    let wide = i >= 12;
                    let x = if wide {
                        full_bar_ambient_x(&mut self.particles, bar, 14.0, 26.0)
                    } else {
                        self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0)
                    };
                    let y = if wide {
                        bar.bottom() - self.particles.range(5.0, 14.0)
                    } else {
                        self.particles.range(kw_rect.center().y, kw_rect.bottom() + 2.0)
                    };
                    let p = Particle {
                        pos: pos2(x, y.max(bar.top() + 18.0)),
                        vel: vec2(self.particles.range(-9.0, 9.0), self.particles.range(-28.0, -12.0)),
                        accel: vec2(0.0, -6.0),
                        age: 0.0,
                        life: self.particles.range(0.68, 1.32),
                        size: self.particles.range(1.1, 2.3),
                        color: Color32::from_rgb(255, 224, 112),
                        shape: ParticleShape::Ember,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(10.0, 16.0),
                        sway: self.particles.range(14.0, 24.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Lightning => {
                for i in 0..16 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(20.0, 44.0);
                    let pos = if i < 10 {
                        kw_rect.center() + vec2(self.particles.range(-14.0, 14.0), self.particles.range(-4.0, 4.0))
                    } else {
                        full_bar_ambient_pos(&mut self.particles, bar, Rect::from_min_max(pos2(bar.left(), bar.top() + 16.0), pos2(bar.right() - 14.0, bar.bottom() - 4.0)), 14.0, 4.0)
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.45),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.28, 0.58),
                        size: self.particles.range(1.4, 2.8),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(236, 252, 255) } else { Color32::from_rgb(108, 220, 255) },
                        shape: if self.particles.next_f32() < 0.5 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 14.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Rain => {
                for i in 0..30 {
                    let layer = i % 3;
                    let (speed_y, len, alpha) = match layer {
                        0 => (self.particles.range(46.0, 58.0), self.particles.range(5.2, 6.8), 0.58),
                        1 => (self.particles.range(64.0, 78.0), self.particles.range(7.2, 9.0), 0.82),
                        _ => (self.particles.range(84.0, 102.0), self.particles.range(9.4, 12.2), 1.0),
                    };
                    let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 24.0);
                    let y = self.particles.range(bar.top() + 16.0, bar.center().y + 8.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(-speed_y * 0.26, speed_y),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.50, 0.88),
                        size: len,
                        color: theme::with_alpha(Color32::from_rgb(206, 236, 255), alpha),
                        shape: ParticleShape::Raindrop,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Snow => {
                for i in 0..20 {
                    let crystal = i % 4 == 0;
                    let far = i % 3 == 1;
                    let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 26.0);
                    let y = self.particles.range(bar.top() + 16.0, bar.center().y + 8.0);
                    let (speed_y, size, alpha, shape) = if crystal {
                        (self.particles.range(13.0, 20.0), self.particles.range(3.0, 4.2), 0.88, ParticleShape::Snowflake6)
                    } else if far {
                        (self.particles.range(7.0, 12.0), self.particles.range(1.0, 1.6), 0.48, ParticleShape::Dust)
                    } else {
                        (self.particles.range(11.0, 17.0), self.particles.range(1.6, 2.5), 0.78, ParticleShape::Dust)
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-2.5, 2.5), speed_y),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.3, 2.3),
                        size,
                        color: theme::with_alpha(Color32::from_rgb(232, 246, 255), alpha),
                        shape,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if crystal { 3.0 } else { 2.0 },
                        sway: self.particles.range(9.0, 18.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Moon => {
                for i in 0..18 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(2.5, 9.0);
                    let pos = if i < 9 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 5.0)
                    } else {
                        let origin = if self.particles.next_f32() < 0.7 { gap_c } else { kw_rect.center() };
                        origin + vec2(ang.cos(), ang.sin()) * self.particles.range(8.0, 22.0)
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.4 - 1.2),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.05, 1.85),
                        size: if i % 3 == 0 { self.particles.range(2.0, 3.2) } else { self.particles.range(1.1, 2.0) },
                        color: if i % 3 == 0 { Color32::from_rgb(240, 238, 255) } else { Color32::from_rgb(198, 194, 252) },
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 3.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Glitch => {
                for i in 0..12 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let color = if i % 2 == 0 { Color32::from_rgb(255, 68, 204) } else { Color32::from_rgb(54, 240, 255) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(if i % 2 == 0 { -22.0 } else { 22.0 }, self.particles.range(-4.0, 4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.24, 0.52),
                        size: self.particles.range(1.2, 2.2),
                        color,
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 16.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crimson => {
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let y = self.particles.range(kw_rect.center().y, kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(10.0, 20.0)),
                        accel: vec2(0.0, 14.0),
                        age: 0.0,
                        life: self.particles.range(0.8, 1.45),
                        size: self.particles.range(2.2, 3.4),
                        color: Color32::from_rgb(210, 28, 52),
                        shape: ParticleShape::Droplet,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crown => {
                for i in 0..18 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(4.0, 13.0);
                    let pos = if i < 9 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 6.0)
                    } else {
                        let origin = if self.particles.next_f32() < 0.68 { gap_c } else { kw_rect.center() };
                        origin + vec2(ang.cos(), ang.sin()) * self.particles.range(6.0, 16.0)
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(ang.cos() * spd * 0.5, self.particles.range(-10.0, -3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.9, 1.6),
                        size: if i % 2 == 0 { self.particles.range(2.2, 3.8) } else { self.particles.range(1.1, 2.0) },
                        color: Color32::from_rgb(255, 232, 162),
                        shape: if i % 2 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 3.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Aurora => {
                for i in 0..16 {
                    let x = full_bar_ambient_x(&mut self.particles, bar, 12.0, 24.0);
                    let y = self.particles.range(bar.top() + 8.0, bar.bottom() - 4.0);
                    let c = aurora_palette((i as f32 / 16.0 + self.particles.next_f32() * 0.12).rem_euclid(1.0));
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-10.0, -4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.3, 2.2),
                        size: self.particles.range(1.6, 3.6),
                        color: c,
                        shape: ParticleShape::Bokeh,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.8,
                        sway: self.particles.range(8.0, 15.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Ghost => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..16 {
                    let is_mote = i % 3 == 0;
                    let pos = if i < 8 {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 8.0, kw_rect.right() + 8.0).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            self.particles.range(kw_rect.top(), kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(4.0, 14.0), self.particles.range(-10.0, -3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if is_mote { self.particles.range(1.2, 2.2) } else { self.particles.range(3.0, 5.2) },
                        color: if is_mote { Color32::from_rgb(198, 236, 248) } else { Color32::from_rgb(176, 208, 224) },
                        shape: if is_mote { ParticleShape::Dot } else { ParticleShape::WispyMist },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_mote { 4.2 } else { 1.8 },
                        sway: 6.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wind => {
                for i in 0..18 {
                    let is_fleck = i % 3 != 0;
                    let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 28.0);
                    let y = self.particles.range(bar.top() + 5.0, bar.bottom() - 5.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(48.0, 88.0), self.particles.range(-4.0, 4.0)),
                        accel: vec2(8.0, 0.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: if is_fleck { self.particles.range(5.0, 10.0) } else { self.particles.range(1.8, 2.8) },
                        color: if is_fleck { Color32::from_rgb(206, 244, 252) } else { Color32::from_rgb(184, 228, 224) },
                        shape: if is_fleck { ParticleShape::WindFleck } else { ParticleShape::Petal },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Shatter => {
                for _ in 0..20 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(16.0, 44.0);
                    let p = Particle {
                        pos: kw_rect.center() + vec2(self.particles.range(-kw_rect.width() * 0.35, kw_rect.width() * 0.35), self.particles.range(-4.0, 4.0)),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.65 - 8.0),
                        accel: vec2(0.0, 34.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(2.2, 4.0),
                        color: if self.particles.next_f32() < 0.55 { Color32::from_rgb(232, 248, 255) } else { Color32::from_rgb(168, 232, 255) },
                        shape: ParticleShape::Shard,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 15.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Time => {
                for i in 0..20 {
                    let pos = if i < 10 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 6.0)
                    } else {
                        let origin = if self.particles.next_f32() < 0.72 { gap_c } else { kw_rect.center() };
                        origin + vec2(self.particles.range(-14.0, 14.0), self.particles.range(-10.0, 4.0))
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-2.5, 2.5), self.particles.range(6.0, 13.0)),
                        accel: vec2(0.0, 3.0),
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if i % 4 == 0 { self.particles.range(1.8, 2.8) } else { self.particles.range(1.0, 1.8) },
                        color: Color32::from_rgb(252, 224, 152),
                        shape: if i % 4 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.0,
                        sway: 3.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Bloom => {
                for i in 0..18 {
                    let pos = if i < 11 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                    } else {
                        kw_rect.center() + vec2(self.particles.range(-16.0, 16.0), self.particles.range(-8.0, 4.0))
                    };
                    let is_pollen = i % 3 == 0;
                    let color = if is_pollen {
                        Color32::from_rgb(255, 232, 168)
                    } else if i % 2 == 0 {
                        Color32::from_rgb(255, 224, 236)
                    } else {
                        Color32::from_rgb(255, 164, 204)
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-6.0, 12.0), if is_pollen { self.particles.range(-6.0, 4.0) } else { self.particles.range(5.0, 13.0) }),
                        accel: vec2(0.0, if is_pollen { -1.0 } else { 2.5 }),
                        age: 0.0,
                        life: self.particles.range(1.1, 1.85),
                        size: if is_pollen { self.particles.range(1.3, 2.2) } else { self.particles.range(2.2, 3.8) },
                        color,
                        shape: if is_pollen { ParticleShape::Dust } else { ParticleShape::Petal },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_pollen { 4.2 } else { 0.0 },
                        sway: if is_pollen { 8.0 } else { self.particles.range(14.0, 22.0) },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Abyss => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..20 {
                    let is_bio = i % 3 == 0;
                    let pos = if i < 10 {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let color = if is_bio {
                        Color32::from_rgb(118, 224, 248)
                    } else if i % 2 == 0 {
                        Color32::from_rgb(176, 184, 232)
                    } else {
                        Color32::from_rgb(116, 98, 232)
                    };
                    let p = Particle {
                        pos,
                        vel: if is_bio {
                            vec2(self.particles.range(-3.0, 3.0), self.particles.range(-10.0, -4.0))
                        } else {
                            vec2(self.particles.range(-3.0, 3.0), self.particles.range(6.0, 12.0))
                        },
                        accel: if is_bio { vec2(0.0, -1.5) } else { vec2(0.0, 14.0) },
                        age: 0.0,
                        life: self.particles.range(0.85, 1.5),
                        size: if is_bio { self.particles.range(1.2, 2.2) } else { self.particles.range(1.0, 1.9) },
                        color,
                        shape: if is_bio { ParticleShape::Dot } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_bio { 4.8 } else { 3.2 },
                        sway: if is_bio { 5.0 } else { 0.0 },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Galaxy => {
                for i in 0..18 {
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 24.0);
                    let y = self.particles.range(bar.top() - 5.0, bar.bottom() + 5.0);
                    let color = match i % 3 {
                        0 => Color32::from_rgb(224, 204, 255),
                        1 => Color32::from_rgb(154, 232, 255),
                        _ => Color32::from_rgb(246, 244, 255),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-2.5, 2.5), self.particles.range(-2.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.0, 1.9),
                        size: self.particles.range(1.2, 3.2),
                        color,
                        shape: if i % 4 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(4.0, 7.5),
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
                // One fast diagonal shooting comet streak crossing inside `fx_clip`.
                let comet = Particle {
                    pos: pos2(bar.left() + 14.0, bar.top() - 3.0),
                    vel: vec2(150.0, 26.0),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: 0.55,
                    size: 16.0,
                    color: Color32::from_rgb(186, 236, 255),
                    shape: ParticleShape::Comet,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(comet);
            }
            EffectKind::Bass => {
                let origin = kw_rect.center();
                for i in 0..20 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(52.0, 118.0);
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(2.0, 7.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.45),
                        accel: vec2(-ang.cos() * spd * 1.1, -ang.sin() * spd * 0.50),
                        age: 0.0,
                        life: self.particles.range(0.32, 0.58),
                        size: self.particles.range(6.0, 11.5),
                        color: if i % 2 == 0 { Color32::from_rgb(236, 92, 208) } else { Color32::from_rgb(168, 92, 255) },
                        shape: ParticleShape::BassDash,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Speed => {
                let safe_v = Rect::from_min_max(pos2(bar.left(), bar.top() + 16.0), pos2(bar.right() - 14.0, bar.bottom() - 4.0));
                for i in 0usize..22 {
                    let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 40.0);
                    let y = self.particles.range(safe_v.top(), safe_v.bottom());
                    let bright = i.is_multiple_of(3);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(150.0, 240.0), self.particles.range(-2.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.30, 0.58),
                        size: self.particles.range(11.0, 20.0),
                        color: if bright { Color32::from_rgb(238, 252, 255) } else { Color32::from_rgb(88, 224, 255) },
                        shape: ParticleShape::SpeedNeedle,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Slash => {
                // Scatter sharp white-gold / steel / crimson sparks along the diagonal cut angle.
                let slash_dir = vec2(1.0, -0.32).normalized();
                let perp = vec2(-slash_dir.y, slash_dir.x);
                for i in 0usize..20 {
                    let t = self.particles.range(-0.65, 0.65);
                    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let origin = kw_rect.center() + slash_dir * (kw_rect.width().max(28.0) * t);
                    let spd = self.particles.range(48.0, 108.0);
                    let spread = self.particles.range(-0.55, 0.55);
                    let vdir = (perp * side * 0.65 + slash_dir * spread).normalized();
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 232, 168),
                        1 => Color32::from_rgb(218, 238, 252),
                        _ => Color32::from_rgb(242, 88, 118),
                    };
                    let p = Particle {
                        pos: pos2(origin.x, origin.y.clamp(bar.top() + 16.0, bar.bottom() - 4.0)),
                        vel: vdir * spd,
                        accel: vec2(0.0, 52.0),
                        age: 0.0,
                        life: self.particles.range(0.28, 0.54),
                        size: self.particles.range(5.0, 9.5),
                        color,
                        shape: ParticleShape::SlashSpark,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Smoke => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..18 {
                    let is_mote = i % 3 == 0;
                    let pos = if i < 10 {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 8.0, kw_rect.right() + 8.0).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            self.particles.range(kw_rect.top(), kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(4.0, 13.0), self.particles.range(-9.0, -3.5)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 1.85),
                        size: if is_mote { self.particles.range(1.0, 1.9) } else { self.particles.range(3.8, 6.2) },
                        color: if is_mote { Color32::from_rgb(206, 212, 224) } else { Color32::from_rgb(174, 178, 196) },
                        shape: if is_mote { ParticleShape::Dust } else { ParticleShape::SmokePlume },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_mote { 2.4 } else { 0.0 },
                        sway: self.particles.range(6.0, 12.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Fortune => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..18 {
                    let is_wide = i >= 10;
                    let is_glint = i % 3 == 0;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0),
                            self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom()).max(spawn_bounds.top()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-13.0, -5.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if is_glint { self.particles.range(2.2, 3.8) } else if i % 5 == 0 { self.particles.range(2.4, 3.4) } else { self.particles.range(1.2, 2.1) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 232, 128) } else { Color32::from_rgb(246, 192, 62) },
                        shape: if is_glint { ParticleShape::Sparkle4 } else if i % 5 == 0 { ParticleShape::CoinQuad } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 7.5 } else { 4.2 },
                        sway: 6.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Halo => {
                for i in 0usize..18 {
                    let is_wide = i >= 10;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                    } else {
                        pos2(
                            kw_rect.center().x + self.particles.range(-kw_rect.width() * 0.55, kw_rect.width() * 0.55),
                            kw_rect.top() - self.particles.range(2.0, 8.0),
                        )
                    };
                    let is_glint = i % 3 == 0;
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-14.0, -6.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if is_glint { self.particles.range(2.0, 3.2) } else { self.particles.range(1.1, 2.0) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 250, 228) } else { Color32::from_rgb(255, 226, 148) },
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.0,
                        sway: self.particles.range(5.0, 10.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Arcane => {
                for i in 0usize..20 {
                    let is_wide = i >= 12;
                    let ang = (i as f32 / 12.0) * std::f32::consts::TAU + self.particles.range(-0.15, 0.15);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
                    let (pos, vel) = if is_wide {
                        (
                            full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                            vec2(self.particles.range(-6.0, 6.0), self.particles.range(-8.0, -2.0)),
                        )
                    } else {
                        let r0 = self.particles.range(8.0, 18.0);
                        (
                            gap_c + rad * r0,
                            tang * self.particles.range(12.0, 22.0) + rad * self.particles.range(4.0, 10.0) + vec2(0.0, -4.0),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel,
                        accel: vec2(0.0, -3.5),
                        age: 0.0,
                        life: self.particles.range(0.80, 1.40),
                        size: if i % 3 == 0 { self.particles.range(2.2, 3.4) } else { self.particles.range(1.2, 2.0) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(232, 162, 255) } else { Color32::from_rgb(255, 214, 255) },
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.2,
                        sway: 8.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sunset => {
                for i in 0..18 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 24.0);
                    let y = self.particles.range(bar.top() - 3.0, bar.bottom() + 3.0);
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 224, 134),
                        1 => Color32::from_rgb(255, 166, 98),
                        _ => Color32::from_rgb(255, 138, 152),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(5.0, 12.0), self.particles.range(-7.0, -2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 1.9),
                        size: self.particles.range(1.2, 2.4),
                        color,
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 4.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::City => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0..16 {
                    let depth = (i % 3) as f32;
                    let size = 1.9 + depth * 1.1;
                    let parallax = 3.5 + depth * 3.8;
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 194, 102),
                        1 => Color32::from_rgb(98, 214, 255),
                        _ => Color32::from_rgb(255, 152, 188),
                    };
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                        vel: vec2(parallax, self.particles.range(-1.8, 1.8)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.25, 2.15),
                        size,
                        color,
                        shape: ParticleShape::Bokeh,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.2,
                        sway: 1.8,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Portal => {
                for i in 0usize..16 {
                    let ang = (i as f32 / 16.0) * std::f32::consts::TAU + self.particles.range(-0.12, 0.12);
                    let r = self.particles.range(16.0, 28.0);
                    let rad = vec2(ang.cos(), ang.sin() * 0.68);
                    let tang = vec2(-ang.sin(), ang.cos() * 0.68);
                    let p = Particle {
                        pos: gap_c + rad * r,
                        vel: -rad * 26.0 + tang * 32.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(2.2, 4.0),
                        color: if i.is_multiple_of(2) { Color32::from_rgb(104, 240, 255) } else { Color32::from_rgb(184, 118, 255) },
                        shape: ParticleShape::PortalSpark,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
                for i in 0..8 {
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                        vel: vec2(self.particles.range(-8.0, 8.0), self.particles.range(-4.0, 4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.45),
                        size: self.particles.range(1.2, 2.4),
                        color: if i % 2 == 0 { Color32::from_rgb(104, 232, 255) } else { Color32::from_rgb(184, 132, 255) },
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Toxic => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 6.0));
                for i in 0usize..16 {
                    let is_wide = i >= 10;
                    let is_mote = i >= 12;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0),
                            self.particles.range(kw_rect.bottom() - 4.0, kw_rect.bottom() + 2.0).min(spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-4.0, 4.0), if is_mote { self.particles.range(-10.0, -4.0) } else { self.particles.range(-20.0, -11.0) }),
                        accel: vec2(0.0, if is_mote { 0.0 } else { -3.0 }),
                        age: 0.0,
                        life: self.particles.range(0.85, 1.35),
                        size: if is_mote { self.particles.range(1.2, 2.0) } else { self.particles.range(2.2, 3.8) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(168, 255, 62) } else { Color32::from_rgb(112, 242, 46) },
                        shape: if is_mote { ParticleShape::Dust } else { ParticleShape::AcidBubble },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_mote { 4.2 } else { 0.0 },
                        sway: self.particles.range(7.0, 14.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Party => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0..22 {
                    let is_glint = i % 5 == 0;
                    let lane_u = (i as f32 + self.particles.range(0.1, 0.9)) / 22.0;
                    let x = spawn_bounds.left() + spawn_bounds.width() * lane_u;
                    let y = self.particles.range(spawn_bounds.top(), spawn_bounds.center().y + 6.0);
                    let color = match i % 5 {
                        0 => Color32::from_rgb(255, 96, 198),
                        1 => Color32::from_rgb(76, 236, 255),
                        2 => Color32::from_rgb(255, 218, 76),
                        3 => Color32::from_rgb(148, 255, 118),
                        _ => Color32::from_rgb(198, 134, 255),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-10.0, 10.0), self.particles.range(-12.0, 8.0)),
                        accel: vec2(0.0, 18.0),
                        age: 0.0,
                        life: self.particles.range(1.05, 1.75),
                        size: if is_glint { self.particles.range(2.2, 3.6) } else { self.particles.range(2.6, 4.0) },
                        color: if is_glint { Color32::WHITE } else { color },
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Confetti },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 8.0 } else { 0.0 },
                        sway: if is_glint { 0.0 } else { self.particles.range(10.0, 18.0) },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Blackhole => {
                for i in 0usize..26 {
                    let ang = (i as f32 / 26.0) * std::f32::consts::TAU + self.particles.range(-0.18, 0.18);
                    let r = if i < 18 {
                        self.particles.range(20.0, 48.0)
                    } else {
                        self.particles.range(48.0, 78.0)
                    };
                    let rad = vec2(ang.cos(), ang.sin() * 0.55);
                    let tang = vec2(-ang.sin(), ang.cos() * 0.55);
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 224, 152),
                        1 => Color32::from_rgb(218, 178, 255),
                        _ => Color32::from_rgb(255, 168, 92),
                    };
                    let p = Particle {
                        pos: gap_c + rad * r,
                        vel: -rad * 32.0 + tang * 42.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.65, 1.25),
                        size: self.particles.range(2.2, 4.0),
                        color,
                        shape: ParticleShape::BlackholeStreak,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
                for _ in 0..8 {
                    let pos = full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 6.0);
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(8.0, 22.0), self.particles.range(-2.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.9, 1.5),
                        size: self.particles.range(1.2, 2.4),
                        color: Color32::from_rgb(214, 188, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Phoenix => {
                for i in 0usize..22 {
                    let is_wide = i >= 12;
                    let is_feather = i % 4 == 0 && !is_wide;
                    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let (pos, vel) = if is_wide {
                        (
                            full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                            vec2(self.particles.range(-8.0, 8.0), self.particles.range(-20.0, -9.0)),
                        )
                    } else {
                        (
                            gap_c + vec2(side * self.particles.range(8.0, 26.0), self.particles.range(-5.0, 4.0)),
                            vec2(side * self.particles.range(10.0, 24.0), self.particles.range(-26.0, -12.0)),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel,
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: if is_feather { self.particles.range(2.6, 3.8) } else { self.particles.range(1.2, 2.3) },
                        color: if is_feather { Color32::from_rgb(255, 162, 54) } else { Color32::from_rgb(255, 224, 112) },
                        shape: if is_feather { ParticleShape::Petal } else { ParticleShape::Ember },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 10.0,
                        sway: 12.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Firework => {
                // Two-stage chrysanthemum starburst offset into open right-center bar space.
                let origin = pos2(bar.left() + bar.width() * 0.68, bar.center().y);
                for i in 0usize..24 {
                    let ang = (i as f32 / 24.0) * std::f32::consts::TAU + self.particles.range(-0.08, 0.08);
                    let spd = self.particles.range(24.0, 54.0);
                    let color = match i % 4 {
                        0 => Color32::from_rgb(255, 224, 108),
                        1 => Color32::from_rgb(92, 240, 255),
                        2 => Color32::from_rgb(255, 108, 206),
                        _ => Color32::from_rgb(122, 255, 174),
                    };
                    let p = Particle {
                        pos: origin,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.52 - 4.0),
                        accel: vec2(-ang.cos() * spd * 0.65, 32.0),
                        age: 0.0,
                        life: self.particles.range(0.45, 0.78),
                        size: self.particles.range(1.8, 3.0),
                        color,
                        shape: ParticleShape::FireworkSpark,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Butterfly => {
                for i in 0usize..20 {
                    let is_wide = i >= 10;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                    } else {
                        kw_rect.center() + vec2(self.particles.range(-18.0, 18.0), self.particles.range(-10.0, 4.0))
                    };
                    let color = match i % 3 {
                        0 => Color32::from_rgb(138, 244, 238),
                        1 => Color32::from_rgb(222, 198, 255),
                        _ => Color32::from_rgb(255, 196, 224),
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-8.0, 12.0), self.particles.range(-11.0, -3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if i % 3 == 0 { self.particles.range(2.2, 3.4) } else { self.particles.range(1.1, 2.0) },
                        color,
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.5,
                        sway: self.particles.range(10.0, 18.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Vinyl => {
                for i in 0usize..16 {
                    let is_note = i % 2 == 0;
                    let pos = if i < 8 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 6.0)
                    } else {
                        let origin = if self.particles.next_f32() < 0.72 { gap_c } else { kw_rect.center() };
                        origin + vec2(self.particles.range(-16.0, 16.0), self.particles.range(-6.0, 6.0))
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-5.0, 7.0), self.particles.range(-14.0, -7.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.0, 1.75),
                        size: if is_note { self.particles.range(3.2, 4.6) } else { self.particles.range(1.2, 2.2) },
                        color: if is_note { Color32::from_rgb(255, 224, 178) } else { Color32::from_rgb(244, 174, 138) },
                        shape: if is_note { ParticleShape::Note } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_note { 0.0 } else { 4.2 },
                        sway: 10.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Compass => {
                for i in 0usize..18 {
                    let ang = (i as f32 / 18.0) * std::f32::consts::TAU;
                    let spd = self.particles.range(10.0, 26.0);
                    let pos = if i < 8 {
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 6.0)
                    } else {
                        gap_c + vec2(ang.cos(), ang.sin()) * 8.0
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(ang.cos() * spd * 0.65, ang.sin() * spd * 0.45),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.75, 1.3),
                        size: if i % 3 == 0 { self.particles.range(2.2, 3.6) } else { self.particles.range(1.1, 1.9) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 232, 152) } else { Color32::from_rgb(236, 108, 92) },
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: ang,
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Euphoria => {
                for i in 0usize..24 {
                    let pos = full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 5.0);
                    let color = match i % 4 {
                        0 => Color32::from_rgb(255, 242, 206),
                        1 => Color32::from_rgb(255, 192, 168),
                        2 => Color32::from_rgb(198, 212, 255),
                        _ => Color32::from_rgb(255, 224, 142),
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-8.0, 10.0), self.particles.range(-18.0, -7.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.90, 1.55),
                        size: if i % 2 == 0 { self.particles.range(2.4, 4.0) } else { self.particles.range(2.0, 3.8) },
                        color,
                        shape: if i % 2 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Bokeh },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.2,
                        sway: 8.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Chains => {
                // White-amber friction sparks flaking off the taut chain links.
                for i in 0usize..18 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let p = Particle {
                        pos: pos2(x, kw_rect.bottom() + 1.0),
                        vel: vec2(side * self.particles.range(24.0, 74.0), self.particles.range(-36.0, -10.0)),
                        accel: vec2(0.0, 96.0),
                        age: 0.0,
                        life: self.particles.range(0.28, 0.56),
                        size: self.particles.range(4.0, 7.5),
                        color: if i % 3 == 0 { Color32::WHITE } else { Color32::from_rgb(255, 196, 108) },
                        shape: ParticleShape::SlashSpark,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Mercury => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0..14 {
                    let is_glint = i >= 10;
                    let pos = if is_glint {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(self.particles.range(kw_rect.left(), kw_rect.right()), kw_rect.bottom().min(spawn_bounds.bottom()))
                    };
                    let p = Particle {
                        pos,
                        vel: if is_glint {
                            vec2(self.particles.range(-4.0, 4.0), self.particles.range(-3.0, 3.0))
                        } else {
                            vec2(self.particles.range(-6.0, 6.0), self.particles.range(6.0, 14.0))
                        },
                        accel: if is_glint { Vec2::ZERO } else { vec2(0.0, 18.0) },
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: if is_glint { self.particles.range(1.8, 2.8) } else { self.particles.range(1.9, 3.1) },
                        color: if is_glint { Color32::from_rgb(240, 248, 255) } else { Color32::from_rgb(212, 224, 244) },
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Droplet },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 5.5 } else { 0.0 },
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Code => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 10.0));
                for i in 0usize..18 {
                    let is_wide = i >= 8;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0),
                            self.particles.range(kw_rect.top(), kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(0.0, self.particles.range(12.0, 28.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(1.7, 2.6),
                        color: if i % 3 == 0 { Color32::from_rgb(216, 255, 236) } else { Color32::from_rgb(66, 236, 152) },
                        shape: ParticleShape::Pixel,
                        phase: 0.0,
                        twinkle: 8.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Forest => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..20 {
                    let is_leaf = i % 4 == 0;
                    let is_glint = i % 5 == 1;
                    let pos = full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0);
                    let color = if is_leaf {
                        Color32::from_rgb(104, 212, 134)
                    } else if i.is_multiple_of(2) {
                        Color32::from_rgb(218, 255, 126)
                    } else {
                        Color32::from_rgb(122, 242, 148)
                    };
                    let p = Particle {
                        pos,
                        vel: if is_leaf {
                            vec2(self.particles.range(-4.0, 9.0), self.particles.range(3.5, 8.5))
                        } else {
                            vec2(self.particles.range(-5.0, 5.0), self.particles.range(-8.0, 3.0))
                        },
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.2, 2.1),
                        size: if is_leaf { self.particles.range(2.2, 3.4) } else if is_glint { self.particles.range(2.0, 3.0) } else { self.particles.range(1.3, 2.3) },
                        color,
                        shape: if is_leaf { ParticleShape::Petal } else if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_leaf { 0.0 } else { self.particles.range(3.8, 7.0) },
                        sway: if is_leaf { 14.0 } else { 9.0 },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Ink => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let tip = pos2(kw_rect.right() + 4.0, kw_rect.center().y.clamp(spawn_bounds.top(), spawn_bounds.bottom()));
                for i in 0usize..18 {
                    let is_wide = i >= 12;
                    let ang = self.particles.range(-1.1, 1.1);
                    let spd = self.particles.range(20.0, 56.0);
                    let gold = i % 3 == 0;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        tip + vec2(self.particles.range(-8.0, 2.0), self.particles.range(-4.0, 4.0))
                    };
                    let vel = if is_wide {
                        vec2(self.particles.range(-5.0, 8.0), self.particles.range(-4.0, 4.0))
                    } else {
                        vec2(ang.cos() * spd, ang.sin() * spd * 0.55)
                    };
                    let p = Particle {
                        pos,
                        vel,
                        accel: if is_wide { Vec2::ZERO } else { vec2(-ang.cos() * spd * 0.85, 10.0) },
                        age: 0.0,
                        life: self.particles.range(0.70, 1.25),
                        size: self.particles.range(1.4, 2.9),
                        color: if gold { Color32::from_rgb(236, 198, 104) } else { Color32::from_rgb(44, 38, 92) },
                        shape: ParticleShape::InkSplatter,
                        phase: 0.0,
                        twinkle: if gold { 0.0 } else { 2.0 },
                        sway: 2.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Velvet => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..18 {
                    let is_glint = i % 3 == 0;
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 224, 162),
                        1 => Color32::from_rgb(248, 198, 222),
                        _ => Color32::from_rgb(255, 236, 206),
                    };
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-5.0, 1.5)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.05, 1.85),
                        size: if is_glint { self.particles.range(2.0, 3.2) } else { self.particles.range(1.1, 2.0) },
                        color,
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 6.0 } else { 3.2 },
                        sway: 4.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sandstorm => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 10.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for i in 0usize..22 {
                    let is_grit = i % 3 == 0;
                    let color = match i % 3 {
                        0 => Color32::from_rgb(252, 212, 134),
                        1 => Color32::from_rgb(236, 166, 92),
                        _ => Color32::from_rgb(212, 128, 68),
                    };
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 10.0, 2.0),
                        vel: vec2(self.particles.range(92.0, 158.0), self.particles.range(-12.0, 4.0)),
                        accel: vec2(10.0, 0.0),
                        age: 0.0,
                        life: self.particles.range(0.42, 0.78),
                        size: if is_grit { self.particles.range(1.0, 1.9) } else { self.particles.range(5.0, 9.0) },
                        color,
                        shape: if is_grit { ParticleShape::Dust } else { ParticleShape::WindFleck },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_grit { 3.5 } else { 0.0 },
                        sway: if is_grit { 3.0 } else { 0.0 },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sleep => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 14.0, bar.top() + 18.0), pos2(bar.right() - 24.0, bar.bottom() - 10.0));
                for i in 0usize..12 {
                    let is_z = i == 0 || i == 5 || i == 9;
                    let pos = if i < 7 {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 14.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 10.0).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            self.particles.range(kw_rect.top() + 1.0, kw_rect.bottom()).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(1.5, 4.5), self.particles.range(-8.0, -3.5)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.25, 2.0),
                        size: if is_z { self.particles.range(2.6, 3.6) } else { self.particles.range(1.8, 3.0) },
                        color: if is_z { Color32::from_rgb(228, 224, 252) } else { Color32::from_rgb(246, 220, 184) },
                        shape: if is_z { ParticleShape::SleepZ } else { ParticleShape::Bokeh },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.0,
                        sway: 5.5,
                    };
                    self.particles.spawn(p);
                }
            }
        }
    }

    fn spawn_ambient_for(&mut self, layer_idx: (bool, usize), bar: Rect, fx_clip: Rect) {
        let Some(active) = (if layer_idx.0 {
            self.active.get(layer_idx.1)
        } else {
            self.page_layers.get(layer_idx.1).map(|l| &l.fx)
        }) else {
            return;
        };
        let is_retained = !layer_idx.0;
        match active.kind {
            EffectKind::Stars => {
                let pos = full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 14.0, 8.0);
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-2.0, 1.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.9, 1.6),
                    size: self.particles.range(2.2, 4.2),
                    color: Color32::from_rgb(255, 242, 198),
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 6.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Heart => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let side = if self.particles.next_f32() < 0.5 { -1.0 } else { 1.0 };
                    let x = r.center().x + side * (r.width() * 0.48 + self.particles.range(4.0, 14.0));
                    let y = r.center().y + self.particles.range(-6.0, 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(side * self.particles.range(5.0, 14.0), self.particles.range(-15.0, -8.0)),
                        accel: vec2(0.0, -2.0),
                        age: 0.0,
                        life: self.particles.range(0.85, 1.35),
                        size: self.particles.range(2.5, 4.4),
                        color: theme::with_alpha(Color32::from_rgb(255, 142, 190), 0.84),
                        shape: ParticleShape::Heart,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: self.particles.range(7.0, 12.0),
                    };
                    self.particles.spawn(p);
                }
                let is_glint = self.particles.next_f32() < 0.45;
                let p_wide = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, bar, 16.0, 4.0),
                    vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-9.0, -4.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.8, 1.35),
                    size: if is_glint { self.particles.range(1.8, 2.9) } else { self.particles.range(1.2, 2.2) },
                    color: theme::with_alpha(Color32::from_rgb(255, 174, 208), 0.75),
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 4.0,
                    sway: 0.0,
                };
                self.particles.spawn(p_wide);
            }
            EffectKind::Sun => {
                if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    let ang = self.particles.range(-std::f32::consts::PI * 0.90, -std::f32::consts::PI * 0.10);
                    let dist = self.particles.range(12.0, 28.0);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * dist,
                        vel: vec2(ang.cos() * 14.0, ang.sin() * 12.0 - 4.0),
                        accel: vec2(0.0, -2.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: self.particles.range(2.2, 3.8),
                        color: Color32::from_rgb(255, 224, 130),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 7.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
                let p_wide = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 14.0, 6.0),
                    vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-8.0, -2.0)),
                    accel: vec2(0.0, -1.5),
                    age: 0.0,
                    life: self.particles.range(0.9, 1.5),
                    size: self.particles.range(1.6, 3.0),
                    color: theme::with_alpha(Color32::from_rgb(255, 226, 146), 0.78),
                    shape: if self.particles.next_f32() < 0.45 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 5.5,
                    sway: 0.0,
                };
                self.particles.spawn(p_wide);
            }
            EffectKind::Wave => {
                let x = full_bar_ambient_x(&mut self.particles, bar, 12.0, 28.0);
                let y = bar.bottom() - self.particles.range(6.0, 14.0);
                let p = Particle {
                    pos: pos2(x, y),
                    vel: vec2(self.particles.range(-5.0, 10.0), self.particles.range(-12.0, -5.0)),
                    accel: vec2(0.0, 5.0),
                    age: 0.0,
                    life: self.particles.range(0.55, 0.95),
                    size: self.particles.range(1.0, 1.9),
                    color: Color32::from_rgb(184, 248, 255),
                    shape: ParticleShape::Dot,
                    phase: 0.0,
                    twinkle: 4.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Fire => {
                let wide = self.particles.next_f32() < 0.60;
                let pos = if wide {
                    pos2(
                        full_bar_ambient_x(&mut self.particles, bar, 14.0, 26.0),
                        bar.bottom() - self.particles.range(5.0, 12.0),
                    )
                } else if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    pos2(self.particles.range(r.left(), r.right()), r.bottom().min(bar.bottom() - 4.0))
                } else {
                    return;
                };
                let p = Particle {
                    pos: pos2(pos.x, pos.y.max(bar.top() + 18.0)),
                    vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(-25.0, -13.0)),
                    accel: vec2(0.0, -5.0),
                    age: 0.0,
                    life: self.particles.range(0.65, 1.15),
                    size: self.particles.range(1.0, 2.0),
                    color: Color32::from_rgb(255, 224, 112),
                    shape: ParticleShape::Ember,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 12.0,
                    sway: 18.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Rain => {
                for layer in 0..4 {
                    let (speed_y, len, alpha) = match layer {
                        0 => (self.particles.range(48.0, 60.0), self.particles.range(5.4, 7.0), 0.58),
                        1 => (self.particles.range(66.0, 80.0), self.particles.range(7.2, 9.0), 0.82),
                        2 => (self.particles.range(86.0, 102.0), self.particles.range(9.4, 12.0), 1.0),
                        _ => (self.particles.range(58.0, 76.0), self.particles.range(6.4, 8.4), 0.72),
                    };
                    let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 24.0);
                    let p = Particle {
                        pos: pos2(x, bar.top() + 16.0),
                        vel: vec2(-speed_y * 0.26, speed_y),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.50, 0.86),
                        size: len,
                        color: theme::with_alpha(Color32::from_rgb(206, 236, 255), alpha),
                        shape: ParticleShape::Raindrop,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Snow => {
                let crystal = self.particles.next_f32() < 0.25;
                let x = full_bar_ambient_x(&mut self.particles, bar, 10.0, 26.0);
                let p = Particle {
                    pos: pos2(x, bar.top() + 16.0),
                    vel: vec2(self.particles.range(-2.0, 2.0), if crystal { self.particles.range(13.0, 19.0) } else { self.particles.range(9.0, 16.0) }),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.25, 2.1),
                    size: if crystal { self.particles.range(3.0, 4.0) } else { self.particles.range(1.2, 2.3) },
                    color: theme::with_alpha(Color32::from_rgb(232, 246, 255), if crystal { 0.86 } else { 0.68 }),
                    shape: if crystal { ParticleShape::Snowflake6 } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.5,
                    sway: self.particles.range(10.0, 18.0),
                };
                self.particles.spawn(p);
            }
            EffectKind::Moon => {
                let ang = self.particles.range(0.0, std::f32::consts::TAU);
                let is_wide = self.particles.next_f32() < 0.58;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(ang.cos(), ang.sin()) * self.particles.range(10.0, 22.0)
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                };
                let is_star = self.particles.next_f32() < 0.35;
                let p = Particle {
                    pos,
                    vel: vec2(ang.cos() * 3.0, ang.sin() * 2.5 - 1.2),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.95, 1.65),
                    size: if is_star { self.particles.range(2.0, 3.0) } else { self.particles.range(1.1, 2.0) },
                    color: if is_star { Color32::from_rgb(240, 238, 255) } else { Color32::from_rgb(206, 200, 255) },
                    shape: if is_star { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 4.2,
                    sway: 3.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Crown => {
                let is_wide = self.particles.next_f32() < 0.55;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(self.particles.range(-16.0, 16.0), self.particles.range(-10.0, 8.0))
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                };
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-7.0, -2.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.8, 1.4),
                    size: self.particles.range(2.0, 3.4),
                    color: Color32::from_rgb(255, 234, 168),
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 6.5,
                    sway: 2.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Crimson => {
                let wide = self.particles.next_f32() < 0.48;
                let pos = if wide {
                    pos2(
                        full_bar_ambient_x(&mut self.particles, bar, 14.0, 26.0),
                        self.particles.range(bar.top() + 18.0, bar.center().y + 6.0),
                    )
                } else if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    pos2(self.particles.range(r.left(), r.right()), r.bottom().clamp(bar.top() + 18.0, bar.bottom() - 6.0))
                } else {
                    return;
                };
                let p = Particle {
                    pos,
                    vel: vec2(0.0, self.particles.range(9.0, 16.0)),
                    accel: vec2(0.0, 11.0),
                    age: 0.0,
                    life: self.particles.range(0.75, 1.25),
                    size: self.particles.range(1.9, 2.9),
                    color: Color32::from_rgb(214, 28, 54),
                    shape: ParticleShape::Droplet,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Aurora => {
                let x = full_bar_ambient_x(&mut self.particles, bar, 12.0, 24.0);
                let c = aurora_palette(self.particles.next_f32());
                let p = Particle {
                    pos: pos2(x, bar.bottom() - self.particles.range(4.0, 12.0)),
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-10.0, -4.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.2, 2.0),
                    size: self.particles.range(1.6, 3.2),
                    color: c,
                    shape: ParticleShape::Bokeh,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.5,
                    sway: 12.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Ghost => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                    let is_wide = self.particles.next_f32() < 0.55;
                    let is_mote = self.particles.next_f32() < 0.42;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(r.left(), r.right()).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            r.center().y.clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(4.0, 11.0), self.particles.range(-8.0, -2.5)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.55),
                        size: if is_mote { self.particles.range(1.1, 2.0) } else { self.particles.range(2.8, 4.8) },
                        color: if is_mote { Color32::from_rgb(198, 236, 248) } else { Color32::from_rgb(176, 208, 224) },
                        shape: if is_mote { ParticleShape::Dot } else { ParticleShape::WispyMist },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_mote { 4.0 } else { 1.5 },
                        sway: 5.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wind => {
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, bar, 6.0, -2.0),
                    vel: vec2(self.particles.range(54.0, 86.0), self.particles.range(-4.0, 4.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.55, 0.95),
                    size: self.particles.range(5.5, 9.5),
                    color: Color32::from_rgb(206, 244, 252),
                    shape: ParticleShape::WindFleck,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Time => {
                let is_wide = self.particles.next_f32() < 0.58;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(self.particles.range(-14.0, 14.0), self.particles.range(-10.0, -2.0))
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                };
                let is_glint = self.particles.next_f32() < 0.25;
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(5.0, 11.0)),
                    accel: vec2(0.0, 2.5),
                    age: 0.0,
                    life: self.particles.range(0.85, 1.45),
                    size: if is_glint { self.particles.range(1.8, 2.8) } else { self.particles.range(1.0, 1.8) },
                    color: Color32::from_rgb(252, 224, 152),
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 4.8,
                    sway: 2.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Bloom => {
                let is_pollen = self.particles.next_f32() < 0.35;
                let pos = full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0);
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-5.0, 12.0), if is_pollen { self.particles.range(-5.0, 4.0) } else { self.particles.range(6.0, 12.0) }),
                    accel: vec2(0.0, if is_pollen { -1.0 } else { 2.0 }),
                    age: 0.0,
                    life: self.particles.range(1.05, 1.75),
                    size: if is_pollen { self.particles.range(1.2, 2.1) } else { self.particles.range(2.2, 3.6) },
                    color: if is_pollen { Color32::from_rgb(255, 234, 174) } else { Color32::from_rgb(255, 178, 212) },
                    shape: if is_pollen { ParticleShape::Dust } else { ParticleShape::Petal },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_pollen { 4.2 } else { 0.0 },
                    sway: if is_pollen { 8.0 } else { 16.0 },
                };
                self.particles.spawn(p);
            }
            EffectKind::Abyss => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                    let is_wide = self.particles.next_f32() < 0.55;
                    let is_bio = self.particles.next_f32() < 0.45;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(
                            self.particles.range(r.left(), r.right()).clamp(spawn_bounds.left(), spawn_bounds.right()),
                            r.bottom().clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                        )
                    };
                    let p = Particle {
                        pos,
                        vel: if is_bio {
                            vec2(self.particles.range(-2.5, 2.5), self.particles.range(-9.0, -3.5))
                        } else {
                            vec2(0.0, self.particles.range(6.0, 11.0))
                        },
                        accel: if is_bio { vec2(0.0, -1.5) } else { vec2(0.0, 12.0) },
                        age: 0.0,
                        life: self.particles.range(0.8, 1.4),
                        size: if is_bio { self.particles.range(1.2, 2.1) } else { self.particles.range(1.0, 1.8) },
                        color: if is_bio { Color32::from_rgb(118, 224, 248) } else { Color32::from_rgb(138, 124, 242) },
                        shape: if is_bio { ParticleShape::Dot } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_bio { 4.8 } else { 3.5 },
                        sway: if is_bio { 4.5 } else { 0.0 },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Galaxy => {
                let pos = full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 8.0, 5.0);
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-1.5, 1.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.9, 1.6),
                    size: self.particles.range(1.4, 2.8),
                    color: Color32::from_rgb(206, 214, 255),
                    shape: if self.particles.next_f32() < 0.35 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 5.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Speed => {
                let p = Particle {
                    pos: pos2(bar.left() + 12.0, self.particles.range(bar.top() + 16.0, bar.bottom() - 6.0)),
                    vel: vec2(self.particles.range(155.0, 235.0), 0.0),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.32, 0.58),
                    size: self.particles.range(11.0, 18.0),
                    color: if self.particles.next_f32() < 0.35 { Color32::from_rgb(238, 252, 255) } else { Color32::from_rgb(88, 224, 255) },
                    shape: ParticleShape::SpeedNeedle,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Smoke => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_mote = self.particles.next_f32() < 0.38;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: vec2(self.particles.range(4.0, 12.0), self.particles.range(-8.5, -3.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.8),
                    size: if is_mote { self.particles.range(1.0, 1.9) } else { self.particles.range(3.8, 6.2) },
                    color: if is_mote { Color32::from_rgb(206, 212, 224) } else { Color32::from_rgb(174, 178, 196) },
                    shape: if is_mote { ParticleShape::Dust } else { ParticleShape::SmokePlume },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_mote { 2.4 } else { 0.0 },
                    sway: 8.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Fortune => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                    let is_wide = self.particles.next_f32() < 0.55;
                    let roll = self.particles.next_f32();
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(self.particles.range(r.left(), r.right()), r.bottom().min(spawn_bounds.bottom()))
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-12.0, -5.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.55),
                        size: if roll < 0.38 { self.particles.range(2.0, 3.4) } else if roll < 0.58 { self.particles.range(2.2, 3.2) } else { self.particles.range(1.1, 1.9) },
                        color: Color32::from_rgb(255, 228, 122),
                        shape: if roll < 0.38 { ParticleShape::Sparkle4 } else if roll < 0.58 { ParticleShape::CoinQuad } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if roll < 0.38 { 7.0 } else { 3.5 },
                        sway: 6.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Halo => {
                let is_wide = self.particles.next_f32() < 0.55;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(self.particles.range(-16.0, 16.0), -6.0)
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                };
                let is_glint = self.particles.next_f32() < 0.35;
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-13.0, -6.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.95, 1.55),
                    size: if is_glint { self.particles.range(2.0, 3.0) } else { self.particles.range(1.1, 2.0) },
                    color: Color32::from_rgb(255, 244, 198),
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 4.5,
                    sway: 7.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Arcane => {
                let is_wide = self.particles.next_f32() < 0.52;
                let ang = self.particles.range(0.0, std::f32::consts::TAU);
                let (pos, vel) = if is_wide {
                    (
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                        vec2(self.particles.range(-5.0, 5.0), self.particles.range(-8.0, -2.0)),
                    )
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
                    (
                        c + rad * self.particles.range(10.0, 18.0),
                        tang * 16.0 + rad * 6.0 + vec2(0.0, -4.0),
                    )
                } else {
                    (
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                        vec2(self.particles.range(-5.0, 5.0), self.particles.range(-8.0, -2.0)),
                    )
                };
                let p = Particle {
                    pos,
                    vel,
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.75, 1.30),
                    size: self.particles.range(1.8, 3.0),
                    color: Color32::from_rgb(232, 162, 255),
                    shape: ParticleShape::Sparkle4,
                    phase: ang,
                    twinkle: 6.0,
                    sway: 7.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Sunset => {
                let p = Particle {
                    pos: pos2(full_bar_ambient_x(&mut self.particles, bar, 8.0, 24.0), bar.bottom() - 2.0),
                    vel: vec2(self.particles.range(5.0, 11.0), self.particles.range(-6.0, -2.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.8),
                    size: self.particles.range(1.2, 2.2),
                    color: Color32::from_rgb(255, 206, 122),
                    shape: ParticleShape::Dust,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 3.5,
                    sway: 4.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::City => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                for _ in 0..2 {
                    let depth = self.particles.next_f32();
                    let color = if depth < 0.35 {
                        Color32::from_rgb(255, 194, 102)
                    } else if depth < 0.72 {
                        Color32::from_rgb(98, 214, 255)
                    } else {
                        Color32::from_rgb(255, 152, 188)
                    };
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                        vel: vec2(self.particles.range(-5.0, 9.0), self.particles.range(-1.6, 1.6)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.3, 2.2),
                        size: 1.8 + depth * 2.1,
                        color,
                        shape: ParticleShape::Bokeh,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.0,
                        sway: 1.8,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Portal => {
                let is_wide = self.particles.next_f32() < 0.40;
                if is_wide {
                    let p = Particle {
                        pos: full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 14.0, 6.0),
                        vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(-3.0, 3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.40),
                        size: self.particles.range(1.2, 2.2),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(104, 232, 255) } else { Color32::from_rgb(184, 132, 255) },
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let r = self.particles.range(16.0, 26.0);
                    let rad = vec2(ang.cos(), ang.sin() * 0.68);
                    let tang = vec2(-ang.sin(), ang.cos() * 0.68);
                    let p = Particle {
                        pos: c + rad * r,
                        vel: -rad * 24.0 + tang * 30.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.60, 1.0),
                        size: self.particles.range(2.2, 3.6),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(104, 240, 255) } else { Color32::from_rgb(184, 118, 255) },
                        shape: ParticleShape::PortalSpark,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Toxic => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 6.0));
                    let is_wide = self.particles.next_f32() < 0.55;
                    let is_mote = is_wide && self.particles.next_f32() < 0.45;
                    let pos = if is_wide {
                        full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0)
                    } else {
                        pos2(self.particles.range(r.left(), r.right()), r.bottom().min(spawn_bounds.bottom()))
                    };
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(-3.0, 3.0), if is_mote { self.particles.range(-9.0, -3.5) } else { self.particles.range(-20.0, -11.0) }),
                        accel: vec2(0.0, if is_mote { 0.0 } else { -3.0 }),
                        age: 0.0,
                        life: self.particles.range(0.85, 1.35),
                        size: if is_mote { self.particles.range(1.2, 2.0) } else { self.particles.range(2.2, 3.6) },
                        color: if is_mote { Color32::from_rgb(198, 255, 92) } else { Color32::from_rgb(154, 252, 58) },
                        shape: if is_mote { ParticleShape::Dust } else { ParticleShape::AcidBubble },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_mote { 4.2 } else { 0.0 },
                        sway: 9.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Party => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_glint = self.particles.next_f32() < 0.25;
                let idx = (self.particles.next_f32() * 5.0) as usize;
                let color = match idx {
                    0 => Color32::from_rgb(255, 96, 198),
                    1 => Color32::from_rgb(76, 236, 255),
                    2 => Color32::from_rgb(255, 218, 76),
                    3 => Color32::from_rgb(148, 255, 118),
                    _ => Color32::from_rgb(198, 134, 255),
                };
                let p = Particle {
                    pos: pos2(full_bar_ambient_x(&mut self.particles, bar, 12.0, 24.0), spawn_bounds.top()),
                    vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(10.0, 20.0)),
                    accel: vec2(0.0, if is_glint { 0.0 } else { 8.0 }),
                    age: 0.0,
                    life: self.particles.range(1.05, 1.65),
                    size: if is_glint { self.particles.range(2.0, 3.2) } else { self.particles.range(2.6, 3.9) },
                    color: if is_glint { Color32::from_rgb(255, 248, 224) } else { color },
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Confetti },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_glint { 7.5 } else { 0.0 },
                    sway: if is_glint { 0.0 } else { self.particles.range(10.0, 18.0) },
                };
                self.particles.spawn(p);
            }
            EffectKind::Blackhole => {
                let is_wide = self.particles.next_f32() < 0.42;
                if is_wide {
                    let pos = full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 6.0);
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(14.0, 28.0), self.particles.range(-2.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.45),
                        size: self.particles.range(1.2, 2.2),
                        color: Color32::from_rgb(218, 186, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.2,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let r = self.particles.range(24.0, 52.0);
                    let rad = vec2(ang.cos(), ang.sin() * 0.55);
                    let tang = vec2(-ang.sin(), ang.cos() * 0.55);
                    let p = Particle {
                        pos: c + rad * r,
                        vel: -rad * 30.0 + tang * 40.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.6, 1.1),
                        size: self.particles.range(2.2, 3.8),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(255, 224, 152) } else { Color32::from_rgb(218, 178, 255) },
                        shape: ParticleShape::BlackholeStreak,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Phoenix => {
                let is_wide = self.particles.next_f32() < 0.55;
                let (pos, vel) = if is_wide {
                    (
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                        vec2(self.particles.range(-6.0, 6.0), self.particles.range(-19.0, -9.0)),
                    )
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    let side = if self.particles.next_f32() < 0.5 { 1.0 } else { -1.0 };
                    (
                        c + vec2(side * self.particles.range(8.0, 24.0), 3.0),
                        vec2(side * self.particles.range(8.0, 18.0), self.particles.range(-24.0, -13.0)),
                    )
                } else {
                    (
                        full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0),
                        vec2(self.particles.range(-6.0, 6.0), self.particles.range(-19.0, -9.0)),
                    )
                };
                let p = Particle {
                    pos,
                    vel,
                    accel: vec2(0.0, -4.0),
                    age: 0.0,
                    life: self.particles.range(0.65, 1.20),
                    size: self.particles.range(1.2, 2.2),
                    color: Color32::from_rgb(255, 214, 98),
                    shape: ParticleShape::Ember,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 10.0,
                    sway: 14.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Butterfly => {
                let is_wide = self.particles.next_f32() < 0.55;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(self.particles.range(-16.0, 16.0), self.particles.range(-8.0, 4.0))
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, bar, 14.0, 5.0)
                };
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-6.0, 8.0), self.particles.range(-10.0, -3.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.9, 1.5),
                    size: self.particles.range(1.4, 2.6),
                    color: Color32::from_rgb(174, 238, 246),
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 5.5,
                    sway: 14.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Vinyl => {
                let is_wide = self.particles.next_f32() < 0.55;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(self.particles.range(-14.0, 14.0), -2.0)
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                };
                let is_note = self.particles.next_f32() < 0.55;
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-4.0, 6.0), self.particles.range(-13.0, -7.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.95, 1.6),
                    size: if is_note { self.particles.range(3.0, 4.2) } else { self.particles.range(1.2, 2.0) },
                    color: if is_note { Color32::from_rgb(255, 224, 178) } else { Color32::from_rgb(244, 174, 138) },
                    shape: if is_note { ParticleShape::Note } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_note { 0.0 } else { 4.0 },
                    sway: 9.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Compass => {
                let ang = self.particles.range(0.0, std::f32::consts::TAU);
                let is_wide = self.particles.next_f32() < 0.58;
                let pos = if is_wide {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                } else if let Some(c) = active.ambient_anchor(self.last_song_t, bar, is_retained) {
                    c + vec2(ang.cos(), ang.sin()) * self.particles.range(8.0, 16.0)
                } else {
                    full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0)
                };
                let is_star = self.particles.next_f32() < 0.45;
                let p = Particle {
                    pos,
                    vel: vec2(ang.cos() * 5.0, ang.sin() * 3.5),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.75, 1.25),
                    size: if is_star { self.particles.range(2.0, 3.2) } else { self.particles.range(1.1, 1.9) },
                    color: if self.particles.next_f32() < 0.72 { Color32::from_rgb(255, 232, 152) } else { Color32::from_rgb(236, 108, 92) },
                    shape: if is_star { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: ang,
                    twinkle: 5.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Euphoria => {
                let is_glint = self.particles.next_f32() < 0.58;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, bar, 12.0, 5.0),
                    vel: vec2(self.particles.range(-5.0, 6.0), self.particles.range(-16.0, -7.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.85, 1.45),
                    size: self.particles.range(2.2, 3.8),
                    color: if is_glint { Color32::from_rgb(255, 238, 198) } else { Color32::from_rgb(214, 198, 255) },
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Bokeh },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 6.2,
                    sway: 7.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Forest => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let roll = self.particles.next_f32();
                let is_leaf = roll < 0.28;
                let is_glint = (0.28..0.50).contains(&roll);
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: if is_leaf {
                        vec2(self.particles.range(-4.0, 8.0), self.particles.range(3.5, 8.0))
                    } else {
                        vec2(self.particles.range(-5.0, 5.0), self.particles.range(-7.0, 3.0))
                    },
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.9),
                    size: if is_leaf { self.particles.range(2.2, 3.2) } else if is_glint { self.particles.range(1.9, 2.9) } else { self.particles.range(1.3, 2.3) },
                    color: if is_leaf { Color32::from_rgb(104, 212, 134) } else { Color32::from_rgb(218, 255, 126) },
                    shape: if is_leaf { ParticleShape::Petal } else if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_leaf { 0.0 } else { 5.5 },
                    sway: if is_leaf { 13.0 } else { 9.0 },
                };
                self.particles.spawn(p);
            }
            EffectKind::Velvet => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_glint = self.particles.next_f32() < 0.38;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: vec2(self.particles.range(-2.5, 2.5), self.particles.range(-4.5, 1.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.05, 1.85),
                    size: if is_glint { self.particles.range(1.9, 3.0) } else { self.particles.range(1.1, 1.9) },
                    color: if is_glint { Color32::from_rgb(255, 224, 162) } else { Color32::from_rgb(248, 198, 222) },
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_glint { 5.8 } else { 3.0 },
                    sway: 4.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Sandstorm => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 10.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_grit = self.particles.next_f32() < 0.35;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 10.0, 2.0),
                    vel: vec2(self.particles.range(100.0, 155.0), self.particles.range(-10.0, 4.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.40, 0.72),
                    size: if is_grit { self.particles.range(1.0, 1.8) } else { self.particles.range(5.0, 8.5) },
                    color: if is_grit { Color32::from_rgb(252, 212, 134) } else { Color32::from_rgb(244, 186, 108) },
                    shape: if is_grit { ParticleShape::Dust } else { ParticleShape::WindFleck },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_grit { 3.5 } else { 0.0 },
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Sleep => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 14.0, bar.top() + 18.0), pos2(bar.right() - 24.0, bar.bottom() - 10.0));
                let is_z = self.particles.next_f32() < 0.22;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 14.0, 2.0),
                    vel: vec2(self.particles.range(1.5, 4.5), self.particles.range(-8.0, -3.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.2, 1.9),
                    size: if is_z { self.particles.range(2.6, 3.6) } else { self.particles.range(1.8, 2.8) },
                    color: if is_z { Color32::from_rgb(228, 224, 252) } else { Color32::from_rgb(246, 220, 184) },
                    shape: if is_z { ParticleShape::SleepZ } else { ParticleShape::Bokeh },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.0,
                    sway: 5.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::World => {
                let pos = full_bar_ambient_pos(&mut self.particles, bar, fx_clip, 12.0, 5.0);
                let is_star = self.particles.next_f32() < 0.42;
                let p = Particle {
                    pos,
                    vel: vec2(self.particles.range(-2.5, 2.5), self.particles.range(-1.5, 1.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.95, 1.65),
                    size: if is_star { self.particles.range(2.0, 3.2) } else { self.particles.range(1.0, 1.9) },
                    color: if is_star { Color32::from_rgb(232, 248, 255) } else { Color32::from_rgb(142, 214, 255) },
                    shape: if is_star { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 5.2,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Lightning => {
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, Rect::from_min_max(pos2(bar.left(), bar.top() + 16.0), pos2(bar.right() - 14.0, bar.bottom() - 4.0)), 14.0, 4.0),
                    vel: vec2(self.particles.range(-12.0, 12.0), self.particles.range(-8.0, 8.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.24, 0.46),
                    size: self.particles.range(1.6, 2.8),
                    color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(236, 252, 255) } else { Color32::from_rgb(108, 224, 255) },
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 14.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Shatter => {
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, Rect::from_min_max(pos2(bar.left(), bar.top() + 16.0), pos2(bar.right() - 14.0, bar.bottom() - 4.0)), 14.0, 4.0),
                    vel: vec2(self.particles.range(-10.0, 16.0), self.particles.range(4.0, 14.0)),
                    accel: vec2(0.0, 10.0),
                    age: 0.0,
                    life: self.particles.range(0.65, 1.15),
                    size: self.particles.range(2.0, 3.4),
                    color: if self.particles.next_f32() < 0.55 { Color32::from_rgb(236, 250, 255) } else { Color32::from_rgb(164, 230, 255) },
                    shape: if self.particles.next_f32() < 0.65 { ParticleShape::Shard } else { ParticleShape::Sparkle4 },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 10.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Mercury => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_glint = self.particles.next_f32() < 0.55;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: if is_glint {
                        vec2(self.particles.range(-3.5, 3.5), self.particles.range(-2.0, 2.0))
                    } else {
                        vec2(self.particles.range(-3.0, 3.0), self.particles.range(5.0, 12.0))
                    },
                    accel: if is_glint { Vec2::ZERO } else { vec2(0.0, 12.0) },
                    age: 0.0,
                    life: self.particles.range(0.80, 1.40),
                    size: if is_glint { self.particles.range(1.8, 2.7) } else { self.particles.range(1.8, 2.9) },
                    color: if is_glint { Color32::from_rgb(240, 248, 255) } else { Color32::from_rgb(206, 222, 244) },
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Droplet },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_glint { 5.2 } else { 0.0 },
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Code => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 10.0));
                let p = Particle {
                    pos: pos2(full_bar_ambient_x(&mut self.particles, bar, 12.0, 24.0), spawn_bounds.top()),
                    vel: vec2(0.0, self.particles.range(14.0, 28.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.75, 1.35),
                    size: self.particles.range(1.6, 2.4),
                    color: if self.particles.next_f32() < 0.35 { Color32::from_rgb(214, 255, 236) } else { Color32::from_rgb(64, 236, 152) },
                    shape: ParticleShape::Pixel,
                    phase: 0.0,
                    twinkle: 7.5,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Ink => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let is_gold = self.particles.next_f32() < 0.32;
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: vec2(self.particles.range(-4.0, 6.0), self.particles.range(-3.0, 3.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.90, 1.60),
                    size: if is_gold { self.particles.range(1.2, 2.0) } else { self.particles.range(1.4, 2.6) },
                    color: if is_gold { Color32::from_rgb(236, 198, 104) } else { Color32::from_rgb(54, 46, 108) },
                    shape: if is_gold { ParticleShape::Dust } else { ParticleShape::InkSplatter },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_gold { 3.5 } else { 2.0 },
                    sway: 2.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Float => {
                let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                let roll = self.particles.next_f32();
                let is_bubble = roll < 0.38;
                let color = if roll < 0.35 {
                    Color32::from_rgb(156, 224, 252)
                } else if roll < 0.68 {
                    Color32::from_rgb(168, 240, 218)
                } else {
                    Color32::from_rgb(208, 198, 248)
                };
                let p = Particle {
                    pos: full_bar_ambient_pos(&mut self.particles, bar, spawn_bounds, 12.0, 2.0),
                    vel: vec2(self.particles.range(-3.5, 3.5), self.particles.range(-10.0, -4.0)),
                    accel: vec2(0.0, -1.2),
                    age: 0.0,
                    life: self.particles.range(0.95, 1.65),
                    size: if is_bubble { self.particles.range(2.4, 4.0) } else { self.particles.range(1.1, 2.0) },
                    color,
                    shape: if is_bubble { ParticleShape::Bokeh } else { ParticleShape::Dust },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_bubble { 2.0 } else { 4.2 },
                    sway: 6.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Disintegrate => {
                if let Some(r) = active.sung_keyword_rect(self.last_song_t, is_retained) {
                    let spawn_bounds = Rect::from_min_max(pos2(bar.left() + 12.0, bar.top() + 16.0), pos2(bar.right() - 24.0, bar.bottom() - 8.0));
                    let roll = self.particles.next_f32();
                    let is_ember = roll < 0.25;
                    let is_shard = (0.25..0.55).contains(&roll);
                    let pos = pos2(
                        (r.right() + self.particles.range(0.0, 22.0)).clamp(spawn_bounds.left(), spawn_bounds.right()),
                        self.particles.range(r.top() + 1.0, r.bottom() - 1.0).clamp(spawn_bounds.top(), spawn_bounds.bottom()),
                    );
                    let p = Particle {
                        pos,
                        vel: vec2(self.particles.range(12.0, 36.0), self.particles.range(-14.0, -2.5)),
                        accel: vec2(3.5, -1.5),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.35),
                        size: if is_shard { self.particles.range(1.5, 2.6) } else if is_ember { self.particles.range(1.0, 1.8) } else { self.particles.range(0.9, 1.7) },
                        color: if is_ember {
                            Color32::from_rgb(255, 168, 86)
                        } else if is_shard {
                            Color32::from_rgb(196, 198, 210)
                        } else {
                            Color32::from_rgb(162, 166, 178)
                        },
                        shape: if is_ember { ParticleShape::Ember } else if is_shard { ParticleShape::Shard } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_ember { 6.5 } else { 3.5 },
                        sway: 3.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Glitch
            | EffectKind::Bass
            | EffectKind::Slash
            | EffectKind::Firework
            | EffectKind::Chains => {}
        }
    }
}

fn estimate_space_width(groups: &[RowGroup<'_>]) -> f32 {
    if groups.len() < 2 {
        return 4.0;
    }
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for pair in groups.windows(2) {
        let gap = pair[1].left - (pair[0].left + pair[0].width);
        if gap > 0.5 && gap < 40.0 {
            sum += gap;
            count += 1;
        }
    }
    if count > 0 { sum / count as f32 } else { 4.5 }
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_out_expo(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t >= 1.0 { 1.0 } else { 1.0 - 2.0f32.powf(-10.0 * t) }
}

fn spring_overshoot(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let raw = |u: f32| 1.0 - (-6.5 * u).exp() * (8.8 * u).cos();
    let end = raw(1.0).max(1e-4);
    raw(t) / end
}

/// Three-phase timing envelope: crisp attack (`hit_dur`), hold (`sustain_dur`), and exponential tail (`tail_dur`).
fn envelope_3phase(elapsed: f32, hit_dur: f32, sustain_dur: f32, tail_dur: f32) -> f32 {
    if elapsed <= 0.0 {
        return 0.0;
    }
    let hit = hit_dur.max(1e-4);
    let sus = sustain_dur.max(0.0);
    let tail = tail_dur.max(1e-4);
    if elapsed < hit {
        ease_out_expo(elapsed / hit)
    } else if elapsed < hit + sus {
        1.0
    } else {
        let u = ((elapsed - hit - sus) / tail).clamp(0.0, 1.0);
        1.0 - ease_out_expo(u)
    }
}

/// Stateless 32-bit hash (Murmur3 finalizer) for deterministic zero-allocation noise.
pub fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^ (x >> 16)
}

/// Smooth 1D value noise in `0.0..=1.0` with cubic Hermite interpolation (stateless, zero alloc).
pub fn noise_1d(x: f32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let f = x - x.floor();
    let u = f * f * (3.0 - 2.0 * f);
    let sample = |i: i32| {
        let h = hash_u32((i as u32).wrapping_mul(0x9E37_79B9) ^ seed);
        (h & 0x00FF_FFFF) as f32 / 16_777_215.0
    };
    let a = sample(xi);
    let b = sample(xi.wrapping_add(1));
    a + (b - a) * u
}

/// Multi-octave 1D fractional Brownian motion in `0.0..=1.0`.
pub fn fbm_1d(x: f32, seed: u32, octaves: u32) -> f32 {
    let octs = octaves.clamp(1, 6);
    let mut sum = 0.0f32;
    let mut amp = 0.5f32;
    let mut norm = 0.0f32;
    let mut freq = 1.0f32;
    for o in 0..octs {
        sum += amp * noise_1d(x * freq, seed.wrapping_add(o.wrapping_mul(0x9E37_79B9)));
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.5 }
}

/// Quantizes `t` to `hz` steps per second (e.g. `18â€“24 Hz` for crisp electric/glitch motion).
pub fn stepped_time(t: f32, hz: f32) -> f32 {
    let h = hz.max(1.0);
    (t * h).floor() / h
}

/// Pre-word anticipation ramp (`-0.08 s..0.00 s`) for word-synced, non-skipped keywords.
/// Returns `0.0` outside the window, on line-synced lyrics, on seek-skipped words, or under reduced motion.
pub fn anticipation_ramp(song_t: f64, word_start: f64, line_synced: bool, skipped: bool, reduced_motion: bool) -> f32 {
    if line_synced || skipped || reduced_motion {
        return 0.0;
    }
    let dt = song_t - word_start;
    if (-0.08..0.0).contains(&dt) {
        ease_out_cubic(((dt + 0.08) / 0.08) as f32)
    } else {
        0.0
    }
}

/// Dual-stage hit flash (`0.00..0.09 s`): flares toward crisp near-white before settling.
fn hit_flash_mix(elapsed: f32, reduced_motion: bool) -> f32 {
    if reduced_motion || !(0.0..0.09).contains(&elapsed) {
        return 0.0;
    }
    (1.0 - ease_out_expo(elapsed / 0.09)) * 0.72
}

/// Shared anchor center for `BackdropRight` motifs (right side of the glass bar, fully framed).
fn backdrop_right_center(bar: Rect) -> Pos2 {
    pos2(bar.right() - (bar.height() * 0.52).clamp(28.0, 48.0), bar.center().y)
}

/// Samples a horizontal X coordinate uniformly across the full `bar.width()` with edge insets.
fn full_bar_ambient_x(pool: &mut ParticlePool, bar: Rect, pad_left: f32, pad_right: f32) -> f32 {
    let min_x = (bar.left() + pad_left).min(bar.center().x);
    let max_x = (bar.right() - pad_right).max(min_x + 1.0);
    pool.range(min_x, max_x)
}

/// Samples a 2D ambient particle position spanning the full `bar.width()` and `v_bounds` height.
fn full_bar_ambient_pos(pool: &mut ParticlePool, bar: Rect, v_bounds: Rect, pad_x: f32, pad_y: f32) -> Pos2 {
    let x = full_bar_ambient_x(pool, bar, pad_x, pad_x);
    let lo_y = v_bounds.top() + pad_y;
    let hi_y = v_bounds.bottom() - pad_y;
    let y = if hi_y > lo_y + 1.0 { pool.range(lo_y, hi_y) } else { v_bounds.center().y };
    pos2(x, y)
}

/// Smoothstep 4-edge alpha multiplier (`0.0` at `fx_clip` bounds, `1.0` inside) to eliminate hard clips.
fn edge_fade_4(pos: Pos2, fx_clip: Rect, h_band: f32, v_band: f32) -> f32 {
    let smooth = |u: f32| {
        let c = u.clamp(0.0, 1.0);
        c * c * (3.0 - 2.0 * c)
    };
    let top = smooth((pos.y - fx_clip.top()) / v_band.max(1.0));
    let bot = smooth((fx_clip.bottom() - pos.y) / v_band.max(1.0));
    let left = smooth((pos.x - fx_clip.left()) / h_band.max(1.0));
    let right = smooth((fx_clip.right() - pos.x) / h_band.max(1.0));
    top * bot * left * right
}

/// Builds a 4x3 full-bar feathered atmospheric band guaranteed to reach `0.0` alpha on all 4 edges.
fn feathered_bar_band(bar: Rect, top_y: f32, peak_y: f32, bot_y: f32, h_feather: f32, peak_col: Color32) -> Shape {
    let f = h_feather.min(bar.width() * 0.45).max(1.0);
    let xs = [bar.left(), bar.left() + f, bar.right() - f, bar.right()];
    let ys = [top_y, peak_y, bot_y];
    let edge = Color32::TRANSPARENT;
    let mut mesh = Mesh::default();
    for (yi, &y) in ys.iter().enumerate() {
        let vy = if yi == 1 { 1.0 } else { 0.0 };
        for (xi, &x) in xs.iter().enumerate() {
            let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
            mesh.colored_vertex(pos2(x, y), if vx * vy > 0.0 { peak_col } else { edge });
        }
    }
    for yi in 0..2u32 {
        for xi in 0..3u32 {
            let i0 = yi * 4 + xi;
            let i1 = i0 + 1;
            let i2 = i0 + 4;
            let i3 = i2 + 1;
            mesh.add_triangle(i0, i1, i3);
            mesh.add_triangle(i0, i3, i2);
        }
    }
    Shape::mesh(mesh)
}

/// Paints a balanced left-third + right-third feathered atmospheric wash spanning the full `bar.width()`.
fn full_bar_wash_dual(shapes: &mut Vec<Shape>, bar: Rect, left_col: Color32, right_col: Color32, alpha: f32) {
    let cy = bar.center().y;
    let rx = bar.width() * 0.42;
    let ry = bar.height() * 0.56;
    shapes.push(radial_glow_shape(
        pos2(bar.left() + bar.width() * 0.28, cy),
        rx,
        ry,
        theme::with_alpha(left_col, 0.11 * alpha),
        Color32::TRANSPARENT,
        24,
    ));
    shapes.push(radial_glow_shape(
        pos2(bar.left() + bar.width() * 0.72, cy),
        rx,
        ry,
        theme::with_alpha(right_col, 0.12 * alpha),
        Color32::TRANSPARENT,
        24,
    ));
}

/// True premultiplied-alpha additive bloom color (`alpha = 0`).
///
/// Verified end-to-end across both backends in `eframe 0.37` / `egui 0.37`:
/// `egui_wgpu` binds `wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING` (`src/shader.rs:368`) and
/// `egui_glow` binds `gl.blend_func_separate(ONE, ONE_MINUS_SRC_ALPHA, ...)` (`src/shader.rs:1323`),
/// so `(r, g, b, 0)` evaluates to `dst.rgb + src.rgb` with zero dark fringe. Reserve for hot bloom
/// cores, sparks, and light streaks; dark scrim + calibrated low-alpha layers carry bright-video contrast.
pub fn glow_color(rgb: Color32, intensity: f32) -> Color32 {
    let k = intensity.clamp(0.0, 1.5);
    let r = ((rgb.r() as f32) * k).round().clamp(0.0, 255.0) as u8;
    let g = ((rgb.g() as f32) * k).round().clamp(0.0, 255.0) as u8;
    let b = ((rgb.b() as f32) * k).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(r, g, b, 0)
}

/// Single-draw-call smooth radial/elliptical glow fan fading from `inner` to `outer` (no rings).
fn radial_glow_shape(center: Pos2, rx: f32, ry: f32, inner: Color32, outer: Color32, segs: usize) -> Shape {
    if rx <= 0.1 || ry <= 0.1 {
        return Shape::Noop;
    }
    let n = segs.clamp(8, 48);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, inner);
    for i in 0..n {
        let ang = (i as f32 / n as f32) * std::f32::consts::TAU;
        mesh.colored_vertex(center + vec2(ang.cos() * rx, ang.sin() * ry), outer);
    }
    for i in 0..n as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    Shape::mesh(mesh)
}

/// Paints a smooth single-draw-call radial/elliptical glow fan fading from `inner` to `outer`.
fn draw_radial_glow_mesh(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    inner: Color32,
    outer: Color32,
    segs: usize,
) {
    let s = radial_glow_shape(center, rx, ry, inner, outer, segs);
    if !matches!(s, Shape::Noop) {
        painter.add(s);
    }
}

/// Builds a smooth vertex-feathered ribbon (3-row quad strip: `outer -> inner -> outer`) along `pts`.
fn feathered_ribbon_shape(
    pts: &[Pos2],
    half_w_fn: impl Fn(f32) -> f32,
    inner: Color32,
    outer: Color32,
) -> Shape {
    if pts.len() < 2 {
        return Shape::Noop;
    }
    let last = (pts.len() - 1) as f32;
    let mut mesh = Mesh::default();
    for (i, &p) in pts.iter().enumerate() {
        let t = i as f32 / last;
        let dir = if i == 0 {
            (pts[1] - pts[0]).normalized()
        } else if i + 1 == pts.len() {
            (pts[i] - pts[i - 1]).normalized()
        } else {
            (pts[i + 1] - pts[i - 1]).normalized()
        };
        let norm = vec2(-dir.y, dir.x);
        let hw = half_w_fn(t).max(0.0);
        let end_fade = (t * 6.0).min(1.0) * ((1.0 - t) * 6.0).min(1.0);
        let center_col = inner.gamma_multiply(end_fade);
        mesh.colored_vertex(p - norm * hw, outer);
        mesh.colored_vertex(p, center_col);
        mesh.colored_vertex(p + norm * hw, outer);
    }
    for i in 0..(pts.len() - 1) as u32 {
        let b = i * 3;
        mesh.add_triangle(b, b + 1, b + 4);
        mesh.add_triangle(b, b + 4, b + 3);
        mesh.add_triangle(b + 1, b + 2, b + 5);
        mesh.add_triangle(b + 1, b + 5, b + 4);
    }
    Shape::mesh(mesh)
}

/// Paints a smooth vertex-feathered ribbon along `pts`.
fn draw_feathered_ribbon(
    painter: &egui::Painter,
    pts: &[Pos2],
    half_w_fn: impl Fn(f32) -> f32,
    inner: Color32,
    outer: Color32,
) {
    let s = feathered_ribbon_shape(pts, half_w_fn, inner, outer);
    if !matches!(s, Shape::Noop) {
        painter.add(s);
    }
}

/// Motion-blurred tapered quad oriented along the true velocity vector `vel`.
fn draw_velocity_streak(
    painter: &egui::Painter,
    pos: Pos2,
    vel: Vec2,
    len_scale: f32,
    width: f32,
    head: Color32,
    tail: Color32,
) {
    let spd = vel.length();
    if spd < 1e-3 || width <= 0.05 {
        return;
    }
    let dir = vel / spd;
    let norm = vec2(-dir.y, dir.x);
    let len = (spd * len_scale).clamp(3.0, 26.0);
    let hw = width * 0.5;
    let p_tail = pos - dir * len;
    let p_head = pos + dir * (hw * 0.8);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(p_tail, tail);
    mesh.colored_vertex(pos - norm * hw, head);
    mesh.colored_vertex(p_head, head);
    mesh.colored_vertex(pos + norm * hw, head);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Single rotated quad mesh centered at `center`.
#[allow(dead_code)]
fn draw_rotated_quad(painter: &egui::Painter, center: Pos2, size: Vec2, angle: f32, col: Color32) {
    let (sa, ca) = angle.sin_cos();
    let hx = size.x * 0.5;
    let hy = size.y * 0.5;
    let rot = |lx: f32, ly: f32| center + vec2(lx * ca - ly * sa, lx * sa + ly * ca);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rot(-hx, -hy), col);
    mesh.colored_vertex(rot(hx, -hy), col);
    mesh.colored_vertex(rot(hx, hy), col);
    mesh.colored_vertex(rot(-hx, hy), col);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// Fake-3D tumbling quad or diamond modulated by `cos(spin_phase)` for coins, confetti, shards, and flakes.
fn draw_3d_flip_quad(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    spin_phase: f32,
    tilt_angle: f32,
    col: Color32,
    diamond: bool,
) {
    let spin_cos = spin_phase.cos();
    let sx = size.max(1.2) * spin_cos.abs().max(0.18);
    let sy = size.max(1.2) * if diamond { 1.12 } else { 0.65 };
    let (sa, ca) = tilt_angle.sin_cos();
    let rot = |lx: f32, ly: f32| center + vec2(lx * ca - ly * sa, lx * sa + ly * ca);
    let corners = if diamond {
        [rot(0.0, -sy), rot(sx, 0.0), rot(0.0, sy), rot(-sx, 0.0)]
    } else {
        [rot(-sx, -sy), rot(sx, -sy), rot(sx, sy), rot(-sx, sy)]
    };
    let shade = if spin_cos >= 0.0 { 1.0 } else { 0.72 };
    let face = col.gamma_multiply(shade);
    let mut mesh = Mesh::default();
    for &pt in &corners {
        mesh.colored_vertex(pt, face);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(Shape::mesh(mesh));
    if diamond && spin_cos.abs() > 0.92 {
        let glint_a = ((spin_cos.abs() - 0.92) / 0.08).clamp(0.0, 1.0);
        draw_diamond_glint_bloom(
            painter,
            center,
            size * 1.45,
            Color32::from_rgb(255, 250, 212).gamma_multiply(glint_a * (col.a() as f32 / 255.0)),
        );
    }
}

/// Single-draw-call crescent / curved blade / lensing arc mesh between `start_ang` and `end_ang`.
#[allow(clippy::too_many_arguments)]
/// Tiny musical note glyph: tilted oval head + crisp stem + curved flag.
#[allow(dead_code)]
fn draw_note_glyph(painter: &egui::Painter, pos: Pos2, size: f32, angle: f32, col: Color32) {
    let s = size.max(2.2);
    let (sa, ca) = angle.sin_cos();
    let rot = |lx: f32, ly: f32| pos + vec2(lx * ca - ly * sa, lx * sa + ly * ca);
    // Tilted oval notehead.
    const SEGS: usize = 8;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(pos, col);
    for i in 0..SEGS {
        let t = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        let lx = t.cos() * (s * 0.56);
        let ly = t.sin() * (s * 0.38);
        mesh.colored_vertex(rot(lx, ly), col);
    }
    for i in 0..SEGS as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SEGS as u32);
    }
    painter.add(Shape::mesh(mesh));
    // Stem + flag.
    let stem_bot = rot(s * 0.45, 0.0);
    let stem_top = rot(s * 0.45, -s * 1.85);
    painter.line_segment([stem_bot, stem_top], Stroke::new((s * 0.22).max(0.8), col));
    let flag = [stem_top, rot(s * 1.15, -s * 1.45), rot(s * 1.25, -s * 0.85)];
    painter.add(Shape::line(flag.to_vec(), Stroke::new((s * 0.20).max(0.75), col)));
}

/// Crisp 4-point diamond lens glint backed by a smooth radial glow fan.
fn draw_diamond_glint_bloom(painter: &egui::Painter, center: Pos2, radius: f32, col: Color32) {
    let r = radius.max(1.2);
    let a = col.a() as f32 / 255.0;
    if a <= 0.01 {
        return;
    }
    draw_radial_glow_mesh(painter, center, r * 1.15, r * 1.15, glow_color(col, a * 0.48), Color32::TRANSPARENT, 12);
    let inner = r * 0.20;
    let pts = [
        pos2(center.x, center.y - r),
        pos2(center.x + inner, center.y - inner),
        pos2(center.x + r, center.y),
        pos2(center.x + inner, center.y + inner),
        pos2(center.x, center.y + r),
        pos2(center.x - inner, center.y + inner),
        pos2(center.x - r, center.y),
        pos2(center.x - inner, center.y - inner),
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::WHITE.gamma_multiply(a));
    for &pt in &pts {
        mesh.colored_vertex(pt, col);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    painter.add(Shape::mesh(mesh));
}

/// Pure Bezier sample generator for a cross-word luminous tether arc clamped inside `clip`.
pub fn compute_tether_arc_points(a: Pos2, b: Pos2, clip: Rect, progress: f32) -> Vec<Pos2> {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.01 || (b - a).length() < 6.0 {
        return Vec::new();
    }
    let clamp_pt = |pt: Pos2| {
        pos2(
            pt.x.clamp(clip.left() + 2.0, clip.right() - 2.0),
            pt.y.clamp(clip.top() + 2.0, clip.bottom() - 2.0),
        )
    };
    let a = clamp_pt(a);
    let b = clamp_pt(b);
    let span = (b.x - a.x).abs();
    let arch = (span * 0.14).clamp(6.0, 14.0);
    let ctrl = clamp_pt(pos2((a.x + b.x) * 0.5, a.y.min(b.y) - arch));
    const SEGS: usize = 16;
    let head = ease_out_expo((p / 0.45).clamp(0.0, 1.0));
    let tail = ease_out_cubic(((p - 0.35) / 0.65).clamp(0.0, 1.0));
    if head <= tail + 0.02 {
        return Vec::new();
    }
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let t = tail + (head - tail) * (i as f32 / SEGS as f32);
        let omt = 1.0 - t;
        let pt = pos2(
            omt * omt * a.x + 2.0 * omt * t * ctrl.x + t * t * b.x,
            omt * omt * a.y + 2.0 * omt * t * ctrl.y + t * t * b.y,
        );
        pts.push(clamp_pt(pt));
    }
    pts
}

/// Builds a smooth feathered cross-word tether arc `Shape` for the `mid_back` layer.
fn tether_arc_shape(a: Pos2, b: Pos2, clip: Rect, progress: f32, col: Color32) -> Shape {
    let pts = compute_tether_arc_points(a, b, clip, progress);
    if pts.len() < 2 {
        return Shape::Noop;
    }
    let env = (1.0 - ((progress - 0.45) / 0.55).clamp(0.0, 1.0)).powf(1.2);
    let halo = feathered_ribbon_shape(
        &pts,
        |t| 3.2 * (t * std::f32::consts::PI).sin(),
        glow_color(col, 0.38 * env),
        Color32::TRANSPARENT,
    );
    let core = feathered_ribbon_shape(
        &pts,
        |t| 1.15 * (t * std::f32::consts::PI).sin(),
        glow_color(Color32::WHITE, 0.55 * env),
        Color32::TRANSPARENT,
    );
    Shape::Vec(vec![halo, core])
}

/// Paints a cross-word tether arc directly onto `painter`.
#[allow(dead_code)]
fn draw_tether_arc(painter: &egui::Painter, a: Pos2, b: Pos2, clip: Rect, progress: f32, col: Color32) {
    let s = tether_arc_shape(a, b, clip, progress, col);
    if !matches!(s, Shape::Noop) {
        painter.add(s);
    }
}

/// Two-pass glowing polyline: wide soft halo stroke underneath a crisp thin core stroke.
fn draw_two_pass_polyline(
    painter: &egui::Painter,
    pts: &[Pos2],
    halo_w: f32,
    halo_col: Color32,
    core_w: f32,
    core_col: Color32,
) {
    if pts.len() < 2 {
        return;
    }
    painter.add(Shape::line(pts.to_vec(), Stroke::new(halo_w, halo_col)));
    painter.add(Shape::line(pts.to_vec(), Stroke::new(core_w, core_col)));
}

fn morph_bubble_to_pop(p: &mut Particle) {
    p.shape = ParticleShape::AcidPop;
    p.vel = Vec2::ZERO;
    p.accel = Vec2::ZERO;
    p.sway = 0.0;
    p.age = 0.0;
    p.life = 0.24;
}

fn move_toward(cur: f32, target: f32, max_delta: f32) -> f32 {
    if (target - cur).abs() <= max_delta {
        target
    } else if target > cur {
        cur + max_delta
    } else {
        cur - max_delta
    }
}

// ------------------------------------------------------------------ foreground painters

/// Sun `mid_back`: layered soft corona + 16 alternating tapered ray blades + wide solar lens streak + white-hot core + outer-bleed glints.
#[allow(clippy::too_many_arguments)]
fn paint_sun_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    open: f32,
    ignite: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    let c = kw_rect.center();
    let bs = bar_scale(bar.height());
    let glow_a = open * (0.30 + 0.70 * ignite);
    let breathe = if reduced { 1.0 } else { 1.0 + 0.05 * (phase * (std::f32::consts::TAU / 1.4)).sin() };
    let max_reach = (bar.height() * 0.44).clamp(24.0, 44.0);
    let r_core = ((6.8 + 2.6 * ignite) * bs * open * breathe).min(max_reach * 0.48);

    // Pass 1: Wide layered soft golden-amber corona fading smoothly into glass.
    shapes.push(radial_glow_shape(
        c,
        r_core * 3.6,
        (r_core * 2.4).min(fx_clip.height() * 0.48),
        theme::with_alpha(Color32::from_rgb(255, 168, 44), (if is_hero { 0.22 } else { 0.14 }) * glow_a),
        Color32::TRANSPARENT,
        28,
    ));
    shapes.push(radial_glow_shape(
        c,
        r_core * 2.0,
        (r_core * 1.65).min(fx_clip.height() * 0.44),
        glow_color(Color32::from_rgb(255, 208, 86), (if is_hero { 0.18 } else { 0.14 }) * glow_a),
        Color32::TRANSPARENT,
        24,
    ));

    if !is_hero {
        // Secondary keyword gets a crisp subtle solar glint without crowding the hero sun.
        push_diamond_glint(shapes, c + vec2(0.0, -kw_rect.height() * 0.55), 5.0 * open, theme::with_alpha(Color32::from_rgb(255, 244, 198), 0.68 * glow_a), 0.28 * glow_a);
        return;
    }

    // Pass 2: Wider horizontal anamorphic lens streak + 16 alternating tapered ray blades.
    let streak_hw = (bar.width() * 0.26).clamp(52.0, 128.0) * open;
    let streak_pts = [pos2(c.x - streak_hw, c.y), c, pos2(c.x + streak_hw, c.y)];
    shapes.push(feathered_ribbon_shape(
        &streak_pts,
        |t| 2.4 * bs.min(1.4) * (t * std::f32::consts::PI).sin().max(0.0),
        glow_color(Color32::from_rgb(255, 238, 174), 0.30 * glow_a),
        Color32::TRANSPARENT,
    ));

    if ignite > 0.02 {
        let rays = 16usize;
        let rot = if reduced { 0.0 } else { phase * 0.22 };
        let max_ray = (max_reach - r_core * 0.4).max(10.0);
        for i in 0..rays {
            let ang = rot + (i as f32 / rays as f32) * std::f32::consts::TAU;
            let pulse = if reduced { 1.0 } else { 0.90 + 0.10 * (phase * 3.6 + i as f32 * 0.9).sin() };
            let long = if i.is_multiple_of(2) { 1.0 } else { 0.62 };
            let r0 = r_core * 0.55;
            let r1 = r0 + (max_ray * long * pulse) * ignite;
            let dir = vec2(ang.cos(), ang.sin());
            let tip = c + dir * r1;
            let ef = edge_fade_4(tip, fx_clip, 12.0, 10.0);
            if ef <= 0.02 {
                continue;
            }
            let ray_pts = [c + dir * r0, c + dir * ((r0 + r1) * 0.5), tip];
            let ray_w = if i.is_multiple_of(2) { 1.9 } else { 1.25 };
            shapes.push(feathered_ribbon_shape(
                &ray_pts,
                |t| ray_w * bs.min(1.35) * (1.0 - 0.72 * t) * open,
                glow_color(Color32::from_rgb(255, 224, 118), 0.48 * ignite * open * ef.max(0.35)),
                Color32::TRANSPARENT,
            ));
        }
    }

    // Pass 3: Controlled white-hot core fading into gold (kept above text center so "sun" stays sharp)
    // + outer-bleed golden sparkles in upper dark space.
    shapes.push(radial_glow_shape(
        c + vec2(0.0, -kw_rect.height() * 0.42),
        r_core * 0.88,
        r_core * 0.72,
        glow_color(Color32::from_rgb(255, 252, 232), 0.11 * glow_a),
        Color32::TRANSPARENT,
        20,
    ));
    let glints = [
        (pos2(c.x + (bar.width() * 0.22).min(96.0), (bar.top() - 4.0).max(fx_clip.top() + 8.0)), 4.6),
        (pos2(bar.left() + bar.width() * 0.64, bar.top() + bar.height() * 0.24), 5.2),
        (pos2(bar.left() + bar.width() * 0.80, bar.top() + bar.height() * 0.42), 4.0),
        (pos2((c.x - 42.0).max(fx_clip.left() + 18.0), (bar.top() - 2.0).max(fx_clip.top() + 9.0)), 3.8),
    ];
    for (gi, (gp, gr)) in glints.into_iter().enumerate() {
        let tw = if reduced { 0.88 } else { 0.65 + 0.35 * (phase * 3.8 + gi as f32 * 1.4).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr * open, theme::with_alpha(Color32::from_rgb(255, 238, 172), 0.78 * glow_a * tw * ef), 0.30 * glow_a * tw * ef);
        }
    }
}

/// Wave `mid_back`: 3-pass translucent ocean swells across full bar width with feathered seafoam crest,
/// soft moonlight glints, and tiny rising sea-spray motes.
fn paint_wave_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, base_y: f32, ignite: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 8.0;
    let x1 = bar.right() - 24.0;
    if x1 <= x0 + 24.0 || ignite <= 0.01 {
        return;
    }
    let span = x1 - x0;
    let h = bar.height();
    let bot_y = (bar.bottom() - 2.0).min(fx_clip.bottom() - 2.0);
    let mid_anchor = (base_y + 2.0).clamp(bar.center().y + h * 0.04, bot_y - 10.0);

    // Pass 1: Soft oceanic teal-aqua atmospheric wash.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(18, 104, 146),
        Color32::from_rgb(38, 162, 194),
        0.60 * ignite,
    );

    // Pass 2: 3 staggered-depth translucent filled ocean swells (zero hard bottom edge).
    const STEPS: usize = 44;
    let travel = if reduced { 0.0 } else { phase * 2.1 };
    let layers: [(f32, f32, f32, f32, Color32, f32); 3] = [
        // (y_offset, amp, freq, speed_mul, color, peak_alpha)
        (-7.5, 4.2, 2.2, 0.72, Color32::from_rgb(16, 110, 148), 0.24),
        (-2.5, 3.6, 2.8, 1.00, Color32::from_rgb(46, 198, 228), 0.26),
        (2.5, 2.6, 3.4, 1.28, Color32::from_rgb(112, 228, 242), 0.16),
    ];

    let mut mid_crest_pts = Vec::with_capacity(STEPS + 1);
    let mut back_crest_pts = Vec::with_capacity(STEPS + 1);
    for (li, &(y_off, amp, freq, spd, col, peak_a)) in layers.iter().enumerate() {
        let mut mesh = Mesh::default();
        for i in 0..=STEPS {
            let f = i as f32 / STEPS as f32;
            let x = x0 + span * f;
            let env = (f / 0.14).min((1.0 - f) / 0.16).clamp(0.0, 1.0);
            let smooth_env = env * env * (3.0 - 2.0 * env);
            let w1 = (f * std::f32::consts::TAU * freq - travel * spd + li as f32 * 1.4).sin();
            let w2 = (f * std::f32::consts::TAU * (freq * 0.5) + travel * spd * 0.45 + li as f32 * 0.8).cos() * 0.42;
            let crest_y = (mid_anchor + y_off + (w1 + w2) * amp * smooth_env).clamp(bar.top() + 8.0, bot_y - 4.0);
            let mid_y = (crest_y + (bot_y - crest_y) * 0.48).min(bot_y - 1.5);

            if li == 0 {
                back_crest_pts.push(pos2(x, crest_y));
            } else if li == 1 {
                mid_crest_pts.push(pos2(x, crest_y));
            }

            let c_top = theme::with_alpha(col, peak_a * ignite * smooth_env);
            let c_mid = theme::with_alpha(col, peak_a * 0.52 * ignite * smooth_env);
            mesh.colored_vertex(pos2(x, crest_y), c_top);
            mesh.colored_vertex(pos2(x, mid_y), c_mid);
            mesh.colored_vertex(pos2(x, bot_y), Color32::TRANSPARENT);
        }
        for i in 0..STEPS as u32 {
            let b = i * 3;
            mesh.add_triangle(b, b + 1, b + 3);
            mesh.add_triangle(b + 1, b + 4, b + 3);
            mesh.add_triangle(b + 1, b + 2, b + 4);
            mesh.add_triangle(b + 2, b + 5, b + 4);
        }
        shapes.push(Shape::mesh(mesh));
    }

    // Delicate feathered seafoam crests on the back & mid swells.
    let crest_taper = |t: f32| {
        let s = (t * std::f32::consts::PI).sin().max(0.0);
        s.powf(0.85)
    };
    shapes.push(feathered_ribbon_shape(
        &back_crest_pts,
        |t| 1.8 * crest_taper(t),
        theme::with_alpha(Color32::from_rgb(138, 228, 246), 0.30 * ignite),
        Color32::TRANSPARENT,
    ));
    shapes.push(feathered_ribbon_shape(
        &mid_crest_pts,
        |t| 2.8 * crest_taper(t),
        glow_color(Color32::from_rgb(112, 238, 252), 0.32 * ignite),
        Color32::TRANSPARENT,
    ));
    shapes.push(feathered_ribbon_shape(
        &mid_crest_pts,
        |t| 1.2 * crest_taper(t),
        theme::with_alpha(Color32::from_rgb(214, 250, 255), 0.56 * ignite),
        Color32::TRANSPARENT,
    ));

    // Pass 3: Subtle moonlight glints and tiny rising sea-spray motes hovering above crests.
    for (gi, &u) in [0.16f32, 0.36, 0.58, 0.76, 0.86].iter().enumerate() {
        let idx = ((u * STEPS as f32).round() as usize).min(STEPS);
        let cp = mid_crest_pts[idx];
        let tw = if reduced { 0.75 } else { 0.50 + 0.50 * (phase * 2.8 + gi as f32 * 1.5).sin().abs() };
        let ef = edge_fade_4(cp, bar, 18.0, 6.0);
        if ef > 0.05 {
            push_diamond_glint(
                shapes,
                cp + vec2(0.0, -1.0),
                2.2 + (gi % 2) as f32 * 0.9,
                theme::with_alpha(Color32::from_rgb(228, 252, 255), 0.52 * ignite * tw * ef),
                0.20 * ignite * tw * ef,
            );
        }
    }
    for mi in 0..8usize {
        let u = 0.12 + (mi as f32 / 7.0) * 0.74;
        let idx = ((u * STEPS as f32).round() as usize).min(STEPS);
        let base_pt = mid_crest_pts[idx];
        let drift = if reduced { 0.35 } else { (phase * 0.55 + mi as f32 * 0.37).fract() };
        let sway = if reduced { 0.0 } else { (phase * 1.8 + mi as f32 * 2.1).sin() * 4.0 };
        let mp = pos2(base_pt.x + sway, (base_pt.y - 3.0 - drift * 14.0).max(bar.top() + 5.0));
        let ef = edge_fade_4(mp, bar, 18.0, 6.0);
        let ma = (1.0 - drift) * (drift * 4.0).min(1.0) * 0.62 * ignite * ef;
        if ma > 0.03 {
            shapes.push(radial_glow_shape(mp, 2.0, 2.0, glow_color(Color32::from_rgb(198, 248, 255), ma * 0.65), Color32::TRANSPARENT, 8));
            shapes.push(Shape::circle_filled(mp, 0.85 + (mi % 2) as f32 * 0.35, theme::with_alpha(Color32::from_rgb(236, 253, 255), ma)));
        }
    }
}

fn push_mini_heart_shape(shapes: &mut Vec<Shape>, c: Pos2, size: f32, color: Color32) {
    let a = color.a() as f32 / 255.0;
    if a <= 0.01 || size <= 0.5 {
        return;
    }
    // Pass 1: Soft outer rose haze.
    shapes.push(radial_glow_shape(
        c,
        size * 2.0,
        size * 1.9,
        glow_color(color, a * 0.30),
        Color32::TRANSPARENT,
        14,
    ));
    // Pass 2: 24-segment crisp sculpted translucent heart mesh (brighter core -> soft translucent edge).
    let s = size * 0.145;
    let steps = 24usize;
    let mut mesh = Mesh::default();
    let core_col = theme::lerp_color(color, Color32::from_rgb(255, 232, 240), 0.38).gamma_multiply(0.46);
    let edge_col = color.gamma_multiply(0.32);
    mesh.colored_vertex(c + vec2(0.0, -size * 0.12), core_col);
    for i in 0..steps {
        let t = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let hx = 16.0 * t.sin().powi(3);
        let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        mesh.colored_vertex(c + vec2(hx * s, hy * s), edge_col);
    }
    for i in 0..steps as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps as u32);
    }
    shapes.push(Shape::mesh(mesh));
    // Pass 3: Delicate glossy specular glint on the upper-left lobe.
    let spec_c = c + vec2(-size * 0.42, -size * 0.46);
    shapes.push(radial_glow_shape(
        spec_c,
        size * 0.42,
        size * 0.32,
        theme::with_alpha(Color32::from_rgb(255, 246, 250), a * 0.58),
        Color32::TRANSPARENT,
        10,
    ));
}

fn paint_mini_heart(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let mut shapes = Vec::with_capacity(3);
    push_mini_heart_shape(&mut shapes, c, size, color);
    if !shapes.is_empty() {
        painter.add(Shape::Vec(shapes));
    }
}

fn paint_droplet(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let r = size.max(1.4);
    let mut mesh = Mesh::default();
    let tip = pos2(c.x, c.y - r * 1.45);
    let left = pos2(c.x - r * 0.72, c.y + r * 0.15);
    let bot = pos2(c.x, c.y + r * 0.95);
    let right = pos2(c.x + r * 0.72, c.y + r * 0.15);
    let dark = theme::lerp_color(color, Color32::from_rgb(96, 8, 20), 0.35);
    mesh.colored_vertex(c, color);
    mesh.colored_vertex(tip, color);
    mesh.colored_vertex(right, dark);
    mesh.colored_vertex(bot, dark);
    mesh.colored_vertex(left, dark);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    mesh.add_triangle(0, 3, 4);
    mesh.add_triangle(0, 4, 1);
    painter.add(Shape::mesh(mesh));
}

/// Fire `mid_back`: feathered warm ember base + asymmetric layered licking flame tongues + drifting embers.
fn paint_fire_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    if ignite <= 0.01 {
        return;
    }
    // Pass 1: Atmospheric dual wash + deeply feathered warm ember bed (zero alpha at bottom edge).
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(228, 56, 18),
        Color32::from_rgb(255, 134, 28),
        0.42 * ignite,
    );
    let f_w = (bar.width() * 0.16).clamp(24.0, 56.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.56,
        bar.bottom() - 10.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(242, 78, 18), 0.24 * ignite),
    ));

    // Pass 2: Asymmetric clustered licking flame tongues with feathered roots (no hard bottom clip).
    let usable_r = (bar.right() - 32.0).max(bar.left() + 60.0);
    let usable_w = usable_r - (bar.left() + 18.0);
    // (x_frac, height_frac, half_width, static_lean) — grouped organically into 3 hearth clusters.
    let specs: [(f32, f32, f32, f32); 11] = [
        (0.08, 0.44, 22.0, -5.0),
        (0.14, 0.68, 28.0, 6.0),
        (0.20, 0.52, 20.0, 10.0),
        (0.36, 0.38, 18.0, -6.0),
        (0.49, 0.62, 26.0, 4.0),
        (0.55, 0.48, 21.0, -8.0),
        (0.68, 0.72, 32.0, 9.0),
        (0.75, 0.58, 24.0, -7.0),
        (0.81, 0.80, 30.0, 5.0),
        (0.87, 0.54, 22.0, 11.0),
        (0.93, 0.42, 18.0, -4.0),
    ];
    let root_y = bar.bottom() - 5.0;
    for (ti, &(xf, h_frac, half_w, lean)) in specs.iter().enumerate() {
        let sway = if reduced {
            lean
        } else {
            lean + (fbm_1d(phase * 2.8 + ti as f32 * 1.9, 0xF14E + ti as u32, 3) - 0.5) * 18.0
        };
        let pulse = if reduced {
            0.92
        } else {
            0.78 + 0.22 * (phase * 3.6 + ti as f32 * 1.37).sin().abs()
        };
        let cx = bar.left() + 18.0 + usable_w * xf;
        let ef = edge_fade_4(pos2(cx, root_y - 14.0), fx_clip, 18.0, 6.0);
        if ef <= 0.02 {
            continue;
        }
        let h = (bar.height() * h_frac * pulse).clamp(18.0, bar.height() * 0.78);
        let layers: [(f32, f32, Color32, f32); 3] = [
            (1.00, 1.00, Color32::from_rgb(228, 52, 16), 0.34),
            (0.68, 0.78, Color32::from_rgb(255, 142, 28), 0.38),
            (0.38, 0.52, Color32::from_rgb(255, 236, 134), 0.44),
        ];
        for &(w_scale, h_scale, rgb, a_mul) in &layers {
            let lh = h * h_scale;
            let lw = half_w * w_scale;
            let top_y = (root_y - lh).max(bar.top() + 10.0);
            let top_fade = ((top_y - bar.top()) / 14.0).clamp(0.0, 1.0);
            let mut mesh = Mesh::default();
            let rows = 6usize;
            for r in 0..rows {
                let u = r as f32 / (rows - 1) as f32;
                let y = root_y - lh * u;
                // S-curve lick so flames bend organically rather than straight spikes.
                let bend = sway * (u * u * 0.9 + 0.25 * (u * std::f32::consts::PI * 1.5).sin());
                // Wide billowing lower belly tapering sharply into a curling tip.
                let belly = (u * std::f32::consts::PI * 0.85).sin().max(0.0).powf(0.55);
                let width = lw * (1.0 - u).max(0.0).powf(0.58) * (0.45 + 0.85 * belly);
                // Feather row 0 smoothly to 0 alpha so no flat bottom clip seam ever shows.
                let row_a = if r == 0 {
                    0.0
                } else if r == 1 {
                    a_mul * 0.95
                } else if u < 0.76 {
                    a_mul * (0.95 - (u - 0.2) * 0.45).max(0.35)
                } else {
                    a_mul * 0.16 * top_fade
                };
                let c = theme::with_alpha(rgb, row_a * ignite * ef);
                if r == rows - 1 {
                    mesh.colored_vertex(pos2(cx + bend, y.max(bar.top() + 10.0)), c);
                } else {
                    mesh.colored_vertex(pos2(cx + bend - width, y), Color32::TRANSPARENT);
                    mesh.colored_vertex(pos2(cx + bend, y), c);
                    mesh.colored_vertex(pos2(cx + bend + width, y), Color32::TRANSPARENT);
                }
            }
            for r in 0..(rows - 2) as u32 {
                let a = r * 3;
                let b = (r + 1) * 3;
                mesh.add_triangle(a, a + 1, b + 1);
                mesh.add_triangle(a, b + 1, b);
                mesh.add_triangle(a + 1, a + 2, b + 2);
                mesh.add_triangle(a + 1, b + 2, b + 1);
            }
            let last_row = ((rows - 2) * 3) as u32;
            let tip_idx = ((rows - 1) * 3) as u32;
            mesh.add_triangle(last_row, last_row + 1, tip_idx);
            mesh.add_triangle(last_row + 1, last_row + 2, tip_idx);
            shapes.push(Shape::mesh(mesh));
        }
    }

    // Pass 3: Visible buoyant ember sparks drifting across open bar space + soft ember root glints.
    for ei in 0..14usize {
        let cyc = if reduced { 0.3 + (ei as f32 * 0.13).fract() * 0.55 } else { (phase * (0.45 + (ei % 4) as f32 * 0.14) + ei as f32 * 0.21).fract() };
        let xf = ((ei as f32 * 0.083) + 0.06 + (ei % 3) as f32 * 0.03).clamp(0.05, 0.96);
        let sway_x = if reduced { 0.0 } else { (phase * 2.4 + ei as f32 * 1.7).sin() * 7.0 };
        let x = bar.left() + 18.0 + usable_w * xf + sway_x;
        let y = (bar.bottom() - 10.0) - cyc * (bar.height() * 0.72);
        let p = pos2(x, y);
        let ef = edge_fade_4(p, fx_clip, 14.0, 12.0);
        let a = ignite * ef * (1.0 - cyc).max(0.0).powf(0.75) * 0.85;
        if a <= 0.04 {
            continue;
        }
        let col = if ei % 3 == 0 {
            Color32::from_rgb(255, 242, 168)
        } else {
            Color32::from_rgb(255, 164, 52)
        };
        let r = if ei % 3 == 0 { 1.8 } else { 1.25 };
        shapes.push(radial_glow_shape(p, r * 2.4, r * 2.4, glow_color(col, 0.45 * a), Color32::TRANSPARENT, 10));
        shapes.push(Shape::circle_filled(p, r, theme::with_alpha(col, a)));
    }
}

/// Lightning `mid_back`: electric-indigo/cyan sky flash + crisp jagged multi-fork bolt across open bar space.
fn paint_lightning_mid_back(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    elapsed: f32,
    reduced: bool,
) {
    if ignite <= 0.01 {
        return;
    }
    let strike_env = if reduced {
        0.72
    } else {
        (1.0 - (elapsed / 0.42).clamp(0.0, 1.0)) * 0.55 + 0.45
    };
    let a = ignite * strike_env;
    // Pass 1: Soft feathered sky flash (charged haze remains softly visible between strikes).
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(76, 118, 255),
        Color32::from_rgb(94, 224, 255),
        0.52 * a,
    );

    // Pass 2 & 3: Hero jagged multi-fork bolt sweeping cleanly across the open right lane (no bottom clip).
    let usable_r = (bar.right() - 34.0).max(bar.left() + 80.0);
    let x0 = bar.left() + (usable_r - bar.left()) * 0.63;
    let x1 = usable_r - 10.0;
    let st = if reduced { 0.0 } else { stepped_time(phase, 10.0) };
    let jitter = |seed: u32, amp: f32| (noise_1d(st * 13.0 + seed as f32 * 2.7, 0x9100 + seed) - 0.5) * amp;

    let y_mid = bar.center().y;
    let clamp_y = |y: f32| y.clamp(bar.top() + 14.0, bar.bottom() - 18.0);
    let trunk = [
        pos2(x0, clamp_y(bar.top() + 16.0)),
        pos2(x0 + (x1 - x0) * 0.19 + jitter(1, 10.0), clamp_y(y_mid - 12.0 + jitter(2, 7.0))),
        pos2(x0 + (x1 - x0) * 0.38 + jitter(3, 12.0), clamp_y(y_mid - 1.0 + jitter(4, 8.0))),
        pos2(x0 + (x1 - x0) * 0.58 + jitter(5, 10.0), clamp_y(y_mid - 15.0 + jitter(6, 7.0))),
        pos2(x0 + (x1 - x0) * 0.78 + jitter(7, 10.0), clamp_y(y_mid + 3.0 + jitter(8, 7.0))),
        pos2(x1, clamp_y(bar.bottom() - 20.0)),
    ];
    let branch_a = [
        trunk[1],
        pos2(trunk[1].x + 20.0 + jitter(10, 6.0), clamp_y(trunk[1].y + 16.0)),
        pos2(trunk[1].x + 36.0 + jitter(11, 5.0), clamp_y(trunk[1].y + 22.0)),
    ];
    let branch_b = [
        trunk[3],
        pos2(trunk[3].x - 18.0 + jitter(12, 6.0), clamp_y(trunk[3].y + 14.0)),
        pos2(trunk[3].x - 32.0 + jitter(13, 5.0), clamp_y(trunk[3].y + 22.0)),
    ];
    let branch_c = [
        trunk[4],
        pos2(trunk[4].x + 16.0 + jitter(14, 5.0), clamp_y(trunk[4].y - 14.0)),
    ];

    let push_bolt = |shapes: &mut Vec<Shape>, pts: &[Pos2], w_mul: f32| {
        if pts.len() < 2 {
            return;
        }
        let n = (pts.len() - 1).max(1) as f32;
        // Wide electric-blue/violet outer bloom.
        shapes.push(feathered_ribbon_shape(
            pts,
            |t| (7.0 * w_mul) * (0.28 + 0.72 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.5)),
            glow_color(Color32::from_rgb(104, 128, 255), 0.34 * a),
            Color32::TRANSPARENT,
        ));
        // Tapered cyan mid stroke + white-hot core fading cleanly at ends.
        for (si, pair) in pts.windows(2).enumerate() {
            let t = (si as f32 + 0.5) / n;
            let end_fade = (t.min(1.0 - t) * 4.5).clamp(0.18, 1.0);
            let mid = pos2((pair[0].x + pair[1].x) * 0.5, (pair[0].y + pair[1].y) * 0.5);
            let ef = edge_fade_4(mid, fx_clip, 16.0, 14.0) * end_fade;
            if ef <= 0.02 {
                continue;
            }
            shapes.push(Shape::line_segment(
                [pair[0], pair[1]],
                Stroke::new(2.5 * w_mul * end_fade.max(0.45), theme::with_alpha(Color32::from_rgb(88, 224, 255), 0.72 * a * ef)),
            ));
            shapes.push(Shape::line_segment(
                [pair[0], pair[1]],
                Stroke::new(1.1 * w_mul * end_fade.max(0.45), theme::with_alpha(Color32::from_rgb(248, 254, 255), 0.96 * a * ef)),
            ));
        }
    };

    push_bolt(shapes, &trunk, 1.0);
    push_bolt(shapes, &branch_a, 0.58);
    push_bolt(shapes, &branch_b, 0.54);
    push_bolt(shapes, &branch_c, 0.45);

    // Subtle secondary distant fork on the upper-left open lane for full-bar balance.
    let lx0 = bar.left() + 26.0;
    let left_fork = [
        pos2(lx0, clamp_y(bar.top() + 14.0)),
        pos2(lx0 + 18.0 + jitter(15, 6.0), clamp_y(bar.top() + 26.0)),
        pos2(lx0 + 36.0 + jitter(16, 6.0), clamp_y(bar.top() + 34.0)),
    ];
    push_bolt(shapes, &left_fork, 0.42);

    // Crackling pinpoint glints at major inner fork junctions (keeping start clear of fading word).
    for &p in &[trunk[1], trunk[3], trunk[4]] {
        let ef = edge_fade_4(p, fx_clip, 16.0, 12.0);
        if ef > 0.05 {
            push_diamond_glint(
                shapes,
                p,
                4.8 * strike_env.max(0.55),
                theme::with_alpha(Color32::from_rgb(232, 252, 255), 0.84 * a * ef),
                0.42 * a * ef,
            );
        }
    }
}

fn paint_lightning_arc(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let alpha = if reduced {
        0.55
    } else {
        envelope_3phase(elapsed, 0.05, 0.14, 0.25)
    };
    if alpha <= 0.02 {
        return;
    }
    let st = if reduced { 0.0 } else { stepped_time(elapsed, 22.0) };
    let (jx, jy) = lightning_jolt(elapsed, gi + 3, reduced);
    let y_top = (kw_rect.top() - 5.0 + jy).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 10.0);
    let y_bot = (kw_rect.bottom() + 4.0 + jy).clamp(y_top + 8.0, fx_clip.bottom() - 4.0);
    let h = y_bot - y_top;
    let x_base = kw_rect.right() + 6.0 + jx;
    let flip = if gi.is_multiple_of(2) { 1.0 } else { -1.0 };
    let n1 = (noise_1d(st * 19.0 + gi as f32 * 2.1, 0x1101) - 0.5) * 4.5;
    let n2 = (noise_1d(st * 23.0 + gi as f32 * 3.3, 0x1102) - 0.5) * 4.5;

    let j1 = pos2(x_base + (4.5 + n1) * flip, y_top + h * 0.28);
    let j2 = pos2(x_base + (-2.4 + n2) * flip, y_top + h * 0.50);
    let j3 = pos2(x_base + (5.0 - n1 * 0.7) * flip, y_top + h * 0.76);
    let trunk = [pos2(x_base - 3.0 * flip, y_top), j1, j2, j3, pos2(x_base + 0.4 * flip, y_bot)];
    let branch_a = [
        j1,
        pos2(j1.x + (5.2 + n2 * 0.5) * flip, (j1.y + h * 0.18).min(fx_clip.bottom() - 4.0)),
    ];
    let branch_b = [
        j2,
        pos2(j2.x - (4.8 - n1 * 0.4) * flip, (j2.y + h * 0.20).min(fx_clip.bottom() - 4.0)),
    ];

    draw_feathered_ribbon(painter, &trunk, |_| 4.2, glow_color(Color32::from_rgb(84, 178, 255), 0.48 * alpha), Color32::TRANSPARENT);
    draw_two_pass_polyline(
        painter,
        &trunk,
        2.8,
        theme::with_alpha(Color32::from_rgb(88, 224, 255), 0.45 * alpha),
        1.15,
        theme::with_alpha(Color32::from_rgb(248, 254, 255), 0.96 * alpha),
    );
    draw_two_pass_polyline(
        painter,
        &branch_a,
        2.0,
        theme::with_alpha(Color32::from_rgb(76, 214, 255), 0.34 * alpha),
        0.75,
        theme::with_alpha(Color32::from_rgb(244, 252, 255), 0.88 * alpha),
    );
    draw_two_pass_polyline(
        painter,
        &branch_b,
        1.9,
        theme::with_alpha(Color32::from_rgb(76, 214, 255), 0.32 * alpha),
        0.75,
        theme::with_alpha(Color32::from_rgb(244, 252, 255), 0.82 * alpha),
    );
    let mut glint_shapes = Vec::new();
    push_diamond_glint(&mut glint_shapes, j1, 4.4 * alpha, theme::with_alpha(Color32::WHITE, 0.9 * alpha), 0.45 * alpha);
    painter.add(Shape::Vec(glint_shapes));
}

fn paint_ripple_arc(painter: &egui::Painter, c: Pos2, life_t: f32, size: f32, color: Color32) {
    let rx = (1.6 + 6.8 * ease_out_cubic(life_t)) * (size / 2.0).clamp(0.7, 1.3);
    let ry = 0.7 + 2.0 * ease_out_cubic(life_t);
    const SEGS: usize = 8;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let ang = std::f32::consts::PI * (i as f32 / SEGS as f32);
        pts.push(pos2(c.x + ang.cos() * rx, c.y + ang.sin() * ry));
    }
    painter.add(Shape::line(pts, Stroke::new(0.95, color.gamma_multiply(0.85))));
}

fn push_snowflake6_shape(shapes: &mut Vec<Shape>, c: Pos2, size: f32, angle: f32, color: Color32) {
    let r = size.max(2.2);
    shapes.push(Shape::circle_filled(c, r * 0.42, color.gamma_multiply(0.28)));
    let stroke = Stroke::new(0.85, color);
    let barb_stroke = Stroke::new(0.65, color.gamma_multiply(0.82));
    for i in 0..3 {
        let a = angle + i as f32 * (std::f32::consts::PI / 3.0);
        let dir = vec2(a.cos(), a.sin());
        shapes.push(Shape::line_segment([c - dir * r, c + dir * r], stroke));
        // Tiny crystal barbs near both tips.
        for sign in [-1.0f32, 1.0] {
            let tip_base = c + dir * (r * 0.58 * sign);
            for b_off in [-0.55f32, 0.55] {
                let ba = a + b_off;
                let bdir = vec2(ba.cos(), ba.sin()) * (r * 0.34 * sign);
                shapes.push(Shape::line_segment([tip_base, tip_base + bdir], barb_stroke));
            }
        }
    }
}

fn paint_snowflake6(painter: &egui::Painter, c: Pos2, size: f32, angle: f32, color: Color32) {
    let mut shapes = Vec::with_capacity(16);
    push_snowflake6_shape(&mut shapes, c, size, angle, color);
    if !shapes.is_empty() {
        painter.add(Shape::Vec(shapes));
    }
}

/// Rain `mid_back`: deeply feathered cool mist wash, 3 depth layers of slanted streaks inside `bar`,
/// and delicate bottom splash ripple arcs.
fn paint_rain_mid_back(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || alpha <= 0.01 {
        return;
    }

    // Pass 1: Deeply feathered cool slate-blue mist wash strictly inside `bar`.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(46, 88, 138),
        Color32::from_rgb(68, 122, 178),
        0.70 * alpha,
    );
    let h_feather = (w * 0.22).clamp(36.0, 76.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.18,
        bar.center().y + h * 0.08,
        bar.bottom() - 3.0,
        h_feather,
        theme::with_alpha(Color32::from_rgb(112, 174, 226), 0.085 * alpha),
    ));

    // Pass 2: 3 depth layers of slanted raindrop streaks strictly inside `bar` bounds.
    let dir = vec2(-0.26, 1.0).normalized();
    let x_min = bar.left() + 14.0;
    let x_max = bar.right() - 26.0;
    let span_x = (x_max - x_min).max(1.0);
    let y_min = bar.top() + 16.0;
    let y_max = bar.bottom() - 5.0;
    let span_y = (y_max - y_min).max(1.0);
    let rain_fade_rect = Rect::from_min_max(pos2(bar.left(), bar.top() + 12.0), pos2(bar.right(), bar.bottom() - 2.0));
    let streak_taper = |t: f32| {
        let s = (t * std::f32::consts::PI).sin().max(0.0);
        s.powf(0.65)
    };

    for i in 0..28usize {
        let layer = i % 3;
        let (len, width, base_a, speed, col) = match layer {
            0 => (7.5 + (i % 5) as f32 * 0.6, 0.72, 0.26, 0.48, Color32::from_rgb(148, 198, 238)),
            1 => (10.5 + (i % 4) as f32 * 0.8, 1.05, 0.48, 0.74, Color32::from_rgb(186, 224, 250)),
            _ => (13.2 + (i % 3) as f32 * 0.9, 1.40, 0.70, 1.02, Color32::from_rgb(220, 244, 255)),
        };
        let seed_x = hash_u32(i as u32 * 37 + 11) as f32 / u32::MAX as f32;
        let seed_y = hash_u32(i as u32 * 73 + 29) as f32 / u32::MAX as f32;
        let cyc = if reduced { seed_y } else { (seed_y + phase * speed).fract() };
        let cy = y_min + cyc * span_y;
        let cx = x_min + ((seed_x - cyc * 0.08).rem_euclid(1.0)) * span_x;
        let mid = pos2(cx, cy);
        let ef = edge_fade_4(mid, rain_fade_rect, 18.0, 10.0);
        let sa = base_a * alpha * ef;
        if sa <= 0.02 {
            continue;
        }
        let p0 = mid - dir * (len * 0.5);
        let p1 = mid + dir * (len * 0.5);
        let pts = [p0, mid, p1];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| width * streak_taper(t),
            theme::with_alpha(col, sa),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: 6 tiny expanding splash/ripple arcs + subtle glint dots near the lower glass edge.
    for ri in 0..6usize {
        let u = 0.12 + (ri as f32 / 5.0) * 0.72;
        let rx_pos = bar.left() + w * u;
        let cyc = if reduced { 0.42 } else { (phase * 0.85 + ri as f32 * 0.31).fract() };
        let ry_pos = bar.bottom() - 7.0 - (ri % 2) as f32 * 2.5;
        let center = pos2(rx_pos, ry_pos);
        let ef = edge_fade_4(center, bar, 18.0, 5.0);
        let ra = (1.0 - cyc) * (cyc * 4.0).min(1.0) * 0.72 * alpha * ef;
        if ra <= 0.03 {
            continue;
        }
        let rx = 2.5 + 6.5 * ease_out_cubic(cyc);
        let ry = 1.0 + 1.8 * ease_out_cubic(cyc);
        push_ellipse_arc_feathered(
            shapes,
            center,
            rx,
            ry,
            0.0,
            0.0,
            std::f32::consts::PI,
            10,
            0.9,
            theme::with_alpha(Color32::from_rgb(198, 232, 255), ra),
            bar,
        );
        if cyc < 0.35 {
            let ga = (1.0 - cyc / 0.35) * 0.65 * alpha * ef;
            shapes.push(Shape::circle_filled(center + vec2(0.0, -1.0), 0.9, theme::with_alpha(Color32::from_rgb(232, 248, 255), ga)));
        }
    }
}

/// Snow `mid_back`: subtle frosty haze, soft blurred background bokeh flakes, distinct 6-point
/// crystalline snowflakes with gentle sinusoidal drift, and frosty pinpoint glints.
fn paint_snow_mid_back(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || ignite <= 0.01 {
        return;
    }

    // Pass 1: Subtle feathered frosty cool haze strictly inside `bar`.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(116, 182, 236),
        Color32::from_rgb(164, 214, 248),
        0.58 * ignite,
    );
    let h_feather = (w * 0.20).clamp(32.0, 68.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.16,
        bar.center().y,
        bar.bottom() - 4.0,
        h_feather,
        theme::with_alpha(Color32::from_rgb(206, 236, 255), 0.065 * ignite),
    ));

    let x_min = bar.left() + 14.0;
    let x_max = bar.right() - 26.0;
    let span_x = (x_max - x_min).max(1.0);
    let y_min = bar.top() + 16.0;
    let y_max = bar.bottom() - 6.0;
    let span_y = (y_max - y_min).max(1.0);
    let snow_fade_rect = Rect::from_min_max(pos2(bar.left(), bar.top() + 12.0), pos2(bar.right(), bar.bottom() - 2.0));

    // Pass 2a: 12 soft blurred background bokeh flakes.
    for i in 0..12usize {
        let sx = hash_u32(i as u32 * 53 + 7) as f32 / u32::MAX as f32;
        let sy = hash_u32(i as u32 * 97 + 13) as f32 / u32::MAX as f32;
        let cyc = if reduced { sy } else { (sy + phase * (0.08 + (i % 3) as f32 * 0.025)).fract() };
        let sway = if reduced { 0.0 } else { (phase * 0.85 + i as f32 * 1.4).sin() * 6.5 };
        let px = (x_min + sx * span_x + sway).clamp(bar.left() + 10.0, bar.right() - 22.0);
        let py = y_min + cyc * span_y;
        let pos = pos2(px, py);
        let ef = edge_fade_4(pos, snow_fade_rect, 18.0, 10.0);
        let r = 3.4 + (i % 4) as f32 * 0.9;
        let ba = (0.14 + (i % 3) as f32 * 0.045) * ignite * ef;
        if ba > 0.02 {
            shapes.push(radial_glow_shape(pos, r, r, theme::with_alpha(Color32::from_rgb(214, 238, 255), ba), Color32::TRANSPARENT, 14));
        }
    }

    // Pass 2b: 11 distinct tiny 6-point crystalline snowflakes with gentle rotation & drift.
    for i in 0..11usize {
        let sx = hash_u32(i as u32 * 41 + 101) as f32 / u32::MAX as f32;
        let sy = hash_u32(i as u32 * 83 + 59) as f32 / u32::MAX as f32;
        let speed = 0.12 + (i % 3) as f32 * 0.04;
        let cyc = if reduced { sy } else { (sy + phase * speed).fract() };
        let sway = if reduced { 0.0 } else { (phase * 1.1 + i as f32 * 1.9).sin() * 7.5 };
        let px = (x_min + sx * span_x + sway).clamp(bar.left() + 12.0, bar.right() - 24.0);
        let py = y_min + cyc * span_y;
        let pos = pos2(px, py);
        let ef = edge_fade_4(pos, snow_fade_rect, 18.0, 10.0);
        let sz = 2.6 + (i % 4) as f32 * 0.72;
        let ang = if reduced { i as f32 * 0.45 } else { i as f32 * 0.45 + phase * (0.45 + (i % 3) as f32 * 0.2) };
        let fa = (0.58 + (i % 3) as f32 * 0.14) * ignite * ef;
        if fa > 0.04 {
            push_snowflake6_shape(shapes, pos, sz, ang, theme::with_alpha(Color32::from_rgb(236, 248, 255), fa));
            // Pass 3: Subtle frosty pinpoint glint on hero crystals.
            if i % 3 == 0 {
                let tw = if reduced { 0.75 } else { 0.55 + 0.45 * (phase * 3.2 + i as f32).sin().abs() };
                push_diamond_glint(shapes, pos, 2.0 + (i % 2) as f32 * 0.8, theme::with_alpha(Color32::from_rgb(244, 252, 255), 0.55 * ignite * tw * ef), 0.18 * ignite * tw * ef);
            }
        }
    }
}

/// Stars `mid_back`: deep-night celestial wash, balanced twinkling 4-point cross-stars and pinpoint
/// dust stars across full bar width, and a crisp tapered shooting star.
fn paint_stars_mid_back(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || ignite <= 0.01 {
        return;
    }

    // Pass 1: Rich deep-night celestial wash spanning full bar width.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(18, 26, 68),
        Color32::from_rgb(30, 24, 76),
        0.85 * ignite,
    );
    shapes.push(radial_glow_shape(
        bar.center() + vec2(w * 0.12, -h * 0.06),
        w * 0.36,
        h * 0.52,
        theme::with_alpha(Color32::from_rgb(92, 128, 212), 0.10 * ignite),
        Color32::TRANSPARENT,
        22,
    ));

    // Pass 2a: 18 pinpoint dust stars balanced left/center/right.
    for i in 0..18usize {
        let sx = hash_u32(i as u32 * 67 + 17) as f32 / u32::MAX as f32;
        let sy = hash_u32(i as u32 * 113 + 31) as f32 / u32::MAX as f32;
        let u = 0.06 + sx * 0.82;
        let v = 0.16 + sy * 0.68;
        let pos = pos2(bar.left() + w * u, bar.top() + h * v);
        let ef = edge_fade_4(pos, bar, 16.0, 6.0);
        let tw = if reduced { 0.80 } else {
            let s = (phase * (2.2 + (i % 5) as f32 * 0.45) + i as f32 * 1.7).sin();
            0.42 + 0.58 * s * s
        };
        let col = match i % 3 {
            0 => Color32::from_rgb(255, 240, 194),
            1 => Color32::from_rgb(236, 244, 255),
            _ => Color32::from_rgb(186, 214, 255),
        };
        let a = 0.72 * ignite * tw * ef;
        if a > 0.04 {
            let r = 0.8 + (i % 3) as f32 * 0.35;
            shapes.push(radial_glow_shape(pos, r * 2.4, r * 2.4, glow_color(col, a * 0.45), Color32::TRANSPARENT, 8));
            shapes.push(Shape::circle_filled(pos, r, theme::with_alpha(col, a)));
        }
    }

    // Pass 2b: 9 varied-size twinkling 4-point cross-star glints balanced left/center/right.
    let hero_stars: [(f32, f32, f32, Color32); 9] = [
        (0.11, 0.28, 3.8, Color32::from_rgb(238, 246, 255)),
        (0.24, 0.72, 2.9, Color32::from_rgb(255, 236, 178)),
        (0.38, 0.22, 4.4, Color32::from_rgb(255, 244, 206)),
        (0.51, 0.74, 3.1, Color32::from_rgb(198, 224, 255)),
        (0.61, 0.30, 5.2, Color32::from_rgb(255, 238, 184)),
        (0.71, 0.64, 3.6, Color32::from_rgb(238, 246, 255)),
        (0.79, 0.24, 4.8, Color32::from_rgb(212, 232, 255)),
        (0.86, 0.56, 3.3, Color32::from_rgb(255, 238, 188)),
        (0.46, 0.42, 2.7, Color32::from_rgb(246, 250, 255)),
    ];
    for (si, &(u, v, r, col)) in hero_stars.iter().enumerate() {
        let pos = pos2(bar.left() + w * u, bar.top() + h * v);
        let ef = edge_fade_4(pos, bar, 16.0, 6.0);
        let tw = if reduced { 0.85 } else {
            let s = (phase * (2.6 + (si % 4) as f32 * 0.55) + si as f32 * 1.15).sin();
            0.52 + 0.48 * s * s
        };
        let a = 0.88 * ignite * tw * ef;
        if a > 0.04 {
            push_diamond_glint(shapes, pos, r * (0.85 + 0.18 * tw), theme::with_alpha(col, a), 0.30 * a);
        }
    }

    // Pass 3: Crisp tapered shooting-star streak arcing gently across upper-right/center sky.
    let cyc = if reduced { 0.52 } else { (phase * 0.42).fract() };
    if cyc < 0.72 {
        let p = cyc / 0.72;
        let head_u = 0.48 + p * 0.38;
        let head_v = 0.18 + p * 0.36;
        let tail_u = head_u - 0.15;
        let tail_v = head_v - 0.14;
        let head = pos2(bar.left() + w * head_u, bar.top() + h * head_v);
        let tail = pos2(bar.left() + w * tail_u, bar.top() + h * tail_v);
        let mid = pos2((head.x + tail.x) * 0.5, (head.y + tail.y) * 0.5 - 1.5);
        let fade = (p * 4.5).min(1.0) * (1.0 - ((p - 0.55) / 0.45).clamp(0.0, 1.0));
        let ef = edge_fade_4(head, bar, 16.0, 6.0);
        let sa = 0.82 * ignite * fade * ef;
        if sa > 0.03 {
            shapes.push(feathered_ribbon_shape(
                &[tail, mid, head],
                |t| 2.0 * t.max(0.0).powf(1.3),
                glow_color(Color32::from_rgb(184, 224, 255), sa * 0.65),
                Color32::TRANSPARENT,
            ));
            shapes.push(feathered_ribbon_shape(
                &[tail, mid, head],
                |t| 0.9 * t.max(0.0).powf(1.4),
                theme::with_alpha(Color32::from_rgb(246, 252, 255), sa),
                Color32::TRANSPARENT,
            ));
            push_diamond_glint(shapes, head, 4.0, theme::with_alpha(Color32::WHITE, sa), 0.38 * sa);
        }
    }
}

/// Glitch `mid_back`: layered RGB chromatic scanline bands + translucent slice blocks + pixel dashes.
fn paint_glitch_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    if ignite <= 0.01 {
        return;
    }
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(42, 224, 255),
        Color32::from_rgb(232, 58, 198),
        0.38 * ignite,
    );
    let st = if reduced { 0.0 } else { stepped_time(phase, 12.0) };
    let max_r = (bar.right() - 28.0).max(bar.left() + 60.0);
    let w = max_r - bar.left() - 12.0;

    // Translucent wide chromatic tear bands in the open right/center half for clear depth.
    let bands: [(f32, f32, f32, f32, bool); 4] = [
        (0.24, 0.48, 0.44, 6.5, true),
        (0.46, 0.56, 0.38, 8.0, false),
        (0.66, 0.42, 0.50, 6.0, true),
        (0.80, 0.60, 0.34, 5.5, false),
    ];
    for (bi, &(yf, xf, len_f, h, is_cyan)) in bands.iter().enumerate() {
        let jx = (noise_1d(st * 13.0 + bi as f32 * 4.3, 0x61A0 + bi as u32) - 0.5) * 18.0;
        let x0 = (bar.left() + 12.0 + w * xf + jx).clamp(bar.left() + 10.0, max_r - 24.0);
        let x1 = (x0 + w * len_f).min(max_r);
        let y = bar.top() + bar.height() * yf;
        let ef = edge_fade_4(pos2((x0 + x1) * 0.5, y), fx_clip, 18.0, 9.0);
        if ef <= 0.03 || x1 <= x0 + 18.0 {
            continue;
        }
        let col = if is_cyan { Color32::from_rgb(48, 236, 255) } else { Color32::from_rgb(248, 56, 198) };
        let mid_c = theme::with_alpha(col, 0.16 * ignite * ef);
        let pts = [pos2(x0, y), pos2((x0 + x1) * 0.5, y), pos2(x1, y)];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| h * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6),
            mid_c,
            Color32::TRANSPARENT,
        ));
    }

    // 9 thin feathered RGB chromatic-split scanline bars across full bar width.
    let specs: [(f32, f32, f32, usize); 9] = [
        (0.18, 0.08, 0.34, 0),
        (0.28, 0.52, 0.38, 1),
        (0.38, 0.22, 0.28, 2),
        (0.48, 0.58, 0.34, 0),
        (0.58, 0.44, 0.42, 1),
        (0.68, 0.14, 0.36, 0),
        (0.76, 0.50, 0.38, 2),
        (0.84, 0.62, 0.28, 1),
        (0.34, 0.66, 0.28, 0),
    ];
    for (si, &(yf, xf, len_f, kind)) in specs.iter().enumerate() {
        let jx = (noise_1d(st * 17.0 + si as f32 * 3.1, 0x61C1 + si as u32) - 0.5) * 24.0;
        let x0 = (bar.left() + 12.0 + w * xf + jx).clamp(bar.left() + 10.0, max_r - 24.0);
        let x1 = (x0 + w * len_f).min(max_r);
        if x1 <= x0 + 12.0 {
            continue;
        }
        let y = bar.top() + bar.height() * yf;
        let ef = edge_fade_4(pos2((x0 + x1) * 0.5, y), fx_clip, 16.0, 9.0);
        if ef <= 0.03 {
            continue;
        }
        let (main_col, split_col) = match kind {
            0 => (Color32::from_rgb(56, 238, 255), Color32::from_rgb(255, 62, 198)),
            1 => (Color32::from_rgb(255, 62, 198), Color32::from_rgb(56, 238, 255)),
            _ => (Color32::from_rgb(236, 252, 255), Color32::from_rgb(164, 88, 255)),
        };
        let pts = [pos2(x0, y), pos2((x0 + x1) * 0.5, y), pos2(x1, y)];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 2.0 * (t * std::f32::consts::PI).sin(),
            glow_color(main_col, 0.42 * ignite * ef),
            Color32::TRANSPARENT,
        ));
        let pts_s = [pos2(x0 + 4.0, y + 1.8), pos2((x0 + x1) * 0.5 + 4.0, y + 1.8), pos2(x1 + 4.0, y + 1.8)];
        shapes.push(feathered_ribbon_shape(
            &pts_s,
            |t| 1.1 * (t * std::f32::consts::PI).sin(),
            glow_color(split_col, 0.30 * ignite * ef),
            Color32::TRANSPARENT,
        ));
    }

    // Crisp stepped pixel-dash & micro-block fragments in open right lane.
    for pi in 0..12usize {
        let fx = noise_1d(st * 23.0 + pi as f32 * 5.7, 0x6200 + pi as u32);
        let fy = noise_1d(st * 19.0 + pi as f32 * 4.3, 0x6300 + pi as u32);
        let x = bar.left() + 18.0 + w * (0.48 + 0.48 * fx).min(0.95);
        let y = bar.top() + 14.0 + (bar.height() - 26.0).max(8.0) * fy;
        let ef = edge_fade_4(pos2(x, y), fx_clip, 14.0, 9.0);
        if ef <= 0.05 {
            continue;
        }
        let col = match pi % 3 {
            0 => Color32::from_rgb(56, 240, 255),
            1 => Color32::from_rgb(255, 62, 198),
            _ => Color32::from_rgb(238, 252, 255),
        };
        let dw = 8.0 + (pi % 4) as f32 * 6.5;
        let dh = if pi % 4 == 0 { 3.2 } else { 1.8 };
        shapes.push(Shape::rect_filled(
            Rect::from_min_size(pos2(x, y), vec2(dw, dh)),
            0.4,
            theme::with_alpha(col, (if pi % 4 == 0 { 0.34 } else { 0.56 }) * ignite * ef),
        ));
    }
}

fn paint_glitch_scanlines(painter: &egui::Painter, kw_rect: Rect, elapsed: f32, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    let trig = if !reduced && elapsed < 0.30 { 1.0 - elapsed / 0.30 } else { 0.0 };
    let base_a = ignite * (0.38 + 0.54 * trig);
    if base_a <= 0.02 {
        return;
    }
    let jitter = if trig > 0.0 { ((elapsed * 45.0 + gi as f32).sin() * 2.6) * trig } else { 0.0 };
    let mag = theme::with_alpha(Color32::from_rgb(255, 62, 198), base_a);
    let cyn = theme::with_alpha(Color32::from_rgb(52, 240, 255), base_a);
    let wht = theme::with_alpha(Color32::from_rgb(238, 252, 255), base_a * 0.85);
    let y0 = kw_rect.top() + kw_rect.height() * 0.24;
    let y1 = kw_rect.top() + kw_rect.height() * 0.54;
    let y2 = kw_rect.top() + kw_rect.height() * 0.80;
    let pulse = if reduced { 0.0 } else { (phase * 8.0 + gi as f32).sin() * 1.4 };
    // Slot-locked flanking RGB micro-slices right outside keyword bounds.
    painter.line_segment([pos2(kw_rect.left() - 12.0 + jitter, y0), pos2(kw_rect.left() - 3.0 + jitter, y0)], Stroke::new(1.3, mag));
    painter.line_segment([pos2(kw_rect.left() - 9.0 - jitter, y2), pos2(kw_rect.left() - 2.0 - jitter, y2)], Stroke::new(1.1, cyn));
    painter.line_segment([pos2(kw_rect.right() + 3.0 - jitter, y1), pos2(kw_rect.right() + 13.0 - jitter + pulse, y1)], Stroke::new(1.3, cyn));
    painter.line_segment([pos2(kw_rect.right() + 2.5 + jitter, y0), pos2(kw_rect.right() + 9.0 + jitter, y0)], Stroke::new(1.1, wht));
    painter.line_segment([pos2(kw_rect.right() + 4.0 + jitter, y2), pos2(kw_rect.right() + 11.0 + jitter, y2)], Stroke::new(1.0, mag));
}

/// Crimson `mid_back`: deep velvety blood-red atmospheric wash + sculpted dark-ruby silk/mist tendrils.
fn paint_crimson_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    if ignite <= 0.01 {
        return;
    }
    let beat = if reduced { 0.35 } else { heartbeat_pulse(phase) };
    // Pass 1: Deep velvety full-bar wash + 4-edge feathered lower ruby band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(148, 14, 34),
        Color32::from_rgb(186, 22, 46),
        (0.46 + 0.16 * beat) * ignite,
    );
    let f_w = (bar.width() * 0.18).clamp(28.0, 62.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.44,
        bar.bottom() - 6.0,
        bar.bottom(),
        f_w,
        theme::with_alpha(Color32::from_rgb(138, 12, 30), (0.14 + 0.06 * beat) * ignite),
    ));

    // Pass 2 & 3: 5 sculpted dark-ruby silk/mist tendrils curving gracefully across open bar space.
    let max_r = (bar.right() - 28.0).max(bar.left() + 80.0);
    let usable_w = max_r - bar.left() - 16.0;
    let lanes = [0.24f32, 0.42, 0.62, 0.78, 0.50];
    for (ti, &yf) in lanes.iter().enumerate() {
        let drift = if reduced { 0.0 } else { (phase * 0.55 + ti as f32 * 1.4).sin() * 4.5 };
        let start_x = bar.left() + 12.0 + usable_w * (if ti >= 3 { 0.44 } else { ti as f32 * 0.22 });
        let span = usable_w * (if ti % 2 == 0 { 0.46 } else { 0.36 });
        let end_x = (start_x + span).min(max_r);
        if end_x <= start_x + 28.0 {
            continue;
        }
        let base_y = bar.top() + bar.height() * yf + drift;
        const SEGS: usize = 16;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for s in 0..=SEGS {
            let t = s as f32 / SEGS as f32;
            let x = start_x + (end_x - start_x) * t;
            let wave = (t * std::f32::consts::TAU * 1.2 + phase * 0.8 + ti as f32 * 1.7).sin() * 5.2;
            pts.push(pos2(x, (base_y + wave).clamp(bar.top() + 12.0, bar.bottom() - 8.0)));
        }
        let ef = edge_fade_4(pos2((start_x + end_x) * 0.5, base_y), fx_clip, 18.0, 9.0);
        if ef <= 0.03 {
            continue;
        }
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 6.8 * (t * std::f32::consts::PI).sin(),
            theme::with_alpha(Color32::from_rgb(138, 12, 32), 0.26 * ignite * ef),
            Color32::TRANSPARENT,
        ));
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 2.0 * (t * std::f32::consts::PI).sin(),
            glow_color(Color32::from_rgb(232, 48, 76), (0.22 + 0.14 * beat) * ignite * ef),
            Color32::TRANSPARENT,
        ));
    }
}

fn paint_crimson_beads(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    if ignite <= 0.05 {
        return;
    }
    let y_base = kw_rect.bottom() - 0.5;
    let max_drop_y = (kw_rect.bottom() + 14.0).min(fx_clip.bottom() - 4.0);
    let offsets = [0.20f32, 0.52, 0.82];
    for (bi, &frac) in offsets.iter().enumerate() {
        let x = kw_rect.left() + kw_rect.width() * frac;
        let cycle = if reduced { 0.45 } else { (phase * 0.68 + gi as f32 * 0.37 + bi as f32 * 0.31).fract() };
        if cycle < 0.64 {
            let p = cycle / 0.64;
            let stretch = 2.0 + 4.8 * ease_out_cubic(p);
            let r = 1.2 + 1.25 * p;
            let bead_y = (y_base + stretch).min(max_drop_y);
            let neck_col = theme::with_alpha(Color32::from_rgb(164, 16, 36), 0.78 * ignite);
            let bead_col = theme::with_alpha(Color32::from_rgb(222, 30, 56), 0.94 * ignite);
            painter.line_segment([pos2(x, y_base), pos2(x, bead_y - r * 0.4)], Stroke::new((1.5 - 0.6 * p).max(0.6), neck_col));
            paint_droplet(painter, pos2(x, bead_y), r, bead_col);
            // Tiny white-pink specular highlight on the bead.
            painter.circle_filled(pos2(x - r * 0.25, bead_y - r * 0.22), (r * 0.28).max(0.5), theme::with_alpha(Color32::from_rgb(255, 206, 214), 0.82 * ignite));
        } else {
            let p = (cycle - 0.64) / 0.36;
            let fall_y = (y_base + 6.4 + p * p * 8.0).min(max_drop_y);
            let bot_fade = ((max_drop_y - fall_y) / 5.0).clamp(0.0, 1.0);
            let a = (1.0 - p) * bot_fade * ignite;
            if a > 0.02 {
                paint_droplet(painter, pos2(x, fall_y), 2.1, theme::with_alpha(Color32::from_rgb(218, 28, 52), a));
                painter.circle_filled(pos2(x - 0.5, fall_y - 0.4), 0.55, theme::with_alpha(Color32::from_rgb(255, 210, 218), a * 0.78));
            }
        }
    }
}

/// Two-stage ember color cooling from hot yellow-white core to vivid orange and smoldering red.
pub fn ember_stage_color(life_t: f32) -> Color32 {
    let t = life_t.clamp(0.0, 1.0);
    if t < 0.35 {
        theme::lerp_color(Color32::from_rgb(255, 240, 146), Color32::from_rgb(255, 146, 38), t / 0.35)
    } else {
        theme::lerp_color(Color32::from_rgb(255, 146, 38), Color32::from_rgb(184, 34, 18), (t - 0.35) / 0.65)
    }
}

/// Slow double-pulse heartbeat envelope (`lub-dub`) in `0.0..=1.0` over a ~1.15 s period.
pub fn heartbeat_pulse(phase: f32) -> f32 {
    let cycle = (phase / 1.15).rem_euclid(1.0);
    let lub = (-((cycle - 0.10) / 0.055).powi(2)).exp();
    let dub = 0.72 * (-((cycle - 0.27) / 0.065).powi(2)).exp();
    (lub + dub).clamp(0.0, 1.0)
}

/// Brief damped micro-jolt `(dx, dy)` for Lightning trigger frames using 22 Hz stepped noise.
fn lightning_jolt(elapsed: f32, seed: usize, reduced: bool) -> (f32, f32) {
    if reduced || !(0.0..0.22).contains(&elapsed) {
        return (0.0, 0.0);
    }
    let env = 1.0 - elapsed / 0.22;
    let st = stepped_time(elapsed, 22.0);
    let sx = noise_1d(st * 19.0 + seed as f32 * 3.1, 0x11A0) * 2.0 - 1.0;
    let sy = noise_1d(st * 23.0 + seed as f32 * 5.7, 0x11A1) * 2.0 - 1.0;
    (sx * 1.55 * env, sy * 0.90 * env)
}

/// Converts a landing raindrop in-place into an expanding baseline ripple arc.
fn morph_raindrop_to_ripple(p: &mut Particle, base_y: f32) {
    p.shape = ParticleShape::Ripple;
    p.pos.y = base_y;
    p.vel = Vec2::ZERO;
    p.accel = Vec2::ZERO;
    p.age = 0.0;
    p.life = 0.38;
    p.size = 2.0;
    p.color = Color32::from_rgb(186, 224, 252);
    p.twinkle = 0.0;
    p.sway = 0.0;
}

/// Smooth 4-stop Aurora prismatic palette: emerald -> cyan -> violet -> soft magenta -> emerald.
pub fn aurora_palette(t: f32) -> Color32 {
    let stops = [
        Color32::from_rgb(78, 245, 178),
        Color32::from_rgb(76, 232, 248),
        Color32::from_rgb(168, 126, 255),
        Color32::from_rgb(242, 126, 224),
    ];
    let p = t.rem_euclid(1.0) * stops.len() as f32;
    let i = (p.floor() as usize) % stops.len();
    let j = (i + 1) % stops.len();
    theme::lerp_color(stops[i], stops[j], p.fract())
}

fn paint_aurora_curtains(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || alpha <= 0.01 {
        return;
    }

    // Pass 1: Subtle dark arctic night sky wash spanning full bar width.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(14, 36, 64),
        Color32::from_rgb(34, 24, 72),
        0.85 * alpha,
    );
    shapes.push(radial_glow_shape(
        bar.center() + vec2(0.0, -h * 0.04),
        w * 0.46,
        h * 0.56,
        glow_color(Color32::from_rgb(56, 212, 178), 0.11 * alpha),
        Color32::TRANSPARENT,
        24,
    ));

    // Pass 2: 3 overlapping undulating vertical northern-lights curtains (zero horizontal band seams).
    let x0 = bar.left() + 10.0;
    let x1 = bar.right() - 24.0;
    let span_x = (x1 - x0).max(1.0);
    let top_y = bar.top() + 2.0;
    let bot_y = bar.bottom() - 2.0;
    const COLS: usize = 36;

    // (crest_yf, amp_y, freq, speed, hue_off, fold_freq, peak_alpha)
    let curtains: [(f32, f32, f32, f32, f32, f32, f32); 3] = [
        (0.56, 6.2, 1.8, 0.55, 0.00, 7.0, 0.30),
        (0.68, 5.4, 2.3, -0.42, 0.22, 9.5, 0.28),
        (0.46, 4.8, 1.5, 0.36, 0.52, 6.0, 0.22),
    ];

    let mut hero_crest_pts = Vec::with_capacity(COLS + 1);
    for (ci, &(crest_yf, amp_y, freq, spd, hue_off, fold_freq, peak_a)) in curtains.iter().enumerate() {
        let mut mesh = Mesh::default();
        for i in 0..=COLS {
            let u = i as f32 / COLS as f32;
            let x = x0 + span_x * u;
            let h_fade = (u / 0.14).min((1.0 - u) / 0.16).clamp(0.0, 1.0);
            let smooth_h = h_fade * h_fade * (3.0 - 2.0 * h_fade);
            let t_phase = if reduced { 0.0 } else { phase * spd };
            let wave = (u * std::f32::consts::TAU * freq + t_phase + ci as f32 * 1.7).sin() * amp_y
                + (u * std::f32::consts::TAU * (freq * 0.5) - t_phase * 0.7 + ci as f32).cos() * (amp_y * 0.42);
            let crest_y = (bar.top() + h * crest_yf + wave).clamp(top_y + 10.0, bot_y - 6.0);
            let upper_y = (top_y + (crest_y - top_y) * 0.45).clamp(top_y + 3.0, crest_y - 4.0);

            if ci == 0 {
                hero_crest_pts.push(pos2(x, crest_y));
            }

            let fold_arg = (u * std::f32::consts::TAU * fold_freq + t_phase * 1.4 + ci as f32 * 2.3).sin() * 0.5 + 0.5;
            let fold = 0.42 + 0.58 * fold_arg.max(0.0).powf(1.5);
            let c_crest = aurora_palette((hue_off + u * 0.36 + if reduced { 0.0 } else { phase * 0.04 }).rem_euclid(1.0));
            let c_upper = aurora_palette((hue_off + 0.42 + u * 0.28 + if reduced { 0.0 } else { phase * 0.04 }).rem_euclid(1.0));

            let a_crest = peak_a * alpha * smooth_h * fold;
            let a_upper = peak_a * 0.58 * alpha * smooth_h * fold;
            mesh.colored_vertex(pos2(x, top_y), Color32::TRANSPARENT);
            mesh.colored_vertex(pos2(x, upper_y), theme::with_alpha(c_upper, a_upper));
            mesh.colored_vertex(pos2(x, crest_y), theme::with_alpha(c_crest, a_crest));
            mesh.colored_vertex(pos2(x, bot_y), Color32::TRANSPARENT);
        }
        for i in 0..COLS as u32 {
            let b = i * 4;
            for r in 0..3u32 {
                let i0 = b + r;
                mesh.add_triangle(i0, i0 + 1, i0 + 4);
                mesh.add_triangle(i0 + 1, i0 + 5, i0 + 4);
            }
        }
        shapes.push(Shape::mesh(mesh));
    }

    // Pass 3: Luminous emerald-mint lower-crest filament + 7 delicate background star glints.
    let taper = |t: f32| {
        let s = (t * std::f32::consts::PI).sin().max(0.0);
        s.powf(0.8)
    };
    shapes.push(feathered_ribbon_shape(
        &hero_crest_pts,
        |t| 3.2 * taper(t),
        glow_color(Color32::from_rgb(86, 248, 194), 0.36 * alpha),
        Color32::TRANSPARENT,
    ));
    shapes.push(feathered_ribbon_shape(
        &hero_crest_pts,
        |t| 1.2 * taper(t),
        theme::with_alpha(Color32::from_rgb(206, 255, 236), 0.54 * alpha),
        Color32::TRANSPARENT,
    ));
    for (si, &(u, v, r)) in [
        (0.12f32, 0.22f32, 2.4f32),
        (0.28, 0.18, 2.0),
        (0.42, 0.26, 2.8),
        (0.58, 0.20, 2.2),
        (0.70, 0.28, 3.0),
        (0.80, 0.19, 2.5),
        (0.87, 0.32, 2.2),
    ]
    .iter()
    .enumerate()
    {
        let pt = pos2(bar.left() + w * u, bar.top() + h * v);
        let tw = if reduced { 0.80 } else { 0.55 + 0.45 * (phase * 2.8 + si as f32 * 1.4).sin().abs() };
        let ef = edge_fade_4(pt, bar, 16.0, 7.0);
        if ef > 0.05 {
            push_diamond_glint(shapes, pt, r, theme::with_alpha(Color32::from_rgb(228, 248, 255), 0.68 * alpha * tw * ef), 0.22 * alpha * tw * ef);
        }
    }
}

/// Wind `mid_back`: airy breeze wash, 6 layered horizontal gust ribbons (with 2 gentle leading curls),
/// crisp motion-echo streamlines, and 10 tiny swept dust/leaf flecks in literal horizontal flow.
fn paint_wind_mid_back(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 12.0;
    let x1 = bar.right() - 26.0;
    let span = x1 - x0;
    if span < 30.0 || ignite <= 0.01 {
        return;
    }

    // Pass 1: Airy cyan-silver breeze wash.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(104, 204, 228),
        Color32::from_rgb(166, 234, 246),
        0.48 * ignite,
    );

    // Pass 2: 6 layered horizontal rushing gust ribbons with smooth two-ended feathering.
    let tracks: [(f32, f32, f32, f32, bool); 6] = [
        (0.20, 0.05, 0.48, 0.34, false),
        (0.34, 0.42, 0.64, 0.44, true),
        (0.48, 0.18, 0.56, 0.38, false),
        (0.62, 0.68, 0.72, 0.42, true),
        (0.74, 0.30, 0.52, 0.36, false),
        (0.84, 0.80, 0.44, 0.30, false),
    ];
    let taper = |t: f32| {
        let s = (t * std::f32::consts::PI).sin().max(0.0);
        s.powf(0.85)
    };
    for (ti, &(yf, off, speed, tail_len, curl)) in tracks.iter().enumerate() {
        let head_f = if reduced { 0.45 + ti as f32 * 0.08 } else { (phase * speed + off).fract() };
        let y_base = bar.top() + bar.height() * yf;
        const SEGS: usize = 20;
        let mut pts = Vec::with_capacity(SEGS + 1);
        let mut ef_sum = 0.0;
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let xf = (head_f - tail_len * (1.0 - u)).clamp(0.0, 1.0);
            let x = x0 + xf * span;
            let ripple = (xf * std::f32::consts::TAU * 1.8 + ti as f32 * 1.3).sin() * 2.2;
            let tip_curl = if curl && u > 0.76 {
                let cu = (u - 0.76) / 0.24;
                -(cu * std::f32::consts::PI * 0.9).sin() * 4.2
            } else {
                0.0
            };
            let pt = pos2(x, (y_base + ripple + tip_curl).clamp(bar.top() + 5.0, bar.bottom() - 5.0));
            ef_sum += edge_fade_4(pt, bar, 18.0, 6.0);
            pts.push(pt);
        }
        let avg_ef = ef_sum / (SEGS + 1) as f32;
        let cycle_fade = (head_f * 4.5).min(1.0) * ((1.0 - head_f) * 3.8 + 0.15).clamp(0.0, 1.0);
        let a = ignite * cycle_fade * avg_ef;
        if a <= 0.02 {
            continue;
        }
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 3.0 * taper(t),
            glow_color(Color32::from_rgb(138, 232, 248), 0.36 * a),
            Color32::TRANSPARENT,
        ));
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 1.15 * taper(t),
            theme::with_alpha(Color32::from_rgb(232, 252, 255), 0.58 * a),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: 10 tiny swept dust/leaf flecks in literal horizontal flow across full bar width.
    for fi in 0..10usize {
        let sx = hash_u32(fi as u32 * 43 + 19) as f32 / u32::MAX as f32;
        let sy = hash_u32(fi as u32 * 79 + 7) as f32 / u32::MAX as f32;
        let u = if reduced { 0.10 + sx * 0.78 } else { (sx + phase * (0.55 + (fi % 3) as f32 * 0.18)).fract() };
        let x = x0 + u * span;
        let y = bar.top() + 8.0 + sy * (bar.height() - 16.0) + (if reduced { 0.0 } else { (phase * 3.2 + fi as f32).sin() * 2.0 });
        let p = pos2(x, y);
        let ef = edge_fade_4(p, bar, 18.0, 6.0);
        let a = 0.62 * ignite * ef;
        if a <= 0.03 {
            continue;
        }
        let len = 5.0 + (fi % 3) as f32 * 2.8;
        let pts = [pos2(x - len, y), pos2(x - len * 0.4, y - 0.3), pos2(x, y)];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 1.2 * taper(t),
            theme::with_alpha(Color32::from_rgb(218, 248, 255), a),
            Color32::TRANSPARENT,
        ));
        if fi % 3 == 0 {
            shapes.push(Shape::circle_filled(p, 1.0, theme::with_alpha(Color32::from_rgb(206, 240, 232), a * 0.85)));
        }
    }
}

/// Shatter `mid_back`: cool crystalline wash + spiderweb fracture web + faceted angular glass shards.
fn paint_shatter_mid_back(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    elapsed: f32,
    reduced: bool,
) {
    if ignite <= 0.01 {
        return;
    }
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(136, 214, 248),
        Color32::from_rgb(196, 236, 255),
        0.34 * ignite,
    );
    let max_r = (bar.right() - 30.0).max(bar.left() + 80.0);
    let center = pos2(bar.left() + (max_r - bar.left()) * 0.68, bar.center().y + 2.0);
    let grow = if reduced { 1.0 } else { ease_out_cubic((elapsed / 0.16).clamp(0.0, 1.0)) };

    // Spiderweb fracture hairlines radiating into the right open lane.
    let rays = 7usize;
    let mut ring_a = Vec::with_capacity(rays + 1);
    let mut ring_b = Vec::with_capacity(rays + 1);
    for i in 0..rays {
        let ang = (i as f32 / rays as f32) * std::f32::consts::TAU + 0.25;
        let dir = vec2(ang.cos(), ang.sin() * 0.65);
        let len = (24.0 + (i % 3) as f32 * 10.0) * grow;
        let p0 = center + dir * 3.0;
        let p1 = center + dir * (len * 0.52);
        let p2 = center + dir * len;
        let ef = edge_fade_4(p1, fx_clip, 14.0, 9.0);
        if ef > 0.03 {
            shapes.push(Shape::line_segment([p0, p2], Stroke::new(2.2, theme::with_alpha(Color32::from_rgb(132, 224, 255), 0.18 * ignite * ef))));
            shapes.push(Shape::line_segment([p0, p2], Stroke::new(0.85, theme::with_alpha(Color32::from_rgb(242, 252, 255), 0.52 * ignite * ef))));
        }
        ring_a.push(p1);
        ring_b.push(p2);
    }
    for ring in [&ring_a, &ring_b] {
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            let mid = pos2((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
            let ef = edge_fade_4(mid, fx_clip, 14.0, 9.0);
            if ef > 0.04 {
                shapes.push(Shape::line_segment([a, b], Stroke::new(0.65, theme::with_alpha(Color32::from_rgb(218, 246, 255), 0.30 * ignite * ef))));
            }
        }
    }

    // 10 distinct angular crystalline glass shard polygons drifting gently across open bar space.
    let shards: [(f32, f32, f32, f32); 10] = [
        (0.10, 0.32, 8.0, 0.4),
        (0.24, 0.72, 6.5, 1.3),
        (0.42, 0.28, 7.5, -0.5),
        (0.56, 0.74, 9.0, 0.9),
        (0.62, 0.34, 11.0, 0.2),
        (0.71, 0.68, 12.5, -0.7),
        (0.79, 0.30, 10.0, 1.1),
        (0.84, 0.58, 13.0, -0.3),
        (0.91, 0.38, 9.5, 0.6),
        (0.94, 0.72, 7.5, 1.8),
    ];
    for (si, &(xf, yf, rad, base_ang)) in shards.iter().enumerate() {
        let drift = if reduced { 0.0 } else { (phase * 0.65 + si as f32 * 1.1).sin() * 2.4 };
        let sc = pos2(bar.left() + 14.0 + (max_r - bar.left() - 14.0) * xf, bar.top() + bar.height() * yf + drift);
        let ef = edge_fade_4(sc, fx_clip, 14.0, 9.0);
        if ef <= 0.04 {
            continue;
        }
        let ang = base_ang + if reduced { 0.0 } else { (phase * 0.45 + si as f32).sin() * 0.14 };
        let (sa, ca) = ang.sin_cos();
        let rot = |dx: f32, dy: f32| pos2(sc.x + dx * ca - dy * sa, sc.y + dx * sa + dy * ca);
        let p0 = rot(rad, 0.0);
        let p1 = rot(-rad * 0.35, -rad * 0.55);
        let p2 = rot(-rad * 0.85, rad * 0.18);
        let p3 = rot(rad * 0.12, rad * 0.52);
        let mut mesh = Mesh::default();
        let c_hi = theme::with_alpha(Color32::from_rgb(240, 252, 255), 0.36 * ignite * ef);
        let c_lo = theme::with_alpha(Color32::from_rgb(138, 222, 252), 0.16 * ignite * ef);
        mesh.colored_vertex(p0, c_hi);
        mesh.colored_vertex(p1, c_hi);
        mesh.colored_vertex(p2, c_lo);
        mesh.colored_vertex(p3, c_lo);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        shapes.push(Shape::mesh(mesh));
        // Lit specular bevel edges.
        shapes.push(Shape::line_segment([p0, p1], Stroke::new(1.0, theme::with_alpha(Color32::WHITE, 0.72 * ignite * ef))));
        shapes.push(Shape::line_segment([p0, p3], Stroke::new(0.75, theme::with_alpha(Color32::from_rgb(186, 238, 255), 0.48 * ignite * ef))));
        if si % 3 == 1 {
            push_diamond_glint(shapes, p0, 3.2, theme::with_alpha(Color32::WHITE, 0.74 * ignite * ef), 0.30 * ignite * ef);
        }
    }
}

fn paint_shatter_fractures(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let alpha = if reduced {
        0.55
    } else if elapsed < 0.08 {
        1.0
    } else {
        (1.0 - (elapsed - 0.08) / 0.42).clamp(0.0, 1.0)
    };
    if alpha <= 0.02 {
        return;
    }
    let c = kw_rect.center();
    let rays = 6usize;
    let halo_col = theme::with_alpha(Color32::from_rgb(138, 226, 255), 0.32 * alpha);
    let core_col = theme::with_alpha(Color32::from_rgb(248, 253, 255), 0.92 * alpha);
    let grow = if reduced { 1.0 } else { ease_out_cubic((elapsed / 0.10).clamp(0.0, 1.0)) };
    for i in 0..rays {
        let ang = (i as f32 / rays as f32) * std::f32::consts::TAU + (gi as f32 * 0.7) + 0.35;
        let dir = vec2(ang.cos(), ang.sin());
        let perp = vec2(-dir.y, dir.x);
        let len = (14.0 + (i % 3) as f32 * 5.0) * grow;
        let clamp_p = |p: Pos2| pos2(p.x.clamp(fx_clip.left() + 2.0, fx_clip.right() - 2.0), p.y.clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 4.0));
        let p0 = clamp_p(c + dir * (kw_rect.width() * 0.25).min(10.0));
        let p1 = clamp_p(c + dir * (len * 0.52) + perp * if i.is_multiple_of(2) { 2.4 } else { -2.4 });
        let p2 = clamp_p(c + dir * len);
        let seg = vec![p0, p1, p2];
        painter.add(Shape::line(seg.clone(), Stroke::new(2.4, halo_col)));
        painter.add(Shape::line(seg, Stroke::new(0.95, core_col)));
    }
}

fn paint_abyss_ripples(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    if ignite <= 0.05 {
        return;
    }
    let cx = kw_rect.center().x;
    let base_y = (kw_rect.bottom() + 2.0).min(fx_clip.bottom() - 5.0);
    for ri in 0..2usize {
        let cyc = if reduced { 0.42 + ri as f32 * 0.28 } else { (phase * 0.56 + gi as f32 * 0.25 + ri as f32 * 0.5).fract() };
        let rx = (kw_rect.width() * 0.58).max(16.0) * (1.0 - 0.30 * cyc);
        let ry = (2.7 - 0.9 * cyc).max(0.8);
        let y = (base_y + cyc * 4.5).min(fx_clip.bottom() - 3.5);
        let ef = edge_fade_4(pos2(cx, y), fx_clip, 10.0, 5.0);
        let a = (1.0 - cyc) * (cyc * 4.0).min(1.0) * 0.52 * ignite * ef;
        if a <= 0.02 {
            continue;
        }
        const SEGS: usize = 16;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let ang = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
            pts.push(pos2(cx + ang.cos() * rx, y + ang.sin() * ry));
        }
        painter.add(Shape::line(pts.clone(), Stroke::new(1.5, theme::with_alpha(Color32::from_rgb(122, 106, 238), a * 0.70))));
        painter.add(Shape::line(pts, Stroke::new(0.75, theme::with_alpha(Color32::from_rgb(118, 224, 248), a * 0.65))));
    }
}

fn paint_petal(painter: &egui::Painter, c: Pos2, size: f32, angle: f32, color: Color32) {
    let rx = size.max(1.4);
    let ry = rx * 0.55;
    let (sin_a, cos_a) = angle.sin_cos();
    const SEGS: usize = 10;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, color);
    for i in 0..SEGS {
        let t = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        let lx = t.cos() * rx;
        let ly = t.sin() * ry;
        mesh.colored_vertex(c + vec2(lx * cos_a - ly * sin_a, lx * sin_a + ly * cos_a), color.gamma_multiply(0.85));
    }
    for i in 0..SEGS as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SEGS as u32);
    }
    painter.add(Shape::mesh(mesh));
}

/// Smoke `mid_back`: soft layered billowing charcoal/silver-slate plumes with curling wisps
/// and subtle rim sheen across open bar space (deeply feathered, low alpha so letters stay crisp).
fn paint_smoke_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    // Pass 1: Charcoal / silver-slate atmospheric dual wash + deeply feathered soft base haze.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(86, 92, 108),
        Color32::from_rgb(142, 148, 166),
        0.58 * alpha,
    );
    let f_w = (w * 0.22).clamp(32.0, 68.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.34,
        bar.bottom() - h * 0.28,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(132, 138, 156), 0.11 * alpha),
    ));

    // Pass 2: 5 layered billowing multi-lobe smoke plumes drifting gently across open bar space.
    const PLUMES: [(f32, f32, f32, f32); 5] = [
        (0.14, 0.72, 28.0, 15.0),
        (0.32, 0.62, 24.0, 13.0),
        (0.52, 0.70, 32.0, 16.0),
        (0.71, 0.56, 26.0, 14.0),
        (0.86, 0.68, 25.0, 14.0),
    ];
    for (pi, &(xf, yf, rx0, ry0)) in PLUMES.iter().enumerate() {
        let drift_x = if reduced { 0.0 } else { (phase * 0.38 + pi as f32 * 1.4).sin() * 8.0 };
        let drift_y = if reduced { 0.0 } else { (phase * 0.32 + pi as f32 * 1.9).cos() * 2.5 };
        let cx = bar.left() + w * xf + drift_x;
        let cy = bar.top() + h * yf + drift_y;
        let ef = edge_fade_4(pos2(cx, cy), fx_clip, 26.0, 10.0);
        if ef <= 0.02 {
            continue;
        }
        let swell = if reduced { 1.0 } else { 0.94 + 0.08 * (phase * 0.5 + pi as f32 * 1.7).sin() };
        let rx = rx0 * swell;
        let ry = ry0 * swell;
        // Core shadow lobe + offset billowing secondary lobes.
        shapes.push(radial_glow_shape(
            pos2(cx, cy),
            rx,
            ry,
            theme::with_alpha(Color32::from_rgb(76, 82, 98), 0.16 * alpha * ef),
            Color32::TRANSPARENT,
            18,
        ));
        shapes.push(radial_glow_shape(
            pos2(cx - rx * 0.38, cy - ry * 0.24),
            rx * 0.68,
            ry * 0.72,
            theme::with_alpha(Color32::from_rgb(156, 162, 180), 0.13 * alpha * ef),
            Color32::TRANSPARENT,
            16,
        ));
        shapes.push(radial_glow_shape(
            pos2(cx + rx * 0.34, cy - ry * 0.18),
            rx * 0.62,
            ry * 0.66,
            theme::with_alpha(Color32::from_rgb(176, 182, 198), 0.11 * alpha * ef),
            Color32::TRANSPARENT,
            16,
        ));
        // Pass 3: Subtle silver-slate upper-edge rim highlight along the plume crest.
        push_arc_feathered(
            shapes,
            pos2(cx, cy - ry * 0.05),
            ry * 0.85,
            std::f32::consts::PI * 1.15,
            std::f32::consts::PI * 1.85,
            8,
            0.9,
            theme::with_alpha(Color32::from_rgb(214, 220, 232), 0.16 * alpha * ef),
            fx_clip,
        );
    }

    // Delicate asymmetric upward-curling smoke plumes drifting up and slightly right.
    const SEGS: usize = 16;
    const CURLS: [(f32, f32, f32, f32); 3] = [
        (0.20, 0.84, 0.34, 1.0),
        (0.54, 0.86, 0.30, -1.0),
        (0.79, 0.82, 0.36, 1.0),
    ];
    for (wi, &(xf, bot_yf, top_yf, dir)) in CURLS.iter().enumerate() {
        let base_x = bar.left() + w * xf;
        let y0 = bar.top() + h * bot_yf;
        let y1 = bar.top() + h * top_yf;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let sway = (u * std::f32::consts::TAU * 1.15 - if reduced { 0.0 } else { phase * 0.65 } + wi as f32 * 1.9).sin() * (5.5 + 4.5 * u) * dir;
            let drift_r = u * 16.0;
            let x = (base_x + sway + drift_r).clamp(bar.left() + 14.0, bar.right() - 26.0);
            let y = (y0 + (y1 - y0) * u).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 5.0);
            pts.push(pos2(x, y));
        }
        let ef = edge_fade_4(pts[SEGS / 2], fx_clip, 22.0, 8.0);
        if ef <= 0.02 {
            continue;
        }
        let col = theme::with_alpha(Color32::from_rgb(198, 204, 222), 0.20 * alpha * ef);
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| (3.2 + 7.5 * t) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6),
            col,
            Color32::TRANSPARENT,
        ));
        // Soft billowing crown lobe at top of each rising plume.
        let top_p = pts[SEGS];
        shapes.push(radial_glow_shape(
            top_p,
            15.0,
            10.0,
            theme::with_alpha(Color32::from_rgb(186, 192, 212), 0.13 * alpha * ef),
            Color32::TRANSPARENT,
            14,
        ));
    }
}

/// Ghost `mid_back`: eerie desaturated cyan-blue/silver mist wash with 3 translucent drifting
/// hooded apparition silhouettes (rising ectoplasm veils with soft inner glow, never tadpoles).
fn paint_ghost_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    let creep = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 1.2).sin() };
    // Pass 1: Desaturated cyan-blue / silver mist dual wash + soft feathered lower veil.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(84, 128, 156),
        Color32::from_rgb(148, 186, 208),
        0.68 * alpha * creep,
    );
    let f_w = (w * 0.24).clamp(36.0, 72.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.44,
        bar.bottom() - h * 0.22,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(138, 174, 198), 0.13 * alpha * creep),
    ));

    // Pass 2 & 3: 3 translucent undulating apparition/phantom silhouettes drifting in open space.
    const PHANTOMS: [(f32, f32, f32, f32); 3] = [
        (0.16, 0.56, 11.0, 19.0),
        (0.58, 0.52, 13.0, 22.0),
        (0.81, 0.58, 10.0, 17.0),
    ];
    for (wi, &(xf, yf, rx, body_h)) in PHANTOMS.iter().enumerate() {
        let sway_x = if reduced { 0.0 } else { (phase * 0.52 + wi as f32 * 2.1).sin() * 6.0 };
        let bob_y = if reduced { 0.0 } else { (phase * 0.78 + wi as f32 * 1.5).cos() * 2.6 };
        let cx = bar.left() + w * xf + sway_x;
        let head_y = (bar.top() + h * yf - body_h * 0.34 + bob_y).clamp(fx_clip.top() + 14.0, fx_clip.bottom() - 18.0);
        let hem_y = (head_y + body_h).min(fx_clip.bottom() - 4.0);
        let ef = edge_fade_4(pos2(cx, (head_y + hem_y) * 0.5), fx_clip, 20.0, 8.0);
        if ef <= 0.03 {
            continue;
        }
        // Soft eerie outer spectral aura.
        shapes.push(radial_glow_shape(
            pos2(cx, (head_y + hem_y) * 0.5),
            rx * 1.85,
            body_h * 0.85,
            theme::with_alpha(Color32::from_rgb(138, 194, 218), 0.16 * alpha * ef * creep),
            Color32::TRANSPARENT,
            18,
        ));
        // Rounded apparition crown + softly scalloped billowing trailing shroud mesh.
        const HEM_SEGS: usize = 10;
        let mut mesh = Mesh::default();
        let center_p = pos2(cx, head_y + body_h * 0.34);
        mesh.colored_vertex(center_p, theme::with_alpha(Color32::from_rgb(206, 234, 246), 0.24 * alpha * ef * creep));
        let mut ring = Vec::with_capacity(HEM_SEGS + 9);
        // Upper dome arc (left -> crown -> right).
        for i in 0..=8usize {
            let ang = std::f32::consts::PI + (i as f32 / 8.0) * std::f32::consts::PI;
            ring.push((pos2(cx + ang.cos() * rx * 0.78, head_y + ang.sin() * rx * 0.62 + rx * 0.35), 0.18));
        }
        // Billowing scalloped lower shroud hem (right -> left), fading smoothly to 0 alpha.
        for i in 0..=HEM_SEGS {
            let u = i as f32 / HEM_SEGS as f32;
            let flare = 1.0 + 0.32 * u;
            let hx = cx + rx * (1.0 - 2.0 * u) * flare * 0.85 + if reduced { 0.0 } else { (phase * 1.1 + wi as f32 + u * 3.0).sin() * 2.2 };
            let scallop = (u * std::f32::consts::PI * 3.0).sin().abs() * 4.5;
            let hy = (hem_y - scallop).min(fx_clip.bottom() - 3.5);
            ring.push((pos2(hx, hy), 0.02));
        }
        for &(pt, a_mul) in &ring {
            mesh.colored_vertex(pt, theme::with_alpha(Color32::from_rgb(174, 214, 232), a_mul * alpha * ef * creep));
        }
        let n = ring.len() as u32;
        for i in 0..n {
            mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        shapes.push(Shape::mesh(mesh));
        // Subtle inner crown highlight + delicate pale-cyan soul glint.
        shapes.push(radial_glow_shape(
            pos2(cx, head_y + rx * 0.28),
            rx * 0.62,
            rx * 0.56,
            glow_color(Color32::from_rgb(220, 246, 255), 0.26 * alpha * ef * creep),
            Color32::TRANSPARENT,
            14,
        ));
        if wi != 1 {
            let tw = if reduced { 0.7 } else { 0.45 + 0.55 * (phase * 1.8 + wi as f32 * 2.2).sin().abs() };
            push_diamond_glint(
                shapes,
                pos2(cx + rx * 0.85, head_y + 2.0),
                2.2,
                theme::with_alpha(Color32::from_rgb(220, 244, 255), 0.44 * alpha * ef * tw),
                0.20 * alpha * ef * tw,
            );
        }
    }
}

/// Sleep `mid_back`: dreamy deep-indigo/lavender wash, soft floating bokeh pillows/cloud wisps,
/// and 2-3 minimal translucent crescent/star glints (strictly contained inside bar bounds).
fn paint_sleep_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    let breathe = if reduced { 1.0 } else { 0.90 + 0.10 * (phase * 0.75).sin() };
    // Pass 1: Dreamy deep-indigo/lavender dual wash + whisper-soft warm lullaby center bloom.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(76, 82, 174),
        Color32::from_rgb(142, 124, 218),
        0.86 * alpha * breathe,
    );
    shapes.push(radial_glow_shape(
        bar.center() + vec2(0.0, 2.0),
        w * 0.30,
        h * 0.42,
        glow_color(Color32::from_rgb(255, 222, 166), 0.14 * alpha * breathe),
        Color32::TRANSPARENT,
        18,
    ));

    // Pass 2: Soft layered cloud pillows tucked gently across open bar space.
    const PILLOWS: [(f32, f32, f32, f32); 4] = [
        (0.17, 0.66, 26.0, 10.5),
        (0.42, 0.56, 22.0, 9.5),
        (0.67, 0.66, 28.0, 11.0),
        (0.82, 0.58, 22.0, 9.0),
    ];
    for (pi, &(xf, yf, rx, ry)) in PILLOWS.iter().enumerate() {
        let dy = if reduced { 0.0 } else { (phase * 0.55 + pi as f32 * 1.6).sin() * 2.0 };
        let cx = bar.left() + w * xf;
        let cy = bar.top() + h * yf + dy;
        let ef = edge_fade_4(pos2(cx, cy), fx_clip, 22.0, 9.0);
        if ef <= 0.02 {
            continue;
        }
        // Multi-lobe soft cloud silhouette.
        shapes.push(radial_glow_shape(pos2(cx, cy), rx, ry, theme::with_alpha(Color32::from_rgb(168, 162, 236), 0.22 * alpha * ef * breathe), Color32::TRANSPARENT, 18));
        shapes.push(radial_glow_shape(pos2(cx - rx * 0.32, cy - ry * 0.28), rx * 0.52, ry * 0.72, theme::with_alpha(Color32::from_rgb(212, 206, 250), 0.18 * alpha * ef * breathe), Color32::TRANSPARENT, 14));
        shapes.push(radial_glow_shape(pos2(cx + rx * 0.30, cy - ry * 0.22), rx * 0.56, ry * 0.68, theme::with_alpha(Color32::from_rgb(232, 224, 255), 0.16 * alpha * ef * breathe), Color32::TRANSPARENT, 14));
    }

    // Pass 3: Luminous crescent moon with soft halo + 3 crisp lullaby star glints.
    let moon_c = pos2(bar.left() + w * 0.80, bar.top() + h * 0.42);
    let moon_ef = edge_fade_4(moon_c, fx_clip, 22.0, 10.0);
    if moon_ef > 0.05 {
        shapes.push(radial_glow_shape(
            moon_c,
            18.0,
            15.0,
            glow_color(Color32::from_rgb(216, 206, 255), 0.22 * alpha * moon_ef * breathe),
            Color32::TRANSPARENT,
            18,
        ));
        push_arc_feathered(
            shapes,
            moon_c,
            8.2,
            std::f32::consts::PI * 0.62,
            std::f32::consts::PI * 1.96,
            14,
            2.4,
            theme::with_alpha(Color32::from_rgb(248, 242, 255), 0.68 * alpha * moon_ef),
            fx_clip,
        );
        push_arc_feathered(
            shapes,
            moon_c + vec2(2.8, -1.0),
            6.8,
            std::f32::consts::PI * 0.72,
            std::f32::consts::PI * 1.84,
            12,
            1.4,
            theme::with_alpha(Color32::from_rgb(255, 234, 192), 0.48 * alpha * moon_ef),
            fx_clip,
        );
    }
    const STARS: [(f32, f32, f32); 3] = [
        (0.14, 0.38, 3.3),
        (0.60, 0.34, 2.9),
        (0.88, 0.56, 2.6),
    ];
    for (si, &(xf, yf, r)) in STARS.iter().enumerate() {
        let p = pos2(bar.left() + w * xf, bar.top() + h * yf);
        let ef = edge_fade_4(p, fx_clip, 18.0, 8.0);
        let tw = if reduced { 0.85 } else { 0.55 + 0.45 * (phase * 1.4 + si as f32 * 2.1).sin().abs() };
        push_diamond_glint(
            shapes,
            p,
            r,
            theme::with_alpha(Color32::from_rgb(255, 240, 206), 0.72 * alpha * ef * tw),
            0.34 * alpha * ef * tw,
        );
    }
}

/// Float `mid_back`: weightless pastel-azure/mint/lavender dual wash with varied-size translucent
/// rising bubbles/orbs featuring crisp curved specular rims and soft inner sheen.
fn paint_float_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    // Pass 1: Weightless pastel-azure & mint/lavender dual atmospheric wash.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(122, 208, 246),
        Color32::from_rgb(176, 178, 244),
        0.66 * alpha,
    );
    shapes.push(radial_glow_shape(
        bar.center(),
        w * 0.28,
        h * 0.42,
        theme::with_alpha(Color32::from_rgb(154, 236, 212), 0.09 * alpha),
        Color32::TRANSPARENT,
        18,
    ));

    // Pass 2 & 3: 7 varied-size translucent rising bubbles with feathered rims + crisp specular arcs.
    const ORBS: [(f32, f32, f32, u8); 7] = [
        (0.11, 0.56, 7.5, 0),
        (0.24, 0.38, 4.8, 1),
        (0.39, 0.68, 6.2, 2),
        (0.56, 0.44, 9.0, 0),
        (0.69, 0.66, 5.4, 1),
        (0.81, 0.42, 7.0, 2),
        (0.90, 0.62, 4.5, 0),
    ];
    for (oi, &(xf, yf, r, palette)) in ORBS.iter().enumerate() {
        let sway_x = if reduced { 0.0 } else { (phase * 0.85 + oi as f32 * 1.3).sin() * 4.5 };
        let bob_y = if reduced { 0.0 } else { (phase * 0.65 + oi as f32 * 1.9).cos() * 3.0 };
        let c = pos2(bar.left() + w * xf + sway_x, bar.top() + h * yf + bob_y);
        let ef = edge_fade_4(c, fx_clip, 18.0, 9.0);
        if ef <= 0.02 {
            continue;
        }
        let col = match palette {
            0 => Color32::from_rgb(156, 224, 252),
            1 => Color32::from_rgb(168, 240, 218),
            _ => Color32::from_rgb(208, 198, 248),
        };
        // Soft inner sheen fill.
        shapes.push(radial_glow_shape(
            c,
            r * 1.35,
            r * 1.35,
            theme::with_alpha(col, 0.14 * alpha * ef),
            Color32::TRANSPARENT,
            16,
        ));
        shapes.push(radial_glow_shape(
            c + vec2(-r * 0.22, -r * 0.22),
            r * 0.65,
            r * 0.65,
            glow_color(Color32::WHITE, 0.16 * alpha * ef),
            Color32::TRANSPARENT,
            12,
        ));
        // Translucent rim.
        push_arc_feathered(
            shapes,
            c,
            r,
            0.0,
            std::f32::consts::TAU,
            18,
            0.9,
            theme::with_alpha(col, 0.34 * alpha * ef),
            fx_clip,
        );
        // Crisp curved upper-left specular highlight arc.
        push_arc_feathered(
            shapes,
            c,
            r * 0.72,
            std::f32::consts::PI * 1.08,
            std::f32::consts::PI * 1.62,
            8,
            1.25,
            theme::with_alpha(Color32::WHITE, 0.52 * alpha * ef),
            fx_clip,
        );
    }

    // 2 subtle floating diamond glints.
    for (gi, &(xf, yf)) in [(0.31f32, 0.48f32), (0.74, 0.36)].iter().enumerate() {
        let p = pos2(bar.left() + w * xf, bar.top() + h * yf);
        let ef = edge_fade_4(p, fx_clip, 18.0, 8.0);
        let tw = if reduced { 0.8 } else { 0.50 + 0.50 * (phase * 1.8 + gi as f32 * 2.4).sin().abs() };
        push_diamond_glint(
            shapes,
            p,
            2.5,
            theme::with_alpha(Color32::from_rgb(232, 248, 255), 0.50 * alpha * ef * tw),
            0.22 * alpha * ef * tw,
        );
    }
}

/// Abyss `mid_back`: deep void-indigo/midnight atmospheric vignette across `bar.width()` with
/// 4-edge smooth feathering, slow sinking dark-violet/cyan tendrils, and rising bioluminescent motes.
fn paint_abyss_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    // Pass 1: Deep void-indigo / midnight dual wash + 4-edge feathered dark vignette band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(46, 38, 128),
        Color32::from_rgb(38, 92, 134),
        0.82 * alpha,
    );
    let f_w = (w * 0.20).clamp(30.0, 64.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.28,
        bar.bottom() - h * 0.24,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(18, 14, 52), 0.26 * alpha),
    ));

    // Pass 2: Deep abyssal pressure arcs + soft wide void plume pulling downward.
    let sink_c = pos2(bar.left() + w * 0.58, bar.bottom() - 4.0);
    let sink_ef = edge_fade_4(sink_c, fx_clip, 26.0, 4.0);
    if sink_ef > 0.02 {
        shapes.push(radial_glow_shape(
            sink_c,
            w * 0.24,
            h * 0.48,
            theme::with_alpha(Color32::from_rgb(12, 10, 42), 0.42 * alpha * sink_ef),
            Color32::TRANSPARENT,
            20,
        ));
        for ai in 0..3usize {
            let cyc = if reduced { 0.28 + ai as f32 * 0.26 } else { (phase * 0.36 + ai as f32 * 0.33).fract() };
            let rx = w * (0.20 - 0.06 * cyc);
            let ry = h * (0.26 - 0.08 * cyc);
            let col = if ai % 2 == 0 {
                Color32::from_rgb(108, 86, 224)
            } else {
                Color32::from_rgb(72, 184, 224)
            };
            push_ellipse_arc_feathered(
                shapes,
                sink_c,
                rx,
                ry,
                0.0,
                std::f32::consts::PI * 1.08,
                std::f32::consts::PI * 1.92,
                16,
                1.4,
                theme::with_alpha(col, (1.0 - cyc * 0.55) * 0.42 * alpha * sink_ef),
                fx_clip,
            );
        }
    }

    // Soft tapered descending abyssal veil wisps (replacing thin S-curve strings).
    const SEGS: usize = 12;
    const TENDRILS: [f32; 4] = [0.16, 0.38, 0.68, 0.84];
    for (ti, &xf) in TENDRILS.iter().enumerate() {
        let base_x = bar.left() + w * xf;
        let top_y = bar.top() + h * (0.30 + (ti % 2) as f32 * 0.06);
        let len = h * (0.50 + (ti % 2) as f32 * 0.08);
        let ef = edge_fade_4(pos2(base_x, top_y + len * 0.5), fx_clip, 20.0, 8.0);
        if ef <= 0.02 {
            continue;
        }
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let sway = if reduced { 0.0 } else { (u * std::f32::consts::TAU * 0.7 - phase * 0.6 + ti as f32 * 1.5).sin() * (2.0 + 3.0 * u) };
            pts.push(pos2(base_x + sway, (top_y + len * u).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 5.0)));
        }
        let col = if ti % 2 == 0 {
            Color32::from_rgb(92, 68, 204)
        } else {
            Color32::from_rgb(64, 152, 196)
        };
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 6.5 * (1.0 - t * 0.45) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6),
            theme::with_alpha(col, 0.16 * alpha * ef),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: Brighter rising pale bioluminescent deep-sea motes with crisp cores.
    const BIO: [(f32, f32, f32); 6] = [
        (0.19, 0.60, 2.4),
        (0.42, 0.50, 3.0),
        (0.56, 0.66, 2.6),
        (0.71, 0.46, 3.2),
        (0.80, 0.64, 2.3),
        (0.86, 0.42, 2.1),
    ];
    for (bi, &(xf, yf, r)) in BIO.iter().enumerate() {
        let rise = if reduced { 0.0 } else { (phase * 0.55 + bi as f32 * 1.7).sin() * 4.0 };
        let p = pos2(bar.left() + w * xf, bar.top() + h * yf - rise);
        let ef = edge_fade_4(p, fx_clip, 18.0, 8.0);
        let tw = if reduced { 0.85 } else { 0.55 + 0.45 * (phase * 2.1 + bi as f32 * 1.9).sin().abs() };
        shapes.push(radial_glow_shape(
            p,
            r * 3.4,
            r * 3.4,
            glow_color(Color32::from_rgb(102, 224, 248), 0.36 * alpha * ef * tw),
            Color32::TRANSPARENT,
            12,
        ));
        shapes.push(radial_glow_shape(
            p,
            r * 1.05,
            r * 1.05,
            glow_color(Color32::from_rgb(228, 250, 255), 0.72 * alpha * ef * tw),
            Color32::TRANSPARENT,
            10,
        ));
    }
}

/// Disintegrate `mid_back`: subtle warm-charcoal/ash atmospheric fade across `bar.width()`.
fn paint_disintegrate_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(76, 72, 74),
        Color32::from_rgb(138, 108, 86),
        0.62 * alpha,
    );
    let f_w = (w * 0.20).clamp(30.0, 64.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.34,
        bar.bottom() - h * 0.26,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(66, 64, 68), 0.16 * alpha),
    ));
    // Sparse drifting ember-to-ash shards across full bar width (covering left & right half gently).
    for ai in 0..8usize {
        let base_u = (ai as f32 * 0.12 + 0.06) % 0.90;
        let frac = if reduced { base_u } else { (base_u + phase * 0.14).fract() };
        let px = bar.left() + w * (0.08 + frac * 0.80);
        let py = bar.top() + h * (0.38 + (ai % 3) as f32 * 0.18) - (frac - 0.5).abs() * 3.0;
        let ef = edge_fade_4(pos2(px, py), fx_clip, 18.0, 8.0);
        let ember_mix = (1.0 - frac).max(0.0).powf(1.6);
        let col = theme::lerp_color(Color32::from_rgb(172, 174, 184), Color32::from_rgb(255, 168, 84), ember_mix * 0.72);
        if ai % 3 == 0 {
            shapes.push(radial_glow_shape(pos2(px, py), 4.2, 4.2, glow_color(col, 0.32 * alpha * ef), Color32::TRANSPARENT, 10));
        }
        let sz = 1.6 + (ai % 2) as f32 * 0.7;
        let pts = [
            pos2(px - sz, py),
            pos2(px, py - sz * 0.65),
            pos2(px + sz, py + sz * 0.2),
            pos2(px, py + sz * 0.75),
        ];
        let mut mesh = Mesh::default();
        for &pt in &pts {
            mesh.colored_vertex(pt, theme::with_alpha(col, 0.52 * alpha * ef));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        shapes.push(Shape::mesh(mesh));
    }
}

/// Disintegrate per-keyword open-edge peel: crisp drifting ember/ash flecks and fine dust shards
/// peeling rightward and upward off the active keyword's open edge (never burying letters).
#[allow(clippy::too_many_arguments)]
fn paint_disintegrate_peel_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    elapsed: f32,
    ignite: f32,
    phase: f32,
    gi: usize,
    reduced: bool,
) {
    let peel = if reduced { 0.75 } else { ease_out_cubic((elapsed / 0.65).clamp(0.0, 1.0)) };
    if peel <= 0.02 || ignite <= 0.02 {
        return;
    }
    let origin_x = kw_rect.right() + 2.0;
    let max_x = bar.right() - 24.0;
    if origin_x >= max_x - 4.0 {
        return;
    }
    let span = (56.0_f32 * peel).min(max_x - origin_x);
    let cy = kw_rect.center().y;
    // Soft warm-ember to matte-ash plume extending rightward from the keyword edge.
    shapes.push(radial_glow_shape(
        pos2(origin_x + 4.0, cy),
        12.0,
        9.0,
        glow_color(Color32::from_rgb(255, 146, 68), 0.22 * ignite * peel),
        Color32::TRANSPARENT,
        14,
    ));
    for si in 0..8usize {
        let u = if reduced {
            (si as f32 + 0.5) / 8.0
        } else {
            ((phase * 0.55 + gi as f32 * 0.21 + si as f32 * 0.125).fract() * 0.92 + 0.06).min(1.0)
        };
        let dx = u * span;
        let row_off = ((si as f32 * 1.73).sin()) * kw_rect.height() * 0.36;
        let lift = -u * (8.0 + (si % 3) as f32 * 3.0);
        let px = origin_x + dx;
        let py = (cy + row_off + lift).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 6.0);
        let ef = edge_fade_4(pos2(px, py), fx_clip, 18.0, 8.0);
        let fade = (1.0 - u).max(0.0).powf(0.85) * ignite * ef;
        if fade <= 0.03 {
            continue;
        }
        let col = theme::lerp_color(
            Color32::from_rgb(255, 178, 92),
            Color32::from_rgb(168, 170, 178),
            (u * 1.35).clamp(0.0, 1.0),
        );
        if si % 3 == 0 {
            shapes.push(radial_glow_shape(pos2(px, py), 3.4, 3.4, glow_color(col, 0.34 * fade), Color32::TRANSPARENT, 10));
        }
        let sz = (1.9 - 0.8 * u).max(0.8);
        let pts = [
            pos2(px - sz, py),
            pos2(px, py - sz * 0.7),
            pos2(px + sz, py + sz * 0.2),
            pos2(px, py + sz * 0.8),
        ];
        let mut mesh = Mesh::default();
        for &pt in &pts {
            mesh.colored_vertex(pt, theme::with_alpha(col, 0.76 * fade));
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        shapes.push(Shape::mesh(mesh));
    }
}

/// Sunset: 4-edge-feathered twilight horizon wash spanning full bar width, soft low glowing sun
/// reflection tucked into open right-center space, wispy lit cloud streaks, and horizon glints.
fn paint_sunset_scrim(shapes: &mut Vec<Shape>, bar: Rect, _fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || alpha <= 0.01 {
        return;
    }

    // Pass 1: Smooth 4-edge-feathered twilight horizon mesh (strictly transparent on all 4 edges).
    let f = (w * 0.18).clamp(28.0, 64.0);
    let xs = [bar.left(), bar.left() + f, bar.right() - f, bar.right()];
    let ys = [
        bar.top() + 2.0,
        bar.top() + h * 0.26,
        bar.top() + h * 0.56,
        bar.bottom() - h * 0.18,
        bar.bottom() - 2.0,
    ];
    let indigo = theme::with_alpha(Color32::from_rgb(46, 28, 88), 0.22 * alpha);
    let coral = theme::with_alpha(Color32::from_rgb(198, 70, 112), 0.22 * alpha);
    let amber = theme::with_alpha(Color32::from_rgb(255, 164, 72), 0.20 * alpha);
    let mut mesh = Mesh::default();
    for (yi, &y) in ys.iter().enumerate() {
        for (xi, &x) in xs.iter().enumerate() {
            let c = if xi == 0 || xi == 3 || yi == 0 || yi == 4 {
                Color32::TRANSPARENT
            } else if yi == 1 {
                indigo
            } else if yi == 2 {
                coral
            } else {
                amber
            };
            mesh.colored_vertex(pos2(x, y), c);
        }
    }
    for yi in 0..4u32 {
        for xi in 0..3u32 {
            let i0 = yi * 4 + xi;
            mesh.add_triangle(i0, i0 + 1, i0 + 5);
            mesh.add_triangle(i0, i0 + 5, i0 + 4);
        }
    }
    shapes.push(Shape::mesh(mesh));

    // Pass 2a: Soft low glowing setting sun reflection tucked into open right-center space.
    let sun_c = pos2(bar.left() + w * 0.74, bar.bottom() - h * 0.30);
    let sun_r = (h * 0.20).clamp(11.0, 18.0);
    shapes.push(radial_glow_shape(
        sun_c,
        sun_r * 3.8,
        sun_r * 1.9,
        theme::with_alpha(Color32::from_rgb(255, 134, 78), 0.20 * alpha),
        Color32::TRANSPARENT,
        24,
    ));
    shapes.push(radial_glow_shape(
        sun_c,
        sun_r * 1.35,
        sun_r * 1.15,
        glow_color(Color32::from_rgb(255, 198, 108), 0.42 * alpha),
        Color32::TRANSPARENT,
        20,
    ));
    shapes.push(radial_glow_shape(
        sun_c,
        sun_r * 0.72,
        sun_r * 0.65,
        theme::with_alpha(Color32::from_rgb(255, 240, 186), 0.60 * alpha),
        Color32::TRANSPARENT,
        16,
    ));
    // Soft horizon shimmer reflection beneath the setting sun (feathered well inside `bar`).
    let sh_y = (bar.bottom() - h * 0.14).min(bar.bottom() - 7.0);
    let sh_pts = [pos2(sun_c.x - 42.0, sh_y), pos2(sun_c.x, sh_y), pos2(sun_c.x + 42.0, sh_y)];
    let taper = |t: f32| {
        let s = (t * std::f32::consts::PI).sin().max(0.0);
        s.powf(0.9)
    };
    shapes.push(feathered_ribbon_shape(
        &sh_pts,
        |t| 3.2 * taper(t),
        glow_color(Color32::from_rgb(255, 214, 128), 0.34 * alpha),
        Color32::TRANSPARENT,
    ));

    // Pass 2b: 5 wispy lit cloud streaks drifting slowly across left/center/right.
    let clouds: [(f32, f32, f32, f32); 5] = [
        (0.18, 0.28, 0.18, 0.012),
        (0.36, 0.42, 0.22, -0.009),
        (0.55, 0.24, 0.17, 0.010),
        (0.66, 0.46, 0.20, -0.008),
        (0.84, 0.30, 0.14, 0.007),
    ];
    for (ci, &(u_base, v, len_f, spd)) in clouds.iter().enumerate() {
        let drift = if reduced { 0.0 } else { (phase * 0.4 + ci as f32 * 1.4).sin() * spd };
        let cx = bar.left() + w * (u_base + drift);
        let cy = bar.top() + h * v;
        let hw = (w * len_f * 0.5).clamp(24.0, 72.0);
        let pts = [pos2(cx - hw, cy), pos2(cx, cy - 1.2), pos2(cx + hw, cy)];
        let rim_pts = [pos2(cx - hw * 0.85, cy + 1.0), pos2(cx, cy + 0.2), pos2(cx + hw * 0.85, cy + 1.0)];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 5.5 * taper(t),
            theme::with_alpha(Color32::from_rgb(142, 66, 118), 0.18 * alpha),
            Color32::TRANSPARENT,
        ));
        shapes.push(feathered_ribbon_shape(
            &rim_pts,
            |t| 2.2 * taper(t),
            glow_color(Color32::from_rgb(255, 198, 132), 0.28 * alpha),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: Delicate golden-peach glints along the horizon & open sunset sky.
    for (gi, &(u, v, r)) in [(0.68f32, 0.78f32, 2.6f32), (0.74, 0.70, 3.2), (0.81, 0.76, 2.4), (0.58, 0.26, 2.2)].iter().enumerate() {
        let gp = pos2(bar.left() + w * u, bar.top() + h * v);
        let tw = if reduced { 0.80 } else { 0.55 + 0.45 * (phase * 2.5 + gi as f32 * 1.3).sin().abs() };
        let ef = edge_fade_4(gp, bar, 18.0, 6.0);
        if ef > 0.05 {
            push_diamond_glint(shapes, gp, r, theme::with_alpha(Color32::from_rgb(255, 236, 182), 0.62 * alpha * tw * ef), 0.22 * alpha * tw * ef);
        }
    }
}

/// City `mid_back`: warm-amber & cool-teal dual urban wash, distant layered skyline silhouettes
/// with lit windows, delicate vertical light-pole reflections, and rim-lit city bokeh orbs.
fn paint_city_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Dual amber/teal night wash + feathered lower horizon band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(255, 178, 84),
        Color32::from_rgb(64, 188, 238),
        1.15 * alpha,
    );
    let f_w = (bar.width() * 0.16).clamp(24.0, 56.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.42,
        bar.bottom() - 8.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(28, 38, 68), 0.24 * alpha),
    ));

    // Pass 2: Two depth planes of soft distant skyline silhouettes along the lower edge.
    let x_start = bar.left() + 18.0;
    let x_end = bar.right() - 32.0;
    let span = (x_end - x_start).max(20.0);
    let bot_y = bar.bottom() - 2.0;
    for plane in 0..2usize {
        let count = if plane == 0 { 14 } else { 10 };
        let base_col = if plane == 0 {
            Color32::from_rgb(18, 26, 48)
        } else {
            Color32::from_rgb(12, 18, 34)
        };
        let plane_a = if plane == 0 { 0.40 } else { 0.52 };
        let h_min = bar.height() * if plane == 0 { 0.18 } else { 0.13 };
        let h_max = bar.height() * if plane == 0 { 0.34 } else { 0.26 };
        for i in 0..count {
            let seed = hash_u32((i as u32).wrapping_mul(0x9E37_79B9) ^ (plane as u32).wrapping_mul(0x51C3) ^ 0xC177);
            let frac = (i as f32 + 0.1) / count as f32;
            let bw = (span / count as f32) * (0.68 + ((seed & 0xFF) as f32 / 255.0) * 0.48);
            let bh = h_min + (((seed >> 8) & 0xFF) as f32 / 255.0) * (h_max - h_min);
            let cx = x_start + span * frac + bw * 0.35;
            let ef = edge_fade_4(pos2(cx, bot_y - bh * 0.5), fx_clip, 26.0, 6.0);
            if ef <= 0.02 {
                continue;
            }
            let top_y = bot_y - bh;
            let b_rect = Rect::from_min_max(pos2(cx - bw * 0.5, top_y), pos2(cx + bw * 0.5, bot_y));
            let mut mesh = Mesh::default();
            let top_c = theme::with_alpha(base_col, plane_a * alpha * ef);
            let bot_c = Color32::TRANSPARENT;
            mesh.colored_vertex(pos2(b_rect.left(), b_rect.top()), top_c);
            mesh.colored_vertex(pos2(b_rect.right(), b_rect.top()), top_c);
            mesh.colored_vertex(pos2(b_rect.right(), b_rect.bottom()), bot_c);
            mesh.colored_vertex(pos2(b_rect.left(), b_rect.bottom()), bot_c);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            shapes.push(Shape::mesh(mesh));

            // Sparse lit window micro-dots on upper half of taller buildings.
            if (seed & 0x10000) != 0 && bh > bar.height() * 0.20 {
                let wx = cx + (((seed >> 18) & 7) as f32 - 3.5) * (bw * 0.08);
                let wy = top_y + 4.0 + (((seed >> 21) & 3) as f32) * 3.8;
                if wy < bot_y - 4.0 {
                    let warm = (seed & 0x20000) != 0;
                    let wcol = if warm { Color32::from_rgb(255, 206, 122) } else { Color32::from_rgb(108, 222, 255) };
                    shapes.push(Shape::rect_filled(
                        Rect::from_center_size(pos2(wx, wy), vec2(2.0, 1.5)),
                        0.4,
                        theme::with_alpha(wcol, 0.58 * alpha * ef),
                    ));
                }
            }
        }
    }

    // 5 delicate vertical light-pole reflections rising gently from lower edge.
    for (pi, &frac) in [0.14f32, 0.30, 0.52, 0.72, 0.86].iter().enumerate() {
        let x = x_start + span * frac;
        let pulse = if reduced { 0.82 } else { 0.68 + 0.32 * (phase * 1.3 + pi as f32 * 1.7).sin() };
        let col = if pi % 2 == 0 { Color32::from_rgb(255, 198, 108) } else { Color32::from_rgb(92, 214, 255) };
        let y_bot = bot_y - 2.0;
        let y_top = (y_bot - bar.height() * (0.28 + (pi % 3) as f32 * 0.07)).max(fx_clip.top() + 12.0);
        let ef = edge_fade_4(pos2(x, (y_top + y_bot) * 0.5), fx_clip, 22.0, 10.0);
        if ef > 0.02 {
            let pts = [pos2(x, y_top), pos2(x, (y_top + y_bot) * 0.5), pos2(x, y_bot)];
            shapes.push(feathered_ribbon_shape(
                &pts,
                |t| 1.2 * (t * std::f32::consts::PI).sin(),
                glow_color(col, 0.28 * alpha * pulse * ef),
                Color32::TRANSPARENT,
            ));
        }
    }

    // Pass 3: 8 varied out-of-focus city bokeh orbs with crisp rim arcs & warm specular dots.
    const ORBS: [(f32, f32, f32, u8); 8] = [
        (0.10, 0.34, 6.2, 0),
        (0.22, 0.62, 4.6, 1),
        (0.36, 0.28, 7.2, 0),
        (0.49, 0.68, 5.2, 2),
        (0.62, 0.30, 5.8, 1),
        (0.74, 0.58, 7.4, 0),
        (0.84, 0.32, 4.8, 2),
        (0.91, 0.62, 5.6, 1),
    ];
    for (oi, &(xf, yf, r, kind)) in ORBS.iter().enumerate() {
        let drift_x = if reduced { 0.0 } else { (phase * (0.35 + oi as f32 * 0.04) + oi as f32 * 1.4).sin() * 8.0 };
        let drift_y = if reduced { 0.0 } else { (phase * 0.55 + oi as f32 * 2.1).cos() * 2.4 };
        let c = pos2(x_start + span * xf + drift_x, (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf + drift_y).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 20.0, 12.0);
        if ef <= 0.02 {
            continue;
        }
        let col = match kind {
            0 => Color32::from_rgb(255, 198, 108),
            1 => Color32::from_rgb(92, 214, 255),
            _ => Color32::from_rgb(255, 152, 188),
        };
        let twinkle = if reduced { 0.85 } else { 0.68 + 0.32 * (phase * 1.5 + oi as f32 * 1.9).sin() };
        shapes.push(radial_glow_shape(c, r * 1.65, r * 1.65, theme::with_alpha(col, 0.16 * alpha * twinkle * ef), Color32::TRANSPARENT, 16));
        push_arc_feathered(shapes, c, r, 0.0, std::f32::consts::TAU, 18, 0.85, theme::with_alpha(col, 0.38 * alpha * twinkle * ef), fx_clip);
        shapes.push(Shape::circle_filled(c + vec2(-r * 0.32, -r * 0.32), (r * 0.18).max(0.7), theme::with_alpha(Color32::from_rgb(255, 246, 224), 0.44 * alpha * twinkle * ef)));
    }
}

/// Party: dual magenta/cyan wash, 3 soft feathered diagonal spotlight shafts, layered bokeh orbs, and micro-glints.
fn paint_party_spotlights(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Tasteful club/festival dual wash.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(238, 76, 188),
        Color32::from_rgb(62, 218, 248),
        0.85 * alpha,
    );

    // Pass 2: 3 soft feathered diagonal spotlight shafts sweeping slowly in open space (zero hard apex).
    let swing = if reduced { 0.0 } else { (phase * 0.95).sin() * 28.0 };
    let top_y = bar.top() + 8.0;
    let bot_y = bar.bottom() - 8.0;
    let beams = [
        (0.16f32, 0.34f32, swing, 16.0f32, 34.0f32, Color32::from_rgb(255, 92, 206)),
        (0.48, 0.50, -swing * 0.65, 14.0, 30.0, Color32::from_rgb(255, 214, 92)),
        (0.82, 0.64, -swing, 16.0, 34.0, Color32::from_rgb(68, 232, 255)),
    ];
    for (ax_f, bx_f, dx, w_top, w_bot, hue) in beams {
        let top_x = bar.left() + bar.width() * ax_f;
        let bot_x = (bar.left() + bar.width() * bx_f + dx).clamp(bar.left() + 28.0, bar.right() - 36.0);
        let mid_c = pos2((top_x + bot_x) * 0.5, (top_y + bot_y) * 0.5);
        let ef = edge_fade_4(mid_c, fx_clip, 18.0, 8.0);
        if ef <= 0.02 {
            continue;
        }
        let col_mid = theme::with_alpha(hue, 0.16 * alpha * ef);
        let mut mesh = Mesh::default();
        // 3x3 feathered shaft grid: all 4 edges are TRANSPARENT, center carries soft beam glow.
        for yi in 0..3usize {
            let v = yi as f32 * 0.5;
            let y = top_y + (bot_y - top_y) * v;
            let cx = top_x + (bot_x - top_x) * v;
            let hw = w_top + (w_bot - w_top) * v;
            for xi in 0..3usize {
                let u = xi as f32 - 1.0;
                let c = if yi == 1 && xi == 1 { col_mid } else { Color32::TRANSPARENT };
                mesh.colored_vertex(pos2(cx + u * hw, y), c);
            }
        }
        for yi in 0..2u32 {
            for xi in 0..2u32 {
                let i0 = yi * 3 + xi;
                mesh.add_triangle(i0, i0 + 1, i0 + 4);
                mesh.add_triangle(i0, i0 + 4, i0 + 3);
            }
        }
        shapes.push(Shape::mesh(mesh));
    }

    // Pass 3: 7 layered magenta/cyan/gold bokeh lights + 4 sparse micro-glints.
    let x_start = bar.left() + 18.0;
    let span = (bar.right() - 30.0 - x_start).max(20.0);
    const ORBS: [(f32, f32, f32, u8); 7] = [
        (0.08, 0.42, 6.4, 0),
        (0.24, 0.64, 4.8, 2),
        (0.40, 0.30, 5.6, 1),
        (0.56, 0.66, 6.2, 0),
        (0.70, 0.34, 5.0, 2),
        (0.83, 0.58, 6.6, 1),
        (0.92, 0.36, 4.4, 0),
    ];
    for (oi, &(xf, yf, r, kind)) in ORBS.iter().enumerate() {
        let dy = if reduced { 0.0 } else { (phase * 1.1 + oi as f32 * 1.7).sin() * 2.8 };
        let c = pos2(x_start + span * xf, (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf + dy).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 18.0, 12.0);
        if ef <= 0.02 {
            continue;
        }
        let col = match kind {
            0 => Color32::from_rgb(255, 96, 206),
            1 => Color32::from_rgb(76, 232, 255),
            _ => Color32::from_rgb(255, 218, 92),
        };
        shapes.push(radial_glow_shape(c, r * 1.7, r * 1.7, theme::with_alpha(col, 0.16 * alpha * ef), Color32::TRANSPARENT, 16));
        push_arc_feathered(shapes, c, r, 0.0, std::f32::consts::TAU, 16, 0.85, theme::with_alpha(col, 0.36 * alpha * ef), fx_clip);
        shapes.push(Shape::circle_filled(c + vec2(-r * 0.3, -r * 0.3), (r * 0.18).max(0.7), theme::with_alpha(Color32::WHITE, 0.42 * alpha * ef)));
    }
    for (gi, &(xf, yf)) in [(0.14f32, 0.28f32), (0.38, 0.68), (0.64, 0.26), (0.86, 0.64)].iter().enumerate() {
        let pulse = if reduced { 0.78 } else { 0.45 + 0.55 * (phase * 2.8 + gi as f32 * 2.0).sin().abs() };
        let c = pos2(x_start + span * xf, (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 18.0, 12.0);
        if ef > 0.02 {
            push_diamond_glint(shapes, c, 3.6 + 1.4 * pulse, theme::with_alpha(Color32::from_rgb(255, 248, 224), 0.58 * alpha * pulse * ef), 0.22 * alpha * pulse * ef);
        }
    }
}

/// Halo `mid_back`: sculpted tilted luminous ring anchored cleanly above the word with front/back depth pass,
/// upward feathered golden shafts, crown specular glint, and ascending gold shimmer across the bar.
#[allow(clippy::too_many_arguments)]
fn paint_halo_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    alpha: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    let hover = if reduced { 0.0 } else { (phase * 1.9).sin() * 1.3 };
    let ring_c = pos2(kw_rect.center().x, (kw_rect.top() - 5.5 + hover).max(fx_clip.top() + 9.0));
    let rx = (kw_rect.width() * 0.56).clamp(20.0, 38.0);
    let ry = (rx * 0.27).clamp(5.0, 9.5);
    let tilt = -0.08_f32;
    let ef_c = edge_fade_4(ring_c, fx_clip, 12.0, 8.0);

    // Subtle word-hugging ivory warmth.
    shapes.push(radial_glow_shape(
        kw_rect.center(),
        (kw_rect.width() * 0.62).max(24.0),
        12.0,
        theme::with_alpha(Color32::from_rgb(255, 236, 174), 0.14 * alpha),
        Color32::TRANSPARENT,
        20,
    ));

    if !is_hero {
        push_diamond_glint(shapes, ring_c, 4.5, theme::with_alpha(Color32::from_rgb(255, 248, 214), 0.62 * alpha * ef_c), 0.24 * alpha * ef_c);
        return;
    }

    // Pass 1: Soft outer golden-ivory haze + 3 gentle upward-fanning feathered shafts.
    shapes.push(radial_glow_shape(
        ring_c,
        rx * 1.48,
        ry * 2.4,
        theme::with_alpha(Color32::from_rgb(255, 232, 162), 0.24 * alpha * ef_c),
        Color32::TRANSPARENT,
        24,
    ));
    let shaft_top = (fx_clip.top() + 2.0).min(ring_c.y - 6.0);
    for si in -1i32..=1 {
        let sway = if reduced { 0.0 } else { (phase * 1.2 + si as f32).sin() * 2.8 };
        let top_x = ring_c.x + si as f32 * 18.0 + sway;
        let base_w = rx * 0.24;
        let top_w = rx * 0.44;
        let mut shaft = Mesh::default();
        let base_col = theme::with_alpha(Color32::from_rgb(255, 244, 198), 0.13 * alpha * ef_c);
        shaft.colored_vertex(pos2(ring_c.x - base_w, ring_c.y + 4.0), base_col);
        shaft.colored_vertex(pos2(ring_c.x + base_w, ring_c.y + 4.0), base_col);
        shaft.colored_vertex(pos2(top_x - top_w, shaft_top), Color32::TRANSPARENT);
        shaft.colored_vertex(pos2(top_x + top_w, shaft_top), Color32::TRANSPARENT);
        shaft.add_triangle(0, 1, 3);
        shaft.add_triangle(0, 3, 2);
        shapes.push(Shape::mesh(shaft));
    }

    // Pass 2: Tilted double/tapered ellipse body with front/back depth pass.
    // Back arc (PI..TAU): dimmer antique gold.
    push_ellipse_arc_feathered(shapes, ring_c, rx, ry, tilt, std::f32::consts::PI, std::f32::consts::TAU, 24, 3.6, theme::with_alpha(Color32::from_rgb(242, 198, 98), 0.24 * alpha), fx_clip);
    push_ellipse_arc_feathered(shapes, ring_c, rx, ry, tilt, std::f32::consts::PI, std::f32::consts::TAU, 24, 1.4, theme::with_alpha(Color32::from_rgb(255, 232, 162), 0.62 * alpha), fx_clip);
    // Front arc (0..PI): brighter luminous gold core.
    push_ellipse_arc_feathered(shapes, ring_c, rx, ry, tilt, 0.0, std::f32::consts::PI, 24, 4.4, theme::with_alpha(Color32::from_rgb(255, 214, 118), 0.30 * alpha), fx_clip);
    push_ellipse_arc_feathered(shapes, ring_c, rx, ry, tilt, 0.0, std::f32::consts::PI, 24, 2.0, theme::with_alpha(Color32::from_rgb(255, 250, 224), 0.90 * alpha), fx_clip);

    // Pass 3: Specular crown glint + distant ascending gold glints across the bar.
    let crown_pt = ring_c + vec2(-rx * 0.42, -ry * 0.72);
    push_diamond_glint(shapes, crown_pt, 5.2, theme::with_alpha(Color32::from_rgb(255, 254, 240), 0.88 * alpha * ef_c), 0.34 * alpha * ef_c);
    for (gi, (ux, uy, gr)) in [(0.56f32, 0.26f32, 4.2f32), (0.72, 0.50, 3.6), (0.85, 0.32, 4.0)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.85 } else { 0.62 + 0.38 * (phase * 3.2 + gi as f32 * 1.3).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(Color32::from_rgb(255, 242, 188), 0.72 * alpha * tw * ef), 0.26 * alpha * tw * ef);
        }
    }
}

/// Bass `mid_back`: deep-magenta/indigo pressure wash + concentric feathered shockwave rings + vibrating air ripples.
fn paint_bass_mid_back(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    elapsed: f32,
    reduced: bool,
) {
    if ignite <= 0.01 {
        return;
    }
    let beat = if reduced { 0.55 } else { (1.0 - (elapsed / 0.45).clamp(0.0, 1.0)) * 0.5 + 0.5 * (phase * 3.8).sin().abs() };
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(132, 42, 232),
        Color32::from_rgb(232, 62, 188),
        (0.42 + 0.16 * beat) * ignite,
    );

    // 3 concentric feathered elliptical shockwave rings radiating across the bar.
    let origin = pos2(bar.left() + (bar.right() - 28.0 - bar.left()) * 0.56, bar.center().y + 1.0);
    let max_ry = (fx_clip.height() * 0.40).max(12.0);
    for ri in 0..3usize {
        let cyc = if reduced { 0.22 + ri as f32 * 0.28 } else { (phase * 0.92 + ri as f32 * 0.33).fract() };
        let exp = ease_out_cubic(cyc);
        let rx = 26.0 + (bar.width() * 0.46) * exp;
        let ry = (7.0 + (max_ry - 7.0) * exp).min(max_ry);
        let fade = (1.0 - cyc).max(0.0).powf(1.15) * ignite;
        if fade <= 0.03 {
            continue;
        }
        let col = if ri % 2 == 0 {
            Color32::from_rgb(232, 72, 198)
        } else {
            Color32::from_rgb(142, 68, 248)
        };
        push_ellipse_arc_feathered(shapes, origin, rx, ry, 0.0, 0.0, std::f32::consts::TAU, 36, 3.8 * (1.0 - cyc * 0.45), theme::with_alpha(col, 0.26 * fade), fx_clip);
        push_ellipse_arc_feathered(shapes, origin, rx, ry, 0.0, 0.0, std::f32::consts::TAU, 36, 1.35 * (1.0 - cyc * 0.35), theme::with_alpha(Color32::from_rgb(255, 224, 250), 0.58 * fade), fx_clip);
    }

    // 5 faint horizontal vibrating air-ripple streaks spanning left/right open space.
    let max_r = (bar.right() - 28.0).max(bar.left() + 80.0);
    let lanes = [0.24f32, 0.38, 0.52, 0.68, 0.80];
    for (li, &yf) in lanes.iter().enumerate() {
        let y0 = bar.top() + bar.height() * yf;
        const SEGS: usize = 18;
        let mut pts = Vec::with_capacity(SEGS + 1);
        let amp = (2.0 + 1.8 * beat) * if li % 2 == 0 { 1.0 } else { -0.8 };
        for s in 0..=SEGS {
            let t = s as f32 / SEGS as f32;
            let x = bar.left() + 12.0 + (max_r - bar.left() - 12.0) * t;
            let osc = (t * std::f32::consts::TAU * 3.5 + phase * 9.0 + li as f32 * 1.3).sin() * amp;
            pts.push(pos2(x, (y0 + osc).clamp(bar.top() + 10.0, bar.bottom() - 6.0)));
        }
        let col = if li % 2 == 0 { Color32::from_rgb(232, 86, 206) } else { Color32::from_rgb(138, 92, 255) };
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 1.45 * (t * std::f32::consts::PI).sin(),
            glow_color(col, 0.24 * ignite),
            Color32::TRANSPARENT,
        ));
    }
}

/// Bass foreground: expanding elliptical double-pass shockwave rings radiating from the hit center.
fn paint_bass_shockwaves(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, reduced: bool) {
    let c = kw_rect.center();
    let max_ry = (fx_clip.height() * 0.40).max(12.0);
    let mut shapes = Vec::new();
    for (idx, delay) in [0.0f32, 0.09].iter().enumerate() {
        let local = if reduced { 0.16 + *delay } else { elapsed - *delay };
        if local <= 0.0 || local >= 0.42 {
            continue;
        }
        let u = (local / 0.42).clamp(0.0, 1.0);
        let expand = ease_out_expo(u);
        let fade = (1.0 - u).max(0.0).powf(1.35) * if idx == 0 { 0.92 } else { 0.65 };
        let rx = (kw_rect.width() * 0.45).max(18.0) + 46.0 * expand;
        let ry = (5.0 + (max_ry - 5.0) * expand).min(max_ry);
        push_ellipse_arc_feathered(&mut shapes, c, rx, ry, 0.0, 0.0, std::f32::consts::TAU, 32, 3.2, theme::with_alpha(Color32::from_rgb(228, 66, 198), 0.36 * fade), fx_clip);
        push_ellipse_arc_feathered(&mut shapes, c, rx, ry, 0.0, 0.0, std::f32::consts::TAU, 32, 1.15, theme::with_alpha(Color32::from_rgb(255, 228, 252), 0.86 * fade), fx_clip);
    }
    if !shapes.is_empty() {
        painter.add(Shape::Vec(shapes));
    }
}

/// Speed `mid_back`: multi-layer parallax cyan/white slipstream ribbons sweeping left-to-right.
fn paint_speed_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    if ignite <= 0.01 {
        return;
    }
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(42, 206, 255),
        Color32::from_rgb(112, 232, 255),
        0.38 * ignite,
    );
    // (y_frac, speed, len, width, layer: 0=far wide bloom, 1=mid cyan ribbon, 2=near white-hot needle)
    let lanes: [(f32, f32, f32, f32, u8); 14] = [
        (0.24, 0.90, 175.0, 6.2, 0),
        (0.48, 1.10, 205.0, 7.0, 0),
        (0.70, 0.95, 165.0, 5.8, 0),
        (0.36, 1.25, 145.0, 5.2, 0),
        (0.18, 1.45, 118.0, 2.8, 1),
        (0.32, 1.95, 138.0, 3.0, 1),
        (0.44, 1.65, 110.0, 2.4, 1),
        (0.58, 2.20, 146.0, 3.2, 1),
        (0.68, 1.80, 122.0, 2.6, 1),
        (0.80, 2.05, 132.0, 2.8, 1),
        (0.26, 2.65, 92.0, 1.7, 2),
        (0.42, 2.85, 106.0, 1.8, 2),
        (0.62, 2.45, 98.0, 1.6, 2),
        (0.76, 2.75, 88.0, 1.5, 2),
    ];
    let max_r = (bar.right() - 26.0).max(bar.left() + 60.0);
    let span = (max_r - bar.left()).max(40.0);
    for (li, &(yf, speed, len, width, layer)) in lanes.iter().enumerate() {
        let frac = if reduced {
            0.22 + ((li as f32 * 0.27).fract()) * 0.72
        } else {
            (phase * speed + li as f32 * 0.23).fract()
        };
        let head_x = bar.left() - 24.0 + (span + len * 0.8 + 28.0) * frac;
        let tail_x = head_x - len;
        let y = (bar.top() + bar.height() * yf).clamp(bar.top() + 14.0, bar.bottom() - 8.0);
        let mid_x = (head_x + tail_x) * 0.5;
        let ef = edge_fade_4(pos2(mid_x.clamp(bar.left(), max_r), y), fx_clip, 18.0, 9.0);
        if ef <= 0.02 {
            continue;
        }
        let pts = [pos2(tail_x, y), pos2(tail_x + len * 0.62, y), pos2(head_x, y)];
        let a = ignite * ef;
        match layer {
            0 => {
                shapes.push(feathered_ribbon_shape(
                    &pts,
                    |t| width * (t * std::f32::consts::PI).sin().max(0.0).powf(0.7),
                    glow_color(Color32::from_rgb(48, 178, 255), 0.16 * a),
                    Color32::TRANSPARENT,
                ));
            }
            1 => {
                shapes.push(feathered_ribbon_shape(
                    &pts,
                    |t| (width * 1.45) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.7),
                    glow_color(Color32::from_rgb(64, 218, 255), 0.34 * a),
                    Color32::TRANSPARENT,
                ));
                shapes.push(feathered_ribbon_shape(
                    &pts,
                    |t| (width * 0.55) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.85),
                    glow_color(Color32::from_rgb(218, 250, 255), 0.52 * a),
                    Color32::TRANSPARENT,
                ));
            }
            _ => {
                shapes.push(feathered_ribbon_shape(
                    &pts,
                    |t| width * (t * std::f32::consts::PI).sin().max(0.0).powf(0.8),
                    glow_color(Color32::WHITE, 0.72 * a),
                    Color32::TRANSPARENT,
                ));
            }
        }
    }
}

/// Slash `mid_back`: restrained steel-blue/crimson wash + sweeping diagonal crescent blade arc + apex glint.
fn paint_slash_mid_back(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    elapsed: f32,
    reduced: bool,
) {
    if ignite <= 0.01 {
        return;
    }
    let hit = if reduced { 0.72 } else { (1.0 - (elapsed / 0.50).clamp(0.0, 1.0)) * 0.55 + 0.45 };
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(108, 178, 224),
        Color32::from_rgb(212, 54, 86),
        0.38 * ignite * hit,
    );

    let max_r = (bar.right() - 32.0).max(bar.left() + 80.0);
    let c = pos2(bar.left() + (max_r - bar.left()) * 0.64, bar.center().y + 1.0);
    let hw = ((max_r - bar.left()) * 0.34).clamp(62.0, 165.0);
    let hh = (bar.height() * 0.32).clamp(16.0, 28.0);
    let p0 = c + vec2(-hw, hh * 0.75);
    let ctrl = c + vec2(-hw * 0.08, -hh * 1.15);
    let p2 = c + vec2(hw, -hh * 0.55);

    const SEGS: usize = 20;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for s in 0..=SEGS {
        let t = s as f32 / SEGS as f32;
        let omt = 1.0 - t;
        pts.push(pos2(
            omt * omt * p0.x + 2.0 * omt * t * ctrl.x + t * t * p2.x,
            omt * omt * p0.y + 2.0 * omt * t * ctrl.y + t * t * p2.y,
        ));
    }
    let ef = edge_fade_4(c, fx_clip, 18.0, 9.0);
    let a = ignite * hit * ef;
    if a <= 0.02 {
        return;
    }
    // Wide cool-steel/crimson motion trail ribbon.
    shapes.push(feathered_ribbon_shape(
        &pts,
        |t| 8.8 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.85),
        glow_color(Color32::from_rgb(218, 64, 96), 0.28 * a),
        Color32::TRANSPARENT,
    ));
    // Razor-thin tapered steel crescent blade mesh.
    let mut mesh = Mesh::default();
    for (i, &p) in pts.iter().enumerate() {
        let t = i as f32 / SEGS as f32;
        let dir = if i == 0 {
            (pts[1] - pts[0]).normalized()
        } else if i == SEGS {
            (pts[i] - pts[i - 1]).normalized()
        } else {
            (pts[i + 1] - pts[i - 1]).normalized()
        };
        let norm = vec2(-dir.y, dir.x);
        let w = 4.6 * (t * std::f32::consts::PI).sin().max(0.0).powf(1.25);
        mesh.colored_vertex(p + norm * w, Color32::TRANSPARENT);
        mesh.colored_vertex(p, theme::with_alpha(Color32::from_rgb(228, 244, 255), 0.88 * a));
        mesh.colored_vertex(p - norm * w * 0.65, theme::with_alpha(Color32::from_rgb(224, 72, 102), 0.28 * a));
    }
    for i in 0..SEGS as u32 {
        let b = i * 3;
        mesh.add_triangle(b, b + 1, b + 4);
        mesh.add_triangle(b, b + 4, b + 3);
        mesh.add_triangle(b + 1, b + 2, b + 5);
        mesh.add_triangle(b + 1, b + 5, b + 4);
    }
    shapes.push(Shape::mesh(mesh));

    // White-gold impact glint at arc apex.
    let apex = pts[SEGS / 2];
    let shimmer = if reduced { 1.0 } else { 0.82 + 0.18 * (phase * 6.0).sin().abs() };
    push_diamond_glint(
        shapes,
        apex,
        7.4 * shimmer,
        theme::with_alpha(Color32::from_rgb(255, 240, 198), 0.92 * a),
        0.52 * a,
    );
}

/// Slash foreground: fast tapered diagonal crescent slash arc whipping across `kw_rect`.
fn paint_slash_arc(painter: &egui::Painter, kw_rect: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let dir_y = if gi.is_multiple_of(2) { -1.0f32 } else { 1.0 };
    let prog = if reduced { 1.0 } else { ease_out_expo((elapsed / 0.14).clamp(0.0, 1.0)) };
    let fade = if reduced { 0.82 } else { envelope_3phase(elapsed, 0.04, 0.08, 0.28) };
    if fade <= 0.01 {
        return;
    }
    let half_w = (kw_rect.width() * 0.64).max(26.0);
    let half_h = (kw_rect.height() * 0.60).max(11.0);
    let c = kw_rect.center();
    let p0 = c + vec2(-half_w, -dir_y * half_h * 0.55);
    let p2 = c + vec2(half_w, dir_y * half_h * 0.55);
    let ctrl = c + vec2(0.0, -dir_y * half_h * 0.85);

    const SEGS: usize = 16;
    let max_step = ((SEGS as f32) * prog).ceil().max(2.0) as usize;
    let mut pts = Vec::with_capacity(max_step + 1);
    for s in 0..=max_step.min(SEGS) {
        let t = (s as f32 / SEGS as f32) * prog;
        let omt = 1.0 - t;
        pts.push(pos2(
            omt * omt * p0.x + 2.0 * omt * t * ctrl.x + t * t * p2.x,
            omt * omt * p0.y + 2.0 * omt * t * ctrl.y + t * t * p2.y,
        ));
    }
    draw_feathered_ribbon(
        painter,
        &pts,
        |t| 4.0 * (t * std::f32::consts::PI).sin().max(0.0),
        glow_color(Color32::from_rgb(228, 76, 108), 0.38 * fade),
        Color32::TRANSPARENT,
    );
    draw_two_pass_polyline(
        painter,
        &pts,
        3.0,
        theme::with_alpha(Color32::from_rgb(168, 232, 255), 0.42 * fade),
        1.35,
        theme::with_alpha(Color32::WHITE, 0.96 * fade),
    );
    if let Some(&tip) = pts.last() {
        let mut glint_shapes = Vec::new();
        push_diamond_glint(&mut glint_shapes, tip, 5.4 * fade, theme::with_alpha(Color32::from_rgb(255, 240, 198), 0.95 * fade), 0.45 * fade);
        painter.add(Shape::Vec(glint_shapes));
    }
}

// ------------------------------------------------------------------ Pack 5 cinema painters

/// Pushes a crisp 4-point cross-star glint + soft glow fan into `shapes`.
fn push_diamond_glint(shapes: &mut Vec<Shape>, center: Pos2, radius: f32, col: Color32, glow_alpha: f32) {
    let r = radius.max(1.2);
    let a = col.a() as f32 / 255.0;
    if a <= 0.01 {
        return;
    }
    if glow_alpha > 0.01 {
        shapes.push(radial_glow_shape(center, r * 1.45, r * 1.45, glow_color(col, glow_alpha), Color32::TRANSPARENT, 12));
    }
    let inner = r * 0.20;
    let pts = [
        pos2(center.x, center.y - r),
        pos2(center.x + inner, center.y - inner),
        pos2(center.x + r, center.y),
        pos2(center.x + inner, center.y + inner),
        pos2(center.x, center.y + r),
        pos2(center.x - inner, center.y + inner),
        pos2(center.x - r, center.y),
        pos2(center.x - inner, center.y - inner),
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, Color32::WHITE.gamma_multiply(a));
    for &pt in &pts {
        mesh.colored_vertex(pt, col);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    shapes.push(Shape::mesh(mesh));
}

/// Pushes a circle/arc stroke whose alpha smoothly feathers to `0.0` at `fx_clip` bounds.
#[allow(clippy::too_many_arguments)]
fn push_arc_feathered(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    r: f32,
    a_start: f32,
    a_end: f32,
    segs: usize,
    width: f32,
    col: Color32,
    fx_clip: Rect,
) {
    let base_a = col.a() as f32 / 255.0;
    if base_a <= 0.005 || segs == 0 {
        return;
    }
    for i in 0..segs {
        let t0 = i as f32 / segs as f32;
        let t1 = (i + 1) as f32 / segs as f32;
        let ang0 = a_start + (a_end - a_start) * t0;
        let ang1 = a_start + (a_end - a_start) * t1;
        let p0 = center + vec2(ang0.cos(), ang0.sin()) * r;
        let p1 = center + vec2(ang1.cos(), ang1.sin()) * r;
        let mid = pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
        let ef = edge_fade_4(mid, fx_clip, 10.0, 9.0);
        if ef <= 0.01 {
            continue;
        }
        shapes.push(Shape::line_segment([p0, p1], Stroke::new(width, theme::with_alpha(col, base_a * ef))));
    }
}

/// Pushes a tilted elliptical arc stroke whose alpha smoothly feathers to `0.0` at `fx_clip` bounds.
#[allow(clippy::too_many_arguments)]
fn push_ellipse_arc_feathered(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    rx: f32,
    ry: f32,
    tilt: f32,
    a_start: f32,
    a_end: f32,
    segs: usize,
    width: f32,
    col: Color32,
    fx_clip: Rect,
) {
    let base_a = col.a() as f32 / 255.0;
    if base_a <= 0.005 || segs == 0 || rx <= 0.1 || ry <= 0.1 {
        return;
    }
    let (sin_t, cos_t) = tilt.sin_cos();
    let eval = |ang: f32| {
        let lx = ang.cos() * rx;
        let ly = ang.sin() * ry;
        center + vec2(lx * cos_t - ly * sin_t, lx * sin_t + ly * cos_t)
    };
    for i in 0..segs {
        let t0 = i as f32 / segs as f32;
        let t1 = (i + 1) as f32 / segs as f32;
        let p0 = eval(a_start + (a_end - a_start) * t0);
        let p1 = eval(a_start + (a_end - a_start) * t1);
        let mid = pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
        let ef = edge_fade_4(mid, fx_clip, 10.0, 9.0);
        if ef <= 0.01 {
            continue;
        }
        shapes.push(Shape::line_segment([p0, p1], Stroke::new(width, theme::with_alpha(col, base_a * ef))));
    }
}

/// `Time` (`BackdropRight`): brushed brass dial with beveled bezel, cardinal markers, tapered hands, and glass reflection.
#[allow(clippy::too_many_arguments)]
fn paint_time_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    // Balance left/right bar atmosphere with warm antique brass wash.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(206, 152, 66), Color32::from_rgb(242, 186, 86), 0.72 * ignite);
    // Pass 1: Wide golden halo + dark brushed-bronze face disc.
    shapes.push(radial_glow_shape(rc, r * 1.65, r * 1.45, theme::with_alpha(Color32::from_rgb(232, 174, 72), 0.24 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(rc, r * 0.98, r * 0.98, theme::with_alpha(Color32::from_rgb(28, 22, 14), 0.52 * a), theme::with_alpha(Color32::from_rgb(18, 14, 10), 0.34 * a), 32));
    shapes.push(radial_glow_shape(rc + vec2(-r * 0.22, -r * 0.24), r * 0.68, r * 0.62, glow_color(Color32::from_rgb(255, 226, 148), 0.14 * a), Color32::TRANSPARENT, 22));
    // Pass 2: Beveled double brass bezel + inner chapter ring.
    let brass_hi = Color32::from_rgb(255, 236, 186);
    let brass_mid = Color32::from_rgb(228, 174, 76);
    push_arc_feathered(shapes, rc, r, 0.0, std::f32::consts::TAU, 48, 3.6, theme::with_alpha(brass_mid, 0.22 * a), fx_clip);
    push_arc_feathered(shapes, rc, r, 0.0, std::f32::consts::TAU, 48, 1.75, theme::with_alpha(brass_hi, 0.62 * a), fx_clip);
    push_arc_feathered(shapes, rc, r * 0.85, 0.0, std::f32::consts::TAU, 40, 0.95, theme::with_alpha(brass_mid, 0.44 * a), fx_clip);
    // Subtle curved top-left glass reflection arc + inner dial bevel.
    push_arc_feathered(shapes, rc, r * 0.72, -2.55, -1.55, 16, 2.1, theme::with_alpha(Color32::from_rgb(255, 248, 228), 0.28 * a), fx_clip);
    push_arc_feathered(shapes, rc, r * 0.92, -0.4, 2.6, 22, 1.1, theme::with_alpha(Color32::from_rgb(168, 122, 46), 0.34 * a), fx_clip);
    // Faint translucent sweeping sector arc behind the minute hand (sells passage of time).
    let min_ang = if reduced { -0.85 } else { -std::f32::consts::FRAC_PI_2 + phase * 0.52 };
    let mut sweep = Mesh::default();
    sweep.colored_vertex(rc, theme::with_alpha(Color32::from_rgb(255, 218, 128), 0.14 * a));
    let sweep_span = 0.95f32;
    for i in 0..=12 {
        let u = i as f32 / 12.0;
        let ang = min_ang - sweep_span * (1.0 - u);
        let pt = rc + vec2(ang.cos(), ang.sin()) * (r * 0.76);
        let fade = u * u;
        sweep.colored_vertex(pt, theme::with_alpha(Color32::from_rgb(255, 218, 132), 0.20 * a * fade));
    }
    for i in 0..12u32 {
        sweep.add_triangle(0, 1 + i, 2 + i);
    }
    shapes.push(Shape::mesh(sweep));
    // 12 hour ticks (cardinal emphasized with inner dots).
    for i in 0..12 {
        let ang = i as f32 * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let dir = vec2(ang.cos(), ang.sin());
        let is_cardinal = i % 3 == 0;
        let len = if is_cardinal { r * 0.22 } else { r * 0.11 };
        let p0 = rc + dir * (r * 0.86 - len * 0.35);
        let p1 = rc + dir * (r * 0.94);
        let ef = edge_fade_4(pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5), fx_clip, 8.0, 7.0);
        if ef > 0.01 {
            shapes.push(Shape::line_segment([p0, p1], Stroke::new(if is_cardinal { 2.0 } else { 1.0 }, theme::with_alpha(brass_hi, (if is_cardinal { 0.72 } else { 0.44 }) * a * ef))));
            if is_cardinal {
                let dp = rc + dir * (r * 0.68);
                shapes.push(Shape::circle_filled(dp, (r * 0.048).max(1.0), theme::with_alpha(brass_hi, 0.55 * a * ef)));
            }
        }
    }
    // Sweeping tapered hour, minute, and fine second hands.
    let hr_ang = if reduced { -2.35 } else { -std::f32::consts::FRAC_PI_2 + phase * 0.08 + 0.85 };
    let sec_ang = if reduced { 0.7 } else { -std::f32::consts::FRAC_PI_2 + phase * 1.65 };
    let draw_hand = |shapes: &mut Vec<Shape>, ang: f32, len: f32, hw: f32, col: Color32| {
        let dir = vec2(ang.cos(), ang.sin());
        let perp = vec2(-dir.y, dir.x);
        let tip = rc + dir * len;
        let tail = rc - dir * (len * 0.16);
        let mut m = Mesh::default();
        m.colored_vertex(tail - perp * (hw * 0.5), col);
        m.colored_vertex(rc + perp * hw, col);
        m.colored_vertex(tip, theme::with_alpha(Color32::from_rgb(255, 248, 224), (col.a() as f32 / 255.0) * 1.1));
        m.colored_vertex(rc - perp * hw, col);
        m.colored_vertex(tail + perp * (hw * 0.5), col);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        m.add_triangle(0, 3, 4);
        shapes.push(Shape::mesh(m));
    };
    draw_hand(shapes, hr_ang, r * 0.46, 2.0, theme::with_alpha(Color32::from_rgb(246, 212, 132), 0.72 * a));
    draw_hand(shapes, min_ang, r * 0.68, 1.4, theme::with_alpha(brass_hi, 0.78 * a));
    let sp = rc + vec2(sec_ang.cos(), sec_ang.sin()) * (r * 0.74);
    shapes.push(Shape::line_segment([rc - vec2(sec_ang.cos(), sec_ang.sin()) * (r * 0.16), sp], Stroke::new(0.85, theme::with_alpha(Color32::from_rgb(255, 168, 92), 0.66 * a * edge_fade_4(sp, fx_clip, 6.0, 6.0)))));
    // Pass 3: Bright pivot jewel + upper-left bezel specular + glint.
    shapes.push(Shape::circle_filled(rc, (r * 0.10).max(2.0), theme::with_alpha(brass_hi, 0.85 * a)));
    shapes.push(Shape::circle_filled(rc, (r * 0.048).max(1.0), theme::with_alpha(Color32::WHITE, 0.90 * a)));
    let glint_pos = rc + vec2(-r * 0.66, -r * 0.68);
    push_diamond_glint(shapes, glint_pos, (r * 0.24).clamp(4.0, 7.5), theme::with_alpha(Color32::from_rgb(255, 248, 224), 0.72 * a * edge_fade_4(glint_pos, fx_clip, 8.0, 7.0)), 0.20 * a);
    // Deterministic drifting golden time-dust motes & subtle tick glints across the bar for full-bar balance.
    for i in 0..12u32 {
        let hx = (hash_u32(i.wrapping_mul(0x3C6E) ^ 0x11D) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x9E37) ^ 0x4A7) as f32) / u32::MAX as f32;
        let drift_y = if reduced { 0.0 } else { (phase * (8.0 + (i % 4) as f32 * 3.0) + hy * 40.0).rem_euclid(bar.height() - 16.0) };
        let sx = bar.left() + 18.0 + hx * (bar.width() - r * 2.2 - 32.0).max(20.0);
        let sy = bar.top() + 8.0 + if reduced { hy * (bar.height() - 16.0) } else { drift_y };
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 6.0);
        let tw = if reduced { 0.8 } else { 0.45 + 0.55 * (phase * (2.2 + (i % 3) as f32) + i as f32 * 1.4).sin().abs() };
        if i % 4 == 0 {
            push_diamond_glint(shapes, sp, 2.4 + (i % 2) as f32 * 1.1, theme::with_alpha(Color32::from_rgb(255, 238, 178), 0.62 * ignite * tw * ef), 0.12 * ignite * tw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 3) as f32 * 0.35, theme::with_alpha(Color32::from_rgb(252, 222, 148), 0.52 * ignite * tw * ef)));
        }
    }
}

/// `Vinyl` (`BackdropRight`): glossy obsidian disc with micro-grooves, bowtie specular sheen, crimson label, and spindle pin.
#[allow(clippy::too_many_arguments)]
fn paint_vinyl_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(196, 108, 78), Color32::from_rgb(232, 134, 96), 0.70 * ignite);
    let spin = if reduced { 0.45 } else { phase * 1.45 };
    // Pass 1: Warm terracotta analog bloom + solid glossy obsidian disc body.
    shapes.push(radial_glow_shape(rc, r * 1.60, r * 1.40, theme::with_alpha(Color32::from_rgb(222, 124, 92), 0.24 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(rc, r, r, theme::with_alpha(Color32::from_rgb(16, 13, 20), 0.76 * a), theme::with_alpha(Color32::from_rgb(10, 8, 14), 0.68 * a), 40));
    // Pass 2: Outer bevel rim + 6 fine concentric micro-groove rings.
    push_arc_feathered(shapes, rc, r, 0.0, std::f32::consts::TAU, 48, 1.5, theme::with_alpha(Color32::from_rgb(255, 224, 186), 0.56 * a), fx_clip);
    push_arc_feathered(shapes, rc, r * 0.96, 0.0, std::f32::consts::TAU, 44, 0.85, theme::with_alpha(Color32::from_rgb(120, 112, 132), 0.34 * a), fx_clip);
    for (idx, g) in [0.46f32, 0.54, 0.62, 0.70, 0.78, 0.88].iter().enumerate() {
        let gcol = if idx % 2 == 0 {
            Color32::from_rgb(228, 214, 232)
        } else {
            Color32::from_rgb(184, 168, 192)
        };
        push_arc_feathered(shapes, rc, r * g, 0.0, std::f32::consts::TAU, 44, 0.75, theme::with_alpha(gcol, (if idx % 2 == 0 { 0.26 } else { 0.18 }) * a), fx_clip);
    }
    // Dual-sided rotating anisotropic bowtie specular sheen across the grooves.
    for off in [0.0f32, std::f32::consts::PI] {
        for (spread, col, k) in [
            (0.42f32, Color32::from_rgb(255, 216, 178), 0.20 * a),
            (0.20f32, Color32::from_rgb(255, 246, 230), 0.32 * a),
        ] {
            let a0 = spin + off - spread;
            let a1 = spin + off + spread;
            let mut w = Mesh::default();
            w.colored_vertex(rc, Color32::TRANSPARENT);
            for s in 0..=8 {
                let u = s as f32 / 8.0;
                let ang = a0 + (a1 - a0) * u;
                let bell = (u * std::f32::consts::PI).sin();
                let pt = rc + vec2(ang.cos() * r * 0.94, ang.sin() * r * 0.94);
                let ef = edge_fade_4(pt, fx_clip, 8.0, 8.0);
                w.colored_vertex(pt, glow_color(col, k * bell * ef));
            }
            for s in 0..8u32 {
                w.add_triangle(0, 1 + s, 2 + s);
            }
            shapes.push(Shape::mesh(w));
        }
    }
    // Rich crimson-coral center label disc + inner cream band + dark spindle hole.
    shapes.push(Shape::circle_filled(rc, r * 0.34, theme::with_alpha(Color32::from_rgb(214, 78, 74), 0.78 * a)));
    shapes.push(Shape::circle_stroke(rc, r * 0.28, Stroke::new(0.9, theme::with_alpha(Color32::from_rgb(255, 232, 198), 0.56 * a))));
    shapes.push(Shape::circle_filled(rc, r * 0.19, theme::with_alpha(Color32::from_rgb(242, 162, 114), 0.38 * a)));
    shapes.push(Shape::circle_filled(rc, (r * 0.068).max(1.8), theme::with_alpha(Color32::from_rgb(10, 8, 12), 0.94 * a)));
    shapes.push(Shape::circle_stroke(rc, (r * 0.075).max(2.0), Stroke::new(0.85, theme::with_alpha(Color32::from_rgb(255, 240, 218), 0.65 * a))));
    // Pass 3: Upper-left glossy rim highlight + spindle glint.
    push_arc_feathered(shapes, rc, r * 0.94, -2.5, -1.65, 14, 1.5, theme::with_alpha(Color32::from_rgb(255, 244, 224), 0.44 * a), fx_clip);
    push_diamond_glint(shapes, rc + vec2(-r * 0.58, -r * 0.58), (r * 0.18).clamp(3.2, 5.8), theme::with_alpha(Color32::from_rgb(255, 242, 218), 0.62 * a), 0.16 * a);
    // Subtle curved sound-groove echo waves & drifting warm analog dust/glints across the bar.
    for w_idx in 0..2 {
        let wave_off = if reduced { 0.0 } else { (phase * 0.9 + w_idx as f32 * 0.5).fract() };
        let wr = r * (1.16 + w_idx as f32 * 0.20 + wave_off * 0.18);
        let wa = (1.0 - wave_off * 0.65) * 0.22 * a;
        push_arc_feathered(shapes, rc, wr, 2.55, 3.73, 14, 1.1, theme::with_alpha(Color32::from_rgb(255, 214, 172), wa), fx_clip);
    }
    for i in 0..10u32 {
        let hx = (hash_u32(i.wrapping_mul(0x41C6) ^ 0x2B9) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x7F4A) ^ 0x5D3) as f32) / u32::MAX as f32;
        let sx = bar.left() + 18.0 + hx * (bar.width() - r * 2.3 - 30.0).max(20.0);
        let sy = bar.top() + 8.0 + hy * (bar.height() - 16.0);
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 6.0);
        let tw = if reduced { 0.8 } else { 0.45 + 0.55 * (phase * (2.0 + (i % 3) as f32 * 0.7) + i as f32 * 1.6).sin().abs() };
        if i % 3 == 0 {
            // Miniature floating eighth-note silhouette.
            let s = 2.4 + (i % 2) as f32 * 0.8;
            let nc = theme::with_alpha(Color32::from_rgb(255, 224, 182), 0.56 * ignite * tw * ef);
            shapes.push(Shape::circle_filled(sp + vec2(-s * 0.4, s * 0.45), s * 0.42, nc));
            shapes.push(Shape::line_segment([sp + vec2(-s * 0.05, s * 0.35), sp + vec2(-s * 0.05, -s * 0.95)], Stroke::new(0.85, nc)));
            shapes.push(Shape::line_segment([sp + vec2(-s * 0.05, -s * 0.95), sp + vec2(s * 0.65, -s * 0.55)], Stroke::new(0.95, nc)));
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.4, theme::with_alpha(Color32::from_rgb(248, 186, 148), 0.48 * ignite * tw * ef)));
        }
    }
}

/// `Compass` (`BackdropRight`): maritime brass bezel, 8-point faceted compass rose, and ruby/silver diamond needle.
#[allow(clippy::too_many_arguments)]
fn paint_compass_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(48, 128, 152), Color32::from_rgb(228, 178, 86), 0.70 * ignite);
    // Pass 1: Wide warm brass halo + deep maritime slate dial face.
    shapes.push(radial_glow_shape(rc, r * 1.60, r * 1.40, theme::with_alpha(Color32::from_rgb(228, 178, 86), 0.22 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(rc, r * 0.98, r * 0.98, theme::with_alpha(Color32::from_rgb(18, 28, 40), 0.58 * a), theme::with_alpha(Color32::from_rgb(10, 16, 26), 0.44 * a), 32));
    // Pass 2: Double brass bezel + 16 degree ticks.
    let brass_hi = Color32::from_rgb(255, 236, 174);
    let brass_dark = Color32::from_rgb(168, 124, 52);
    push_arc_feathered(shapes, rc, r, 0.0, std::f32::consts::TAU, 48, 3.0, theme::with_alpha(brass_dark, 0.26 * a), fx_clip);
    push_arc_feathered(shapes, rc, r, 0.0, std::f32::consts::TAU, 48, 1.65, theme::with_alpha(brass_hi, 0.64 * a), fx_clip);
    push_arc_feathered(shapes, rc, r * 0.87, 0.0, std::f32::consts::TAU, 40, 0.85, theme::with_alpha(brass_hi, 0.36 * a), fx_clip);
    for i in 0..16 {
        let ang = i as f32 * (std::f32::consts::TAU / 16.0) - std::f32::consts::FRAC_PI_2;
        let dir = vec2(ang.cos(), ang.sin());
        let len = if i % 4 == 0 { r * 0.16 } else if i % 2 == 0 { r * 0.11 } else { r * 0.06 };
        let p0 = rc + dir * (r * 0.88 - len * 0.35);
        let p1 = rc + dir * (r * 0.94);
        let ef = edge_fade_4(pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5), fx_clip, 8.0, 7.0);
        if ef > 0.01 {
            shapes.push(Shape::line_segment([p0, p1], Stroke::new(if i % 4 == 0 { 1.6 } else { 0.85 }, theme::with_alpha(brass_hi, (if i % 4 == 0 { 0.72 } else { 0.38 }) * a * ef))));
        }
    }
    // Faceted 8-point compass rose star.
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
        let is_card = i % 2 == 0;
        let len = if is_card { r * 0.62 } else { r * 0.42 };
        let half_w = if is_card { r * 0.13 } else { r * 0.09 };
        let dir = vec2(ang.cos(), ang.sin());
        let perp = vec2(-dir.y, dir.x);
        let tip = rc + dir * len;
        let mut lit = Mesh::default();
        lit.colored_vertex(rc, theme::with_alpha(brass_hi, 0.52 * a));
        lit.colored_vertex(rc + perp * half_w, theme::with_alpha(brass_hi, 0.38 * a));
        lit.colored_vertex(tip, theme::with_alpha(Color32::from_rgb(255, 248, 218), 0.58 * a));
        lit.add_triangle(0, 1, 2);
        shapes.push(Shape::mesh(lit));
        let mut shade = Mesh::default();
        shade.colored_vertex(rc, theme::with_alpha(brass_dark, 0.48 * a));
        shade.colored_vertex(rc - perp * half_w, theme::with_alpha(brass_dark, 0.34 * a));
        shade.colored_vertex(tip, theme::with_alpha(brass_dark, 0.52 * a));
        shade.add_triangle(0, 1, 2);
        shapes.push(Shape::mesh(shade));
    }
    // Distinct 2-tone faceted diamond needle (ruby-crimson North + silver-pearl South).
    let needle_ang = -std::f32::consts::FRAC_PI_2 + if reduced { 0.0 } else { (phase * 1.15).sin() * 0.18 };
    let nd = vec2(needle_ang.cos(), needle_ang.sin());
    let np = vec2(-nd.y, nd.x);
    let n_tip = rc + nd * (r * 0.78);
    let s_tip = rc - nd * (r * 0.68);
    let nw = r * 0.125;
    let mut north_l = Mesh::default();
    north_l.colored_vertex(rc, theme::with_alpha(Color32::from_rgb(255, 118, 112), 0.90 * a));
    north_l.colored_vertex(rc + np * nw, theme::with_alpha(Color32::from_rgb(246, 86, 88), 0.85 * a));
    north_l.colored_vertex(n_tip, theme::with_alpha(Color32::from_rgb(255, 186, 174), 0.94 * a));
    north_l.add_triangle(0, 1, 2);
    shapes.push(Shape::mesh(north_l));
    let mut north_r = Mesh::default();
    north_r.colored_vertex(rc, theme::with_alpha(Color32::from_rgb(196, 38, 48), 0.90 * a));
    north_r.colored_vertex(rc - np * nw, theme::with_alpha(Color32::from_rgb(168, 28, 38), 0.85 * a));
    north_r.colored_vertex(n_tip, theme::with_alpha(Color32::from_rgb(228, 62, 68), 0.92 * a));
    north_r.add_triangle(0, 1, 2);
    shapes.push(Shape::mesh(north_r));
    let mut south_m = Mesh::default();
    south_m.colored_vertex(rc, theme::with_alpha(Color32::from_rgb(224, 232, 246), 0.80 * a));
    south_m.colored_vertex(rc + np * nw, theme::with_alpha(Color32::from_rgb(168, 182, 204), 0.72 * a));
    south_m.colored_vertex(s_tip, theme::with_alpha(Color32::from_rgb(196, 208, 228), 0.82 * a));
    south_m.colored_vertex(rc - np * nw, theme::with_alpha(Color32::from_rgb(118, 132, 156), 0.72 * a));
    south_m.add_triangle(0, 1, 2);
    south_m.add_triangle(0, 2, 3);
    shapes.push(Shape::mesh(south_m));
    // Pass 3: White-gold center pivot cap + North tip glint + glass arc.
    shapes.push(Shape::circle_filled(rc, (r * 0.11).max(2.2), theme::with_alpha(brass_hi, 0.88 * a)));
    shapes.push(Shape::circle_filled(rc, (r * 0.05).max(1.1), theme::with_alpha(Color32::WHITE, 0.92 * a)));
    push_diamond_glint(shapes, n_tip, (r * 0.18).clamp(3.2, 5.5), theme::with_alpha(Color32::from_rgb(255, 224, 204), 0.74 * a), 0.18 * a);
    push_arc_feathered(shapes, rc, r * 0.74, -2.55, -1.65, 14, 1.5, theme::with_alpha(Color32::from_rgb(248, 252, 255), 0.18 * a), fx_clip);
    // Faint nautical bearing line + North-star glints across left/center bar for full-bar balance.
    let bx_end = (rc.x - r * 1.18).max(bar.left() + 40.0);
    let bx_start = bar.left() + bar.width() * 0.18;
    if bx_end > bx_start + 16.0 {
        let mut bearing = Vec::with_capacity(9);
        for i in 0..=8 {
            let u = i as f32 / 8.0;
            bearing.push(pos2(bx_start + (bx_end - bx_start) * u, rc.y));
        }
        shapes.push(feathered_ribbon_shape(&bearing, |t| 0.9 * (t * std::f32::consts::PI).sin(), theme::with_alpha(Color32::from_rgb(255, 232, 168), 0.18 * ignite), Color32::TRANSPARENT));
    }
    for i in 0..10u32 {
        let hx = (hash_u32(i.wrapping_mul(0x61C8) ^ 0x3F1) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x5BD1) ^ 0x8A7) as f32) / u32::MAX as f32;
        let sx = bar.left() + 18.0 + hx * (bar.width() - r * 2.3 - 30.0).max(20.0);
        let sy = bar.top() + 8.0 + hy * (bar.height() - 16.0);
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 6.0);
        let tw = if reduced { 0.8 } else { 0.45 + 0.55 * (phase * (2.2 + (i % 4) as f32 * 0.6) + i as f32 * 1.3).sin().abs() };
        if i % 3 == 0 {
            push_diamond_glint(shapes, sp, 2.5 + (i % 2) as f32 * 1.2, theme::with_alpha(Color32::from_rgb(255, 238, 178), 0.66 * ignite * tw * ef), 0.12 * ignite * tw * ef);
        } else {
            let col = if i % 4 == 0 { Color32::from_rgb(246, 118, 108) } else { Color32::from_rgb(255, 232, 164) };
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.4, theme::with_alpha(col, 0.52 * ignite * tw * ef)));
        }
    }
}

/// `Crown` (`BackdropRight`): sculpted filled metallic 3-peak crown with velvet recess, jewels, finial orbs, and glints.
#[allow(clippy::too_many_arguments)]
fn paint_crown_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(198, 136, 36), Color32::from_rgb(246, 182, 54), 0.72 * ignite);
    let s = r / 9.2;
    let p = |x: f32, y: f32| rc + vec2(x * s, y * s);
    // Pass 1: Wide radiant royal-gold outer bloom + warm inner glow.
    shapes.push(radial_glow_shape(rc + vec2(0.0, 1.0), r * 1.68, r * 1.38, theme::with_alpha(Color32::from_rgb(245, 174, 46), 0.25 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(rc, r * 0.95, r * 0.78, glow_color(Color32::from_rgb(255, 224, 132), 0.18 * a), Color32::TRANSPARENT, 22));
    // Pass 2: Recessed royal crimson velvet cushion behind peaks.
    let mut velvet = Mesh::default();
    velvet.colored_vertex(p(-6.2, 3.0), theme::with_alpha(Color32::from_rgb(122, 22, 42), 0.56 * a));
    velvet.colored_vertex(p(-3.2, -2.6), theme::with_alpha(Color32::from_rgb(168, 34, 58), 0.48 * a));
    velvet.colored_vertex(p(0.0, -3.6), theme::with_alpha(Color32::from_rgb(186, 42, 66), 0.52 * a));
    velvet.colored_vertex(p(3.2, -2.6), theme::with_alpha(Color32::from_rgb(168, 34, 58), 0.48 * a));
    velvet.colored_vertex(p(6.2, 3.0), theme::with_alpha(Color32::from_rgb(122, 22, 42), 0.56 * a));
    velvet.add_triangle(0, 1, 2);
    velvet.add_triangle(0, 2, 4);
    velvet.add_triangle(2, 3, 4);
    shapes.push(Shape::mesh(velvet));
    // Sculpted metallic gradient 3-peak crown body.
    let gold_hi = Color32::from_rgb(255, 242, 186);
    let gold_mid = Color32::from_rgb(238, 178, 56);
    let gold_lo = Color32::from_rgb(168, 112, 28);
    let mut body = Mesh::default();
    // Base vertices: 0=bl, 1=bm, 2=br; peaks/valleys: 3=lp, 4=lv, 5=cp, 6=rv, 7=rp.
    body.colored_vertex(p(-7.6, 4.6), theme::with_alpha(gold_lo, 0.80 * a));
    body.colored_vertex(p(0.0, 5.1), theme::with_alpha(gold_mid, 0.84 * a));
    body.colored_vertex(p(7.6, 4.6), theme::with_alpha(gold_lo, 0.80 * a));
    body.colored_vertex(p(-9.0, -2.4), theme::with_alpha(gold_hi, 0.86 * a));
    body.colored_vertex(p(-4.0, 0.8), theme::with_alpha(gold_mid, 0.78 * a));
    body.colored_vertex(p(0.0, -6.2), theme::with_alpha(gold_hi, 0.92 * a));
    body.colored_vertex(p(4.0, 0.8), theme::with_alpha(gold_mid, 0.78 * a));
    body.colored_vertex(p(9.0, -2.4), theme::with_alpha(gold_hi, 0.86 * a));
    body.add_triangle(0, 3, 4);
    body.add_triangle(0, 4, 1);
    body.add_triangle(1, 4, 5);
    body.add_triangle(1, 5, 6);
    body.add_triangle(1, 6, 2);
    body.add_triangle(2, 6, 7);
    shapes.push(Shape::mesh(body));
    // Crisp bright gold outer rim stroke.
    let outline = vec![p(-7.6, 4.6), p(-9.0, -2.4), p(-4.0, 0.8), p(0.0, -6.2), p(4.0, 0.8), p(9.0, -2.4), p(7.6, 4.6), p(0.0, 5.1), p(-7.6, 4.6)];
    shapes.push(Shape::line(outline, Stroke::new(1.35, theme::with_alpha(Color32::from_rgb(255, 246, 206), 0.78 * a))));
    // Beveled base band with filigree trim.
    let band = vec![p(-7.4, 2.7), p(0.0, 3.1), p(7.4, 2.7)];
    shapes.push(Shape::line(band, Stroke::new(1.0, theme::with_alpha(Color32::from_rgb(255, 244, 198), 0.62 * a))));
    // 3 band jewels (center ruby + flanking sapphire/pearl) and 3 peak finial orbs.
    shapes.push(Shape::circle_filled(p(0.0, 3.9), (1.05 * s).max(2.0), theme::with_alpha(Color32::from_rgb(240, 58, 76), 0.90 * a)));
    shapes.push(Shape::circle_filled(p(-3.8, 3.7), (0.82 * s).max(1.5), theme::with_alpha(Color32::from_rgb(92, 186, 255), 0.86 * a)));
    shapes.push(Shape::circle_filled(p(3.8, 3.7), (0.82 * s).max(1.5), theme::with_alpha(Color32::from_rgb(92, 186, 255), 0.86 * a)));
    for &(px, py, rad) in &[(-9.0f32, -2.9, 0.95f32), (0.0, -6.9, 1.25), (9.0, -2.9, 0.95)] {
        shapes.push(Shape::circle_filled(p(px, py), (rad * s).max(1.8), theme::with_alpha(gold_hi, 0.92 * a)));
        shapes.push(Shape::circle_filled(p(px - 0.25, py - 0.25), (rad * 0.45 * s).max(0.9), theme::with_alpha(Color32::WHITE, 0.92 * a)));
    }
    // Pass 3: White-gold specular glints on peaks and shimmering crown band.
    let tw = if reduced { 0.85 } else { 0.65 + 0.35 * (phase * 3.4).sin().abs() };
    push_diamond_glint(shapes, p(0.0, -6.9), (r * 0.26).clamp(4.0, 8.0), theme::with_alpha(Color32::from_rgb(255, 252, 226), 0.86 * a * tw), 0.24 * a * tw);
    push_diamond_glint(shapes, p(9.0, -2.9), (r * 0.16).clamp(2.8, 5.2), theme::with_alpha(Color32::from_rgb(255, 246, 206), 0.68 * a * (1.15 - tw * 0.3)), 0.14 * a);
    // Ascending royal gold-dust sparkles distributed across the bar for regal balance.
    for i in 0..12u32 {
        let hx = (hash_u32(i.wrapping_mul(0x85EB) ^ 0x19C) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0xC2B2) ^ 0x4E1) as f32) / u32::MAX as f32;
        let rise = if reduced { 0.0 } else { (phase * (7.0 + (i % 4) as f32 * 2.5) + hy * 40.0).rem_euclid(bar.height() - 16.0) };
        let sx = bar.left() + 18.0 + hx * (bar.width() - r * 2.2 - 28.0).max(20.0);
        let sy = if reduced { bar.top() + 8.0 + hy * (bar.height() - 16.0) } else { bar.bottom() - 8.0 - rise };
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 6.0);
        let stw = if reduced { 0.82 } else { 0.45 + 0.55 * (phase * (2.6 + (i % 4) as f32 * 0.7) + i as f32 * 1.5).sin().abs() };
        if i % 3 == 0 {
            push_diamond_glint(shapes, sp, 2.6 + (i % 2) as f32 * 1.3, theme::with_alpha(Color32::from_rgb(255, 246, 198), 0.72 * ignite * stw * ef), 0.14 * ignite * stw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.45, theme::with_alpha(Color32::from_rgb(255, 218, 128), 0.56 * ignite * stw * ef)));
        }
    }
}

/// `Moon` (`BackdropRight`): sculpted shaded crescent with earthshine silhouette, lit silver-white limb, and drifting stars.
#[allow(clippy::too_many_arguments)]
fn paint_moon_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    // Full-bar twilight indigo + cool silver moonlight balance.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(76, 86, 178), Color32::from_rgb(154, 146, 242), 0.74 * ignite);
    // Pass 1: Wide ultra-soft indigo-violet atmospheric haze + silver-lavender inner bloom.
    shapes.push(radial_glow_shape(rc, r * 1.80, r * 1.50, theme::with_alpha(Color32::from_rgb(122, 118, 228), 0.26 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(rc + vec2(-r * 0.16, 0.0), r * 1.18, r * 1.10, glow_color(Color32::from_rgb(206, 204, 255), 0.20 * ignite), Color32::TRANSPARENT, 24));
    // Pass 2: Subtle dark-side earthshine silhouette disc + faint cool earthshine rim.
    let moon_r = r * 0.84;
    shapes.push(radial_glow_shape(rc, moon_r, moon_r, theme::with_alpha(Color32::from_rgb(24, 28, 52), 0.56 * a), theme::with_alpha(Color32::from_rgb(36, 44, 78), 0.42 * a), 32));
    push_arc_feathered(shapes, rc, moon_r, -1.1, 1.1, 18, 0.8, theme::with_alpha(Color32::from_rgb(142, 162, 232), 0.24 * a), fx_clip);
    // Sculpted shaded crescent body: outer circle minus offset inner terminator circle.
    let cut_c = rc + vec2(moon_r * 0.44, -moon_r * 0.12);
    let cut_r = moon_r * 0.86;
    let segs = 36usize;
    let mut crescent = Mesh::default();
    let a_start = std::f32::consts::PI - 1.72;
    let a_end = std::f32::consts::PI + 1.72;
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let ang = a_start + (a_end - a_start) * u;
        let outer_p = rc + vec2(ang.cos(), ang.sin()) * moon_r;
        // Project outer angle ray onto the inner terminator circle edge for clean tapered horns.
        let to_outer = outer_p - cut_c;
        let dist = to_outer.length().max(0.001);
        let horn_taper = (u * std::f32::consts::PI).sin().max(0.0).powf(0.45);
        let inner_target = cut_c + (to_outer / dist) * cut_r;
        let inner_p = Pos2::new(
            outer_p.x + (inner_target.x - outer_p.x) * horn_taper,
            outer_p.y + (inner_target.y - outer_p.y) * horn_taper,
        );
        let ef_o = edge_fade_4(outer_p, fx_clip, 8.0, 7.0);
        let lit_col = theme::with_alpha(Color32::from_rgb(246, 246, 255), 0.90 * a * ef_o * (0.45 + 0.55 * horn_taper));
        let term_col = theme::with_alpha(Color32::from_rgb(176, 174, 232), 0.58 * a * ef_o * horn_taper);
        crescent.colored_vertex(outer_p, lit_col);
        crescent.colored_vertex(inner_p, term_col);
    }
    for i in 0..segs as u32 {
        let b = i * 2;
        crescent.add_triangle(b, b + 1, b + 3);
        crescent.add_triangle(b, b + 3, b + 2);
    }
    shapes.push(Shape::mesh(crescent));
    // Crisp feathered silver-white lit limb highlight along the outer belly.
    push_arc_feathered(shapes, rc, moon_r, a_start + 0.14, a_end - 0.14, 28, 1.45, theme::with_alpha(Color32::from_rgb(255, 255, 255), 0.78 * a), fx_clip);
    // Pass 3: Outer belly specular bloom + deterministic twinkling pinpoint star glints across full bar width.
    let belly = rc + vec2(-moon_r * 0.88, moon_r * 0.08);
    shapes.push(radial_glow_shape(belly, r * 0.42, r * 0.56, glow_color(Color32::from_rgb(240, 240, 255), 0.24 * a), Color32::TRANSPARENT, 18));
    for i in 0..14u32 {
        let hx = (hash_u32(i.wrapping_mul(0x9E37) ^ 0xA11) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x7F4A) ^ 0xB22) as f32) / u32::MAX as f32;
        let sx = bar.left() + 14.0 + hx * (bar.width() - 28.0);
        let sy = bar.top() + 8.0 + hy * (bar.height() - 16.0);
        let sp = pos2(sx, sy);
        if (sp - rc).length() < moon_r * 0.92 {
            continue;
        }
        let tw = if reduced { 0.8 } else { 0.45 + 0.55 * (phase * (2.2 + (i % 4) as f32 * 0.8) + i as f32 * 1.7).sin().abs() };
        let ef = edge_fade_4(sp, fx_clip, 8.0, 6.0);
        if i % 3 == 0 {
            push_diamond_glint(shapes, sp, 2.6 + (i % 2) as f32 * 1.4, theme::with_alpha(Color32::from_rgb(242, 240, 255), 0.72 * ignite * tw * ef), 0.14 * ignite * tw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.45, theme::with_alpha(Color32::from_rgb(220, 218, 255), 0.62 * ignite * tw * ef)));
        }
    }
}

/// `Blackhole` (`BackdropRight`): deep event-horizon void, tilted multi-layer accretion disk (back + front), photon ring, and lensing arcs.
#[allow(clippy::too_many_arguments)]
fn paint_blackhole_backdrop(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    rc: Pos2,
    r: f32,
    ignite: f32,
    alpha: f32,
    phase: f32,
    reduced: bool,
) {
    let ef_c = edge_fade_4(rc, fx_clip, 12.0, 10.0);
    let a = alpha * ef_c;
    if a <= 0.01 {
        return;
    }
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let bc = rc - vec2(r * 0.25, 0.0);
    let sr = r * (0.65 + 0.35 * pop);
    let core_r = sr * 0.46;
    let disk_rx = sr * 1.56;
    let disk_ry = sr * 0.38;
    let tilt = -0.28f32;
    let (ts, tc) = tilt.sin_cos();
    let rot_pt = |lx: f32, ly: f32| bc + vec2(lx * tc - ly * ts, lx * ts + ly * tc);
    // Balance bar with deep cosmic violet left + warm accretion amber right.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(92, 46, 168), Color32::from_rgb(224, 134, 62), 0.72 * ignite);
    // Pass 1: Wide deep-violet gravitational haze + warm amber accretion bloom.
    shapes.push(radial_glow_shape(bc, sr * 2.15, sr * 1.48, theme::with_alpha(Color32::from_rgb(104, 48, 196), 0.30 * ignite), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(bc, sr * 1.52, sr * 0.88, glow_color(Color32::from_rgb(255, 162, 68), 0.24 * a), Color32::TRANSPARENT, 24));
    let shimmer = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 2.8).sin() };
    // Pass 2a: Back half of tilted accretion disk (upper arc behind the event horizon).
    let mut back_outer = Vec::with_capacity(21);
    let mut back_inner = Vec::with_capacity(21);
    for i in 0..=20 {
        let u = i as f32 / 20.0;
        let ang = std::f32::consts::PI + u * std::f32::consts::PI; // PI -> TAU (upper half)
        back_outer.push(rot_pt(ang.cos() * disk_rx, ang.sin() * disk_ry));
        back_inner.push(rot_pt(ang.cos() * disk_rx * 0.78, ang.sin() * disk_ry * 0.78));
    }
    shapes.push(feathered_ribbon_shape(&back_outer, |t| 5.8 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6), theme::with_alpha(Color32::from_rgb(198, 92, 232), 0.44 * a * shimmer), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&back_inner, |t| 3.6 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6), glow_color(Color32::from_rgb(255, 196, 104), 0.56 * a * shimmer), Color32::TRANSPARENT));
    // Upper gravitational lensing (Einstein) halo arching above the core.
    let mut lens_top = Vec::with_capacity(19);
    for i in 0..=18 {
        let u = i as f32 / 18.0;
        let ang = std::f32::consts::PI + 0.20 + u * (std::f32::consts::PI - 0.40);
        lens_top.push(rot_pt(ang.cos() * core_r * 1.48, ang.sin() * core_r * 1.42));
    }
    shapes.push(feathered_ribbon_shape(&lens_top, |t| 3.0 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(255, 224, 152), 0.52 * a * shimmer), Color32::TRANSPARENT));
    // Pass 2b: Pitch-black event-horizon void core + soft dark penumbra.
    shapes.push(radial_glow_shape(bc, core_r * 1.24, core_r * 1.24, theme::with_alpha(Color32::from_rgb(4, 4, 10), 0.78 * a), Color32::TRANSPARENT, 24));
    shapes.push(Shape::circle_filled(bc, core_r, theme::with_alpha(Color32::from_rgb(3, 3, 8), 0.96 * a)));
    // Pass 2c: Crisp photon ring hugging the event horizon (brighter on Doppler-boosted left edge).
    push_arc_feathered(shapes, bc, core_r * 1.06, 0.0, std::f32::consts::TAU, 36, 1.35, theme::with_alpha(Color32::from_rgb(255, 228, 168), 0.76 * a), fx_clip);
    push_arc_feathered(shapes, bc, core_r * 1.08, 2.2, 4.1, 16, 2.1, theme::with_alpha(Color32::from_rgb(255, 248, 224), 0.86 * a), fx_clip);
    // Pass 2d: Front half of tilted accretion disk (wraps across IN FRONT of the dark void).
    let mut front_outer = Vec::with_capacity(21);
    let mut front_inner = Vec::with_capacity(21);
    for i in 0..=20 {
        let u = i as f32 / 20.0;
        let ang = u * std::f32::consts::PI; // 0 -> PI (lower/front half)
        front_outer.push(rot_pt(ang.cos() * disk_rx * 1.04, ang.sin() * disk_ry * 1.06));
        front_inner.push(rot_pt(ang.cos() * disk_rx * 0.78, ang.sin() * disk_ry * 0.82));
    }
    shapes.push(feathered_ribbon_shape(&front_outer, |t| 6.2 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.55), theme::with_alpha(Color32::from_rgb(255, 134, 52), 0.56 * a * shimmer), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&front_inner, |t| 3.2 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.55), glow_color(Color32::from_rgb(255, 238, 178), 0.78 * a * shimmer), Color32::TRANSPARENT));
    // Pass 3: Doppler-boosted white-gold flare on left disk edge + subtle lower lensing arc.
    let doppler = rot_pt(-disk_rx * 0.72, 0.0);
    push_diamond_glint(shapes, doppler, (sr * 0.24).clamp(4.0, 7.5), theme::with_alpha(Color32::from_rgb(255, 246, 214), 0.78 * a), 0.22 * a);
    let mut lens_bot = Vec::with_capacity(15);
    for i in 0..=14 {
        let u = i as f32 / 14.0;
        let ang = 0.35 + u * (std::f32::consts::PI - 0.70);
        lens_bot.push(rot_pt(ang.cos() * core_r * 1.38, ang.sin() * core_r * 1.30));
    }
    shapes.push(feathered_ribbon_shape(&lens_bot, |t| 2.0 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(218, 176, 255), 0.36 * a), Color32::TRANSPARENT));
    // Wide-spaced graceful infall filaments + stretched cosmic motes pulling smoothly from left-center to the accretion rim.
    let v_pad = 12.0f32;
    let y_min = bar.top() + v_pad;
    let y_max = (bar.bottom() - v_pad).max(y_min + 2.0);
    let lanes: &[(f32, f32, f32, Color32)] = &[
        (0.10, -0.82, 0.88, Color32::from_rgb(208, 172, 255)),
        (0.18, -0.44, 0.86, Color32::from_rgb(255, 220, 150)),
        (0.24, 0.04, 0.88, Color32::from_rgb(255, 198, 122)),
        (0.14, 0.48, 0.86, Color32::from_rgb(202, 166, 255)),
        (0.22, 0.82, 0.84, Color32::from_rgb(255, 226, 160)),
    ];
    for (li, &(fx, fy, span, col)) in lanes.iter().enumerate() {
        let sx = bar.left() + bar.width() * fx;
        let sy = (bc.y + fy * (bar.height() * 0.34)).clamp(y_min, y_max);
        let ex = bc.x - disk_rx * 0.86;
        let ey = (bc.y + fy * core_r * 0.24).clamp(y_min, y_max);
        if ex <= sx + 18.0 {
            continue;
        }
        let drift = if reduced { 0.0 } else { (phase * (0.26 + li as f32 * 0.05) + li as f32 * 0.29).fract() };
        let u0 = if reduced { 0.04 } else { drift * 0.20 };
        let u1 = (u0 + span * 0.82).min(0.98);
        let mut pts = Vec::with_capacity(11);
        for s in 0..=10 {
            let u = u0 + (u1 - u0) * (s as f32 / 10.0);
            let px = sx + (ex - sx) * u;
            let funnel = 1.0 - (1.0 - u) * (1.0 - u);
            let py = (sy + (ey - sy) * funnel).clamp(y_min, y_max);
            pts.push(pos2(px, py));
        }
        let sa = (0.58 + 0.16 * (li as f32 * 0.9).sin().abs()) * ignite;
        shapes.push(feathered_ribbon_shape(&pts, |t| 2.25 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.65), glow_color(col, sa), Color32::TRANSPARENT));
    }
    // Subtle full-bar cosmic dust & pinpoint starlight pulled gently rightward toward the singularity.
    for i in 0..12u32 {
        let hx = (hash_u32(i.wrapping_mul(0x7F4A) ^ 0x2C1) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x9E37) ^ 0x6B5) as f32) / u32::MAX as f32;
        let sx = bar.left() + 18.0 + hx * (bc.x - disk_rx * 1.15 - bar.left() - 18.0).max(24.0);
        let sy = (y_min + hy * (y_max - y_min)).clamp(y_min, y_max);
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 8.0);
        let tw = if reduced { 0.85 } else { 0.5 + 0.5 * (phase * (2.2 + (i % 4) as f32 * 0.6) + i as f32 * 1.3).sin().abs() };
        let col = if i % 3 == 0 { Color32::from_rgb(255, 226, 162) } else { Color32::from_rgb(214, 192, 255) };
        if i % 4 == 0 {
            push_diamond_glint(shapes, sp, 2.4 + (i % 2) as f32 * 1.1, theme::with_alpha(col, 0.72 * ignite * tw * ef), 0.14 * ignite * tw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.45, theme::with_alpha(col, 0.58 * ignite * tw * ef)));
        }
    }
}

/// `Galaxy` (`FullBarSweep`): tilted 3-arm spiral galaxy spanning full `bar.width()` with dust lanes, core bulge, and pinpoint stars.
fn paint_galaxy_sweep(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
) {
    let sweep_c = bar.center();
    let hw = bar.width() * 0.50;
    let hy = bar.height() * 0.44;
    // Pass 1: Multi-hue feathered nebula dust washes spanning full bar width.
    shapes.push(radial_glow_shape(sweep_c + vec2(-hw * 0.42, -2.0), hw * 0.68, hy * 0.92, theme::with_alpha(Color32::from_rgb(84, 54, 198), 0.20 * ignite), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(sweep_c + vec2(hw * 0.40, 2.0), hw * 0.68, hy * 0.88, theme::with_alpha(Color32::from_rgb(178, 66, 212), 0.16 * ignite), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(sweep_c, hw * 0.44, hy * 0.72, glow_color(Color32::from_rgb(76, 196, 242), 0.14 * ignite), Color32::TRANSPARENT, 22));
    // Pass 2: Tilted 3-arm logarithmic spiral galaxy constrained safely inside fx_clip with dusty feathered falloff.
    let rx = bar.width() * 0.42;
    let ry = (bar.height() * 0.27).min((fx_clip.height() * 0.5 - 10.0).max(12.0));
    let tilt = -0.10f32;
    let (ts, tc) = tilt.sin_cos();
    let spin = if reduced { 0.35 } else { phase * 0.16 };
    let arm_colors = [
        (Color32::from_rgb(138, 102, 255), Color32::from_rgb(218, 206, 255)),
        (Color32::from_rgb(86, 212, 252), Color32::from_rgb(216, 248, 255)),
        (Color32::from_rgb(224, 108, 228), Color32::from_rgb(255, 214, 252)),
    ];
    for (ai, &(outer_c, core_c)) in arm_colors.iter().enumerate() {
        let base_ang = spin + ai as f32 * (std::f32::consts::TAU / 3.0);
        let mut pts = Vec::with_capacity(25);
        for i in 0..=24 {
            let u = i as f32 / 24.0;
            let ang = base_ang + u * 2.55;
            let rad = 0.08 + u * 0.92;
            let lx = ang.cos() * rx * rad;
            let ly = (ang.sin() * ry * rad).clamp(-(bar.height() * 0.34), bar.height() * 0.34);
            let p = sweep_c + vec2(lx * tc - ly * ts, lx * ts + ly * tc);
            pts.push(pos2(p.x, p.y.clamp(bar.top() + 9.0, bar.bottom() - 9.0)));
        }
        // Soft wide volumetric nebula arm ribbon (wider, dustier falloff).
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| (13.5 * (1.0 - t * 0.45) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.55)).max(1.0),
            theme::with_alpha(outer_c, 0.20 * ignite),
            Color32::TRANSPARENT,
        ));
        // Soft luminous starlight core ridge along the spiral arm.
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| (3.8 * (1.0 - t * 0.60) * (t * std::f32::consts::PI).sin().max(0.0).powf(0.6)).max(0.5),
            glow_color(core_c, 0.34 * ignite),
            Color32::TRANSPARENT,
        ));
    }
    // Pass 3: Layered luminous galactic core + 20 varied pinpoint stars and 4-point glints across bar width.
    shapes.push(radial_glow_shape(sweep_c, rx * 0.26, ry * 0.36, theme::with_alpha(Color32::from_rgb(174, 146, 255), 0.30 * ignite), Color32::TRANSPARENT, 22));
    shapes.push(radial_glow_shape(sweep_c, rx * 0.10, ry * 0.18, glow_color(Color32::from_rgb(236, 248, 255), 0.42 * ignite), Color32::TRANSPARENT, 18));
    for i in 0..22u32 {
        let hx = (hash_u32(i.wrapping_mul(0x5BD1) ^ 0x6A1) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0x27D4) ^ 0x9C3) as f32) / u32::MAX as f32;
        let sx = bar.left() + 12.0 + hx * (bar.width() - 24.0);
        let sy = bar.top() + 7.0 + hy * (bar.height() - 14.0);
        let sp = pos2(sx, sy);
        let ef = edge_fade_4(sp, fx_clip, 10.0, 6.0);
        let tw = if reduced { 0.85 } else { 0.45 + 0.55 * (phase * (2.6 + (i % 5) as f32 * 0.7) + i as f32 * 1.9).sin().abs() };
        let col = match i % 3 {
            0 => Color32::from_rgb(246, 244, 255),
            1 => Color32::from_rgb(168, 236, 255),
            _ => Color32::from_rgb(232, 198, 255),
        };
        if i % 4 == 0 {
            push_diamond_glint(shapes, sp, 2.8 + (i % 3) as f32 * 1.1, theme::with_alpha(col, 0.82 * ignite * tw * ef), 0.18 * ignite * tw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.85 + (i % 2) as f32 * 0.55, theme::with_alpha(col, 0.72 * ignite * tw * ef)));
        }
    }
}

/// `World` (`FullBarSweep`): shaded layered planetary globe with Rayleigh atmosphere, continents, cloud wisps, and starfield.
fn paint_world_sweep(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
) {
    let r = (bar.height() * 0.39).clamp(21.0, 38.0);
    let wc = pos2(bar.right() - (bar.height() * 0.88).clamp(52.0, 90.0), bar.center().y);
    let ef_w = edge_fade_4(wc, fx_clip, 12.0, 10.0);
    let a = ignite * ef_w;
    if a <= 0.01 {
        return;
    }
    // Pass 1: Full-bar deep-space cobalt-azure wash + atmospheric halo + Rayleigh limb glow.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(38, 108, 206), Color32::from_rgb(66, 174, 255), 0.78 * ignite);
    shapes.push(radial_glow_shape(wc, r * 1.90, r * 1.50, theme::with_alpha(Color32::from_rgb(48, 142, 255), 0.30 * a), Color32::TRANSPARENT, 28));
    shapes.push(radial_glow_shape(wc, r * 1.28, r * 1.28, glow_color(Color32::from_rgb(112, 216, 255), 0.34 * a), Color32::TRANSPARENT, 26));
    // Subtle tilted orbital ellipse arc spanning behind the globe for planetary motion feel.
    let mut orbit_pts = Vec::with_capacity(21);
    let otilt = -0.22f32;
    let (ots, otc) = otilt.sin_cos();
    for i in 0..=20 {
        let u = i as f32 / 20.0;
        let ang = std::f32::consts::PI * 0.88 + u * std::f32::consts::PI * 1.24;
        let lx = ang.cos() * r * 1.75;
        let ly = ang.sin() * r * 0.42;
        orbit_pts.push(wc + vec2(lx * otc - ly * ots, lx * ots + ly * otc));
    }
    shapes.push(feathered_ribbon_shape(&orbit_pts, |t| 1.25 * (t * std::f32::consts::PI).sin(), theme::with_alpha(Color32::from_rgb(186, 232, 255), 0.34 * a), Color32::TRANSPARENT));
    // Pass 2: Shaded 3D ocean sphere (sunlit cerulean upper-left -> midnight navy lower-right).
    let light_c = wc + vec2(-r * 0.36, -r * 0.32);
    let segs = 40usize;
    let mut ocean = Mesh::default();
    ocean.colored_vertex(light_c, theme::with_alpha(Color32::from_rgb(56, 158, 240), 0.92 * a));
    for i in 0..segs {
        let ang = (i as f32 / segs as f32) * std::f32::consts::TAU;
        let pt = wc + vec2(ang.cos(), ang.sin()) * r;
        let sun_dot = ((-ang.cos() * 0.72 - ang.sin() * 0.68) * 0.5 + 0.5).clamp(0.0, 1.0);
        let rim_col = theme::lerp_color(Color32::from_rgb(10, 30, 74), Color32::from_rgb(46, 148, 232), sun_dot);
        ocean.colored_vertex(pt, theme::with_alpha(rim_col, 0.90 * a));
    }
    for i in 0..segs as u32 {
        ocean.add_triangle(0, 1 + i, 1 + (i + 1) % segs as u32);
    }
    shapes.push(Shape::mesh(ocean));
    // Crisp organic emerald-green Earth continent silhouettes (Americas + Europe/Africa) clipped inside sphere.
    let lon_shift = if reduced { 0.0 } else { phase * 0.08 };
    let draw_land_poly = |shapes: &mut Vec<Shape>, lon_deg: f32, pts_norm: &[(f32, f32)], col: Color32, land_a: f32| {
        let phi = lon_deg.to_radians() + lon_shift;
        let vis = ((phi.cos() + 0.25) / 0.55).clamp(0.0, 1.0);
        if vis <= 0.05 || pts_norm.len() < 3 {
            return;
        }
        let x_shift = phi.sin() * 0.22;
        let x_scale = 0.62 + 0.38 * phi.cos().max(0.0);
        let mut poly_pts = Vec::with_capacity(pts_norm.len());
        let mut cx = 0.0f32;
        let mut cy = 0.0f32;
        for &(nx, ny) in pts_norm {
            let mut lx = (nx * x_scale + x_shift) * r;
            let mut ly = ny * r;
            let d = (lx * lx + ly * ly).sqrt();
            let max_r = r * 0.90;
            if d > max_r {
                lx *= max_r / d;
                ly *= max_r / d;
            }
            let p = pos2(wc.x + lx, wc.y + ly);
            cx += p.x;
            cy += p.y;
            poly_pts.push(p);
        }
        let center = pos2(cx / poly_pts.len() as f32, cy / poly_pts.len() as f32);
        let mut m = Mesh::default();
        m.colored_vertex(center, theme::with_alpha(col, land_a * a * vis));
        for &pt in &poly_pts {
            let sun = (((-(pt.x - wc.x) * 0.55 - (pt.y - wc.y) * 0.45) / r) * 0.5 + 0.5).clamp(0.38, 1.0);
            m.colored_vertex(pt, theme::with_alpha(col, land_a * a * vis * sun));
        }
        let n = poly_pts.len() as u32;
        for i in 0..n {
            m.add_triangle(0, 1 + i, 1 + (i + 1) % n);
        }
        shapes.push(Shape::mesh(m));
    };
    // Recognizable Atlantic view: North America (upper-left), South America (lower-left tapered), Europe + Africa (right).
    let north_am = [(-0.62, -0.50), (-0.36, -0.62), (-0.16, -0.42), (-0.28, -0.22), (-0.34, -0.04), (-0.50, -0.18), (-0.64, -0.34)];
    let south_am = [(-0.34, 0.06), (-0.14, 0.14), (-0.06, 0.30), (-0.18, 0.58), (-0.28, 0.66), (-0.34, 0.38), (-0.38, 0.20)];
    let europe = [(0.24, -0.60), (0.52, -0.56), (0.58, -0.34), (0.36, -0.28), (0.20, -0.38)];
    let africa = [(0.16, -0.22), (0.48, -0.20), (0.64, -0.02), (0.52, 0.26), (0.38, 0.54), (0.24, 0.40), (0.22, 0.12), (0.10, -0.04)];
    draw_land_poly(shapes, -6.0, &north_am, Color32::from_rgb(78, 208, 132), 0.90);
    draw_land_poly(shapes, -6.0, &south_am, Color32::from_rgb(64, 186, 118), 0.88);
    draw_land_poly(shapes, -6.0, &europe, Color32::from_rgb(96, 204, 132), 0.86);
    draw_land_poly(shapes, -6.0, &africa, Color32::from_rgb(82, 194, 120), 0.88);
    // Subtle angled wispy white cloud curls (light opacity so continents stay crisp and un-striped).
    for &(y_off, ang_s, ang_e, tilt_y, width) in &[(-0.46f32, -2.1f32, -0.9f32, -0.16f32, 1.8f32), (0.42, -1.7, -0.6, 0.14, 1.4)] {
        let mut pts = Vec::with_capacity(9);
        for i in 0..=8 {
            let u = i as f32 / 8.0;
            let ang = ang_s + (ang_e - ang_s) * u;
            let px = wc.x + ang.cos() * r * 0.68 + (if reduced { 0.0 } else { (phase * 0.25 + y_off * 4.0).sin() * 1.5 });
            let py = wc.y + (y_off + u * tilt_y) * r + ang.sin() * r * 0.08;
            if ((px - wc.x).powi(2) + (py - wc.y).powi(2)).sqrt() < r * 0.88 {
                pts.push(pos2(px, py));
            }
        }
        if pts.len() >= 2 {
            shapes.push(feathered_ribbon_shape(&pts, |t| width * (t * std::f32::consts::PI).sin(), theme::with_alpha(Color32::from_rgb(242, 252, 255), 0.30 * a), Color32::TRANSPARENT));
        }
    }
    // Crisp sunlit Fresnel atmospheric crescent rim along upper-left horizon.
    push_arc_feathered(shapes, wc, r * 1.02, -2.85, -0.35, 28, 2.2, theme::with_alpha(Color32::from_rgb(176, 236, 255), 0.82 * a), fx_clip);
    push_arc_feathered(shapes, wc, r * 1.00, 0.35, 2.35, 20, 1.0, theme::with_alpha(Color32::from_rgb(38, 108, 198), 0.34 * a), fx_clip);
    // Pass 3: Horizon specular glint + 18 deterministic twinkling 4-point star glints across full bar width.
    push_diamond_glint(shapes, wc + vec2(-r * 0.74, -r * 0.68), (r * 0.22).clamp(3.6, 6.6), theme::with_alpha(Color32::from_rgb(226, 248, 255), 0.78 * a), 0.22 * a);
    for i in 0..18u32 {
        let hx = (hash_u32(i.wrapping_mul(0x85EB) ^ 0x3D1) as f32) / u32::MAX as f32;
        let hy = (hash_u32(i.wrapping_mul(0xC2B2) ^ 0x7E5) as f32) / u32::MAX as f32;
        let sx = bar.left() + 12.0 + hx * (bar.width() - 24.0);
        let sy = bar.top() + 7.0 + hy * (bar.height() - 14.0);
        let sp = pos2(sx, sy);
        if (sp - wc).length() < r * 1.18 {
            continue;
        }
        let tw = if reduced { 0.85 } else { 0.45 + 0.55 * (phase * (2.4 + (i % 4) as f32 * 0.8) + i as f32 * 1.5).sin().abs() };
        let ef = edge_fade_4(sp, fx_clip, 8.0, 6.0);
        if i % 3 == 0 {
            push_diamond_glint(shapes, sp, 2.8 + (i % 2) as f32 * 1.4, theme::with_alpha(Color32::from_rgb(228, 246, 255), 0.82 * ignite * tw * ef), 0.16 * ignite * tw * ef);
        } else {
            shapes.push(Shape::circle_filled(sp, 0.9 + (i % 2) as f32 * 0.45, theme::with_alpha(Color32::from_rgb(168, 224, 255), 0.68 * ignite * tw * ef)));
        }
    }
}

/// Heart `mid_back`: controlled pulsing rose glow behind `kw_rect` + distinct varied-size translucent
/// hearts placed cleanly outside the glyph box + delicate rose-white glints across the bar.
#[allow(clippy::too_many_arguments)]
fn paint_heart_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    let beat = if reduced { 0.35 } else { heartbeat_pulse(phase) };
    let ac = kw_rect.center();
    let r = (kw_rect.width() * 0.58).max(20.0);
    // Controlled pulsing rose halo behind the trigger word (keeps letters crisp).
    shapes.push(radial_glow_shape(
        ac,
        r * 1.45,
        14.0 + 3.0 * beat,
        theme::with_alpha(Color32::from_rgb(255, 86, 148), (0.16 + 0.06 * beat) * ignite),
        Color32::TRANSPARENT,
        24,
    ));
    shapes.push(radial_glow_shape(
        ac,
        r * 0.82,
        9.5 + 2.0 * beat,
        glow_color(Color32::from_rgb(255, 156, 198), (0.14 + 0.06 * beat) * ignite),
        Color32::TRANSPARENT,
        20,
    ));

    if !is_hero {
        return;
    }

    // Distinct, varied-size translucent floating hearts drifting in open space on the right side
    // and mid/right bar so letters on slot 0/1/2 (e.g. "don't", "getting", "baby") stay unobstructed.
    let sway = |seed: f32| if reduced { 0.0 } else { (phase * 1.9 + seed).sin() * 2.0 };
    let float_y = |seed: f32| if reduced { 0.0 } else { (phase * 1.5 + seed).cos() * 1.6 };
    let right_x = kw_rect.right() + 26.0;
    let specs = [
        (pos2(right_x, ac.y - 2.0) + vec2(sway(0.4), float_y(0.9)), 4.6_f32, 0.78_f32),
        (pos2(bar.left() + bar.width() * 0.62, bar.top() + bar.height() * 0.34) + vec2(sway(1.7), float_y(2.1)), 5.4, 0.74),
        (pos2(bar.left() + bar.width() * 0.78, bar.top() + bar.height() * 0.56) + vec2(sway(2.9), float_y(0.3)), 4.0, 0.66),
    ];
    for (i, (hp, hs, ha)) in specs.into_iter().enumerate() {
        let clamped_x = hp.x.min(bar.right() - 34.0);
        let clamped_y = hp.y.clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 8.0);
        let p = pos2(clamped_x, clamped_y);
        let ef = edge_fade_4(p, fx_clip, 14.0, 9.0);
        if ef > 0.05 {
            let tint = match i % 3 {
                0 => Color32::from_rgb(255, 146, 192),
                1 => Color32::from_rgb(255, 118, 168),
                _ => Color32::from_rgb(255, 178, 212),
            };
            push_mini_heart_shape(shapes, p, hs * (0.96 + 0.06 * beat), theme::with_alpha(tint, ha * ignite * ef));
        }
    }

    // Balance center/right of bar with 3 delicate rose-white diamond glints.
    for (gi, (ux, uy, gr)) in [(0.54f32, 0.34f32, 4.0f32), (0.70, 0.56, 3.6), (0.84, 0.32, 4.2)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.85 } else { 0.62 + 0.38 * (phase * 3.1 + gi as f32 * 1.4).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(Color32::from_rgb(255, 224, 238), 0.72 * ignite * tw * ef), 0.24 * ignite * tw * ef);
        }
    }
}

/// Arcane `mid_back`: multi-layered concentric mystic circle/sigil with rune ticks, hexagram star,
/// glowing core, and delicate drifting arcane glints across the bar.
#[allow(clippy::too_many_arguments)]
fn paint_arcane_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    let c = kw_rect.center();
    let r = (bar.height() * 0.36).clamp(18.0, 32.0);
    let rot = if reduced { 0.0 } else { phase * 0.28 };
    let ef_c = edge_fade_4(c, fx_clip, 12.0, 10.0);

    if !is_hero {
        // Keep secondary arcane word subtly tinted with zero starburst over dim/unsung words.
        shapes.push(radial_glow_shape(c, r * 0.52, r * 0.40, theme::with_alpha(Color32::from_rgb(168, 96, 255), 0.07 * ignite * ef_c), Color32::TRANSPARENT, 14));
        return;
    }

    // Pass 1: Deep ultraviolet outer aura + inner lavender bloom.
    shapes.push(radial_glow_shape(c, r * 1.75, r * 1.25, theme::with_alpha(Color32::from_rgb(118, 56, 214), 0.24 * ignite), Color32::TRANSPARENT, 24));
    shapes.push(radial_glow_shape(c, r * 0.85, r * 0.78, glow_color(Color32::from_rgb(212, 138, 255), 0.22 * ignite), Color32::TRANSPARENT, 20));

    // Pass 2: Concentric sigil rings, 12 radial rune ticks, and inscribed 6-point hexagram.
    let violet = Color32::from_rgb(198, 126, 255);
    let orchid = Color32::from_rgb(244, 214, 255);
    push_arc_feathered(shapes, c, r, 0.0, std::f32::consts::TAU, 40, 2.4, theme::with_alpha(violet, 0.18 * ignite), fx_clip);
    push_arc_feathered(shapes, c, r, 0.0, std::f32::consts::TAU, 40, 1.05, theme::with_alpha(orchid, 0.54 * ignite), fx_clip);
    push_arc_feathered(shapes, c, r * 0.72, 0.0, std::f32::consts::TAU, 32, 0.85, theme::with_alpha(violet, 0.42 * ignite), fx_clip);

    for i in 0..12 {
        let ang = rot + (i as f32 / 12.0) * std::f32::consts::TAU;
        let dir = vec2(ang.cos(), ang.sin());
        let p0 = c + dir * (r * 0.74);
        let p1 = c + dir * (r * 0.98);
        let ef = edge_fade_4(p1, fx_clip, 10.0, 9.0);
        if ef > 0.04 {
            shapes.push(Shape::line_segment([p0, p1], Stroke::new(0.85, theme::with_alpha(orchid, 0.46 * ignite * ef))));
        }
    }

    // Inscribed hexagram (two opposing equilateral triangles).
    let r_hex = r * 0.70;
    for tri in 0..2 {
        let base_ang = -rot * 0.7 + if tri == 0 { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 };
        let pts: [Pos2; 3] = [0, 1, 2].map(|k| {
            let a = base_ang + (k as f32 / 3.0) * std::f32::consts::TAU;
            c + vec2(a.cos(), a.sin()) * r_hex
        });
        for e in 0..3 {
            let p0 = pts[e];
            let p1 = pts[(e + 1) % 3];
            let mid = pos2((p0.x + p1.x) * 0.5, (p0.y + p1.y) * 0.5);
            let ef = edge_fade_4(mid, fx_clip, 10.0, 9.0);
            if ef > 0.04 {
                shapes.push(Shape::line_segment([p0, p1], Stroke::new(0.8, theme::with_alpha(orchid, 0.36 * ignite * ef))));
            }
        }
    }

    // Pass 3: Vertex sparks + right-bar arcane glints.
    for k in 0..6 {
        let a = rot + (k as f32 / 6.0) * std::f32::consts::TAU;
        let vp = c + vec2(a.cos(), a.sin()) * r_hex;
        let ef = edge_fade_4(vp, fx_clip, 10.0, 9.0);
        if ef > 0.08 {
            push_diamond_glint(shapes, vp, 2.8, theme::with_alpha(Color32::from_rgb(255, 238, 255), 0.72 * ignite * ef), 0.22 * ignite * ef);
        }
    }
    for (gi, (ux, uy, gr)) in [(0.74f32, 0.68f32, 3.5f32), (0.83, 0.34, 3.4), (0.90, 0.60, 3.2)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.85 } else { 0.60 + 0.40 * (phase * 3.8 + gi as f32 * 1.2).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(orchid, 0.74 * ignite * tw * ef), 0.26 * ignite * tw * ef);
        }
    }
}

/// Portal `mid_back`: layered dimensional vortex with outer distortion haze, deep dark interior,
/// rotating swirling arc passes, crisp glowing rim, and chasing rim speculars.
#[allow(clippy::too_many_arguments)]
fn paint_portal_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    let c = pos2(kw_rect.center().x, (kw_rect.top() - 2.0).max(fx_clip.top() + 12.0));
    let rx = (bar.height() * 0.36).clamp(19.0, 32.0);
    let ry = rx * 0.62;
    let rot = if reduced { 0.0 } else { phase * 1.45 };
    let cyan = Color32::from_rgb(64, 224, 255);
    let violet = Color32::from_rgb(164, 92, 255);

    if !is_hero {
        shapes.push(radial_glow_shape(kw_rect.center(), rx * 0.8, ry * 0.8, theme::with_alpha(cyan, 0.12 * ignite), Color32::TRANSPARENT, 18));
        return;
    }

    // Pass 1: Wide cyan-violet distortion haze + deep dark-indigo interior core for strong contrast.
    shapes.push(radial_glow_shape(c, rx * 1.65, ry * 1.45, theme::with_alpha(violet, 0.24 * ignite), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(c, rx * 1.22, ry * 1.12, theme::with_alpha(cyan, 0.18 * ignite), Color32::TRANSPARENT, 24));
    shapes.push(radial_glow_shape(
        c,
        rx * 0.82,
        ry * 0.82,
        theme::with_alpha(Color32::from_rgb(10, 8, 28), 0.56 * ignite),
        theme::with_alpha(Color32::from_rgb(24, 14, 58), 0.20 * ignite),
        26,
    ));

    // Pass 2: 3 offset rotating spiral arc passes + crisp double-pass glowing outer rim.
    for si in 0..3 {
        let a0 = rot * (1.0 + 0.18 * si as f32) + si as f32 * (std::f32::consts::TAU / 3.0);
        let arc_col = if si % 2 == 0 { cyan } else { violet };
        let k = 0.48 + si as f32 * 0.16;
        push_ellipse_arc_feathered(shapes, c, rx * k, ry * k, 0.12, a0, a0 + 2.35, 16, 1.35, theme::with_alpha(arc_col, 0.54 * ignite), fx_clip);
    }
    push_ellipse_arc_feathered(shapes, c, rx, ry, -0.06, 0.0, std::f32::consts::TAU, 36, 3.2, theme::with_alpha(violet, 0.24 * ignite), fx_clip);
    push_ellipse_arc_feathered(shapes, c, rx, ry, -0.06, 0.0, std::f32::consts::TAU, 36, 1.35, theme::with_alpha(cyan, 0.76 * ignite), fx_clip);

    // Pass 3: 2 chasing rim specular glints + right-bar dimensional sparks.
    for gi in 0..2 {
        let a = rot * 1.15 + gi as f32 * std::f32::consts::PI;
        let gp = c + vec2(a.cos() * rx, a.sin() * ry);
        let ef = edge_fade_4(gp, fx_clip, 10.0, 9.0);
        if ef > 0.06 {
            push_diamond_glint(shapes, gp, 4.2, theme::with_alpha(Color32::from_rgb(228, 250, 255), 0.84 * ignite * ef), 0.30 * ignite * ef);
        }
    }
    for (gi, (ux, uy, gr)) in [(0.60f32, 0.30f32, 3.8f32), (0.76, 0.54, 4.0), (0.88, 0.34, 3.6)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let col = if gi % 2 == 0 { cyan } else { violet };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(col, 0.68 * ignite * ef), 0.24 * ignite * ef);
        }
    }
}

/// Phoenix `mid_back`: recognizable sculpted flame wings/crest silhouette with curved feather layers,
/// hot white-gold spine, wingtip embers, and subtle secondary glow.
#[allow(clippy::too_many_arguments)]
fn paint_phoenix_wings_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    open: f32,
    ignite: f32,
    phase: f32,
    reduced: bool,
    is_hero: bool,
) {
    // Anchor the sculpted phoenix wings cleanly above the glyph row so "phoenix" stays razor-sharp.
    let c = pos2(kw_rect.center().x, (kw_rect.top() - 4.0).max(fx_clip.top() + 14.0));
    let unfold = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.40 + 0.60 * unfold);
    let a = open * (0.30 + 0.70 * ignite);

    if !is_hero {
        shapes.push(radial_glow_shape(kw_rect.center(), (kw_rect.width() * 0.58).max(18.0), 10.0, theme::with_alpha(Color32::from_rgb(255, 118, 28), 0.12 * a), Color32::TRANSPARENT, 20));
        return;
    }

    // Subtle warm ember backlight on the word itself (no white-hot glare over letters).
    shapes.push(radial_glow_shape(kw_rect.center(), (kw_rect.width() * 0.68).max(24.0), 11.0, theme::with_alpha(Color32::from_rgb(228, 68, 22), 0.14 * a), Color32::TRANSPARENT, 20));

    let wing_span = (bar.width() * 0.12).clamp(40.0, 68.0) * scale;
    let max_h = (bar.height() * 0.30).clamp(16.0, 24.0);
    let flap = if reduced { 0.0 } else { (phase * 3.8).sin() * 2.0 };

    // Pass 1: Soft crimson-orange ember wash + molten amber inner bloom centered on the wings above the line.
    shapes.push(radial_glow_shape(c, wing_span * 1.10, max_h * 1.05, theme::with_alpha(Color32::from_rgb(228, 52, 20), 0.22 * a), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(c, wing_span * 0.48, max_h * 0.70, glow_color(Color32::from_rgb(255, 182, 56), 0.22 * a), Color32::TRANSPARENT, 22));

    // Pass 2: 5 upward-sweeping curved flame-feather arcs per side (clear V-wingspan silhouette).
    let feathers = [
        (1.00_f32, -0.95_f32, 2.8_f32, Color32::from_rgb(226, 46, 22)),
        (0.90, -0.72, 2.5, Color32::from_rgb(255, 108, 24)),
        (0.76, -0.48, 2.1, Color32::from_rgb(255, 168, 42)),
        (0.60, -0.26, 1.8, Color32::from_rgb(255, 214, 88)),
        (0.44, -0.06, 1.4, Color32::from_rgb(255, 244, 168)),
    ];
    for side in [-1.0_f32, 1.0] {
        for &(len_k, y_k, w, col) in &feathers {
            let sx = wing_span * len_k;
            let ty = (y_k * max_h + flap * (1.0 - y_k.abs() * 0.35)) * scale;
            let pts = [
                c + vec2(side * 2.5, 1.5),
                c + vec2(side * sx * 0.24, ty * 0.24 - 4.0 * scale),
                c + vec2(side * sx * 0.52, ty * 0.56 - 4.5 * scale),
                c + vec2(side * sx * 0.80, ty * 0.86 - 2.0 * scale),
                c + vec2(side * sx, ty),
            ];
            let ef = edge_fade_4(pts[4], fx_clip, 10.0, 8.0);
            if ef <= 0.02 {
                continue;
            }
            shapes.push(feathered_ribbon_shape(
                &pts,
                |t| w * (1.0 - 0.65 * t) * scale,
                glow_color(col, 0.72 * a * ef.max(0.40)),
                Color32::TRANSPARENT,
            ));
        }
        let tip = c + vec2(side * wing_span * 0.94, (-0.88 * max_h + flap) * scale);
        let ef_t = edge_fade_4(tip, fx_clip, 10.0, 8.0);
        if ef_t > 0.05 {
            push_diamond_glint(shapes, tip, 3.8 * scale, theme::with_alpha(Color32::from_rgb(255, 236, 152), 0.76 * a * ef_t), 0.26 * a * ef_t);
        }
    }

    // Pass 3: Rising white-gold central crest/spine plume + bar-wide ember glints.
    let crest_top = pos2(c.x, (c.y - max_h * 0.82).max(fx_clip.top() + 7.0));
    let crest_pts = [c + vec2(0.0, 2.0), pos2(c.x, (c.y + crest_top.y) * 0.5), crest_top];
    shapes.push(feathered_ribbon_shape(
        &crest_pts,
        |t| 2.0 * (1.0 - 0.70 * t) * scale,
        glow_color(Color32::from_rgb(255, 248, 212), 0.62 * a),
        Color32::TRANSPARENT,
    ));
    for (gi, (ux, uy, gr)) in [(0.62f32, 0.34f32, 3.8f32), (0.78, 0.52, 3.4), (0.88, 0.28, 3.8)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.85 } else { 0.60 + 0.40 * (phase * 4.4 + gi as f32 * 1.1).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(Color32::from_rgb(255, 218, 128), 0.72 * a * tw * ef), 0.26 * a * tw * ef);
        }
    }
}

/// Firework `mid_back`: 3 staggered multi-shell bursts offset into open bar space with curved
/// gravity-drooping tapered spark trails, glowing tips, secondary crackle glints, and soft core flashes.
fn paint_firework_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, _elapsed: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if w < 40.0 || ignite <= 0.01 {
        return;
    }

    // Pass 1: Subtle dark-night sky tint so vibrant firework trails pop without washing out text.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(14, 18, 42),
        Color32::from_rgb(28, 16, 48),
        0.70 * ignite,
    );

    // 3 staggered shells offset into open bar space (clear of `>` chevron).
    let shells: [(f32, f32, f32, f32, Color32, Color32); 3] = [
        (0.66, 0.44, 0.00, 30.0, Color32::from_rgb(255, 208, 92), Color32::from_rgb(255, 138, 62)),
        (0.83, 0.38, 0.34, 24.0, Color32::from_rgb(92, 236, 255), Color32::from_rgb(206, 248, 255)),
        (0.42, 0.62, 0.67, 22.0, Color32::from_rgb(255, 118, 204), Color32::from_rgb(184, 128, 255)),
    ];

    for (si, &(ux, uy, off, max_r, col_a, col_b)) in shells.iter().enumerate() {
        let cyc = if reduced { 0.46 + si as f32 * 0.14 } else { (phase * 0.65 + off).fract() };
        if cyc > 0.88 {
            continue;
        }
        let u = (cyc / 0.88).clamp(0.0, 1.0);
        let p = ease_out_cubic(u);
        let fade = 1.0 - u.max(0.0).powf(2.0);
        let sa = ignite * fade;
        if sa <= 0.03 {
            continue;
        }
        let c = pos2(bar.left() + w * ux, bar.top() + h * uy);

        // Soft ambient radial bloom behind each active shell (kept moderate for text legibility).
        shapes.push(radial_glow_shape(
            c,
            max_r * (0.65 + 0.55 * p),
            max_r * 0.62,
            glow_color(col_a, 0.18 * sa),
            Color32::TRANSPARENT,
            20,
        ));

        // Brief soft core flash early in each cycle.
        if p < 0.28 {
            let cf = (1.0 - p / 0.28) * sa;
            shapes.push(radial_glow_shape(c, 11.0 * (0.6 + p), 9.0 * (0.6 + p), glow_color(Color32::from_rgb(255, 248, 224), 0.34 * cf), Color32::TRANSPARENT, 14));
            push_diamond_glint(shapes, c, 5.2 * (0.7 + p), theme::with_alpha(Color32::WHITE, 0.72 * cf), 0.28 * cf);
        }

        // Pass 2: 14 radial tapered curved streak trails with slight gravity droop.
        let rays = 14usize;
        let droop_max = 3.5 + (si % 2) as f32 * 2.5;
        for ri in 0..rays {
            let ang = (ri as f32 / rays as f32) * std::f32::consts::TAU + si as f32 * 0.25;
            let len_mul = 0.78 + (hash_u32(si as u32 * 31 + ri as u32 * 17) as f32 / u32::MAX as f32) * 0.28;
            let r_outer = max_r * p * len_mul;
            let r_inner = r_outer * (0.28 + 0.34 * u);
            let dir = vec2(ang.cos(), ang.sin() * 0.78);
            let droop = droop_max * p * p;

            let p0 = c + dir * r_inner + vec2(0.0, droop * 0.32);
            let p1 = c + dir * ((r_inner + r_outer) * 0.5) + vec2(0.0, droop * 0.62);
            let p2 = c + dir * r_outer + vec2(0.0, droop);
            let ef = edge_fade_4(p2, fx_clip, 14.0, 8.0);
            if ef <= 0.04 {
                continue;
            }
            let trail_col = if ri.is_multiple_of(2) { col_a } else { col_b };
            shapes.push(feathered_ribbon_shape(
                &[p0, p1, p2],
                |t| 0.25 + 1.55 * t,
                glow_color(trail_col, 0.62 * sa * ef),
                Color32::TRANSPARENT,
            ));

            // Pass 3: Glowing tip bloom + crisp diamond spark at outer streak tips.
            shapes.push(radial_glow_shape(p2, 2.8, 2.8, glow_color(trail_col, 0.58 * sa * ef), Color32::TRANSPARENT, 8));
            if ri % 2 == 0 {
                push_diamond_glint(shapes, p2, 2.3 + (1.0 - u) * 0.9, theme::with_alpha(Color32::from_rgb(255, 250, 232), 0.78 * sa * ef), 0.20 * sa * ef);
            } else {
                shapes.push(Shape::circle_filled(p2, 1.05, theme::with_alpha(Color32::from_rgb(255, 250, 236), 0.82 * sa * ef)));
            }

            // Secondary crackle sparks on mature shells.
            if p > 0.45 && ri % 3 == 0 {
                let cr = 3.2 + (p - 0.45) * 6.0;
                let cp = p2 + vec2((ang + 0.5).cos() * cr, (ang + 0.5).sin() * cr * 0.6 + 1.8);
                let cef = edge_fade_4(cp, fx_clip, 14.0, 8.0);
                if cef > 0.05 {
                    push_diamond_glint(shapes, cp, 1.8, theme::with_alpha(Color32::WHITE, 0.64 * sa * cef), 0.16 * sa * cef);
                }
            }
        }
    }
}

/// Butterfly `mid_back`: sculpted paired-wing silhouette with translucent iridescent fill,
/// pale rim/vein highlights, tiny body & antennae, gentle wingbeat, and drifting shimmer motes.
#[allow(clippy::too_many_arguments)]
fn paint_butterfly_wings_mid_back(
    shapes: &mut Vec<Shape>,
    kw_rect: Rect,
    bar: Rect,
    fx_clip: Rect,
    open: f32,
    ignite: f32,
    phase: f32,
    reduced: bool,
    idx: usize,
) {
    if idx >= 2 {
        let ef = edge_fade_4(kw_rect.center(), fx_clip, 10.0, 9.0);
        if ef > 0.04 {
            shapes.push(radial_glow_shape(kw_rect.center(), 18.0, 10.0, theme::with_alpha(Color32::from_rgb(168, 218, 248), 0.18 * ignite * ef), Color32::TRANSPARENT, 16));
        }
        return;
    }

    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let is_hero = idx == 0;
    let scale = open * (0.50 + 0.50 * pop) * if is_hero { 1.0 } else { 0.72 };
    let seed = idx as f32 * 1.9;
    let flap = if reduced { 0.88 } else { 0.52 + 0.48 * (phase * 5.2 + seed).cos().abs() };
    let bob = if reduced { 0.0 } else { (phase * 2.4 + seed).sin() * 2.0 };
    let offset = if is_hero { vec2(0.0, -7.5 + bob) } else { vec2(kw_rect.width() * 0.45 + 14.0, -11.0 + bob) };
    let c = pos2(kw_rect.center().x + offset.x, (kw_rect.top() + offset.y).max(fx_clip.top() + 11.0));
    let a = open * (0.34 + 0.66 * ignite);
    let max_r = (bar.height() * 0.24).clamp(11.0, 17.5) * scale;
    let ef_c = edge_fade_4(c, fx_clip, 12.0, 8.0);
    if ef_c <= 0.04 {
        return;
    }

    // Pass 1: Soft iridescent teal-lavender aura.
    shapes.push(radial_glow_shape(c, max_r * 2.2, max_r * 1.25, theme::with_alpha(Color32::from_rgb(122, 226, 232), 0.22 * a * ef_c), Color32::TRANSPARENT, 22));

    let aqua = Color32::from_rgb(112, 240, 236);
    let lavender = Color32::from_rgb(208, 176, 255);
    let rose = Color32::from_rgb(244, 176, 218);
    let rim_col = theme::with_alpha(Color32::from_rgb(232, 252, 255), 0.72 * a * ef_c);

    // Pass 2: Sculpted forewing & hindwing polygons + pale pearl rim/veins + body/antennae.
    for side in [-1.0_f32, 1.0] {
        let fx = |x: f32| side * x * max_r * flap;
        let fy = |y: f32| y * max_r;
        // Forewing (swept teardrop).
        let fw = [
            c + vec2(fx(0.08), fy(-0.08)),
            c + vec2(fx(0.58), fy(-0.88)),
            c + vec2(fx(1.22), fy(-0.74)),
            c + vec2(fx(1.06), fy(-0.14)),
            c + vec2(fx(0.46), fy(0.08)),
        ];
        let mut fw_mesh = Mesh::default();
        fw_mesh.colored_vertex(fw[0], theme::with_alpha(aqua, 0.80 * a * ef_c));
        fw_mesh.colored_vertex(fw[1], theme::with_alpha(aqua, 0.62 * a * ef_c));
        fw_mesh.colored_vertex(fw[2], theme::with_alpha(lavender, 0.56 * a * ef_c));
        fw_mesh.colored_vertex(fw[3], theme::with_alpha(lavender, 0.62 * a * ef_c));
        fw_mesh.colored_vertex(fw[4], theme::with_alpha(aqua, 0.72 * a * ef_c));
        fw_mesh.add_triangle(0, 1, 2);
        fw_mesh.add_triangle(0, 2, 3);
        fw_mesh.add_triangle(0, 3, 4);
        shapes.push(Shape::mesh(fw_mesh));
        for e in 0..5 {
            shapes.push(Shape::line_segment([fw[e], fw[(e + 1) % 5]], Stroke::new(0.85, rim_col)));
        }
        // Subtle central forewing vein.
        shapes.push(Shape::line_segment([fw[0], fw[2]], Stroke::new(0.6, theme::with_alpha(Color32::WHITE, 0.34 * a * ef_c))));

        // Hindwing (rounded lower lobe).
        let hw = [
            c + vec2(fx(0.08), fy(0.06)),
            c + vec2(fx(0.66), fy(0.08)),
            c + vec2(fx(0.86), fy(0.46)),
            c + vec2(fx(0.44), fy(0.76)),
            c + vec2(fx(0.10), fy(0.48)),
        ];
        let mut hw_mesh = Mesh::default();
        hw_mesh.colored_vertex(hw[0], theme::with_alpha(lavender, 0.76 * a * ef_c));
        hw_mesh.colored_vertex(hw[1], theme::with_alpha(lavender, 0.60 * a * ef_c));
        hw_mesh.colored_vertex(hw[2], theme::with_alpha(rose, 0.56 * a * ef_c));
        hw_mesh.colored_vertex(hw[3], theme::with_alpha(rose, 0.62 * a * ef_c));
        hw_mesh.colored_vertex(hw[4], theme::with_alpha(lavender, 0.70 * a * ef_c));
        hw_mesh.add_triangle(0, 1, 2);
        hw_mesh.add_triangle(0, 2, 3);
        hw_mesh.add_triangle(0, 3, 4);
        shapes.push(Shape::mesh(hw_mesh));
        for e in 0..5 {
            shapes.push(Shape::line_segment([hw[e], hw[(e + 1) % 5]], Stroke::new(0.75, rim_col.gamma_multiply(0.85))));
        }

        // Pass 3: Specular pearl wing spot.
        push_diamond_glint(shapes, c + vec2(fx(0.76), fy(-0.46)), 2.2 * scale, theme::with_alpha(Color32::WHITE, 0.72 * a * ef_c), 0.16 * a * ef_c);
    }

    // Tiny thorax/abdomen body + curved antennae.
    let body_col = theme::with_alpha(Color32::from_rgb(46, 38, 68), 0.85 * a * ef_c);
    shapes.push(Shape::line_segment([c + vec2(0.0, -max_r * 0.24), c + vec2(0.0, max_r * 0.48)], Stroke::new(1.5 * scale, body_col)));
    for side in [-1.0_f32, 1.0] {
        let a_root = c + vec2(0.0, -max_r * 0.22);
        let a_tip = c + vec2(side * max_r * 0.28, -max_r * 0.58);
        shapes.push(Shape::line_segment([a_root, a_tip], Stroke::new(0.7, theme::with_alpha(Color32::from_rgb(220, 232, 255), 0.70 * a * ef_c))));
    }

    if is_hero {
        for (gi, (ux, uy, gr)) in [(0.62f32, 0.34f32, 3.8f32), (0.76, 0.56, 3.6), (0.87, 0.30, 4.0)].into_iter().enumerate() {
            let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
            let tw = if reduced { 0.85 } else { 0.62 + 0.38 * (phase * 3.5 + gi as f32 * 1.4).sin().abs() };
            let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
            if ef > 0.04 {
                push_diamond_glint(shapes, gp, gr, theme::with_alpha(aqua, 0.72 * a * tw * ef), 0.24 * a * tw * ef);
            }
        }
    }
}

/// Bloom `FullBarSweep`: layered unfolding sakura-blush blossoms spanning the full `bar.width()`
/// with 4-edge feathered wash, pointed almond petals, warm golden stamens, and pearl glints.
fn paint_bloom_sweep(
    shapes: &mut Vec<Shape>,
    bar: Rect,
    fx_clip: Rect,
    ignite: f32,
    phase: f32,
    reduced: bool,
) {
    // Pass 1: Soft full-bar floral wash + feathered pastel mist band.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(255, 152, 194), Color32::from_rgb(255, 206, 178), 0.60 * ignite);
    let f_w = (bar.width() * 0.16).clamp(26.0, 58.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + 2.0,
        bar.center().y,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(255, 192, 218), 0.055 * ignite),
    ));

    let draw_blossom = |shapes: &mut Vec<Shape>, bc: Pos2, radius: f32, rot0: f32, open_k: f32, alpha: f32| {
        let ef = edge_fade_4(bc, fx_clip, 16.0, 10.0);
        let a = alpha * ef;
        if a <= 0.02 || open_k <= 0.02 {
            return;
        }
        let draw_ring = |shapes: &mut Vec<Shape>, count: usize, len: f32, wid: f32, offset_ang: f32, tip_col: Color32, p_alpha: f32| {
            for i in 0..count {
                let ang = offset_ang + (i as f32 / count as f32) * std::f32::consts::TAU;
                let dir = vec2(ang.cos(), ang.sin());
                let perp = vec2(-dir.y, dir.x);
                let base = bc + dir * (len * 0.10);
                let tip = bc + dir * len;
                let mid = bc + dir * (len * 0.56);
                let mut m = Mesh::default();
                let base_c = theme::with_alpha(Color32::from_rgb(255, 240, 244), p_alpha * a);
                let tip_c = theme::with_alpha(tip_col, p_alpha * 0.62 * a);
                m.colored_vertex(base, base_c);
                m.colored_vertex(mid + perp * wid, tip_c);
                m.colored_vertex(tip, tip_c.gamma_multiply(0.85));
                m.colored_vertex(mid - perp * wid, tip_c);
                m.add_triangle(0, 1, 2);
                m.add_triangle(0, 2, 3);
                shapes.push(Shape::mesh(m));
                shapes.push(Shape::line_segment([base, tip], Stroke::new(0.6, theme::with_alpha(Color32::from_rgb(255, 246, 250), p_alpha * 0.32 * a))));
            }
        };
        let r = radius * (0.45 + 0.55 * open_k);
        // Outer 6 petals + inner 5 rotated petals.
        draw_ring(shapes, 6, r, r * 0.28, rot0, Color32::from_rgb(255, 146, 192), 0.72);
        draw_ring(shapes, 5, r * 0.68, r * 0.22, rot0 + 0.32, Color32::from_rgb(255, 192, 218), 0.80);
        // Pass 3: Warm golden-champagne center stamen bloom.
        shapes.push(radial_glow_shape(bc, r * 0.34, r * 0.34, glow_color(Color32::from_rgb(255, 224, 142), 0.45 * a), Color32::TRANSPARENT, 16));
        for k in 0..5 {
            let a_s = rot0 + (k as f32 / 5.0) * std::f32::consts::TAU;
            let sp = bc + vec2(a_s.cos(), a_s.sin()) * (r * 0.16);
            shapes.push(Shape::circle_filled(sp, 1.15, theme::with_alpha(Color32::from_rgb(255, 238, 174), 0.82 * a)));
        }
    };

    let breathe = if reduced { 1.0 } else { 1.0 + 0.04 * (phase * 1.4).sin() };
    let rot_drift = if reduced { 0.0 } else { phase * 0.12 };
    let open_k = if reduced { 1.0 } else { ease_out_cubic(ignite) };

    // 3 unfolding blossoms balanced left-center, hero center-right, and upper-far-right.
    let bh = bar.height();
    draw_blossom(shapes, pos2(bar.left() + bar.width() * 0.24, bar.top() + bh * 0.48), (bh * 0.32).clamp(16.0, 26.0) * breathe, 0.2 + rot_drift, open_k, 0.72 * ignite);
    draw_blossom(shapes, pos2(bar.left() + bar.width() * 0.66, bar.top() + bh * 0.50), (bh * 0.42).clamp(22.0, 34.0) * breathe, -0.3 - rot_drift * 0.8, open_k, 0.88 * ignite);
    draw_blossom(shapes, pos2(bar.left() + bar.width() * 0.84, bar.top() + bh * 0.36), (bh * 0.25).clamp(13.0, 20.0) * breathe, 0.7 + rot_drift * 1.1, open_k, 0.68 * ignite);

    // Subtle botanical glints across the bar.
    for (gi, (ux, uy, gr)) in [(0.12f32, 0.32f32, 3.4f32), (0.44, 0.28, 3.8), (0.56, 0.68, 3.5), (0.78, 0.66, 3.6)].into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.85 } else { 0.62 + 0.38 * (phase * 2.8 + gi as f32 * 1.2).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr, theme::with_alpha(Color32::from_rgb(255, 240, 224), 0.72 * ignite * tw * ef), 0.24 * ignite * tw * ef);
        }
    }
}

/// Euphoria `mid_back`: wide iridescent light ribbons + layered multi-hue soft bokeh + pinpoint glints
/// spanning the full glass bar (balanced left/center/right, controlled alpha).
#[allow(clippy::too_many_arguments)]
fn paint_euphoria_mid_back(
    shapes: &mut Vec<Shape>,
    c: Pos2,
    bar: Rect,
    fx_clip: Rect,
    open: f32,
    ignite: f32,
    phase: f32,
    reduced: bool,
) {
    let a = open * (0.30 + 0.70 * ignite);
    // Pass 1: Balanced dual-hue atmospheric wash + soft champagne center bloom.
    full_bar_wash_dual(shapes, bar, Color32::from_rgb(255, 186, 148), Color32::from_rgb(184, 178, 255), 0.56 * a);
    shapes.push(radial_glow_shape(c, 46.0 * open, 19.0, theme::with_alpha(Color32::from_rgb(255, 204, 162), 0.20 * a), Color32::TRANSPARENT, 26));

    // Pass 2: 3 wide undulating iridescent light ribbons spanning the full glass bar.
    let x0 = bar.left() + 24.0;
    let x1 = bar.right() - 28.0;
    if x1 > x0 + 40.0 {
        let steps = 28usize;
        let ribbons = [
            (Color32::from_rgb(255, 222, 152), -6.5_f32, 3.6_f32, 0.0_f32, 0.44_f32),
            (Color32::from_rgb(255, 178, 198), 2.0, 3.2, 1.8, 0.38),
            (Color32::from_rgb(168, 226, 255), 8.5, 2.8, 3.4, 0.34),
        ];
        for (col, y_off, w_max, p_off, r_a) in ribbons {
            let mut pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let u = i as f32 / steps as f32;
                let x = x0 + (x1 - x0) * u;
                let wave = if reduced {
                    (u * std::f32::consts::TAU * 1.4 + p_off).sin() * 4.5
                } else {
                    (u * std::f32::consts::TAU * 1.4 - phase * 1.6 + p_off).sin() * 5.2
                };
                let y = (bar.center().y + y_off + wave).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 8.0);
                pts.push(pos2(x, y));
            }
            shapes.push(feathered_ribbon_shape(
                &pts,
                |t| w_max * (t * std::f32::consts::PI).sin().max(0.0).powf(0.85) * open,
                glow_color(col, r_a * a),
                Color32::TRANSPARENT,
            ));
        }
    }

    // Layered multi-hue soft bokeh discs across left/center/right.
    let bokeh_specs = [
        (0.16_f32, 0.36_f32, 8.5_f32, Color32::from_rgb(255, 214, 152)),
        (0.28, 0.66, 6.5, Color32::from_rgb(255, 178, 196)),
        (0.42, 0.30, 7.2, Color32::from_rgb(255, 234, 192)),
        (0.56, 0.62, 9.0, Color32::from_rgb(198, 188, 255)),
        (0.68, 0.34, 7.5, Color32::from_rgb(164, 232, 255)),
        (0.80, 0.60, 8.2, Color32::from_rgb(255, 206, 172)),
        (0.88, 0.32, 5.8, Color32::from_rgb(228, 186, 255)),
    ];
    for (bi, (ux, uy, br, col)) in bokeh_specs.into_iter().enumerate() {
        let drift = if reduced { 0.0 } else { (phase * 1.1 + bi as f32 * 0.9).sin() * 2.5 };
        let bp = pos2(bar.left() + bar.width() * ux + drift, bar.top() + bar.height() * uy);
        let ef = edge_fade_4(bp, fx_clip, 16.0, 9.0);
        if ef > 0.05 {
            shapes.push(radial_glow_shape(bp, br, br, theme::with_alpha(col, 0.16 * a * ef), Color32::TRANSPARENT, 16));
            shapes.push(Shape::circle_stroke(bp, br * 0.86, Stroke::new(0.75, theme::with_alpha(col, 0.24 * a * ef))));
        }
    }

    // Pass 3: 6 crisp pinpoint starlight glints twinkling along the ribbons.
    let glint_specs = [
        (0.14_f32, 0.44_f32, 4.0_f32),
        (0.32, 0.28, 4.5),
        (0.49, 0.56, 4.8),
        (0.64, 0.30, 4.4),
        (0.77, 0.50, 4.2),
        (0.87, 0.38, 3.8),
    ];
    for (gi, (ux, uy, gr)) in glint_specs.into_iter().enumerate() {
        let gp = pos2(bar.left() + bar.width() * ux, bar.top() + bar.height() * uy);
        let tw = if reduced { 0.88 } else { 0.58 + 0.42 * (phase * 3.8 + gi as f32 * 1.15).sin().abs() };
        let ef = edge_fade_4(gp, fx_clip, 14.0, 9.0);
        if ef > 0.04 {
            push_diamond_glint(shapes, gp, gr * open, theme::with_alpha(Color32::from_rgb(255, 248, 224), 0.84 * a * tw * ef), 0.30 * a * tw * ef);
        }
    }
}

/// Helper: renders a single 3-pass forged metallic oval chain link (gunmetal body + rim bevel + silver glint).
#[allow(clippy::too_many_arguments)]
fn push_chain_link(
    shapes: &mut Vec<Shape>,
    center: Pos2,
    tilt: f32,
    rx: f32,
    ry: f32,
    is_front_oval: bool,
    alpha: f32,
    fx_clip: Rect,
) {
    let ef = edge_fade_4(center, fx_clip, 16.0, 10.0);
    let a = alpha * ef;
    if a <= 0.02 {
        return;
    }
    let shadow = theme::with_alpha(Color32::from_rgb(20, 26, 36), 0.72 * a);
    let body = theme::with_alpha(Color32::from_rgb(62, 74, 94), 0.92 * a);
    let rim = theme::with_alpha(Color32::from_rgb(168, 188, 216), 0.90 * a);
    let spec = theme::with_alpha(Color32::from_rgb(242, 248, 255), 0.94 * a);
    if is_front_oval {
        push_ellipse_arc_feathered(shapes, center + vec2(0.5, 0.8), rx, ry, tilt, 0.0, std::f32::consts::TAU, 18, 3.6, shadow, fx_clip);
        push_ellipse_arc_feathered(shapes, center, rx, ry, tilt, 0.0, std::f32::consts::TAU, 18, 2.7, body, fx_clip);
        push_ellipse_arc_feathered(shapes, center + vec2(-0.35, -0.45), rx * 0.95, ry * 0.95, tilt, 0.0, std::f32::consts::TAU, 18, 1.35, rim, fx_clip);
        push_ellipse_arc_feathered(shapes, center + vec2(-0.45, -0.65), rx * 0.92, ry * 0.92, tilt, std::f32::consts::PI * 1.05, std::f32::consts::PI * 1.82, 8, 0.9, spec, fx_clip);
    } else {
        let (st, ct) = tilt.sin_cos();
        let d = vec2(ct * rx * 1.05, st * rx * 1.05);
        shapes.push(Shape::line_segment([center - d + vec2(0.4, 0.8), center + d + vec2(0.4, 0.8)], Stroke::new(4.0, shadow)));
        shapes.push(Shape::line_segment([center - d, center + d], Stroke::new(3.1, body)));
        shapes.push(Shape::line_segment([center - d * 0.94 + vec2(-0.2, -0.5), center + d * 0.94 + vec2(-0.2, -0.5)], Stroke::new(1.5, rim)));
        shapes.push(Shape::line_segment([center - d * 0.50 + vec2(-0.2, -0.8), center + d * 0.45 + vec2(-0.2, -0.8)], Stroke::new(0.85, spec)));
    }
}

/// Chains `mid_back`: cool forged-steel wash + 2 interlocked draped catenary chain arcs with feathered ends.
fn paint_chains_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, ignite: f32, phase: f32, reduced: bool) {
    if ignite <= 0.01 {
        return;
    }
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(74, 92, 122),
        Color32::from_rgb(112, 134, 168),
        0.36 * ignite,
    );
    let max_r = (bar.right() - 28.0).max(bar.left() + 80.0);
    let usable_w = max_r - bar.left() - 12.0;
    let rx = 6.2f32;
    let ry = 3.2f32;
    let step = rx * 1.46;

    // Two interlocked catenary chain arcs anchored cleanly across open upper-right & lower-left lanes.
    let arcs: [(f32, f32, f32, f32); 2] = [
        (0.56, 0.98, bar.top() + 14.0, 24.0),
        (0.02, 0.40, bar.bottom() - 20.0, 11.0),
    ];
    for (ai, &(xf0, xf1, y_end, sag)) in arcs.iter().enumerate() {
        let sway = if reduced { 0.0 } else { (phase * 1.15 + ai as f32 * 1.8).sin() * 2.0 };
        let x0 = bar.left() + 8.0 + usable_w * xf0;
        let x1 = bar.left() + 8.0 + usable_w * xf1;
        let span = (x1 - x0).max(40.0);
        let links = ((span / step).floor() as usize).max(6) + 1;
        for li in 0..links {
            let t = li as f32 / (links - 1).max(1) as f32;
            let x = x0 + span * t;
            let curve = 4.0 * t * (1.0 - t);
            let y = (y_end + (sag + sway) * curve).clamp(bar.top() + 12.0, bar.bottom() - 8.0);
            let dy_dt = (sag + sway) * 4.0 * (1.0 - 2.0 * t);
            let tilt = dy_dt.atan2(span);
            // Smoothly fade end links so chains anchor invisibly into the glass instead of floating abruptly.
            let end_fade = (t.min(1.0 - t) * 5.0).clamp(0.0, 1.0);
            let a = 0.88 * ignite * end_fade;
            if a <= 0.03 {
                continue;
            }
            let is_oval = li.is_multiple_of(2);
            push_chain_link(shapes, pos2(x, y), tilt, rx, ry, is_oval, a, fx_clip);
            if ai == 0 && li == links / 2 {
                push_diamond_glint(shapes, pos2(x - 1.0, y - 2.0), 3.8, theme::with_alpha(Color32::from_rgb(232, 244, 255), 0.82 * ignite), 0.36 * ignite);
            }
        }
    }
}

/// Chains foreground: interlocking metallic forged links snapping taut cleanly below the keyword baseline.
fn paint_chains_baseline(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, ignite: f32, reduced: bool) {
    let a = ignite * 0.72 * if reduced { 0.85 } else { ease_out_expo((elapsed / 0.10).clamp(0.0, 1.0)) };
    if a <= 0.02 {
        return;
    }
    let recoil = if !reduced && elapsed < 0.22 {
        1.6 * envelope_3phase(elapsed, 0.03, 0.03, 0.16) * (elapsed * 34.0).cos()
    } else {
        0.0
    };
    let y = (kw_rect.bottom() + 4.5 + recoil).min(fx_clip.bottom() - 3.5);
    let x0 = kw_rect.left() - 1.0;
    let x1 = kw_rect.right() + 1.0;
    let step = 6.6f32;
    let mut x = x0 + 3.5;
    let mut idx = 0usize;
    let mut shapes = Vec::new();
    while x < x1 {
        push_chain_link(&mut shapes, pos2(x, y), 0.0, 4.6, 2.2, idx.is_multiple_of(2), a, fx_clip);
        x += step;
        idx += 1;
    }
    if !shapes.is_empty() {
        painter.add(Shape::Vec(shapes));
    }
}

/// Fortune `mid_back`: deep emerald/warm-gold dual wash, sculpted faceted diamonds and tilted
/// bevel-rimmed gold coins, with tight specular centers and ascending gold-dust glints.
fn paint_fortune_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Refined deep emerald + warm gold dual wash and soft lower sheen.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(26, 128, 84),
        Color32::from_rgb(246, 192, 68),
        0.95 * alpha,
    );
    let f_w = (bar.width() * 0.16).clamp(24.0, 56.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.36,
        bar.bottom() - 8.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(214, 158, 42), 0.10 * alpha),
    ));

    // Pass 2: 8 sculpted faceted diamonds & tilted gold-coin silhouettes across the bar (varied scale/depth).
    let x_start = bar.left() + 18.0;
    let span = (bar.right() - 34.0 - x_start).max(20.0);
    const MOTIFS: [(f32, f32, f32, bool, f32); 8] = [
        (0.05, 0.34, 5.4, true, 0.72),  // background diamond left
        (0.14, 0.64, 7.6, true, 1.00),  // hero faceted diamond left-third
        (0.24, 0.36, 4.8, false, 0.68), // soft background coin
        (0.33, 0.64, 6.2, false, 0.95), // tilted coin
        (0.54, 0.30, 6.8, true, 1.00),  // faceted diamond center
        (0.68, 0.66, 4.8, true, 0.68),  // small background diamond
        (0.77, 0.54, 7.6, false, 1.00), // hero tilted coin right
        (0.90, 0.36, 6.4, true, 0.92),  // faceted diamond right
    ];
    for (mi, &(xf, yf, sz, is_diamond, depth_a)) in MOTIFS.iter().enumerate() {
        let bob = if reduced { 0.0 } else { (phase * 1.1 + mi as f32 * 1.6).sin() * 2.2 };
        let c = pos2(
            x_start + span * xf,
            (bar.top() + 14.0 + (bar.height() - 26.0).max(8.0) * yf + bob).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 11.0),
        );
        let ef = edge_fade_4(c, fx_clip, 18.0, 11.0) * depth_a;
        if ef <= 0.02 {
            continue;
        }
        let shimmer = if reduced { 0.85 } else { 0.65 + 0.35 * (phase * 2.1 + mi as f32 * 1.4).sin() };
        shapes.push(radial_glow_shape(c, sz * 1.9, sz * 1.6, theme::with_alpha(Color32::from_rgb(255, 206, 78), 0.16 * alpha * shimmer * ef), Color32::TRANSPARENT, 16));
        if is_diamond {
            // Faceted diamond crown (champagne-gold) + lower pavilion (burnished amber).
            let top_l = pos2(c.x - sz * 0.52, c.y - sz * 0.38);
            let top_r = pos2(c.x + sz * 0.52, c.y - sz * 0.38);
            let mid_l = pos2(c.x - sz * 0.92, c.y - sz * 0.02);
            let mid_r = pos2(c.x + sz * 0.92, c.y - sz * 0.02);
            let bot = pos2(c.x, c.y + sz * 0.96);
            let mut crown = Mesh::default();
            crown.colored_vertex(top_l, theme::with_alpha(Color32::from_rgb(255, 248, 206), 0.52 * alpha * ef));
            crown.colored_vertex(top_r, theme::with_alpha(Color32::from_rgb(255, 232, 138), 0.44 * alpha * ef));
            crown.colored_vertex(mid_r, theme::with_alpha(Color32::from_rgb(238, 184, 52), 0.40 * alpha * ef));
            crown.colored_vertex(mid_l, theme::with_alpha(Color32::from_rgb(252, 224, 118), 0.48 * alpha * ef));
            crown.add_triangle(0, 1, 2);
            crown.add_triangle(0, 2, 3);
            shapes.push(Shape::mesh(crown));

            let mut pav = Mesh::default();
            pav.colored_vertex(mid_l, theme::with_alpha(Color32::from_rgb(218, 158, 36), 0.48 * alpha * ef));
            pav.colored_vertex(mid_r, theme::with_alpha(Color32::from_rgb(168, 108, 22), 0.42 * alpha * ef));
            pav.colored_vertex(bot, theme::with_alpha(Color32::from_rgb(248, 198, 68), 0.54 * alpha * ef));
            pav.add_triangle(0, 1, 2);
            shapes.push(Shape::mesh(pav));

            let rim = theme::with_alpha(Color32::from_rgb(255, 240, 168), 0.62 * alpha * shimmer * ef);
            shapes.push(Shape::line_segment([top_l, top_r], Stroke::new(0.85, rim)));
            shapes.push(Shape::line_segment([top_r, mid_r], Stroke::new(0.85, rim)));
            shapes.push(Shape::line_segment([mid_r, bot], Stroke::new(0.85, rim)));
            shapes.push(Shape::line_segment([bot, mid_l], Stroke::new(0.85, rim)));
            shapes.push(Shape::line_segment([mid_l, top_l], Stroke::new(0.85, rim)));
            push_diamond_glint(shapes, pos2(c.x - sz * 0.25, c.y - sz * 0.36), 3.4 + 1.2 * shimmer, theme::with_alpha(Color32::from_rgb(255, 250, 218), 0.72 * alpha * shimmer * ef), 0.24 * alpha * shimmer * ef);
        } else {
            // Tilted bevel-rimmed gold coin.
            let rx = sz * 0.92;
            let ry = sz * 0.58;
            let tilt = -0.24;
            shapes.push(radial_glow_shape(c, rx, ry, theme::with_alpha(Color32::from_rgb(122, 78, 18), 0.54 * alpha * ef), theme::with_alpha(Color32::from_rgb(228, 168, 42), 0.44 * alpha * ef), 18));
            push_ellipse_arc_feathered(shapes, c, rx, ry, tilt, 0.0, std::f32::consts::TAU, 18, 1.05, theme::with_alpha(Color32::from_rgb(255, 224, 118), 0.66 * alpha * shimmer * ef), fx_clip);
            push_ellipse_arc_feathered(shapes, c, rx * 0.68, ry * 0.68, tilt, std::f32::consts::PI * 1.1, std::f32::consts::PI * 1.9, 10, 0.85, theme::with_alpha(Color32::from_rgb(255, 250, 214), 0.64 * alpha * shimmer * ef), fx_clip);
            push_diamond_glint(shapes, c + vec2(rx * 0.42, -ry * 0.48), 2.8 + 1.0 * shimmer, theme::with_alpha(Color32::from_rgb(255, 248, 210), 0.62 * alpha * shimmer * ef), 0.20 * alpha * shimmer * ef);
        }
    }

    // Pass 3: Sparse ascending gold-dust glints.
    for (gi, &(xf, yf)) in [(0.17f32, 0.26f32), (0.39, 0.72), (0.64, 0.28), (0.82, 0.70)].iter().enumerate() {
        let lift = if reduced { 0.0 } else { (phase * 0.8 + gi as f32 * 1.3).fract() * 8.0 };
        let c = pos2(x_start + span * xf, (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf - lift).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 18.0, 11.0);
        if ef > 0.02 {
            push_diamond_glint(shapes, c, 2.8, theme::with_alpha(Color32::from_rgb(255, 240, 168), 0.56 * alpha * ef), 0.20 * alpha * ef);
        }
    }
}

/// Toxic `mid_back`: luminous acid-green/chartreuse vapor band, distinct translucent rising bubbles
/// with dark green-black interiors and curved specular rim arcs, plus caustic motes.
fn paint_toxic_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Venom-green & chartreuse dual wash + rolling deeply feathered vapor band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(34, 148, 42),
        Color32::from_rgb(148, 242, 44),
        0.95 * alpha,
    );
    let f_w = (bar.width() * 0.18).clamp(26.0, 60.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.44,
        bar.bottom() - 10.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(92, 224, 38), 0.16 * alpha),
    ));
    let x_start = bar.left() + 18.0;
    let span = (bar.right() - 32.0 - x_start).max(20.0);
    for (li, &frac) in [0.18f32, 0.44, 0.72].iter().enumerate() {
        let sway = if reduced { 0.0 } else { (phase * 0.65 + li as f32 * 1.9).sin() * 14.0 };
        let c = pos2(x_start + span * frac + sway, bar.bottom() - bar.height() * 0.28);
        let ef = edge_fade_4(c, fx_clip, 28.0, 10.0);
        if ef > 0.02 {
            shapes.push(radial_glow_shape(c, 58.0, 18.0, theme::with_alpha(Color32::from_rgb(112, 236, 48), 0.13 * alpha * ef), Color32::TRANSPARENT, 20));
        }
    }

    // Pass 2: 8 distinct translucent rising acid bubbles with varied scale (tiny, mid, hero).
    const BUBBLES: [(f32, f32, f32); 8] = [
        (0.08, 0.60, 7.6),
        (0.18, 0.34, 3.4),
        (0.29, 0.56, 5.2),
        (0.41, 0.46, 8.2),
        (0.55, 0.30, 3.6),
        (0.66, 0.58, 6.0),
        (0.79, 0.38, 4.2),
        (0.90, 0.54, 6.8),
    ];
    for (bi, &(xf, yf, r)) in BUBBLES.iter().enumerate() {
        let rise = if reduced { 0.0 } else { (phase * (0.28 + (bi % 3) as f32 * 0.06) + bi as f32 * 0.23).fract() };
        let sway = if reduced { 0.0 } else { (phase * 1.4 + bi as f32 * 2.1).sin() * 4.5 };
        let base_y = bar.bottom() - 16.0 - rise * (bar.height() - 32.0).max(8.0);
        let y = if reduced {
            bar.top() + 14.0 + (bar.height() - 28.0).max(8.0) * yf
        } else {
            base_y
        };
        let c = pos2(x_start + span * xf + sway, y.clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 13.0));
        let ef = edge_fade_4(c, fx_clip, 20.0, 12.0);
        if ef <= 0.02 {
            continue;
        }
        // Soft outer chartreuse haze.
        shapes.push(radial_glow_shape(c, r * 1.75, r * 1.75, theme::with_alpha(Color32::from_rgb(138, 250, 48), 0.16 * alpha * ef), Color32::TRANSPARENT, 16));
        // Dark green-black translucent interior for unmistakable bubble volume.
        shapes.push(radial_glow_shape(c, (r - 0.5).max(1.2), (r - 0.5).max(1.2), theme::with_alpha(Color32::from_rgb(10, 32, 12), 0.72 * alpha * ef), theme::with_alpha(Color32::from_rgb(48, 126, 26), 0.42 * alpha * ef), 16));
        // Crisp acid-lime rim + curved upper-left specular rim arc + tight highlight dot.
        push_arc_feathered(shapes, c, r, 0.0, std::f32::consts::TAU, 18, 0.95, theme::with_alpha(Color32::from_rgb(174, 255, 76), 0.62 * alpha * ef), fx_clip);
        push_arc_feathered(shapes, c, r * 0.74, std::f32::consts::PI * 1.05, std::f32::consts::PI * 1.62, 8, 0.9, theme::with_alpha(Color32::from_rgb(232, 255, 184), 0.72 * alpha * ef), fx_clip);
        shapes.push(Shape::circle_filled(c + vec2(-r * 0.34, -r * 0.34), (r * 0.18).max(0.65), theme::with_alpha(Color32::from_rgb(246, 255, 224), 0.76 * alpha * ef)));
    }
}

/// Mercury `mid_back`: cool silver-slate directional sheen and sculpted undulating molten-mercury
/// droplets with dark slate bodies, sharp Fresnel rims, and tight white specular crescents.
fn paint_mercury_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Cool steel-slate & silver-chrome dual wash + slow sweeping sheen band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(118, 138, 172),
        Color32::from_rgb(204, 222, 246),
        0.95 * alpha,
    );
    let f_w = (bar.width() * 0.18).clamp(26.0, 58.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.36,
        bar.bottom() - 8.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(148, 168, 202), 0.13 * alpha),
    ));

    // Pass 2: 5 sculpted molten-mercury droplets/pools moving with heavy viscous tension.
    let x_start = bar.left() + 20.0;
    let span = (bar.right() - 34.0 - x_start).max(20.0);
    const BLOBS: [(f32, f32, f32, f32); 5] = [
        (0.10, 0.56, 12.0, 6.2),
        (0.28, 0.34, 8.6, 5.2),
        (0.55, 0.64, 14.0, 5.8),
        (0.75, 0.36, 9.4, 5.4),
        (0.89, 0.58, 11.2, 5.8),
    ];
    for (bi, &(xf, yf, rx0, ry0)) in BLOBS.iter().enumerate() {
        let breath = if reduced { 0.0 } else { (phase * 1.15 + bi as f32 * 1.7).sin() };
        let rx = rx0 * (1.0 + 0.08 * breath);
        let ry = ry0 * (1.0 - 0.06 * breath);
        let drift_y = if reduced { 0.0 } else { (phase * 0.72 + bi as f32 * 2.1).cos() * 2.0 };
        let c = pos2(
            x_start + span * xf,
            (bar.top() + 14.0 + (bar.height() - 26.0).max(8.0) * yf + drift_y).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0),
        );
        let ef = edge_fade_4(c, fx_clip, 20.0, 11.0);
        if ef <= 0.02 {
            continue;
        }
        // Soft cool silver atmospheric halo.
        shapes.push(radial_glow_shape(c, rx * 1.55, ry * 1.85, theme::with_alpha(Color32::from_rgb(196, 214, 242), 0.16 * alpha * ef), Color32::TRANSPARENT, 18));
        // Heavy dark slate-chrome liquid body.
        shapes.push(radial_glow_shape(c, rx, ry, theme::with_alpha(Color32::from_rgb(26, 34, 48), 0.78 * alpha * ef), theme::with_alpha(Color32::from_rgb(88, 108, 138), 0.56 * alpha * ef), 20));
        // Sharp metallic Fresnel rim + tight white specular crescent on upper-left curve.
        push_ellipse_arc_feathered(shapes, c, rx, ry, -0.06, 0.0, std::f32::consts::TAU, 20, 1.0, theme::with_alpha(Color32::from_rgb(206, 224, 248), 0.62 * alpha * ef), fx_clip);
        push_ellipse_arc_feathered(shapes, c, rx * 0.72, ry * 0.66, -0.06, std::f32::consts::PI * 1.08, std::f32::consts::PI * 1.66, 10, 1.15, theme::with_alpha(Color32::from_rgb(248, 252, 255), 0.80 * alpha * ef), fx_clip);
        // Pass 3: Tight specular glint.
        if bi % 2 == 0 {
            push_diamond_glint(shapes, c + vec2(-rx * 0.42, -ry * 0.46), 3.0, theme::with_alpha(Color32::from_rgb(248, 252, 255), 0.64 * alpha * ef), 0.22 * alpha * ef);
        }
    }
}

/// Mercury `mid_back`: gleaming undulating liquid-chrome wave surface beneath the word.
fn paint_mercury_wave_mid_back(shapes: &mut Vec<Shape>, kw_rect: Rect, bar: Rect, ignite: f32, phase: f32, reduced: bool) {
    let x0 = (kw_rect.left() - 12.0).max(bar.left() + 4.0);
    let x1 = (kw_rect.right() + 12.0).min(bar.right() - 18.0);
    if x1 <= x0 + 10.0 {
        return;
    }
    let y_base = (kw_rect.bottom() + 4.5).min(bar.bottom() - 4.0);
    const SEGS: usize = 20;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let f = i as f32 / SEGS as f32;
        let x = x0 + (x1 - x0) * f;
        let w = if reduced { 0.0 } else { (f * std::f32::consts::TAU * 2.5 - phase * 4.2).sin() * 1.4 };
        pts.push(pos2(x, y_base + w));
    }
    shapes.push(feathered_ribbon_shape(&pts, |_| 2.8, theme::with_alpha(Color32::from_rgb(104, 122, 156), 0.34 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |_| 1.0, glow_color(Color32::from_rgb(236, 246, 255), 0.48 * ignite), Color32::TRANSPARENT));
}

/// Mercury foreground: stretching liquid-silver bead droplets detaching from the baseline.
fn paint_mercury_beads(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    if ignite <= 0.05 {
        return;
    }
    let y_base = kw_rect.bottom() - 0.5;
    for (bi, &frac) in [0.24f32, 0.58, 0.84].iter().enumerate() {
        let x = kw_rect.left() + kw_rect.width() * frac;
        let cyc = if reduced { 0.42 } else { (phase * 0.78 + gi as f32 * 0.33 + bi as f32 * 0.29).fract() };
        if cyc < 0.62 {
            let p = cyc / 0.62;
            let stretch = 1.8 + 4.4 * ease_out_cubic(p);
            let by = (y_base + stretch).min(fx_clip.bottom() - 4.0);
            let bc = pos2(x, by);
            let ef = edge_fade_4(bc, fx_clip, 14.0, 8.0);
            let r = 1.4 + 1.0 * p;
            painter.line_segment([pos2(x, y_base), pos2(x, by - 0.8)], Stroke::new((1.4 - 0.6 * p).max(0.6), theme::with_alpha(Color32::from_rgb(186, 204, 232), 0.78 * ignite * ef)));
            painter.circle_filled(bc, r, theme::with_alpha(Color32::from_rgb(38, 48, 66), 0.86 * ignite * ef));
            painter.circle_stroke(bc, r, Stroke::new(0.85, theme::with_alpha(Color32::from_rgb(220, 236, 255), 0.88 * ignite * ef)));
            painter.circle_filled(bc + vec2(-r * 0.32, -r * 0.32), (r * 0.28).max(0.55), theme::with_alpha(Color32::WHITE, 0.92 * ignite * ef));
        } else {
            let p = (cyc - 0.62) / 0.38;
            let fy = y_base + 6.2 + p * p * 11.0;
            let bc = pos2(x, fy);
            let ef = edge_fade_4(bc, fx_clip, 14.0, 8.0);
            let a = (1.0 - p) * ef * ignite;
            if a > 0.02 {
                let r = 2.0;
                painter.circle_filled(bc, r, theme::with_alpha(Color32::from_rgb(38, 48, 66), 0.82 * a));
                painter.circle_stroke(bc, r, Stroke::new(0.8, theme::with_alpha(Color32::from_rgb(224, 238, 255), 0.90 * a)));
                painter.circle_filled(bc + vec2(-0.6, -0.6), 0.55, theme::with_alpha(Color32::WHITE, a));
            }
        }
    }
}

/// Code `mid_back`: dark emerald/cyan terminal scan wash and staggered falling vertical streams
/// of translucent glyph/dash ticks with brighter mint-white leading heads and smooth fading tails.
fn paint_code_rain_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    if w < 40.0 || alpha <= 0.01 {
        return;
    }
    // Pass 1: Subtle dark emerald/cyan terminal scan wash + slow horizontal scanline band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(18, 122, 78),
        Color32::from_rgb(24, 148, 154),
        0.85 * alpha,
    );
    let scan_u = if reduced { 0.45 } else { (phase * 0.22).fract() };
    let scan_y = bar.top() + 14.0 + scan_u * (bar.height() - 28.0).max(8.0);
    let f_w = (bar.width() * 0.16).clamp(24.0, 54.0);
    shapes.push(feathered_bar_band(
        bar,
        (scan_y - 8.0).max(fx_clip.top() + 4.0),
        scan_y,
        (scan_y + 8.0).min(fx_clip.bottom() - 4.0),
        f_w,
        theme::with_alpha(Color32::from_rgb(76, 240, 178), 0.08 * alpha),
    ));

    // Pass 2: Two depth planes of staggered vertical falling streams of translucent glyph/dash ticks.
    let x_start = bar.left() + 16.0;
    let x_end = bar.right() - 28.0;
    let span = (x_end - x_start).max(20.0);
    for plane in 0..2usize {
        let cols = if plane == 0 { ((span / 26.0) as usize).clamp(7, 14) } else { ((span / 20.0) as usize).clamp(10, 18) };
        let h = (bar.height() - 16.0).max(16.0);
        let plane_a = if plane == 0 { 0.50 } else { 1.0 };
        for ci in 0..cols {
            let seed = hash_u32((ci as u32).wrapping_mul(0x9E37_79B9) ^ (plane as u32).wrapping_mul(0x41B7) ^ 0xC0DE);
            let speed = (if plane == 0 { 0.18 } else { 0.28 }) + ((seed & 0xFF) as f32 / 255.0) * 0.42;
            let off = ((seed >> 8) & 0xFF) as f32 / 255.0;
            let x_jit = (((seed >> 12) & 0xF) as f32 - 7.5) * 0.6;
            let x = (x_start + (ci as f32 + 0.5) * (span / cols as f32) + x_jit).clamp(x_start, x_end);
            let frac = if reduced { off } else { (phase * speed + off).fract() };
            let head_y = bar.top() + 8.0 + frac * h;
            let tail_len = 14.0 + ((seed >> 16) & 0x1F) as f32 * 0.72;
            let tail_y = head_y - tail_len;
            let is_cyan = (seed & 0x20000) != 0;
            let trail_col = if is_cyan { Color32::from_rgb(56, 224, 212) } else { Color32::from_rgb(58, 232, 142) };

            let ef_head = edge_fade_4(pos2(x, head_y), fx_clip, 18.0, 12.0) * plane_a;
            if ef_head > 0.02 && head_y > tail_y.max(fx_clip.top() + 8.0) + 4.0 {
                let ty_clamped = tail_y.max(fx_clip.top() + 6.0);
                let pts = [pos2(x, ty_clamped), pos2(x, (ty_clamped + head_y) * 0.5), pos2(x, head_y)];
                shapes.push(feathered_ribbon_shape(
                    &pts,
                    |t| (if plane == 0 { 0.75 } else { 1.0 }) * t,
                    theme::with_alpha(trail_col, 0.20 * alpha * ef_head),
                    Color32::TRANSPARENT,
                ));
            }

            // 5 discrete glyph/dash micro-ticks trailing upward from head.
            for ti in 1..=5usize {
                let ty = head_y - ti as f32 * 4.6;
                if ty < fx_clip.top() + 8.0 {
                    break;
                }
                let ef = edge_fade_4(pos2(x, ty), fx_clip, 18.0, 12.0) * plane_a;
                if ef <= 0.02 {
                    continue;
                }
                let t_fade = 1.0 - ti as f32 / 6.0;
                let tick_kind = (seed.wrapping_add(ti as u32 * 13) >> 4) % 3;
                let sz = match tick_kind {
                    0 => vec2(4.2, 1.2), // horizontal binary dash
                    1 => vec2(2.2, 2.0), // pixel bit
                    _ => vec2(1.4, 3.0), // vertical bar
                };
                shapes.push(Shape::rect_filled(
                    Rect::from_center_size(pos2(x, ty), sz),
                    0.25,
                    theme::with_alpha(trail_col, 0.38 * t_fade * alpha * ef),
                ));
            }

            // Pass 3: Brighter leading mint-white head tick with compact emerald glow fan.
            if ef_head > 0.02 && plane == 1 {
                shapes.push(radial_glow_shape(
                    pos2(x, head_y),
                    5.0,
                    5.0,
                    glow_color(trail_col, 0.30 * alpha * ef_head),
                    Color32::TRANSPARENT,
                    12,
                ));
                shapes.push(Shape::rect_filled(
                    Rect::from_center_size(pos2(x, head_y), vec2(3.0, 1.9)),
                    0.3,
                    theme::with_alpha(Color32::from_rgb(218, 255, 236), 0.78 * alpha * ef_head),
                ));
            }
        }
    }
}

/// Forest `mid_back`: deep moss/emerald twilight dual wash, delicate layered pine/fern tufts
/// tucked along the lower edge (clearing descenders & chevron), dappled canopy shafts, and firefly glints.
fn paint_forest_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    if alpha <= 0.01 || w < 40.0 {
        return;
    }
    // Pass 1: Deep moss / emerald twilight dual wash + soft lower canopy mist.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(42, 134, 82),
        Color32::from_rgb(76, 178, 96),
        0.78 * alpha,
    );
    let f_w = (w * 0.22).clamp(32.0, 68.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.44,
        bar.bottom() - h * 0.20,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(28, 86, 52), 0.20 * alpha),
    ));

    // Pass 2a: Soft diagonal dappled canopy light shafts filtering down across open bar space.
    const SHAFTS: [f32; 3] = [0.24, 0.56, 0.78];
    for (si, &xf) in SHAFTS.iter().enumerate() {
        let sway = if reduced { 0.0 } else { (phase * 0.45 + si as f32 * 1.8).sin() * 4.0 };
        let top_x = bar.left() + w * xf + sway;
        let top_y = bar.top() + 8.0;
        let bot_x = top_x - 18.0;
        let bot_y = bar.bottom() - 8.0;
        let mid_ef = edge_fade_4(pos2((top_x + bot_x) * 0.5, (top_y + bot_y) * 0.5), fx_clip, 22.0, 8.0);
        if mid_ef <= 0.02 {
            continue;
        }
        let pts = [pos2(top_x, top_y), pos2((top_x + bot_x) * 0.5, (top_y + bot_y) * 0.5), pos2(bot_x, bot_y)];
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| 11.0 * (t * std::f32::consts::PI).sin().max(0.0).powf(0.85),
            glow_color(Color32::from_rgb(166, 242, 134), 0.08 * alpha * mid_ef),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 2b: Clearly recognizable layered conifer pine silhouettes tucked along the lower edge.
    const TUFTS: [(f32, f32, f32); 6] = [
        (0.11, 11.5, 18.0),
        (0.26, 9.5, 14.5),
        (0.45, 12.5, 19.5),
        (0.62, 10.5, 16.0),
        (0.76, 13.0, 21.0),
        (0.86, 9.5, 15.0),
    ];
    let ground_y = bar.bottom() - 3.5;
    for (ti, &(xf, half_w, height)) in TUFTS.iter().enumerate() {
        let cx = bar.left() + w * xf;
        let ef = edge_fade_4(pos2(cx, ground_y - height * 0.45), fx_clip, 18.0, 5.0);
        if ef <= 0.02 {
            continue;
        }
        let body_col = if ti % 2 == 0 {
            theme::with_alpha(Color32::from_rgb(36, 108, 66), 0.62 * alpha * ef)
        } else {
            theme::with_alpha(Color32::from_rgb(56, 146, 86), 0.52 * alpha * ef)
        };
        let rim_col = theme::with_alpha(Color32::from_rgb(138, 228, 146), 0.28 * alpha * ef);
        // Two stacked pine tiers for unmistakable evergreen silhouette.
        for tier in 0..2usize {
            let t_scale = if tier == 0 { 1.0 } else { 0.68 };
            let y_bot = ground_y - tier as f32 * height * 0.36;
            let y_tip = y_bot - height * (if tier == 0 { 0.58 } else { 0.62 });
            let hw = half_w * t_scale;
            let mut mesh = Mesh::default();
            mesh.colored_vertex(pos2(cx, y_tip), body_col);
            mesh.colored_vertex(pos2(cx - hw, y_bot), body_col.gamma_multiply(0.32));
            mesh.colored_vertex(pos2(cx + hw, y_bot), body_col.gamma_multiply(0.32));
            mesh.add_triangle(0, 1, 2);
            shapes.push(Shape::mesh(mesh));
            shapes.push(Shape::line_segment([pos2(cx, y_tip), pos2(cx + hw * 0.85, y_bot - 1.5)], Stroke::new(0.75, rim_col)));
        }
    }

    // Pass 3: Firefly-gold & pale-emerald diamond glint accents floating in open bar space.
    const FLIES: [(f32, f32, f32); 4] = [
        (0.18, 0.46, 2.8),
        (0.48, 0.38, 2.4),
        (0.72, 0.52, 3.0),
        (0.84, 0.40, 2.3),
    ];
    for (fi, &(xf, yf, r)) in FLIES.iter().enumerate() {
        let dx = if reduced { 0.0 } else { (phase * 0.8 + fi as f32 * 2.0).sin() * 4.0 };
        let dy = if reduced { 0.0 } else { (phase * 1.1 + fi as f32 * 1.4).cos() * 2.5 };
        let p = pos2(bar.left() + w * xf + dx, bar.top() + h * yf + dy);
        let ef = edge_fade_4(p, fx_clip, 18.0, 8.0);
        let tw = if reduced { 0.85 } else { 0.45 + 0.55 * (phase * 2.6 + fi as f32 * 1.7).sin().abs() };
        let col = if fi % 2 == 0 {
            Color32::from_rgb(226, 255, 138)
        } else {
            Color32::from_rgb(154, 248, 178)
        };
        push_diamond_glint(shapes, p, r, theme::with_alpha(col, 0.58 * alpha * ef * tw), 0.28 * alpha * ef * tw);
    }
}

/// Forest `mid_back`: parametrically growing curling emerald vine tendrils + unfurling glowing leaves.
#[allow(clippy::too_many_arguments)]
fn paint_forest_vines_mid_back(shapes: &mut Vec<Shape>, kw_rect: Rect, bar: Rect, fx_clip: Rect, elapsed: f32, ignite: f32, phase: f32, reduced: bool) {
    let grow = if reduced { 1.0 } else { ease_out_expo((elapsed / 0.55).clamp(0.0, 1.0)) };
    let y_base = (kw_rect.bottom() + 1.0).min(bar.bottom() - 4.0);
    let cx = kw_rect.center().x;
    let ef = edge_fade_4(pos2(cx, y_base), fx_clip, 18.0, 6.0);
    if ef <= 0.02 {
        return;
    }
    let half_span = ((kw_rect.width() * 0.68).max(26.0)) * grow;
    shapes.push(radial_glow_shape(pos2(cx, y_base - 2.0), half_span * 1.15, 11.0, theme::with_alpha(Color32::from_rgb(56, 196, 102), 0.20 * ignite * ef), Color32::TRANSPARENT, 20));
    for side in [-1.0f32, 1.0] {
        const SEGS: usize = 12;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let x = (cx + side * half_span * u).clamp(bar.left() + 8.0, bar.right() - 22.0);
            let sway = if reduced { 0.0 } else { (phase * 2.0 + u * 3.0).sin() * 0.7 };
            let curl = (u * std::f32::consts::TAU * 1.25).sin() * 2.4 * u + sway;
            pts.push(pos2(x, y_base - curl));
        }
        shapes.push(feathered_ribbon_shape(&pts, |t| 1.8 * (1.0 - 0.5 * t), theme::with_alpha(Color32::from_rgb(82, 224, 124), 0.72 * ignite * ef), Color32::TRANSPARENT));
        // 2 tiny unfurling glowing leaf blades along each tendril.
        for &li in &[4usize, 9usize] {
            let lp = pts[li];
            let leaf_dir = vec2(side * 2.4, -2.2 * grow);
            shapes.push(feathered_ribbon_shape(&[lp, lp + leaf_dir * 0.5, lp + leaf_dir], |t| 1.5 * (t * std::f32::consts::PI).sin().max(0.0), glow_color(Color32::from_rgb(168, 255, 152), 0.62 * ignite * ef), Color32::TRANSPARENT));
        }
    }
}

/// Ink `mid_back`: tapered sumi-e calligraphic brush stroke rimmed with luminous indigo & liquid gold.
fn paint_ink_brush_mid_back(shapes: &mut Vec<Shape>, kw_rect: Rect, elapsed: f32, ignite: f32, gi: usize, reduced: bool) {
    let sweep = if reduced { 1.0 } else { ease_out_expo((elapsed / 0.24).clamp(0.0, 1.0)) };
    if sweep <= 0.02 {
        return;
    }
    let x0 = kw_rect.left() - 10.0;
    let x1 = x0 + (kw_rect.width() + 22.0) * sweep;
    let cy = kw_rect.center().y;
    let tilt = if gi.is_multiple_of(2) { -1.8f32 } else { 1.8 };
    const SEGS: usize = 12;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let u = i as f32 / SEGS as f32;
        let x = x0 + (x1 - x0) * u;
        let arch = (u * std::f32::consts::PI).sin() * tilt;
        pts.push(pos2(x, cy + arch));
    }
    // Luminous indigo-violet bleed + subtle liquid-gold outer accent edge behind the sumi-e obsidian stroke.
    shapes.push(feathered_ribbon_shape(&pts, |t| (13.0 * (0.4 + 0.6 * (t * std::f32::consts::PI).sin())).max(2.4), theme::with_alpha(Color32::from_rgb(92, 72, 174), 0.28 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |t| (10.2 * (0.4 + 0.6 * (t * std::f32::consts::PI).sin())).max(2.0), glow_color(Color32::from_rgb(242, 198, 86), 0.44 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |t| (8.0 * (0.35 + 0.65 * (t * std::f32::consts::PI).sin())).max(1.5), theme::with_alpha(Color32::from_rgb(12, 14, 30), 0.80 * ignite), Color32::TRANSPARENT));
}

/// Ink `mid_back`: high-contrast billowing deep-indigo/violet ink-in-water blooms with luminous
/// watercolor bleed edges, sweeping tapered sumi-e calligraphic brush arcs, and gold-leaf accents.
fn paint_ink_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    if alpha <= 0.01 || bar.width() < 40.0 {
        return;
    }
    // Pass 1: Luminous indigo & slate-violet dual wash so ink blooms separate vividly from dark glass.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(66, 58, 152),
        Color32::from_rgb(108, 72, 178),
        1.10 * alpha,
    );

    // Pass 2: 5 layered billowing ink-in-water plumes with luminous watercolor edge bleed.
    let x_start = bar.left() + 18.0;
    let span = (bar.right() - 32.0 - x_start).max(20.0);
    const PLUMES: [(f32, f32, f32); 5] = [
        (0.11, 0.54, 24.0),
        (0.29, 0.36, 19.0),
        (0.53, 0.60, 26.0),
        (0.74, 0.38, 21.0),
        (0.89, 0.56, 22.0),
    ];
    for (pi, &(xf, yf, r0)) in PLUMES.iter().enumerate() {
        let swell = if reduced { 1.0 } else { 0.92 + 0.14 * (phase * 0.55 + pi as f32 * 1.8).sin() };
        let r = r0 * swell;
        let dx = if reduced { 0.0 } else { (phase * 0.42 + pi as f32 * 1.5).sin() * 5.0 };
        let c = pos2(
            x_start + span * xf + dx,
            (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf).clamp(fx_clip.top() + 13.0, fx_clip.bottom() - 10.0),
        );
        let ef = edge_fade_4(c, fx_clip, 22.0, 11.0);
        if ef <= 0.02 {
            continue;
        }
        // Brighter watercolor bloom rim (clearly visible on dark glass).
        shapes.push(radial_glow_shape(c, r * 1.45, r * 0.90, theme::with_alpha(Color32::from_rgb(124, 98, 224), 0.36 * alpha * ef), Color32::TRANSPARENT, 18));
        shapes.push(radial_glow_shape(c + vec2(r * 0.36, -r * 0.14), r * 0.96, r * 0.64, theme::with_alpha(Color32::from_rgb(88, 128, 206), 0.26 * alpha * ef), Color32::TRANSPARENT, 16));
        // Deep indigo plume body + obsidian core for dramatic sumi-e contrast.
        shapes.push(radial_glow_shape(c + vec2(-r * 0.16, r * 0.08), r * 0.78, r * 0.52, theme::with_alpha(Color32::from_rgb(26, 22, 68), 0.66 * alpha * ef), Color32::TRANSPARENT, 16));
        shapes.push(radial_glow_shape(c, r * 0.44, r * 0.32, theme::with_alpha(Color32::from_rgb(8, 10, 26), 0.78 * alpha * ef), Color32::TRANSPARENT, 14));
        // Satellite ink-in-water droplets fanning gently outward.
        for di in 0..3usize {
            let ang = pi as f32 * 1.3 + di as f32 * 2.1;
            let sp = c + vec2(ang.cos() * r * 0.85, ang.sin() * r * 0.48);
            let sef = edge_fade_4(sp, fx_clip, 18.0, 10.0);
            if sef > 0.02 {
                shapes.push(Shape::circle_filled(sp, 1.8 + (di % 2) as f32 * 0.9, theme::with_alpha(Color32::from_rgb(142, 118, 232), 0.42 * alpha * sef)));
            }
        }
    }

    // 2 long graceful sweeping calligraphic brush arcs spanning left->center and center->right.
    let sweeps = [
        (0.06f32, 0.54f32, 0.70f32, -10.0f32, 6.4f32),
        (0.42f32, 0.92f32, 0.46f32, 9.0f32, 5.6f32),
    ];
    for (si, &(xf0, xf1, yf, arc_h, width)) in sweeps.iter().enumerate() {
        let sx0 = x_start + span * xf0;
        let sx1 = x_start + span * xf1;
        let sy = bar.top() + bar.height() * yf;
        const SEGS: usize = 18;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let wave = if reduced { 0.0 } else { (phase * 0.85 + u * 2.8 + si as f32).sin() * 2.2 };
            let arch = (u * std::f32::consts::PI).sin() * arc_h + wave;
            pts.push(pos2(sx0 + (sx1 - sx0) * u, (sy + arch).clamp(fx_clip.top() + 13.0, fx_clip.bottom() - 8.0)));
        }
        // Luminous violet-indigo outer bleed + delicate liquid-gold accent edge + deep obsidian brush core.
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| width * 1.45 * (t * std::f32::consts::PI).sin(),
            theme::with_alpha(Color32::from_rgb(138, 112, 232), 0.34 * alpha),
            Color32::TRANSPARENT,
        ));
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| width * 0.88 * (t * std::f32::consts::PI).sin(),
            theme::with_alpha(Color32::from_rgb(14, 14, 34), 0.72 * alpha),
            Color32::TRANSPARENT,
        ));
        let gold_pts: Vec<Pos2> = pts.iter().map(|&p| pos2(p.x, p.y - width * 0.32)).collect();
        shapes.push(feathered_ribbon_shape(
            &gold_pts,
            |t| 1.4 * (t * std::f32::consts::PI).sin(),
            glow_color(Color32::from_rgb(244, 206, 118), 0.48 * alpha),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: Subtle warm gold-leaf micro-glints catching plume edges.
    for &(xf, yf) in &[(0.18f32, 0.42f32), (0.44, 0.68), (0.71, 0.30), (0.87, 0.60)] {
        let c = pos2(x_start + span * xf, (bar.top() + 14.0 + (bar.height() - 24.0).max(8.0) * yf).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 18.0, 11.0);
        if ef > 0.02 {
            push_diamond_glint(shapes, c, 3.0, theme::with_alpha(Color32::from_rgb(244, 208, 122), 0.58 * alpha * ef), 0.20 * alpha * ef);
        }
    }
}

/// Velvet `mid_back`: deep plum/burgundy/wine dual wash, 3 sculpted flowing silk/velvet ribbon
/// folds with directional sheen gradients catching the ridges, and sparse dim-lit gilt dust motes.
fn paint_velvet_ribbon_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 12.0;
    let x1 = bar.right() - 26.0;
    if x1 <= x0 + 24.0 || alpha <= 0.01 {
        return;
    }
    // Pass 1: Tactile dark luxury plum/burgundy/wine dual wash + 4-edge feathered base band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(86, 22, 66),
        Color32::from_rgb(128, 28, 62),
        1.15 * alpha,
    );
    let f_w = (bar.width() * 0.18).clamp(26.0, 60.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.bottom() - bar.height() * 0.48,
        bar.bottom() - 10.0,
        bar.bottom() - 1.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(92, 18, 52), 0.24 * alpha),
    ));

    // Pass 2: 3 sculpted flowing silk/velvet ribbon folds with ridge sheen highlights.
    let folds = [
        (0.56f32, 0.9f32, 0.0f32, 7.6f32, Color32::from_rgb(112, 26, 68), Color32::from_rgb(218, 128, 174), 0.30f32),
        (0.71, 1.15, 1.8, 8.2, Color32::from_rgb(132, 28, 64), Color32::from_rgb(236, 152, 194), 0.34),
        (0.84, 1.35, 3.6, 6.4, Color32::from_rgb(88, 18, 54), Color32::from_rgb(255, 222, 212), 0.28),
    ];
    const SEGS: usize = 28;
    for &(yf, freq, off, width, body_col, sheen_col, a_k) in &folds {
        let y_base = bar.top() + bar.height() * yf;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let f = i as f32 / SEGS as f32;
            let x = x0 + (x1 - x0) * f;
            let drape = if reduced {
                (f * std::f32::consts::TAU * 1.4 + off).sin() * 2.8
            } else {
                (f * std::f32::consts::TAU * 1.5 - phase * freq + off).sin() * 3.4
            };
            pts.push(pos2(x, (y_base + drape).clamp(fx_clip.top() + 14.0, fx_clip.bottom() - 5.0)));
        }
        // Rich burgundy-velvet fold body.
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| width * (0.45 + 0.55 * (t * std::f32::consts::PI).sin()),
            theme::with_alpha(body_col, a_k * 1.25 * alpha),
            Color32::TRANSPARENT,
        ));
        // Soft directional sheen ridge along the upper curve.
        let mut ridge_pts = Vec::with_capacity(SEGS + 1);
        for &p in &pts {
            ridge_pts.push(pos2(p.x, p.y - width * 0.24));
        }
        shapes.push(feathered_ribbon_shape(
            &ridge_pts,
            |t| (width * 0.28).max(1.4) * (t * std::f32::consts::PI).sin(),
            glow_color(sheen_col, a_k * 0.95 * alpha),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: Sparse dim-lit floating gilt dust motes across the bar.
    let span = x1 - x0;
    for (gi, &(xf, yf)) in [(0.12f32, 0.30f32), (0.31, 0.48), (0.52, 0.26), (0.71, 0.44), (0.88, 0.32)].iter().enumerate() {
        let twinkle = if reduced { 0.72 } else { 0.40 + 0.60 * (phase * 1.8 + gi as f32 * 2.1).sin().abs() };
        let c = pos2(x0 + span * xf, (bar.top() + 14.0 + (bar.height() - 28.0).max(8.0) * yf).clamp(fx_clip.top() + 12.0, fx_clip.bottom() - 10.0));
        let ef = edge_fade_4(c, fx_clip, 18.0, 12.0);
        if ef > 0.02 {
            push_diamond_glint(shapes, c, 2.6 + 1.0 * twinkle, theme::with_alpha(Color32::from_rgb(255, 224, 162), 0.50 * alpha * twinkle * ef), 0.16 * alpha * twinkle * ef);
        }
    }
}

/// Sandstorm `mid_back`: warm ochre/amber haze band spanning full `bar.width()` with multi-depth
/// wind-driven diagonal/horizontal sand streaks, gentle turbulence, and warm sun-caught sheen flecks.
fn paint_sandstorm_mid_back(shapes: &mut Vec<Shape>, bar: Rect, fx_clip: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    let h = bar.height();
    let x0 = bar.left() + 10.0;
    let x1 = bar.right() - 24.0;
    if alpha <= 0.01 || x1 <= x0 + 20.0 {
        return;
    }
    // Pass 1: Warm ochre/amber dual wash + deeply feathered haze band.
    full_bar_wash_dual(
        shapes,
        bar,
        Color32::from_rgb(206, 122, 60),
        Color32::from_rgb(238, 174, 92),
        0.72 * alpha,
    );
    let f_w = (w * 0.22).clamp(32.0, 68.0);
    shapes.push(feathered_bar_band(
        bar,
        bar.top() + h * 0.30,
        bar.bottom() - h * 0.28,
        bar.bottom() - 2.0,
        f_w,
        theme::with_alpha(Color32::from_rgb(228, 148, 72), 0.14 * alpha),
    ));

    // Pass 2: 6 multi-depth wind-driven diagonal/horizontal sand streaks with gentle turbulence.
    struct SandStreak {
        yf: f32,
        start_f: f32,
        len_f: f32,
        spd: f32,
        slant: f32,
        rgb: (u8, u8, u8),
        a_k: f32,
    }
    const STREAKS: [SandStreak; 6] = [
        SandStreak { yf: 0.32, start_f: 0.08, len_f: 0.56, spd: 2.2, slant: -3.5, rgb: (252, 214, 134), a_k: 0.22 },
        SandStreak { yf: 0.46, start_f: 0.22, len_f: 0.62, spd: 1.9, slant: -4.5, rgb: (238, 166, 86), a_k: 0.24 },
        SandStreak { yf: 0.58, start_f: 0.04, len_f: 0.72, spd: 2.6, slant: -2.5, rgb: (212, 122, 62), a_k: 0.20 },
        SandStreak { yf: 0.68, start_f: 0.18, len_f: 0.58, spd: 2.1, slant: -4.0, rgb: (246, 194, 114), a_k: 0.26 },
        SandStreak { yf: 0.76, start_f: 0.30, len_f: 0.60, spd: 1.6, slant: -2.0, rgb: (255, 226, 164), a_k: 0.19 },
        SandStreak { yf: 0.84, start_f: 0.06, len_f: 0.68, spd: 2.9, slant: -3.0, rgb: (204, 112, 56), a_k: 0.22 },
    ];
    const SEGS: usize = 16;
    for (si, st) in STREAKS.iter().enumerate() {
        let sx0 = x0 + (x1 - x0) * st.start_f;
        let sx1 = (sx0 + (x1 - x0) * st.len_f).min(x1);
        let y_base = bar.top() + h * st.yf;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let f = i as f32 / SEGS as f32;
            let x = sx0 + (sx1 - sx0) * f;
            let gust = if reduced { 0.0 } else { (f * std::f32::consts::TAU * 1.8 - phase * st.spd + si as f32 * 1.3).sin() * 2.2 };
            let y = (y_base + st.slant * f + gust).clamp(fx_clip.top() + 8.0, fx_clip.bottom() - 5.0);
            pts.push(pos2(x, y));
        }
        let w_peak = if si % 2 == 0 { 2.8 } else { 4.2 };
        let (r, g, b) = st.rgb;
        shapes.push(feathered_ribbon_shape(
            &pts,
            |t| w_peak * (t * std::f32::consts::PI).sin().max(0.0).powf(0.85),
            theme::with_alpha(Color32::from_rgb(r, g, b), st.a_k * alpha),
            Color32::TRANSPARENT,
        ));
    }

    // Pass 3: Subtle warm sun-caught sand-gold sheen flecks sweeping left-to-right.
    for fi in 0..4usize {
        let frac = if reduced { 0.22 + fi as f32 * 0.20 } else { (phase * 0.65 + fi as f32 * 0.26).fract() };
        let px = x0 + (x1 - x0) * frac;
        let py = bar.top() + h * (0.36 + (fi % 3) as f32 * 0.20);
        let ef = edge_fade_4(pos2(px, py), fx_clip, 18.0, 8.0);
        push_diamond_glint(
            shapes,
            pos2(px, py),
            2.1,
            theme::with_alpha(Color32::from_rgb(255, 232, 174), 0.44 * alpha * ef),
            0.18 * alpha * ef,
        );
    }
}

/// Tiny glowing lullaby `"Z"` mote for Sleep.
fn paint_sleep_z(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let r = (size * 0.55).max(1.6);
    let pts = [
        pos2(c.x - r, c.y - r),
        pos2(c.x + r, c.y - r),
        pos2(c.x - r, c.y + r),
        pos2(c.x + r, c.y + r),
    ];
    draw_two_pass_polyline(painter, &pts, 2.2, color.gamma_multiply(0.32), 1.0, color);
}

// ------------------------------------------------------------------ debug preview

#[cfg(debug_assertions)]
pub mod debug_preview {
    use std::sync::OnceLock;

    use super::EffectKind;
    use crate::lyrics::{Line, Lyrics, Part, Provider, Sync};

    const LINE_SECS: f64 = 4.0;

    /// Custom multi-slot synthetic scenes for `/ui-shots` verification.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum CustomScene {
        Slot2Heart,
        MultiLightsBaby,
    }

    /// Runtime state for cycling all fifty effects on synthetic showcase lines (debug builds only).
    #[derive(Default)]
    pub struct Preview {
        env_checked: bool,
        pub active: bool,
        /// `None` = auto-cycle through all 50; `Some(idx)` = pinned to one showcase line.
        pub pinned: Option<usize>,
        /// Optional custom 3-line scene (overrides showcase lyrics when `Some`).
        pub custom: Option<CustomScene>,
        /// Simulated song time advanced per frame for custom 3-slot scenes (avoids `TIME_JUMP`).
        custom_t: f64,
        /// When true, renders the synthetic showcase lines without reactive FX layers.
        pub suppress_fx: bool,
        started_at: f64,
    }

    impl Preview {
        /// Deterministically pins a showcase effect by name (case-insensitive) at `elapsed_offset` seconds
        /// into its 4-second line (used by the debug UI screenshot harness).
        pub fn set_scene(&mut self, effect_name: Option<&str>, now: f64, elapsed_offset: f64, suppress_fx: bool) {
            self.env_checked = true;
            self.suppress_fx = suppress_fx;
            self.custom = None;
            self.custom_t = 0.0;
            self.active = true;
            self.started_at = now - elapsed_offset;
            self.pinned = effect_name.and_then(effect_index_by_name);
        }

        /// Activates a custom 3-line synthetic scene starting on slot 0 so `StagePage` organically
        /// populates slot 0 -> slot 1 -> slot 2 via `step_frame`.
        pub fn set_custom_scene(&mut self, scene: CustomScene, now: f64) {
            self.env_checked = true;
            self.suppress_fx = false;
            self.active = true;
            self.pinned = None;
            self.custom = Some(scene);
            self.custom_t = 0.15;
            self.started_at = now;
        }

        /// Advances simulated song time for custom 3-slot scenes by a small step below `TIME_JUMP`.
        pub fn step_frame(&mut self) {
            if self.custom.is_some() {
                self.custom_t = (self.custom_t + 0.22).min(3.20);
            }
        }

        /// Distinct key so `karaoke::View` relayouts cleanly when switching showcase vs custom scenes.
        pub fn scene_key(&self) -> u64 {
            match self.custom {
                None => 0,
                Some(CustomScene::Slot2Heart) => 1,
                Some(CustomScene::MultiLightsBaby) => 2,
            }
        }

        /// Reads `YTM_LYRIC_FX_PREVIEW` once and handles hidden hotkeys (`Ctrl+Shift+F9` to
        /// toggle preview, `Ctrl+Shift+F10` to step to the next effect).
        pub fn update(&mut self, ctx: &egui::Context, now: f64) {
            if !self.env_checked {
                self.env_checked = true;
                if let Ok(val) = std::env::var("YTM_LYRIC_FX_PREVIEW") {
                    let v = val.trim().to_ascii_lowercase();
                    if !v.is_empty() && v != "0" && v != "false" && v != "off" {
                        self.active = true;
                        self.started_at = now;
                        self.pinned = effect_index_by_name(&v);
                    }
                }
            }
            let (toggle, step) = ctx.input_mut(|i| {
                let mods = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
                (i.consume_key(mods, egui::Key::F9), i.consume_key(mods, egui::Key::F10))
            });
            if toggle {
                self.active = !self.active;
                self.pinned = None;
                self.custom = None;
                self.started_at = now;
            } else if step {
                self.custom = None;
                if !self.active {
                    self.active = true;
                    self.pinned = Some(0);
                } else {
                    let cur = self.pinned.unwrap_or_else(|| self.auto_index(now));
                    self.pinned = Some((cur + 1) % EffectKind::ALL.len());
                }
                self.started_at = now;
            }
        }

        fn auto_index(&self, now: f64) -> usize {
            let elapsed = (now - self.started_at).max(0.0);
            ((elapsed / LINE_SECS) as usize) % EffectKind::ALL.len()
        }

        /// Returns the synthetic word-synced lyrics and simulated song time (seconds) when active.
        pub fn frame(&self, now: f64) -> Option<(&'static Lyrics, f64)> {
            if !self.active {
                return None;
            }
            if let Some(scene) = self.custom {
                return Some((custom_lyrics(scene), self.custom_t));
            }
            let lyrics = showcase_lyrics();
            let elapsed = (now - self.started_at).max(0.0);
            let t = match self.pinned {
                Some(idx) => idx as f64 * LINE_SECS + (elapsed % LINE_SECS),
                None => elapsed % (EffectKind::ALL.len() as f64 * LINE_SECS),
            };
            Some((lyrics, t))
        }
    }

    pub(crate) fn effect_index_by_name(name: &str) -> Option<usize> {
        let lower = name.trim().to_ascii_lowercase();
        match lower.as_str() {
            "sun" => Some(0),
            "wave" => Some(1),
            "stars" => Some(2),
            "heart" => Some(3),
            "disintegrate" => Some(4),
            "float" => Some(5),
            "world" => Some(6),
            "fire" => Some(7),
            "lightning" => Some(8),
            "rain" => Some(9),
            "snow" => Some(10),
            "moon" => Some(11),
            "glitch" => Some(12),
            "crimson" => Some(13),
            "crown" => Some(14),
            "aurora" => Some(15),
            "ghost" => Some(16),
            "wind" => Some(17),
            "shatter" => Some(18),
            "time" => Some(19),
            "bloom" => Some(20),
            "abyss" => Some(21),
            "galaxy" => Some(22),
            "bass" => Some(23),
            "speed" => Some(24),
            "slash" => Some(25),
            "smoke" => Some(26),
            "fortune" => Some(27),
            "halo" => Some(28),
            "arcane" => Some(29),
            "sunset" => Some(30),
            "city" => Some(31),
            "portal" => Some(32),
            "toxic" => Some(33),
            "party" => Some(34),
            "blackhole" => Some(35),
            "phoenix" => Some(36),
            "firework" => Some(37),
            "butterfly" => Some(38),
            "vinyl" => Some(39),
            "compass" => Some(40),
            "euphoria" => Some(41),
            "chains" => Some(42),
            "mercury" => Some(43),
            "code" => Some(44),
            "forest" => Some(45),
            "ink" => Some(46),
            "velvet" => Some(47),
            "sandstorm" => Some(48),
            "sleep" => Some(49),
            _ => None,
        }
    }

    pub(super) const SHOWCASE_LINES: [&[&str]; 50] = [
        &["Why", "does", "the", "sun", "go", "on", "shining?"],
        &["Why", "does", "the", "sea", "rush", "to", "shore?"],
        &["Why", "do", "the", "stars", "glow", "above?"],
        &["'Cause", "you", "don't", "love", "me", "anymore"],
        &["Don't", "they", "know", "it's", "the", "end?"],
        &["Why", "do", "the", "birds", "go", "on", "singing?"],
        &["Don't", "they", "know", "it's", "the", "world?"],
        &["Watch", "the", "fire", "ignite", "in", "flames"],
        &["Feel", "the", "lightning", "flash", "like", "thunder"],
        &["Standing", "in", "the", "rain", "hiding", "tears"],
        &["Quietly", "settles", "the", "winter", "snow"],
        &["Waiting", "beneath", "the", "crescent", "moon"],
        &["Stuck", "inside", "the", "neon", "glitch"],
        &["Traces", "of", "crimson", "start", "to", "bleed"],
        &["Heavy", "lies", "the", "royal", "crown"],
        &["Colors", "of", "the", "aurora", "fill", "the", "horizon"],
        &["Only", "a", "ghost", "in", "the", "dark", "shadow"],
        &["Carried", "away", "on", "a", "gentle", "breeze"],
        &["Watch", "the", "mirror", "shatter", "into", "glass"],
        &["Waiting", "for", "time", "to", "last", "forever"],
        &["A", "fresh", "rose", "begins", "to", "bloom"],
        &["Weightless", "and", "falling", "into", "the", "abyss"],
        &["Far", "across", "a", "distant", "galaxy", "orbit"],
        &["Feel", "the", "heavy", "bass", "and", "beat", "drop"],
        &["Moving", "fast", "at", "turbo", "speed", "down", "the", "highway"],
        &["A", "sharp", "steel", "blade", "with", "a", "clean", "slash"],
        &["Curling", "through", "the", "heavy", "smoke", "and", "haze"],
        &["Counting", "all", "this", "gold", "fortune", "and", "wealth"],
        &["An", "angelic", "halo", "above", "this", "heaven"],
        &["Weaving", "an", "arcane", "spell", "of", "mystic", "magic"],
        &["Watching", "the", "warm", "amber", "coral", "sunset"],
        &["Walking", "through", "the", "city", "lights", "and", "skyline"],
        &["Pulled", "into", "a", "spinning", "vortex", "portal"],
        &["A", "wild", "toxic", "acid", "hazard", "warning"],
        &["Let's", "dance", "and", "celebrate", "this", "party", "tonight"],
        &["Drawn", "into", "a", "blackhole", "singularity", "of", "oblivion"],
        &["Like", "a", "phoenix", "reborn", "to", "soar", "again"],
        &["Watch", "the", "firework", "explode", "into", "a", "finale"],
        &["A", "delicate", "butterfly", "with", "freedom", "to", "flutter"],
        &["Playing", "a", "vintage", "vinyl", "record", "and", "melody"],
        &["Follow", "the", "compass", "north", "on", "this", "voyage"],
        &["True", "euphoria", "and", "bliss", "in", "every", "smile"],
        &["Breaking", "every", "iron", "chain", "and", "shackle"],
        &["Like", "liquid", "mercury", "and", "chrome", "in", "motion"],
        &["Streaming", "binary", "code", "across", "the", "matrix"],
        &["Deep", "in", "the", "emerald", "forest", "with", "fireflies"],
        &["A", "calligraphy", "brush", "painting", "with", "ink"],
        &["Draped", "in", "velvet", "silk", "and", "pearl", "glitter"],
        &["Crossing", "the", "desert", "dunes", "in", "a", "sandstorm"],
        &["Settling", "into", "sleep", "in", "peaceful", "slumber"],
    ];

    fn build_custom_lyrics(defs: &[(i32, i32, &[&str])]) -> Lyrics {
        let mut lines = Vec::with_capacity(defs.len());
        for &(start_ms, dur_ms, words) in defs {
            let n = words.len();
            let step = (dur_ms - 80).max(40) / n.max(1) as i32;
            let mut parts = Vec::with_capacity(n * 2);
            for (wi, &w) in words.iter().enumerate() {
                let ws = start_ms + wi as i32 * step;
                parts.push(Part { text: w.to_owned(), start: ws, dur: step.max(60), bg: false });
                if wi + 1 < n {
                    parts.push(Part { text: " ".to_owned(), start: ws + step, dur: 0, bg: false });
                }
            }
            lines.push(Line { start: start_ms, dur: dur_ms, text: words.join(" "), parts, ..Line::default() });
        }
        Lyrics {
            lines,
            sync: Sync::Word,
            provider: Provider::UnisonRich,
            language: Some("en".to_owned()),
            songwriters: Vec::new(),
            unison: None,
        }
    }

    pub(crate) fn custom_lyrics(scene: CustomScene) -> &'static Lyrics {
        match scene {
            CustomScene::Slot2Heart => {
                static LYRICS: OnceLock<Lyrics> = OnceLock::new();
                LYRICS.get_or_init(|| {
                    build_custom_lyrics(&[
                        (0, 450, &["Keep", "it", "going", "just", "like", "this"]),
                        (450, 450, &["Always", "ready", "getting", "mine"]),
                        (900, 1800, &["Getting", "mine,", "baby"]),
                    ])
                })
            }
            CustomScene::MultiLightsBaby => {
                static LYRICS: OnceLock<Lyrics> = OnceLock::new();
                LYRICS.get_or_init(|| {
                    build_custom_lyrics(&[
                        (0, 450, &["All", "of", "the", "lights"]),
                        (450, 450, &["All", "of", "the", "lights"]),
                        (900, 1800, &["Turn", "up", "the", "lights", "in", "here,", "baby"]),
                    ])
                })
            }
        }
    }

    fn showcase_lyrics() -> &'static Lyrics {
        static LYRICS: OnceLock<Lyrics> = OnceLock::new();
        LYRICS.get_or_init(|| {
            let samples = &SHOWCASE_LINES;
            let mut lines = Vec::with_capacity(samples.len());
            for (li, words) in samples.iter().enumerate() {
                let start_ms = (li as f64 * LINE_SECS * 1000.0) as i32;
                let dur_ms = (LINE_SECS * 1000.0) as i32;
                let n = words.len();
                let step = (dur_ms - 800).max(200) / n.max(1) as i32;
                let mut parts = Vec::with_capacity(n * 2);
                for (wi, &w) in words.iter().enumerate() {
                    let ws = start_ms + 200 + wi as i32 * step;
                    parts.push(Part { text: w.to_owned(), start: ws, dur: (step - 40).max(220), bg: false });
                    if wi + 1 < n {
                        parts.push(Part { text: " ".to_owned(), start: ws + step, dur: 0, bg: false });
                    }
                }
                lines.push(Line {
                    start: start_ms,
                    dur: dur_ms,
                    text: words.join(" "),
                    parts,
                    ..Line::default()
                });
            }
            Lyrics {
                lines,
                sync: Sync::Word,
                provider: Provider::UnisonRich,
                language: Some("en".to_owned()),
                songwriters: Vec::new(),
                unison: None,
            }
        })
    }
}

// ------------------------------------------------------------------ tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_keywords_across_all_effects() {
        let mut seen: HashMap<&'static str, EffectKind> = HashMap::new();
        for kind in EffectKind::ALL {
            assert!(!kind.keywords().is_empty(), "{kind:?} must have keywords");
            for &kw in kind.keywords() {
                assert_eq!(kw, normalize_word(kw), "keyword {kw:?} on {kind:?} must be pre-normalized lowercase");
                if let Some(prev) = seen.insert(kw, kind) {
                    panic!("duplicate keyword {kw:?} shared by {prev:?} and {kind:?}");
                }
            }
        }
    }

    #[test]
    fn classification_every_keyword_in_every_list() {
        for kind in EffectKind::ALL {
            for &word in kind.keywords() {
                assert_eq!(classify_word(word), Some(kind), "failed for keyword {word:?} on {kind:?}");
            }
        }
        // Spot-check ownership boundaries & explicit Pack 4 / Step 3 additions.
        for (word, expected) in [
            ("drip", EffectKind::Fortune),
            ("dripping", EffectKind::Fortune),
            ("dusk", EffectKind::Sunset),
            ("horizon", EffectKind::Aurora),
            ("neon", EffectKind::Glitch),
            ("glow", EffectKind::Stars),
            ("glowing", EffectKind::Stars),
            ("drift", EffectKind::Wind),
            ("drifting", EffectKind::Wind),
            ("ray", EffectKind::Sunset),
            ("rays", EffectKind::Sunset),
            ("soul", EffectKind::Halo),
            ("souls", EffectKind::Halo),
            ("spirit", EffectKind::Ghost),
            ("spirits", EffectKind::Ghost),
            ("vibe", EffectKind::Party),
            ("vibes", EffectKind::Party),
            ("bounce", EffectKind::Bass),
            ("bouncing", EffectKind::Bass),
            ("highway", EffectKind::Speed),
            ("mirror", EffectKind::Shatter),
            ("forever", EffectKind::Time),
            ("808", EffectKind::Bass),
            ("katana", EffectKind::Slash),
            ("cloudnine", EffectKind::Smoke),
            ("bullion", EffectKind::Fortune),
            ("cherub", EffectKind::Halo),
            ("tarot", EffectKind::Arcane),
            ("goldenhour", EffectKind::Sunset),
            ("skyline", EffectKind::City),
            ("wormhole", EffectKind::Portal),
            ("biohazard", EffectKind::Toxic),
            ("confetti", EffectKind::Party),
            ("blackhole", EffectKind::Blackhole),
            ("phoenix", EffectKind::Phoenix),
            ("firework", EffectKind::Firework),
            ("butterfly", EffectKind::Butterfly),
            ("vinyl", EffectKind::Vinyl),
            ("compass", EffectKind::Compass),
            ("euphoria", EffectKind::Euphoria),
            ("chains", EffectKind::Chains),
            ("mercury", EffectKind::Mercury),
            ("code", EffectKind::Code),
            ("forest", EffectKind::Forest),
            ("ink", EffectKind::Ink),
            ("velvet", EffectKind::Velvet),
            ("sandstorm", EffectKind::Sandstorm),
            ("sleep", EffectKind::Sleep),
        ] {
            assert_eq!(classify_word(word), Some(expected), "ownership failed for {word:?}");
        }
    }

    #[test]
    fn classification_case_punctuation_and_apostrophes() {
        assert_eq!(classify_word("SUN"), Some(EffectKind::Sun));
        assert_eq!(classify_word("Shining?"), Some(EffectKind::Sun));
        assert_eq!(classify_word("sun's"), Some(EffectKind::Sun));
        assert_eq!(classify_word("world\u{2019}s!"), Some(EffectKind::World));
        assert_eq!(classify_word("\"(Love,)\""), Some(EffectKind::Heart));
        assert_eq!(classify_word("birds'"), Some(EffectKind::Float));
        assert_eq!(classify_word("night's"), Some(EffectKind::Stars));
        assert_eq!(classify_word("...gone..."), Some(EffectKind::Disintegrate));
        assert_eq!(classify_word("shore?"), Some(EffectKind::Wave));
        assert_eq!(classify_word("FIRE!"), Some(EffectKind::Fire));
        assert_eq!(classify_word("thunder's"), Some(EffectKind::Lightning));
        assert_eq!(classify_word("tears,"), Some(EffectKind::Rain));
        assert_eq!(classify_word("Winter\u{2019}s"), Some(EffectKind::Snow));
        assert_eq!(classify_word("(Moonlight)"), Some(EffectKind::Moon));
        assert_eq!(classify_word("NEON?"), Some(EffectKind::Glitch));
        assert_eq!(classify_word("crimson's"), Some(EffectKind::Crimson));
        assert_eq!(classify_word("\"Crown!\""), Some(EffectKind::Crown));
        assert_eq!(classify_word("AURORA!"), Some(EffectKind::Aurora));
        assert_eq!(classify_word("ghost's"), Some(EffectKind::Ghost));
        assert_eq!(classify_word("(Breeze,)"), Some(EffectKind::Wind));
        assert_eq!(classify_word("Mirror\u{2019}s?"), Some(EffectKind::Shatter));
        assert_eq!(classify_word("...forever..."), Some(EffectKind::Time));
        assert_eq!(classify_word("Roses!"), Some(EffectKind::Bloom));
        assert_eq!(classify_word("ABYSS?"), Some(EffectKind::Abyss));
        assert_eq!(classify_word("galaxy's"), Some(EffectKind::Galaxy));
        assert_eq!(classify_word("BASS!"), Some(EffectKind::Bass));
        assert_eq!(classify_word("(808s?)"), None);
        assert_eq!(classify_word("(808!)"), Some(EffectKind::Bass));
        assert_eq!(classify_word("Turbo's"), Some(EffectKind::Speed));
        assert_eq!(classify_word("BLADE,"), Some(EffectKind::Slash));
        assert_eq!(classify_word("Haze\u{2019}s"), Some(EffectKind::Smoke));
        assert_eq!(classify_word("\"Fortune!\""), Some(EffectKind::Fortune));
        assert_eq!(classify_word("Heaven's"), Some(EffectKind::Halo));
        assert_eq!(classify_word("ARCANE?"), Some(EffectKind::Arcane));
        assert_eq!(classify_word("...sunset..."), Some(EffectKind::Sunset));
        assert_eq!(classify_word("City's"), Some(EffectKind::City));
        assert_eq!(classify_word("(Portal!)"), Some(EffectKind::Portal));
        assert_eq!(classify_word("TOXIC,"), Some(EffectKind::Toxic));
        assert_eq!(classify_word("Party\u{2019}s"), Some(EffectKind::Party));
        assert_eq!(classify_word("BLACKHOLE!"), Some(EffectKind::Blackhole));
        assert_eq!(classify_word("Phoenix's"), Some(EffectKind::Phoenix));
        assert_eq!(classify_word("(Fireworks!)"), Some(EffectKind::Firework));
        assert_eq!(classify_word("Butterfly\u{2019}s"), Some(EffectKind::Butterfly));
        assert_eq!(classify_word("\"Vinyl\""), Some(EffectKind::Vinyl));
        assert_eq!(classify_word("COMPASS?"), Some(EffectKind::Compass));
        assert_eq!(classify_word("...euphoria..."), Some(EffectKind::Euphoria));
        assert_eq!(classify_word("Chains'"), Some(EffectKind::Chains));
        assert_eq!(classify_word("MERCURY!"), Some(EffectKind::Mercury));
        assert_eq!(classify_word("Code's"), Some(EffectKind::Code));
        assert_eq!(classify_word("(Forest,)"), Some(EffectKind::Forest));
        assert_eq!(classify_word("Ink\u{2019}s"), Some(EffectKind::Ink));
        assert_eq!(classify_word("VELVET?"), Some(EffectKind::Velvet));
        assert_eq!(classify_word("Sandstorm!"), Some(EffectKind::Sandstorm));
        assert_eq!(classify_word("Sleep's"), Some(EffectKind::Sleep));
    }

    #[test]
    fn classification_rejects_substring_false_positives() {
        for word in [
            "send", "friend", "bend", "sunflower", "shiningly", "brightly",
            "seashore", "season", "rushmore", "starfish", "lovely", "heartbreak",
            "birdsong", "singer", "worldly", "earthly", "blues",
            "fireproof", "embered", "boltless", "raincoat", "cryptic", "tearing",
            "snowball", "moonwalk", "cyberwar", "bloodhound", "kingdomless",
            "auroral", "vividly", "shadowbox", "windfall", "shatterproof",
            "hourly", "secondary", "flowery", "rosemary", "gardener",
            "avoid", "voided", "sinker", "planetoid",
            // Pack 4 substring traps:
            "bassist", "beaten", "dropout", "boomer", "banging", "slammer", "drummer", "rhythmically",
            "fasten", "breakfast", "racetrack", "runway", "dashboard", "carpet", "cartoon", "wheeler", "gearbox",
            "cutlery", "sharpener", "slicer", "edgy", "steely", "strikethrough", "piercer",
            "smokeless", "hazelnut", "foghorn", "mistake", "steamer", "fumigate", "puffin",
            "monkey", "cashier", "goldfish", "enrichment", "bandit", "stacker", "baggage", "coinage", "bankrupt", "checkout",
            "angelfish", "halogens", "holiness", "gracefully", "blessingless", "purify", "godfather", "saintly", "merciful",
            "magician", "spelling", "cursing", "bewitched", "charmedly", "hexagon", "fatal", "daydreaming", "trancelike",
            "dawdle", "peachiness", "warmup", "heater", "morningside", "orangutan", "crayon",
            "citizen", "streetcar", "roadway", "lighthouse", "trafficless", "towery", "bridged", "builder", "lampoon",
            "portable", "spiraling", "swirled", "warpath", "tunneled", "amaze", "spindle", "loophole", "lostness", "limousine",
            "intoxicated", "acidify", "slimer", "mutated", "virulent", "sickness", "feverish", "madness", "wildly", "rebellion", "alarming",
            "partner", "dancers", "clubhouse", "discovery", "toaster", "cheering", "grooving", "jumper", "staging",
            // Pack 5 substring traps:
            "singular", "devouring", "hollowed", "chasmic", "reborned", "mythology", "titanic", "victorious",
            "explosive", "blaster", "popcorn", "cannoneer", "cocooned", "delicately", "monarchy", "unbounded",
            "recorder", "tapedeck", "guitars", "pianist", "melodic", "classicism", "ballads",
            "northern", "southern", "eastern", "western", "mapped", "sailors", "shipment", "anchored", "pathway", "mountainous",
            "happier", "smiley", "laughable", "joyous", "gleeclub", "delightful",
            "chainsaw", "locker", "keyboard", "cagedin", "trapper", "knotted", "irony", "wireframe",
            "liquids", "silveryish", "chromed", "metallica", "moltenness", "floodgate", "waterfallish",
            "codex", "hackneyed", "database", "bitrate", "systematic", "networking", "robotically", "encryption", "algorithmic",
            "forestry", "woodpecker", "treetop", "rooted", "leaflet", "mossy", "greenhouse", "natural", "breathless",
            "inkjet", "paintbrush", "artistic", "drawer", "writer", "pencil", "paperback", "storyline", "poetic", "bookworm",
            "glittery", "pearly", "silken", "velvety", "lipsticked", "candied", "sugary", "caramelized", "lacing",
            "deserted", "sandwich", "droughts", "oases", "pyramidal", "nomadic", "barrenness",
            "sleepless", "slumbering", "bedspread", "pillowy", "yawning", "tireless", "awakening", "quietude", "softness", "restful",
            "don't", "it's", "", "???",
        ] {
            assert_eq!(classify_word(word), None, "unexpected match for {word:?}");
        }
    }

    #[test]
    fn language_metadata_filters_non_english_only_when_explicit() {
        assert!(language_allows_english(None));
        assert!(language_allows_english(Some("")));
        assert!(language_allows_english(Some("en")));
        assert!(language_allows_english(Some("en-US")));
        assert!(language_allows_english(Some("EN_GB")));
        assert!(!language_allows_english(Some("ja")));
        assert!(!language_allows_english(Some("fr-FR")));
        assert!(!language_allows_english(Some("es")));
    }

    #[test]
    fn selection_respects_priority_and_picks_one_effect_per_line() {
        // Split-gap motifs (18) highest -> Bar/kinetic effects (32):
        let ladder = [
            ("blackhole", EffectKind::Blackhole),
            ("phoenix", EffectKind::Phoenix),
            ("firework", EffectKind::Firework),
            ("butterfly", EffectKind::Butterfly),
            ("galaxy", EffectKind::Galaxy),
            ("halo", EffectKind::Halo),
            ("arcane", EffectKind::Arcane),
            ("portal", EffectKind::Portal),
            ("compass", EffectKind::Compass),
            ("vinyl", EffectKind::Vinyl),
            ("euphoria", EffectKind::Euphoria),
            ("crown", EffectKind::Crown),
            ("time", EffectKind::Time),
            ("bloom", EffectKind::Bloom),
            ("moon", EffectKind::Moon),
            ("sun", EffectKind::Sun),
            ("world", EffectKind::World),
            ("love", EffectKind::Heart),
            ("slash", EffectKind::Slash),
            ("bass", EffectKind::Bass),
            ("speed", EffectKind::Speed),
            ("lightning", EffectKind::Lightning),
            ("fire", EffectKind::Fire),
            ("glitch", EffectKind::Glitch),
            ("shatter", EffectKind::Shatter),
            ("toxic", EffectKind::Toxic),
            ("chains", EffectKind::Chains),
            ("mercury", EffectKind::Mercury),
            ("code", EffectKind::Code),
            ("ink", EffectKind::Ink),
            ("sandstorm", EffectKind::Sandstorm),
            ("crimson", EffectKind::Crimson),
            ("fortune", EffectKind::Fortune),
            ("velvet", EffectKind::Velvet),
            ("party", EffectKind::Party),
            ("sunset", EffectKind::Sunset),
            ("forest", EffectKind::Forest),
            ("aurora", EffectKind::Aurora),
            ("stars", EffectKind::Stars),
            ("sea", EffectKind::Wave),
            ("wind", EffectKind::Wind),
            ("city", EffectKind::City),
            ("smoke", EffectKind::Smoke),
            ("rain", EffectKind::Rain),
            ("snow", EffectKind::Snow),
            ("ghost", EffectKind::Ghost),
            ("sleep", EffectKind::Sleep),
            ("birds", EffectKind::Float),
            ("abyss", EffectKind::Abyss),
            ("end", EffectKind::Disintegrate),
        ];
        assert_eq!(ladder.len(), EffectKind::ALL.len());
        for i in 0..ladder.len() {
            let words: Vec<&str> = ladder[i..].iter().map(|(w, _)| *w).collect();
            assert_eq!(select_line_effect(&words), Some((ladder[i].1, vec![0])), "priority failed at step {i}");
        }
        // Multiple keywords of the winning effect are all returned; lower-priority keywords are ignored.
        assert_eq!(
            select_line_effect(&["Why", "does", "the", "sun", "fade", "while", "shining?"]),
            Some((EffectKind::Sun, vec![3, 6]))
        );
        assert_eq!(select_line_effect(&["hello", "there", "friend"]), None);
    }

    #[test]
    fn cooldown_suppresses_by_both_line_count_and_song_time() {
        let mut cd = Cooldown::default();
        // First matching line triggers immediately.
        assert_eq!(cd.decide(Some(EffectKind::Sun), 10.0, false), Some(EffectKind::Sun));
        // Next two lines suppressed even if time has elapsed.
        assert_eq!(cd.decide(Some(EffectKind::Heart), 20.0, false), None);
        assert_eq!(cd.decide(Some(EffectKind::Heart), 25.0, false), None);
        // After COOLDOWN_LINES (2) skipped lines and >= COOLDOWN_SECS, next line triggers.
        assert_eq!(cd.decide(Some(EffectKind::Heart), 26.0, false), Some(EffectKind::Heart));

        // Time gate: 2 non-effect lines within < COOLDOWN_SECS still suppressed until time passes.
        assert_eq!(cd.decide(None, 27.0, false), None);
        assert_eq!(cd.decide(None, 28.0, false), None);
        assert_eq!(cd.decide(Some(EffectKind::Stars), 30.0, false), None); // only 4 s since 26.0
        assert_eq!(cd.decide(Some(EffectKind::Stars), 34.5, false), Some(EffectKind::Stars)); // 8.5 s >= 8.0 s

        // Reset clears cooldown immediately.
        cd.reset();
        assert_eq!(cd.decide(Some(EffectKind::World), 1.0, false), Some(EffectKind::World));
    }

    #[test]
    fn split_gap_picks_nearest_midpoint_shrinks_and_skips_when_full() {
        // 4 equal words of 40 px with 5 px spaces => total 175 px, midpoint 87.5 px.
        // Boundary 1 = 42.5, Boundary 2 = 87.5 (exact midpoint!), Boundary 3 = 132.5.
        let plan = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 300.0, 38.0, 24.0);
        assert_eq!(plan.split_index, Some(2));
        assert_eq!(plan.gap_width, 38.0);
        assert_eq!(plan.offsets, vec![0.0, 0.0, 38.0, 38.0]);
        assert!((plan.gap_center_x - (85.0 + 21.5)).abs() < 1e-3);

        // Tight bar: 175 px text in 205 px bar => 30 px available => shrinks to 30 px (>= 24).
        let shrunk = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 205.0, 38.0, 24.0);
        assert_eq!(shrunk.split_index, Some(2));
        assert_eq!(shrunk.gap_width, 30.0);
        assert_eq!(shrunk.offsets, vec![0.0, 0.0, 30.0, 30.0]);

        // Too tight: 175 px text in 190 px bar => 15 px available (< 24) => skip split.
        let skipped = plan_split_gap(&[40.0, 40.0, 40.0, 40.0], 5.0, 190.0, 38.0, 24.0);
        assert_eq!(skipped.split_index, None);
        assert_eq!(skipped.gap_width, 0.0);
        assert_eq!(skipped.offsets, vec![0.0, 0.0, 0.0, 0.0]);

        // Single word cannot split.
        let single = plan_split_gap(&[60.0], 5.0, 300.0, 38.0, 24.0);
        assert_eq!(single.split_index, None);
        assert_eq!(single.offsets, vec![0.0]);

        // Split-gap sentence breaking is removed so all lyric lines stay completely unbroken.
        for kind in EffectKind::ALL {
            assert!(!kind.uses_split_gap(), "split-gap must be disabled for {kind:?}");
        }
        // Former split-gap motifs are re-staged into BackdropRight, WordAnchored, or FullBarSweep.
        for k in [EffectKind::Time, EffectKind::Vinyl, EffectKind::Compass, EffectKind::Crown, EffectKind::Moon, EffectKind::Blackhole] {
            assert_eq!(k.staging(), MotifStaging::BackdropRight, "{k:?} should stage as BackdropRight");
        }
        for k in [EffectKind::Phoenix, EffectKind::Butterfly, EffectKind::Portal, EffectKind::Sun, EffectKind::Heart, EffectKind::Halo, EffectKind::Arcane] {
            assert_eq!(k.staging(), MotifStaging::WordAnchored, "{k:?} should stage as WordAnchored");
        }
        for k in [EffectKind::Aurora, EffectKind::Galaxy, EffectKind::Firework, EffectKind::Bloom, EffectKind::World, EffectKind::Euphoria] {
            assert_eq!(k.staging(), MotifStaging::FullBarSweep, "{k:?} should stage as FullBarSweep");
        }
    }

    #[test]
    fn glow_tags_are_unique_and_nonzero_across_all_effects() {
        let mut seen = std::collections::HashSet::new();
        for kind in EffectKind::ALL {
            let tag = kind.glow_tag();
            assert!(tag > 0, "{kind:?} glow_tag must be nonzero");
            assert!(seen.insert(tag), "duplicate glow_tag {tag} on {kind:?}");
        }
    }

    #[test]
    fn particle_pool_enforces_cap_decays_to_empty_and_no_growth_when_paused() {
        let mut pool = ParticlePool::default();
        let make = |life: f32| Particle {
            pos: pos2(10.0, 10.0),
            vel: vec2(5.0, -5.0),
            accel: Vec2::ZERO,
            age: 0.0,
            life,
            size: 2.0,
            color: Color32::WHITE,
            shape: ParticleShape::Dot,
            phase: 0.0,
            twinkle: 0.0,
            sway: 0.0,
        };
        assert_eq!(MAX_PARTICLES, 240);
        for _ in 0..(MAX_PARTICLES + 40) {
            pool.spawn(make(0.5));
        }
        assert_eq!(pool.len(), MAX_PARTICLES);

        // Decays cleanly to empty while playing.
        for _ in 0..20 {
            pool.step(0.05, true);
        }
        assert!(pool.is_empty());

        // Paused: positions freeze and particles decay to empty without growing.
        pool.spawn(make(1.0));
        let p0 = pool.items()[0].pos;
        pool.step(0.05, false);
        assert_eq!(pool.len(), 1);
        assert_eq!(pool.items()[0].pos, p0);
        for _ in 0..12 {
            pool.step(0.05, false);
        }
        assert!(pool.is_empty());
    }

    #[test]
    fn burst_gate_one_shot_seek_skip_and_reset() {
        let mut gate = BurstGate::default();
        assert!(gate.try_fire(3, 2));
        assert!(!gate.try_fire(3, 2), "must not re-fire within the same line");
        assert!(gate.try_fire(3, 5), "other keyword on same line still fires once");
        assert!(!gate.try_fire(3, 5));

        // Reset (seek / track change) allows firing again.
        gate.reset();
        assert!(gate.try_fire(3, 2));

        // Seek skipping past word 2 must suppress word 2 while still allowing future word 5.
        gate.reset();
        gate.mark_skipped(3, [0, 1, 2]);
        assert!(!gate.try_fire(3, 2), "skipped word must not fire burst");
        assert!(gate.try_fire(3, 5), "upcoming word after seek still fires");
    }

    #[test]
    fn state_seek_and_track_change_clear_particles_gap_and_skip_passed_words() {
        let mut st = State::default();
        let groups = [
            RowGroup { text: "Why", first_word: 0, end_word: 1, start: 10.0, dur: 0.4, line_synced: false, left: 0.0, width: 30.0 },
            RowGroup { text: "sun", first_word: 1, end_word: 2, start: 10.5, dur: 0.5, line_synced: false, left: 35.0, width: 30.0 },
            RowGroup { text: "shining?", first_word: 2, end_word: 3, start: 12.0, dur: 0.6, line_synced: false, left: 70.0, width: 60.0 },
        ];
        // Normal playback hits "sun" at t=10.6 -> queues burst for group 1 and never opens a split gap.
        st.tick(1.0, 10.6, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        st.tick(1.2, 10.8, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert_eq!(st.gap_eased, 0.0);
        assert_eq!(st.pending_bursts, vec![1]);
        // Simulate painting spawning particles once the word rect is recorded.
        st.begin_paint();
        st.record_word_rect(1, Rect::from_min_size(pos2(35.0, 10.0), vec2(30.0, 16.0)));
        st.spawn_burst(1, Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 38.0)));
        st.pending_bursts.clear();
        assert!(!st.particles.is_empty());

        // Seek forward to t=11.5 (past "sun" at 10.5, before "shining?" at 12.0).
        st.on_seek(11.5);
        assert!(st.particles.is_empty());
        assert_eq!(st.gap_eased, 0.0);
        st.tick(1.3, 11.5, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert!(st.pending_bursts.is_empty(), "skipped word 'sun' must not burst after seek");
        // Advance to t=12.1 ("shining?" starts at 12.0) -> fires once.
        st.tick(1.4, 12.1, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert_eq!(st.pending_bursts, vec![2]);

        // Track change clears everything cleanly.
        st.on_track_change();
        assert!(st.particles.is_empty());
        assert_eq!(st.gap_eased, 0.0);
        assert!(st.active.is_empty());
    }

    #[test]
    fn overhaul_visual_helpers_cool_pulse_and_morph_cleanly() {
        // Two-stage ember cools from hot bright yellow-white toward dim red.
        let hot = ember_stage_color(0.0);
        let cool = ember_stage_color(1.0);
        assert!(hot.g() > cool.g() && hot.b() > cool.b());
        assert!(cool.r() > cool.g() && cool.r() > cool.b());

        // Heartbeat double-pulse peaks at lub (~0.10) and dub (~0.27) and rests low in diastole.
        let lub = heartbeat_pulse(0.10 * 1.15);
        let dip = heartbeat_pulse(0.18 * 1.15);
        let dub = heartbeat_pulse(0.27 * 1.15);
        let rest = heartbeat_pulse(0.75 * 1.15);
        assert!(lub > 0.9 && dub > 0.65 && dip < dub && rest < 0.05);

        // Landing raindrop morphs in-place into a zero-velocity baseline ripple.
        let mut p = Particle {
            pos: pos2(40.0, 28.0),
            vel: vec2(-20.0, 72.0),
            accel: Vec2::ZERO,
            age: 0.2,
            life: 0.6,
            size: 7.0,
            color: Color32::WHITE,
            shape: ParticleShape::Raindrop,
            phase: 0.0,
            twinkle: 0.0,
            sway: 0.0,
        };
        morph_raindrop_to_ripple(&mut p, 26.0);
        assert_eq!(p.shape, ParticleShape::Ripple);
        assert_eq!(p.pos.y, 26.0);
        assert_eq!(p.vel, Vec2::ZERO);

        // Rising acid bubble morphs in-place into a stationary expanding splash pop.
        let mut b = Particle { shape: ParticleShape::AcidBubble, vel: vec2(0.0, -18.0), ..p };
        morph_bubble_to_pop(&mut b);
        assert_eq!(b.shape, ParticleShape::AcidPop);
        assert_eq!(b.vel, Vec2::ZERO);
    }

    #[test]
    fn shared_timing_primitives_behave_as_expected() {
        assert_eq!(ease_out_expo(0.0), 0.0);
        assert_eq!(ease_out_expo(1.0), 1.0);
        assert!(ease_out_expo(0.25) > 0.75);

        assert_eq!(spring_overshoot(0.0), 0.0);
        assert_eq!(spring_overshoot(1.0), 1.0);
        assert!(spring_overshoot(0.36) > 1.0, "spring should overshoot briefly before settling");

        assert_eq!(envelope_3phase(0.0, 0.1, 0.05, 0.2), 0.0);
        assert_eq!(envelope_3phase(0.12, 0.1, 0.05, 0.2), 1.0);
        let tail = envelope_3phase(0.22, 0.1, 0.05, 0.2);
        assert!(tail > 0.0 && tail < 0.6);
        assert_eq!(envelope_3phase(0.40, 0.1, 0.05, 0.2), 0.0);

        // Premultiplied additive glow color keeps alpha == 0.
        let g = glow_color(Color32::from_rgb(200, 100, 50), 0.5);
        assert_eq!(g.a(), 0);
        assert_eq!(g.r(), 100);
        assert_eq!(g.g(), 50);

        // Deterministic noise & stepped time.
        assert_eq!(noise_1d(1.37, 42), noise_1d(1.37, 42));
        for i in 0..20 {
            let v = noise_1d(i as f32 * 0.37, 7);
            assert!((0.0..=1.0).contains(&v));
            let f = fbm_1d(i as f32 * 0.23, 9, 3);
            assert!((0.0..=1.0).contains(&f));
        }
        assert!((stepped_time(0.09, 20.0) - 0.05).abs() < 1e-5);
        assert!((stepped_time(0.11, 20.0) - 0.10).abs() < 1e-5);

        // Pre-word anticipation (-0.08 s..0.00 s) suppressed when skipped, line-synced, or reduced.
        assert_eq!(anticipation_ramp(9.90, 10.0, false, false, false), 0.0);
        let mid = anticipation_ramp(9.96, 10.0, false, false, false);
        assert!(mid > 0.3 && mid < 1.0);
        assert_eq!(anticipation_ramp(10.0, 10.0, false, false, false), 0.0);
        assert_eq!(anticipation_ramp(9.96, 10.0, true, false, false), 0.0);
        assert_eq!(anticipation_ramp(9.96, 10.0, false, true, false), 0.0);
        assert_eq!(anticipation_ramp(9.96, 10.0, false, false, true), 0.0);

        // Tether arc points stay strictly clamped inside clip rect.
        let clip = Rect::from_min_max(pos2(0.0, 0.0), pos2(200.0, 40.0));
        let pts = compute_tether_arc_points(pos2(20.0, 12.0), pos2(180.0, 12.0), clip, 0.35);
        assert!(pts.len() >= 2);
        for pt in pts {
            assert!(clip.contains(pt), "tether point {pt:?} escaped clip {clip:?}");
        }

        // Secondary expiry spawn fires when playing and respects MAX_PARTICLES cap.
        let mut pool = ParticlePool::default();
        pool.spawn(Particle {
            pos: pos2(50.0, 20.0),
            vel: vec2(0.0, -10.0),
            accel: Vec2::ZERO,
            age: 0.0,
            life: 0.04,
            size: 2.0,
            color: Color32::WHITE,
            shape: ParticleShape::FireworkSpark,
            phase: 0.0,
            twinkle: 0.0,
            sway: 0.0,
        });
        pool.step(0.05, true);
        assert!(!pool.is_empty(), "expiring FireworkSpark should spawn secondary crackle pops");
        assert!(pool.items().iter().all(|p| p.shape == ParticleShape::CracklePop));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn debug_preview_showcase_lines_match_each_effect() {
        assert_eq!(debug_preview::SHOWCASE_LINES.len(), EffectKind::ALL.len());
        for (i, (&expected, &words)) in EffectKind::ALL.iter().zip(debug_preview::SHOWCASE_LINES.iter()).enumerate() {
            let selected = select_line_effect(words).map(|(k, _)| k);
            assert_eq!(selected, Some(expected), "showcase line #{i} ({words:?}) did not select {expected:?}");
        }
    }

    #[test]
    fn split_gap_bounds_and_scales_adapt_to_taller_bar() {
        assert_eq!(split_gap_bounds(38.0), (38.0, 24.0));
        let (d60, m60) = split_gap_bounds(60.0);
        assert!((53.0..=56.0).contains(&d60) && (33.0..=36.0).contains(&m60));
        assert_eq!(split_gap_bounds(64.0), (56.0, (64.0 * 0.56f32).clamp(GAP_MIN, 36.0)));
        assert_eq!(split_gap_bounds(90.0), (56.0, 36.0));
        assert_eq!(bar_scale(38.0), 1.0);
        assert!(bar_scale(64.0) > 1.6 && bar_scale(64.0) <= 1.68);
        assert_eq!(drift_scale(38.0), 1.0);
        assert!(drift_scale(64.0) > 1.4 && drift_scale(64.0) <= 1.45);
    }

    #[test]
    fn dense_every_line_matches_counts_suppressed_lines_and_respects_intensity() {
        // Subtle: 2 lines & 8.0 s â€” suppressed keyword lines still count toward COOLDOWN_LINES.
        let mut subtle = Cooldown::with_intensity(FxIntensity::Subtle);
        assert_eq!(subtle.decide(Some(EffectKind::Sun), 0.0, false), Some(EffectKind::Sun));
        assert_eq!(subtle.decide(Some(EffectKind::Heart), 5.0, false), None); // suppressed (lines_since=0 -> 1)
        assert_eq!(subtle.decide(Some(EffectKind::Stars), 9.0, false), None); // suppressed (lines_since=1 -> 2, even though 9s >= 8s)
        assert_eq!(subtle.decide(Some(EffectKind::Wave), 10.0, false), Some(EffectKind::Wave)); // 2 suppressed lines + 10s >= 8s -> fires!

        // Normal (default): 1 line & 3.5 s.
        let mut normal = Cooldown::with_intensity(FxIntensity::Normal);
        assert_eq!(normal.decide(Some(EffectKind::Sun), 0.0, false), Some(EffectKind::Sun));
        assert_eq!(normal.decide(Some(EffectKind::Heart), 4.0, false), None); // suppressed (lines_since=0 -> 1)
        assert_eq!(normal.decide(Some(EffectKind::Stars), 5.0, false), Some(EffectKind::Stars)); // 1 suppressed line + 5s >= 3.5s -> fires!

        // Lavish: 0 lines & 0.8 s.
        let mut lavish = Cooldown::with_intensity(FxIntensity::Lavish);
        assert_eq!(lavish.decide(Some(EffectKind::Sun), 0.0, false), Some(EffectKind::Sun));
        assert_eq!(lavish.decide(Some(EffectKind::Heart), 0.5, false), None); // 0.5s < 0.8s
        assert_eq!(lavish.decide(Some(EffectKind::Stars), 0.9, false), Some(EffectKind::Stars)); // 0.9s >= 0.8s -> fires!
    }

    #[test]
    fn frame_hitch_half_second_without_seek_fires_normally_and_seek_back_respects_cooldown() {
        let mut st = State::default();
        st.set_intensity(FxIntensity::Normal); // 1 line & 3.5 s
        let line0 = [RowGroup { text: "sun", first_word: 0, end_word: 1, start: 10.0, dur: 0.5, line_synced: false, left: 0.0, width: 30.0 }];
        let line1 = [RowGroup { text: "heart", first_word: 0, end_word: 1, start: 11.0, dur: 0.5, line_synced: false, left: 0.0, width: 40.0 }];

        // Line 0 fires at t=10.0.
        st.tick(1.0, 10.0, true, false, Some("en"), Some((0, 0, 1, &line0, 300.0)), false);
        assert_eq!(st.pending_bursts, vec![0]);
        st.pending_bursts.clear();

        // 0.5 s frame hitch without seek while advancing onto line 0's second check or line 1:
        // Brief window_hidden toggle does not wipe cooldown.
        st.set_hidden(true);
        st.tick(1.5, 10.5, true, false, Some("en"), Some((0, 0, 1, &line0, 300.0)), false);
        st.set_hidden(false);

        // Line 1 at t=11.0 is suppressed by Normal cooldown (0 lines, 1.0 s).
        st.tick(2.0, 11.0, true, false, Some("en"), Some((1, 0, 1, &line1, 300.0)), false);
        assert!(st.active.is_empty());

        // Manually seeking back onto missed line 1 at t=11.0 must NOT wipe cooldown and make it appear.
        st.on_seek(11.0);
        st.tick(2.1, 11.0, true, false, Some("en"), Some((1, 0, 1, &line1, 300.0)), false);
        assert!(st.active.is_empty(), "seeking back onto a suppressed line must not bypass cooldown");

        // 0.5 s frame hitch without seek on an eligible line (line 2 at t=15.0) fires cleanly without skipping.
        let line2 = [
            RowGroup { text: "hello", first_word: 0, end_word: 1, start: 14.6, dur: 0.3, line_synced: false, left: 0.0, width: 40.0 },
            RowGroup { text: "stars", first_word: 1, end_word: 2, start: 14.9, dur: 0.4, line_synced: false, left: 45.0, width: 40.0 },
        ];
        st.tick(2.5, 14.6, true, false, Some("en"), Some((2, 0, 2, &line2, 300.0)), false);
        // Simulate 0.5 s frame hitch jumping directly to t=15.1 (past "stars" start 14.9) without on_seek.
        st.tick(3.0, 15.1, true, false, Some("en"), Some((2, 0, 2, &line2, 300.0)), false);
        assert_eq!(st.pending_bursts, vec![1], "0.5s frame hitch without seek must still fire keyword burst");
    }

    #[test]
    fn intensity_presets_match_spec() {
        assert_eq!(FxIntensity::default(), FxIntensity::Normal);
        assert_eq!(FxIntensity::Subtle.cooldown(), (2, 8.0));
        assert_eq!(FxIntensity::Normal.cooldown(), (1, 3.5));
        assert_eq!(FxIntensity::Lavish.cooldown(), (0, 0.8));
        for p in FxIntensity::ALL {
            assert_eq!(FxIntensity::parse(p.key()), p);
        }
        assert_eq!(FxIntensity::parse("unknown"), FxIntensity::Normal);
    }

    #[test]
    fn dying_fx_decays_smoothly_and_clears_on_seek_or_track_change() {
        let mut st = State::default();
        let time_line = [RowGroup { text: "time", first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        let plain_line = [RowGroup { text: "hello", first_word: 0, end_word: 1, start: 2.0, dur: 1.0, line_synced: false, left: 0.0, width: 36.0 }];

        st.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &time_line, 300.0)), false);
        assert!(!st.active.is_empty());
        // Advance wall clock so motif ignite rises above 0.01.
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &time_line, 300.0)), false);
        }
        assert!(st.backdrop_right_occupancy() > 0.5, "Time motif should occupy right side");

        // Advance to plain line (single-line mode): active moves to dying instead of hard-chopping.
        st.tick(1.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &plain_line, 300.0)), false);
        assert!(st.active.is_empty());
        assert!(!st.dying.is_empty(), "outgoing FX must decay smoothly via dying list");
        assert!(st.backdrop_right_occupancy() > 0.2, "chevron stays faded during dying decay");
        assert!(st.is_animating());

        // Seeking clears dying immediately.
        st.on_seek(2.5);
        assert!(st.dying.is_empty());
        assert_eq!(st.backdrop_right_occupancy(), 0.0);

        // Repeat after track change and verify natural decay expiry (~0.34 s).
        st.on_track_change();
        st.tick(2.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &time_line, 300.0)), false);
        for k in 1..=6 {
            st.tick(2.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &time_line, 300.0)), false);
        }
        st.tick(2.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &plain_line, 300.0)), false);
        assert!(!st.dying.is_empty());
        for k in 1..=10 {
            st.tick(2.30 + k as f64 * 0.04, 2.0 + k as f64 * 0.04, true, false, Some("en"), Some((1, 0, 1, &plain_line, 300.0)), false);
        }
        assert!(st.dying.is_empty(), "dying FX must expire after ~0.34 s");
        assert_eq!(st.backdrop_right_occupancy(), 0.0);

        // Track change clears active immediately.
        st.tick(3.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &time_line, 300.0)), false);
        st.on_track_change();
        assert!(st.active.is_empty() && st.dying.is_empty());
    }

    #[test]
    fn page_scoped_fx_persists_across_slots_and_clears_on_page_reset() {
        let mut st = State::default();
        st.set_intensity(FxIntensity::Lavish);
        let sun_line = [RowGroup { text: "sun", first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        let plain_line = [RowGroup { text: "hello", first_word: 0, end_word: 1, start: 2.0, dur: 1.0, line_synced: false, left: 0.0, width: 36.0 }];

        // Slot 0: Sun ignites.
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &sun_line, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &sun_line, 300.0)), false);
        }
        assert!(!st.active.is_empty());
        assert!(st.page_layers.is_empty());

        // Slot 1 (plain line): Sun stays alive in page_layers and dims toward 0.60.
        st.set_page_context(Some(PageContext { active_slot: Some(1), page_cleared: false }));
        st.tick(1.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &plain_line, 300.0)), false);
        assert!(st.active.is_empty());
        assert_eq!(st.page_layers.len(), 1);
        assert_eq!(st.page_layers[0].fx.kind, EffectKind::Sun);
        assert!((st.page_layers[0].target_alpha - PAGE_OLDER_SLOT_ALPHA).abs() < 1e-4);
        assert!(st.dying.is_empty(), "advancing within same page must not kill FX");

        // Slot 2 (plain line): Sun still retained, eased toward 0.60.
        st.set_page_context(Some(PageContext { active_slot: Some(2), page_cleared: false }));
        for k in 1..=8 {
            st.tick(1.30 + k as f64 * 0.04, 2.0 + k as f64 * 0.04, true, false, Some("en"), Some((2, 0, 1, &plain_line, 300.0)), false);
        }
        assert_eq!(st.page_layers.len(), 1);
        assert!((st.page_layers[0].alpha - PAGE_OLDER_SLOT_ALPHA).abs() < 0.02);

        // Page clear back to slot 0 retires all page FX together to dying (~0.34 s).
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: true }));
        st.tick(1.70, 3.0, true, false, Some("en"), Some((3, 0, 1, &plain_line, 300.0)), false);
        assert!(st.page_layers.is_empty());
        assert_eq!(st.dying.len(), 1);
        for k in 1..=10 {
            st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
            st.tick(1.70 + k as f64 * 0.04, 3.0 + k as f64 * 0.04, true, false, Some("en"), Some((3, 0, 1, &plain_line, 300.0)), false);
        }
        assert!(st.dying.is_empty());
    }

    #[test]
    fn lane_conflicts_crossfade_right_and_sweep_while_word_anchored_coexist() {
        // 1. WordAnchored coexistence: Sun + Heart both stay alive on the same page.
        let mut st = State::default();
        st.set_intensity(FxIntensity::Lavish);
        let sun = [RowGroup { text: "sun", first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        let heart = [RowGroup { text: "love", first_word: 0, end_word: 1, start: 2.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &sun, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &sun, 300.0)), false);
        }
        st.set_page_context(Some(PageContext { active_slot: Some(1), page_cleared: false }));
        st.tick(1.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &heart, 300.0)), false);
        assert_eq!(st.active.first().map(|a| a.kind), Some(EffectKind::Heart));
        assert_eq!(st.page_layers.len(), 1, "WordAnchored FX must coexist");
        assert_eq!(st.page_layers[0].fx.kind, EffectKind::Sun);
        assert!(st.dying.is_empty());

        // 2. BackdropRight cross-fade: Time -> Moon replaces right-side owner smoothly once Moon ignites.
        st.on_track_change();
        let time = [RowGroup { text: "time", first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        let moon = [RowGroup { text: "moon", first_word: 0, end_word: 1, start: 2.0, dur: 1.0, line_synced: false, left: 0.0, width: 32.0 }];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &time, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &time, 300.0)), false);
        }
        st.set_page_context(Some(PageContext { active_slot: Some(1), page_cleared: false }));
        st.tick(1.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &moon, 300.0)), false);
        assert_eq!(st.active.first().map(|a| a.kind), Some(EffectKind::Moon));
        assert!(st.page_layers.is_empty(), "older BackdropRight must move out of page_layers");
        assert_eq!(st.dying.len(), 1);
        assert_eq!(st.dying[0].fx.kind, EffectKind::Time);

        // 3. FullBarSweep cross-fade: Galaxy -> World replaces dominant wash and caps scrim <= 1.0.
        st.on_track_change();
        let galaxy = [RowGroup { text: "galaxy", first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 0.0, width: 42.0 }];
        let world = [RowGroup { text: "world", first_word: 0, end_word: 1, start: 2.0, dur: 1.0, line_synced: false, left: 0.0, width: 42.0 }];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 1, &galaxy, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.04, true, false, Some("en"), Some((0, 0, 1, &galaxy, 300.0)), false);
        }
        st.set_page_context(Some(PageContext { active_slot: Some(1), page_cleared: false }));
        st.tick(1.30, 2.0, true, false, Some("en"), Some((1, 0, 1, &world, 300.0)), false);
        assert_eq!(st.active.first().map(|a| a.kind), Some(EffectKind::World));
        assert!(st.page_layers.is_empty(), "older FullBarSweep must cross-fade via dying");
        assert_eq!(st.dying.len(), 1);
        assert_eq!(st.dying[0].fx.kind, EffectKind::Galaxy);
        assert!(st.target_scrim_alpha() <= 1.0);
    }

    #[test]
    fn multi_trigger_same_line_and_repeated_lights_sequence() {
        let mk_g = |text: &'static str, i: usize, start: f64| RowGroup {
            text,
            first_word: i,
            end_word: i + 1,
            start,
            dur: 0.4,
            line_synced: false,
            left: i as f32 * 40.0,
            width: 36.0,
        };

        // 1. "Turn up the lights in here, baby" triggers BOTH City ("lights") and Heart ("baby").
        let line = [
            mk_g("Turn", 0, 1.0),
            mk_g("up", 1, 1.2),
            mk_g("the", 2, 1.4),
            mk_g("lights", 3, 1.6),
            mk_g("in", 4, 1.8),
            mk_g("here,", 5, 2.0),
            mk_g("baby", 6, 2.2),
        ];
        let mut st = State::default();
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 2.3, true, false, Some("en"), Some((0, 0, 7, &line, 400.0)), false);
        assert_eq!(st.active.len(), 2);
        let kinds: Vec<EffectKind> = st.active.iter().map(|a| a.kind).collect();
        assert_eq!(kinds, vec![EffectKind::City, EffectKind::Heart]);
        assert_eq!(st.pending_bursts, vec![3, 6]);
        assert!(st.word_override(3, 2.3).is_some(), "lights must keep its override");
        assert!(st.word_override(6, 2.3).is_some(), "baby must keep its override");

        // 2. Repeated "lights" sequence under DEFAULT Normal cooldown:
        //    "Lights, lights" (slot 0) -> "All of the lights" (slot 1) -> "Turn up the lights in here, baby" (slot 2)
        let mut st2 = State::default();
        assert_eq!(st2.cooldown.min_lines, 1); // Normal default
        let l0 = [mk_g("Lights,", 0, 1.0), mk_g("lights", 1, 1.4)];
        let l1 = [mk_g("All", 0, 2.0), mk_g("of", 1, 2.2), mk_g("the", 2, 2.4), mk_g("lights", 3, 2.6)];
        let l2 = [
            mk_g("Turn", 0, 3.2),
            mk_g("up", 1, 3.4),
            mk_g("the", 2, 3.6),
            mk_g("lights", 3, 3.8),
            mk_g("in", 4, 4.0),
            mk_g("here,", 5, 4.2),
            mk_g("baby", 6, 4.4),
        ];
        st2.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st2.tick(1.0, 1.0, true, false, Some("en"), Some((0, 0, 2, &l0, 400.0)), false);
        for k in 1..=6 {
            st2.tick(1.0 + k as f64 * 0.04, 1.0 + k as f64 * 0.08, true, false, Some("en"), Some((0, 0, 2, &l0, 400.0)), false);
        }
        assert_eq!(st2.pending_bursts, vec![0, 1], "both 'lights' on line 0 must fire");
        st2.pending_bursts.clear();

        st2.set_page_context(Some(PageContext { active_slot: Some(1), page_cleared: false }));
        st2.tick(1.30, 2.7, true, false, Some("en"), Some((1, 0, 4, &l1, 400.0)), false);
        for k in 1..=3 {
            st2.tick(1.30 + k as f64 * 0.04, 2.7, true, false, Some("en"), Some((1, 0, 4, &l1, 400.0)), false);
        }
        assert_eq!(st2.pending_bursts, vec![3], "3rd 'lights' on line 1 must fire via same-page echo");
        st2.pending_bursts.clear();

        st2.set_page_context(Some(PageContext { active_slot: Some(2), page_cleared: false }));
        st2.tick(1.50, 4.5, true, false, Some("en"), Some((2, 0, 7, &l2, 400.0)), false);
        assert_eq!(st2.pending_bursts, vec![3, 6], "4th 'lights' AND 'baby' on line 2 must both fire");
        assert_eq!(st2.active.len(), 2);

        // Page clear retires all accumulated page FX together.
        st2.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: true }));
        st2.tick(1.70, 5.0, true, false, Some("en"), None, false);
        assert!(st2.active.is_empty() && st2.page_layers.is_empty());
        assert!(!st2.dying.is_empty());
    }

    #[test]
    fn same_line_lane_conflicts_hand_off_chronologically_and_keep_word_glow() {
        let mk_g = |text: &'static str, i: usize, start: f64| RowGroup {
            text,
            first_word: i,
            end_word: i + 1,
            start,
            dur: 0.4,
            line_synced: false,
            left: i as f32 * 40.0,
            width: 36.0,
        };

        // 1. BackdropRight: "time" then "moon" on the same line.
        let mut st = State::default();
        let line = [mk_g("time", 0, 1.0), mk_g("and", 1, 1.5), mk_g("moon", 2, 2.0)];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.1, true, false, Some("en"), Some((0, 0, 3, &line, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.1, true, false, Some("en"), Some((0, 0, 3, &line, 300.0)), false);
        }
        assert!(!st.active[0].lane_suppressed && st.active[0].lane_claimed);
        assert!(!st.active[1].lane_claimed);

        // Reach "moon": "time" hands off to "moon" via dying while keeping its word override.
        st.tick(1.30, 2.1, true, false, Some("en"), Some((0, 0, 3, &line, 300.0)), false);
        assert!(st.active[0].lane_suppressed, "earlier BackdropRight must yield when later word ignites");
        assert!(!st.active[1].lane_suppressed && st.active[1].lane_claimed);
        assert!(st.dying.iter().any(|d| d.fx.kind == EffectKind::Time));
        assert!(st.word_override(0, 2.1).is_some(), "yielded word must keep its word-level glow/tint");
        assert!(st.word_override(2, 2.1).is_some());

        // 2. FullBarSweep: "galaxy" then "world" on the same line.
        st.on_track_change();
        let sweep = [mk_g("galaxy", 0, 1.0), mk_g("world", 1, 2.0)];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.1, true, false, Some("en"), Some((0, 0, 2, &sweep, 300.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.1, true, false, Some("en"), Some((0, 0, 2, &sweep, 300.0)), false);
        }
        st.tick(1.30, 2.1, true, false, Some("en"), Some((0, 0, 2, &sweep, 300.0)), false);
        assert!(st.active[0].lane_suppressed);
        assert!(!st.active[1].lane_suppressed);
        assert!(st.dying.iter().any(|d| d.fx.kind == EffectKind::Galaxy));
        assert!(st.target_scrim_alpha() <= 1.0);

        // 3. MAX_EFFECTS_PER_LINE cap = 3 distinct kinds.
        let four = ["sun", "love", "moon", "galaxy"];
        assert_eq!(select_line_effects(&four, MAX_EFFECTS_PER_LINE).len(), MAX_EFFECTS_PER_LINE);
    }

    #[test]
    fn particle_pool_throttles_emission_scale_when_multiple_fx_coexist() {
        let mk_p = || Particle {
            pos: pos2(0.0, 0.0),
            vel: Vec2::ZERO,
            accel: Vec2::ZERO,
            age: 0.0,
            life: 1.0,
            size: 1.0,
            color: Color32::WHITE,
            shape: ParticleShape::Dot,
            phase: 0.0,
            twinkle: 0.0,
            sway: 0.0,
        };
        let mut pool = ParticlePool::default();
        pool.set_emission_scale(1.0);
        for _ in 0..10 {
            pool.spawn(mk_p());
        }
        assert_eq!(pool.len(), 10);

        pool.clear();
        pool.set_emission_scale(0.5);
        for _ in 0..10 {
            pool.spawn(mk_p());
        }
        assert_eq!(pool.len(), 5, "0.5 emission scale should emit half the particles");
    }

    #[test]
    fn slot_rects_anchor_fx_accurately_and_page_layers_stay_locked() {
        let mk_g = |text: &'static str, i: usize, start: f64| RowGroup {
            text,
            first_word: i,
            end_word: i + 1,
            start,
            dur: 0.4,
            line_synced: false,
            left: i as f32 * 40.0,
            width: 36.0,
        };
        let bar = Rect::from_min_size(pos2(0.0, 84.0), vec2(500.0, 96.0));
        let mut st = State::default();

        // Slot 0: "Lights, lights" at y = 100
        let l0 = [mk_g("Lights,", 0, 1.0), mk_g("lights", 1, 1.4)];
        st.set_page_context(Some(PageContext { active_slot: Some(0), page_cleared: false }));
        st.tick(1.0, 1.5, true, false, Some("en"), Some((0, 0, 2, &l0, 400.0)), false);
        for k in 1..=6 {
            st.tick(1.0 + k as f64 * 0.04, 1.5, true, false, Some("en"), Some((0, 0, 2, &l0, 400.0)), false);
        }
        st.begin_paint();
        let s0_w0 = Rect::from_min_size(pos2(20.0, 94.0), vec2(44.0, 16.0));
        st.record_word_rect(0, s0_w0);
        st.record_word_rect(1, Rect::from_min_size(pos2(70.0, 94.0), vec2(40.0, 16.0)));
        st.pending_bursts.clear();

        // Slot 2: "Turn up the lights in here, baby" at y = 164 (slot 0 moves to page_layers).
        let l2 = [
            mk_g("Turn", 0, 3.2),
            mk_g("up", 1, 3.4),
            mk_g("the", 2, 3.6),
            mk_g("lights", 3, 3.8),
            mk_g("in", 4, 4.0),
            mk_g("here,", 5, 4.2),
            mk_g("baby", 6, 4.4),
        ];
        st.set_page_context(Some(PageContext { active_slot: Some(2), page_cleared: false }));
        st.tick(1.40, 4.5, true, false, Some("en"), Some((2, 0, 7, &l2, 400.0)), false);
        assert_eq!(st.page_layers.len(), 1);
        assert_eq!(st.page_layers[0].fx.keyword_rects[0], Some(s0_w0));

        // Refresh retained slot 0 at updated position y = 98 and confirm it stays locked to slot 0.
        let s0_w0_moved = Rect::from_min_size(pos2(24.0, 98.0), vec2(44.0, 16.0));
        st.begin_page_layer_paint(0);
        st.record_page_layer_word_rect(0, 0, s0_w0_moved);
        assert_eq!(st.page_layers[0].fx.keyword_rects[0], Some(s0_w0_moved));

        // Before slot 2's "baby" rect is recorded, its burst must defer rather than fall back to bar.center().
        let baby_rect = Rect::from_min_size(pos2(210.0, 158.0), vec2(38.0, 16.0));
        st.begin_paint();
        st.pending_bursts = vec![6];
        let ctx = egui::Context::default();
        ctx.run_ui(Default::default(), |ui| {
            st.paint_foreground(ui.painter(), bar, bar.expand2(vec2(16.0, 16.0)));
        })
        .textures_delta
        .clear();
        assert_eq!(st.pending_bursts, vec![6], "burst must wait until word rect is recorded");
        assert!(st.particles.is_empty());

        // Now record exact slot 2 "baby" rect -> burst spawns directly around baby_rect.center().
        st.record_word_rect(6, baby_rect);
        ctx.run_ui(Default::default(), |ui| {
            st.paint_foreground(ui.painter(), bar, bar.expand2(vec2(16.0, 16.0)));
        })
        .textures_delta
        .clear();
        assert!(st.pending_bursts.is_empty());
        assert!(!st.particles.is_empty());
        // Filter to Heart burst particles so concurrent full-bar City ambient bokeh doesn't skew the centroid check.
        let heart_particles: Vec<&Particle> = st.particles.items().iter().filter(|p| p.shape == ParticleShape::Heart).collect();
        assert!(!heart_particles.is_empty());
        let avg_x = heart_particles.iter().map(|p| p.pos.x).sum::<f32>() / heart_particles.len() as f32;
        let avg_y = heart_particles.iter().map(|p| p.pos.y).sum::<f32>() / heart_particles.len() as f32;
        assert!((avg_x - baby_rect.center().x).abs() < 20.0, "expected x near {}, got {avg_x}", baby_rect.center().x);
        assert!((avg_y - baby_rect.center().y).abs() < 20.0, "expected y near {}, got {avg_y}", baby_rect.center().y);
    }

    #[test]
    fn city_and_sun_ambient_particles_span_full_bar_width() {
        let bar = Rect::from_min_size(pos2(0.0, 100.0), vec2(520.0, 92.0));
        let fx_clip = bar.expand2(vec2(36.0, 16.0));
        let mid_x = bar.center().x;

        for (word, kind) in [("lights", EffectKind::City), ("sun", EffectKind::Sun)] {
            let mut st = State::default();
            let line = [RowGroup { text: word, first_word: 0, end_word: 1, start: 1.0, dur: 1.0, line_synced: false, left: 10.0, width: 38.0 }];
            st.tick(1.0, 1.2, true, false, Some("en"), Some((0, 0, 1, &line, 480.0)), false);
            assert_eq!(st.active[0].kind, kind);
            st.begin_paint();
            st.record_word_rect(0, Rect::from_min_size(pos2(10.0, 110.0), vec2(38.0, 16.0)));
            for _ in 0..24 {
                st.spawn_ambient_for((true, 0), bar, fx_clip);
            }
            let left_count = st.particles.items().iter().filter(|p| p.pos.x < mid_x).count();
            let right_count = st.particles.items().iter().filter(|p| p.pos.x >= mid_x).count();
            assert!(left_count > 0 && right_count > 0, "{kind:?} ambient must span both halves of bar (left={left_count}, right={right_count})");
        }
    }

    #[test]
    fn sung_keyword_rect_blocks_unsung_ambient_leakage() {
        let mut st = State::default();
        let line = [RowGroup { text: "fire", first_word: 0, end_word: 1, start: 2.0, dur: 0.8, line_synced: false, left: 20.0, width: 32.0 }];
        st.tick(1.0, 1.5, true, false, Some("en"), Some((0, 0, 1, &line, 400.0)), false);
        let r = Rect::from_min_size(pos2(20.0, 110.0), vec2(32.0, 16.0));
        st.begin_paint();
        st.record_word_rect(0, r);
        assert_eq!(st.active[0].sung_keyword_rect(1.5, false), None, "unsung word must not leak ambient rect");
        assert_eq!(st.active[0].sung_keyword_rect(2.1, false), Some(r), "sung word must return recorded rect");
        assert_eq!(st.active[0].sung_keyword_rect(1.5, true), Some(r), "retained page layer returns recorded rect");
    }

    #[test]
    fn all_fifty_effects_and_custom_scenes_resolve_via_debug_preview() {
        for (i, kind) in EffectKind::ALL.iter().enumerate() {
            let name = format!("{kind:?}");
            assert_eq!(debug_preview::effect_index_by_name(&name), Some(i), "case-insensitive lookup failed for {name}");
            assert_eq!(debug_preview::effect_index_by_name(&name.to_ascii_lowercase()), Some(i));
            assert_eq!(debug_preview::effect_index_by_name(&format!("  {} ", name.to_ascii_uppercase())), Some(i));
        }

        let s2 = debug_preview::custom_lyrics(debug_preview::CustomScene::Slot2Heart);
        assert_eq!(s2.lines.len(), 3);
        let w0: Vec<&str> = s2.lines[0].parts.iter().filter(|p| p.text != " ").map(|p| p.text.as_str()).collect();
        let w1: Vec<&str> = s2.lines[1].parts.iter().filter(|p| p.text != " ").map(|p| p.text.as_str()).collect();
        let w2: Vec<&str> = s2.lines[2].parts.iter().filter(|p| p.text != " ").map(|p| p.text.as_str()).collect();
        assert!(select_line_effects(&w0, MAX_EFFECTS_PER_LINE).is_empty());
        assert!(select_line_effects(&w1, MAX_EFFECTS_PER_LINE).is_empty());
        assert_eq!(select_line_effects(&w2, MAX_EFFECTS_PER_LINE).iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![EffectKind::Heart]);

        let ml = debug_preview::custom_lyrics(debug_preview::CustomScene::MultiLightsBaby);
        assert_eq!(ml.lines.len(), 3);
        let m2: Vec<&str> = ml.lines[2].parts.iter().filter(|p| p.text != " ").map(|p| p.text.as_str()).collect();
        let kinds: Vec<EffectKind> = select_line_effects(&m2, MAX_EFFECTS_PER_LINE).into_iter().map(|(k, _)| k).collect();
        assert!(kinds.contains(&EffectKind::City) && kinds.contains(&EffectKind::Heart), "expected City + Heart on slot 2, got {kinds:?}");
    }
}
