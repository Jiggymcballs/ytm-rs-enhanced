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
/// `38 px` bar -> `(38, 24) px`; `60–64 px` desktop bar -> up to `(56, 36) px`.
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

    /// Fixed priority used to pick one effect per line (50 total — ultra-rare spectacle motifs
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

    /// Only the eighteen center-motif effects open a mid-line split gap.
    pub const fn uses_split_gap(self) -> bool {
        matches!(
            self,
            Self::Blackhole
                | Self::Phoenix
                | Self::Firework
                | Self::Butterfly
                | Self::Galaxy
                | Self::Halo
                | Self::Arcane
                | Self::Portal
                | Self::Compass
                | Self::Vinyl
                | Self::Euphoria
                | Self::Crown
                | Self::Time
                | Self::Bloom
                | Self::Moon
                | Self::Sun
                | Self::World
                | Self::Heart
        )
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
            Self::Float => Color32::from_rgb(255, 178, 214),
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
/// apostrophe suffixes (`'s`, `'ll`, trailing `'`, curly `’`).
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

/// Picks at most one effect for a line by fixed priority, returning the winning effect and
/// the indices of all words matching that effect (words of other kinds are ignored).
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
}

impl Default for ParticlePool {
    fn default() -> Self {
        Self { items: Vec::with_capacity(MAX_PARTICLES), rng: 0x9E37_79B9_7F4A_7C15 }
    }
}

impl ParticlePool {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> &[Particle] {
        &self.items
    }

    fn items_mut(&mut self) -> &mut [Particle] {
        &mut self.items
    }

    /// Attempts to add a particle; silently drops if at [`MAX_PARTICLES`] cap.
    pub fn spawn(&mut self, p: Particle) -> bool {
        if self.items.len() >= MAX_PARTICLES {
            return false;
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
}

/// Per-`karaoke::View` reactive effects runtime state.
pub struct State {
    cooldown: Cooldown,
    gate: BurstGate,
    particles: ParticlePool,
    active: Option<ActiveLineFx>,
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
    /// Eased motif ignition `0.0..=1.0` (ignites when the first keyword is sung).
    motif_ignite: f32,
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
            active: None,
            scanned: None,
            gap_eased: 0.0,
            scrim_alpha: 0.0,
            scrim_hue: Color32::TRANSPARENT,
            scrim_kind: None,
            motif_ignite: 0.0,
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
        self.active = None;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.scrim_kind = None;
        self.motif_ignite = 0.0;
        self.pending_seek_t = None;
        self.pre_seek_active = None;
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Snaps the gap closed, clears all particles, resets one-shot gating, and records
    /// `song_t` so words skipped over by the seek will not trigger bursts.
    pub fn on_seek(&mut self, song_t: f64) {
        self.pre_seek_active = self.active.as_ref().map(|a| (a.line_index, a.kind));
        self.gate.reset();
        self.particles.clear();
        self.active = None;
        self.scanned = None;
        self.gap_eased = 0.0;
        self.scrim_alpha = 0.0;
        self.scrim_kind = None;
        self.motif_ignite = 0.0;
        self.pending_seek_t = Some(song_t);
        self.pending_bursts.clear();
        self.ambient_accum = 0.0;
    }

    /// Enables or disables cooldown bypass (used only by the debug preview).
    #[cfg(debug_assertions)]
    pub fn set_bypass_cooldown(&mut self, bypass: bool) {
        self.bypass_cooldown = bypass;
    }

    /// True whenever particles, gap transitions, scrim transitions, or an active effect
    /// animation needs another frame. Returns `false` when inert or under `anim_off`.
    pub fn is_animating(&self) -> bool {
        if self.hidden || self.reduced_motion {
            return false;
        }
        if !self.particles.is_empty() {
            return true;
        }
        let target_gap = self.target_gap_open();
        if (self.gap_eased - target_gap).abs() > 0.005 {
            return true;
        }
        let target_scrim = if self.active.is_some() { 1.0 } else { 0.0 };
        if (self.scrim_alpha - target_scrim).abs() > 0.005 {
            return true;
        }
        if self.playing && self.active.is_some() {
            return true;
        }
        false
    }

    fn target_gap_open(&self) -> f32 {
        match &self.active {
            Some(a) if a.gap_plan.split_index.is_some() => 1.0,
            _ => 0.0,
        }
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
        } else {
            self.particles.step(dt, playing);
            if playing {
                if let Some(target) = self.active.as_ref().and_then(|a| a.gap_screen_center) {
                    let step_dt = dt.clamp(0.0, 0.05);
                    for p in self.particles.items_mut() {
                        if matches!(p.shape, ParticleShape::PortalSpark | ParticleShape::BlackholeStreak) {
                            let to_c = target - p.pos;
                            let dist = to_c.length();
                            let kill_r = if p.shape == ParticleShape::BlackholeStreak { 4.8 } else { 2.4 };
                            if dist <= kill_r {
                                p.age = p.life;
                            } else {
                                let inward = to_c / dist;
                                let tang = vec2(-inward.y, inward.x);
                                let pull = if p.shape == ParticleShape::BlackholeStreak {
                                    34.0 + (26.0 - dist).max(0.0) * 1.8
                                } else {
                                    28.0 + (24.0 - dist).max(0.0) * 1.4
                                };
                                let swirl = if p.shape == ParticleShape::BlackholeStreak { 44.0 } else { 36.0 };
                                p.vel = inward * pull + tang * swirl;
                                p.pos += p.vel * step_dt * 0.35;
                            }
                        }
                    }
                }
                self.phase = (self.phase + dt) % std::f32::consts::TAU.mul_add(16.0, 0.0);
            }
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
                self.active = None;
                self.scanned = None;
                self.pending_seek_t = None;
            }
        }

        // Advance eased scrim, split-gap, and motif ignition.
        let target_scrim = if self.active.is_some() { 1.0 } else { 0.0 };
        let target_gap = self.target_gap_open();
        if reduced_motion {
            self.scrim_alpha = target_scrim;
            self.gap_eased = target_gap;
        } else {
            let scrim_rate = if target_scrim > self.scrim_alpha { 1.0 / 0.28 } else { 1.0 / 0.24 };
            self.scrim_alpha = move_toward(self.scrim_alpha, target_scrim, dt * scrim_rate);
            let gap_rate = if target_gap > self.gap_eased { 1.0 / 0.34 } else { 1.0 / 0.22 };
            self.gap_eased = move_toward(self.gap_eased, target_gap, dt * gap_rate);
        }

        // Evaluate keyword triggers and ignition for the active effect line.
        if let Some(active) = &mut self.active {
            let mut any_sung = false;
            for &gi in &active.matched_groups {
                let (w_start, _) = active.group_times[gi];
                let sung = active.line_synced || song_t >= w_start;
                if sung {
                    any_sung = true;
                    if active.ignited_at.is_none() {
                        active.ignited_at = Some(song_t);
                    }
                    if playing && !reduced_motion && self.gate.try_fire(active.line_index, gi) {
                        self.pending_bursts.push(gi);
                    }
                }
            }
            let target_ignite = if any_sung { 1.0 } else { 0.0 };
            if reduced_motion {
                self.motif_ignite = target_ignite;
            } else {
                let rate = if target_ignite > self.motif_ignite { 1.0 / 0.22 } else { 1.0 / 0.20 };
                self.motif_ignite = move_toward(self.motif_ignite, target_ignite, dt * rate);
            }
            if playing && !reduced_motion && any_sung {
                self.ambient_accum += dt;
            }
        } else {
            self.motif_ignite = if reduced_motion { 0.0 } else { move_toward(self.motif_ignite, 0.0, dt * 5.0) };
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
        let selected = select_line_effect(&texts);

        let chosen = if is_new_line {
            let cand = selected.as_ref().map(|(k, _)| *k);
            let same_line_seek = seek_t.is_some()
                && self.pre_seek_active.take().is_some_and(|(prev_line, prev_kind)| prev_line == line_idx && cand == Some(prev_kind));
            let (picked, reason) = if same_line_seek {
                (cand, "")
            } else {
                self.cooldown.decide_with_reason(cand, song_t, self.bypass_cooldown)
            };
            #[cfg(debug_assertions)]
            log_transition(
                line_idx,
                song_t,
                selected.as_ref().and_then(|(k, idxs)| idxs.first().map(|&gi| (*k, groups[gi].text))),
                picked.is_some(),
                reason,
            );
            let _ = reason;
            picked
        } else {
            // Wrapped to a subsequent row of the same line: keep active effect only if
            // this row also contains keywords of the already-chosen kind.
            self.active.as_ref().map(|a| a.kind).filter(|k| selected.as_ref().is_some_and(|(sk, _)| sk == k))
        };

        let Some(kind) = chosen else {
            self.active = None;
            return;
        };
        let matched_groups = match selected {
            Some((k, idxs)) if k == kind => idxs,
            _ => {
                self.active = None;
                return;
            }
        };

        let rush_groups: Vec<usize> = if kind == EffectKind::Wave {
            matched_groups
                .iter()
                .copied()
                .filter(|&gi| matches!(normalize_word(groups[gi].text).as_str(), "rush" | "rushes" | "rushing" | "rushed"))
                .collect()
        } else {
            Vec::new()
        };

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

        // Compute split gap scaled to the active bar height for the 18 centerpiece effects.
        let planned_bar_h = self.last_bar_rect.map_or(38.0, |r| r.height());
        let group_widths: Vec<f32> = groups.iter().map(|g| g.width).collect();
        let space_w = estimate_space_width(groups);
        let gap_plan = if kind.uses_split_gap() {
            let (desired_gap, min_gap) = split_gap_bounds(planned_bar_h);
            plan_split_gap(&group_widths, space_w, bar_width, desired_gap, min_gap)
        } else {
            SplitGapPlan { split_index: None, gap_width: 0.0, offsets: vec![0.0; groups.len()], gap_center_x: 0.0 }
        };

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

        self.scrim_hue = kind.scrim_hue();
        self.scrim_kind = Some(kind);
        self.motif_ignite = 0.0;
        self.ambient_accum = 0.0;
        // Snap gap back to 0 when transitioning onto a fresh split line so it eases open cleanly.
        if is_new_line {
            self.gap_eased = 0.0;
        }
        self.active = Some(ActiveLineFx {
            line_index: line_idx,
            kind,
            line_synced,
            matched_groups,
            skipped_groups,
            rush_groups,
            word_to_group,
            group_times,
            group_chars,
            group_widths,
            space_w,
            bar_width,
            planned_bar_h,
            gap_plan,
            keyword_rects: vec![None; groups.len()],
            ignited_at: None,
            row_bounds: None,
            gap_screen_center: None,
        });
    }

    /// Computes the per-word visual override for token index `word_idx` on the active line.
    /// Returns `None` if no effect is active on this line.
    pub fn word_override(&self, word_idx: usize, song_t: f64) -> Option<WordOverride> {
        let active = self.active.as_ref()?;
        let gi = active.word_to_group.get(word_idx).copied().flatten()?;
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
                    lit_color: Some(Color32::from_rgb(255, 248, 252)),
                    grad_bottom: Some(Color32::from_rgb(255, 162, 206)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 174, 214), 5.6, 0.56, tag)),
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
                let tint = theme::lerp_color(Color32::from_rgb(255, 226, 152), Color32::from_rgb(255, 250, 232), env);
                WordOverride {
                    gap_dx: gap_dx + jx,
                    glyph_pop: (!self.reduced_motion).then_some((elapsed, 3.6)),
                    lit_color: Some(tint),
                    grad_bottom: Some(Color32::from_rgb(255, 168, 56)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 134, 24), 7.4 + 2.8 * env, (0.72 + 0.24 * env).min(1.0), tag)),
                    ..Default::default()
                }
            }
            EffectKind::Speed => {
                let burst = if self.reduced_motion { 0.0 } else { 1.0 - ease_out_expo((elapsed / 0.45).clamp(0.0, 1.0)) };
                let skew = 0.22 + 0.08 * burst;
                WordOverride {
                    gap_dx,
                    skew_tan: skew,
                    smear_alpha: if self.reduced_motion { 0.0 } else { 1.25 },
                    smear_color: Some(Color32::from_rgb(255, 108, 58)),
                    lit_color: Some(Color32::from_rgb(236, 252, 255)),
                    grad_bottom: Some(Color32::from_rgb(255, 178, 128)),
                    alpha_mul: 1.0,
                    glow: Some((Color32::from_rgb(255, 84, 48), 7.2 + 1.6 * burst, 0.76, tag)),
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
        if let Some(active) = &mut self.active {
            active.keyword_rects.fill(None);
            active.row_bounds = None;
            active.gap_screen_center = None;
        }
    }

    /// Records a rendered token's screen rect during `paint_words`.
    pub fn record_word_rect(&mut self, word_idx: usize, screen_rect: Rect) {
        let Some(active) = &mut self.active else { return };
        let Some(gi) = active.word_to_group.get(word_idx).copied().flatten() else { return };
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

    /// Records the gap center position in screen space from `paint_words`.
    pub fn record_gap_center(&mut self, content_to_screen: impl Fn(Pos2) -> Pos2, row_center_y: f32) {
        let Some(active) = &mut self.active else { return };
        if active.gap_plan.split_index.is_some() {
            let gx = active.gap_plan.gap_center_x;
            active.gap_screen_center = Some(content_to_screen(pos2(gx, row_center_y)));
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
        let mid = theme::with_alpha(wash, 0.38 * a);
        let edge = Color32::TRANSPARENT;
        // Horizontally & vertically feathered 3-band strip scaled to bar height (no pill border).
        let feather = (bar.width() * 0.08).clamp(14.0, 30.0);
        let v_feather = (bar.height() * 0.14).clamp(4.0, 9.0);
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
        if self.hidden || (self.scrim_alpha <= 0.004 && self.active.is_none()) {
            return Shape::Noop;
        }
        let a = ease_out_cubic(self.scrim_alpha);
        let mut shapes = Vec::new();
        let feather = (bar.width() * 0.08).clamp(12.0, 26.0);
        let xs = [bar.left(), bar.left() + feather, bar.right() - feather, bar.right()];
        let edge = Color32::TRANSPARENT;

        // Full-bar atmospheric layers behind text.
        if matches!(self.scrim_kind, Some(EffectKind::Rain | EffectKind::Ghost)) {
            let mist_top = bar.center().y;
            let mist_col = if self.scrim_kind == Some(EffectKind::Rain) {
                theme::with_alpha(Color32::from_rgb(112, 174, 226), 0.16 * a)
            } else {
                let creep = if self.reduced_motion { 1.0 } else { 0.85 + 0.15 * (self.phase * 1.4).sin() };
                theme::with_alpha(Color32::from_rgb(168, 182, 204), 0.17 * a * creep)
            };
            let mut mist = Mesh::default();
            let my = [mist_top, bar.bottom() - 3.0, bar.bottom()];
            for (yi, &y) in my.iter().enumerate() {
                let vy = if yi == 1 { 1.0 } else { 0.0 };
                for (xi, &x) in xs.iter().enumerate() {
                    let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
                    mist.colored_vertex(pos2(x, y), if vx * vy > 0.0 { mist_col } else { edge });
                }
            }
            for yi in 0..2u32 {
                for xi in 0..3u32 {
                    let i0 = yi * 4 + xi;
                    let i1 = i0 + 1;
                    let i2 = i0 + 4;
                    let i3 = i2 + 1;
                    mist.add_triangle(i0, i1, i3);
                    mist.add_triangle(i0, i3, i2);
                }
            }
            shapes.push(Shape::mesh(mist));
        }

        match self.scrim_kind {
            Some(EffectKind::Aurora) => paint_aurora_curtains(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Smoke) => paint_smoke_haze_band(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sunset) => paint_sunset_scrim(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Party) => paint_party_spotlights(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Speed) => {
                let cy = bar.bottom() - 3.5;
                let cx = bar.center().x;
                let hw = bar.width() * 0.44;
                shapes.push(radial_glow_shape(pos2(cx, cy), hw, 5.0, theme::with_alpha(Color32::from_rgb(255, 62, 38), 0.24 * a), Color32::TRANSPARENT, 24));
                shapes.push(radial_glow_shape(pos2(cx + hw * 0.15, cy), hw * 0.55, 2.5, glow_color(Color32::from_rgb(255, 168, 72), 0.24 * a), Color32::TRANSPARENT, 20));
            }
            Some(EffectKind::Code) => paint_code_rain_mid_back(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Velvet) => paint_velvet_ribbon_mid_back(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sandstorm) => paint_sandstorm_strata_mid_back(&mut shapes, bar, a, self.phase, self.reduced_motion),
            Some(EffectKind::Sleep) => {
                let c = bar.center();
                let hw = bar.width() * 0.44;
                shapes.push(radial_glow_shape(c, hw, bar.height() * 0.62, theme::with_alpha(Color32::from_rgb(72, 74, 146), 0.24 * a), Color32::TRANSPARENT, 26));
                shapes.push(radial_glow_shape(c + vec2(0.0, 2.0), hw * 0.45, bar.height() * 0.42, glow_color(Color32::from_rgb(255, 212, 146), 0.14 * a), Color32::TRANSPARENT, 20));
            }
            _ => {}
        }

        if let Some(active) = &self.active {
            let ignite = ease_out_cubic(self.motif_ignite);
            let gap_open = ease_out_cubic(self.gap_eased);
            let phase = self.phase;
            let reduced = self.reduced_motion;

            // Pre-word anticipation gather bloom (-0.08 s..0.00 s) on non-skipped word-synced keywords.
            if !active.line_synced && !reduced {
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
            if active.matched_groups.len() >= 2 && !reduced {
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

            // Behind-glyph bar ribbons & motif atmospheric backings.
            if ignite > 0.01 {
                match active.kind {
                    EffectKind::Wave => {
                        let base_y = active.row_bounds.map_or(bar.bottom() - 4.0, |(_, _, b, _, _)| b + 2.5);
                        paint_wave_mid_back(&mut shapes, bar, base_y, ignite, phase, reduced);
                    }
                    EffectKind::Wind => {
                        paint_wind_mid_back(&mut shapes, bar, ignite, phase, reduced);
                    }
                    EffectKind::Speed => {
                        paint_speed_mid_back(&mut shapes, bar, ignite, phase, reduced);
                    }
                    _ => {}
                }

                // Gap-centered smooth radial backings (behind glyphs, scaled to bar height).
                if let Some(gc) = active.gap_screen_center
                    && gap_open > 0.04
                {
                    let bs = bar_scale(bar.height());
                    let max_ry = bar.height() * 0.48;
                    match active.kind {
                        EffectKind::Sun => {
                            paint_sun_mid_back(&mut shapes, gc, bar, gap_open, ignite, phase, reduced);
                        }
                        EffectKind::Heart => {
                            let beat = if reduced { 0.35 } else { heartbeat_pulse(phase) };
                            let r = ((16.5 + 3.0 * beat) * bs * gap_open).min(max_ry * 1.15);
                            shapes.push(radial_glow_shape(gc, r * 1.4, r * 1.05, theme::with_alpha(Color32::from_rgb(255, 86, 148), (0.24 + 0.14 * beat) * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, r * 0.72, r * 0.62, glow_color(Color32::from_rgb(255, 146, 192), (0.22 + 0.14 * beat) * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::World => {
                            let breathe = if reduced { 1.0 } else { 1.0 + 0.05 * (phase * 2.6).sin() };
                            let r = (10.5 * bs * gap_open * breathe).min(bar.height() * 0.44);
                            shapes.push(radial_glow_shape(gc, r * 2.1, r * 1.35, theme::with_alpha(Color32::from_rgb(66, 168, 255), 0.24 * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, r * 1.15, r * 0.95, glow_color(Color32::from_rgb(132, 212, 255), 0.30 * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Moon => {
                            let r = (9.5 * bs * gap_open).min(bar.height() * 0.42);
                            shapes.push(radial_glow_shape(gc, r * 2.2, r * 1.35, theme::with_alpha(Color32::from_rgb(142, 134, 236), 0.20 * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, r * 1.25, r * 1.05, glow_color(Color32::from_rgb(206, 200, 255), 0.26 * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Crown => {
                            let ry = (14.5 * bs * gap_open).min(max_ry);
                            shapes.push(radial_glow_shape(gc, 20.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(245, 174, 46), 0.24 * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 11.0 * bs * gap_open, ry * 0.65, glow_color(Color32::from_rgb(255, 224, 136), 0.28 * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Time => {
                            let breathe = if reduced { 0.7 } else { 0.72 + 0.28 * (phase * 2.4).sin() };
                            let ry = (15.0 * bs * gap_open).min(max_ry);
                            shapes.push(radial_glow_shape(gc, 22.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(232, 174, 72), 0.22 * ignite * breathe), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 12.0 * bs * gap_open, ry * 0.66, glow_color(Color32::from_rgb(252, 220, 136), 0.24 * ignite * breathe), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Bloom => {
                            let ry = (18.0 * bs).min(max_ry);
                            shapes.push(radial_glow_shape(gc + vec2(0.0, 2.0), 54.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(255, 152, 194), 0.22 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 26.0 * bs * gap_open, ry * 0.66, glow_color(Color32::from_rgb(255, 220, 232), 0.20 * a * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Galaxy => {
                            let ry = (17.0 * bs).min(max_ry);
                            shapes.push(radial_glow_shape(gc + vec2(-18.0 * bs, -1.0), 52.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(104, 72, 220), 0.24 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc + vec2(18.0 * bs, 1.0), 48.0 * bs * gap_open, ry * 0.94, theme::with_alpha(Color32::from_rgb(196, 86, 224), 0.18 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc + vec2(6.0 * bs, -2.0), 34.0 * bs * gap_open, ry * 0.72, glow_color(Color32::from_rgb(82, 212, 246), 0.18 * a * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Halo => {
                            paint_halo_shafts(&mut shapes, gc, bar, a * ignite * gap_open, phase, reduced);
                        }
                        EffectKind::Arcane => {
                            let ry = (18.0 * bs).min(max_ry);
                            shapes.push(radial_glow_shape(gc, 52.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(118, 56, 214), 0.26 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 26.0 * bs * gap_open, ry * 0.65, glow_color(Color32::from_rgb(206, 126, 255), 0.22 * a * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Portal => {
                            let ry = (16.0 * bs).min(max_ry);
                            let rot = if reduced { 0.0 } else { phase * 1.4 };
                            let off = vec2(rot.cos() * 8.0 * bs, rot.sin() * 2.5 * bs);
                            shapes.push(radial_glow_shape(gc + off, 46.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(56, 214, 255), 0.22 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc - off, 44.0 * bs * gap_open, ry * 0.94, theme::with_alpha(Color32::from_rgb(148, 72, 255), 0.24 * a * ignite), Color32::TRANSPARENT, 24));
                        }
                        EffectKind::Blackhole => {
                            paint_blackhole_mid_back(&mut shapes, gc, bar.height(), gap_open, ignite, phase, reduced);
                        }
                        EffectKind::Phoenix => {
                            paint_phoenix_wings_mid_back(&mut shapes, gc, bar.height(), gap_open, ignite, phase, reduced);
                        }
                        EffectKind::Firework => {
                            let elapsed_fw = active.ignited_at.map_or(0.3, |t0| (self.last_song_t - t0).max(0.0) as f32);
                            paint_firework_mid_back(&mut shapes, gc, bar, gap_open, ignite, elapsed_fw, reduced);
                        }
                        EffectKind::Butterfly => {
                            paint_butterfly_wings_mid_back(&mut shapes, gc, bar.height(), gap_open, ignite, phase, reduced);
                        }
                        EffectKind::Vinyl => {
                            let ry = (15.0 * bs).min(max_ry);
                            shapes.push(radial_glow_shape(gc, 24.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(218, 126, 98), 0.26 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 12.0 * bs * gap_open, ry * 0.62, glow_color(Color32::from_rgb(255, 214, 154), 0.24 * a * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Compass => {
                            let ry = (15.0 * bs).min(max_ry);
                            shapes.push(radial_glow_shape(gc, 24.0 * bs * gap_open, ry, theme::with_alpha(Color32::from_rgb(228, 178, 86), 0.24 * a * ignite), Color32::TRANSPARENT, 24));
                            shapes.push(radial_glow_shape(gc, 11.0 * bs * gap_open, ry * 0.62, glow_color(Color32::from_rgb(255, 232, 158), 0.22 * a * ignite), Color32::TRANSPARENT, 20));
                        }
                        EffectKind::Euphoria => {
                            paint_euphoria_mid_back(&mut shapes, gc, bar, gap_open, ignite, phase, reduced);
                        }
                        _ => {}
                    }
                }

                // Per-keyword behind-glyph environmental anchors & shockwave fills.
                for &gi in &active.matched_groups {
                    let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                    let (w_start, _) = active.group_times[gi];
                    if !active.line_synced && self.last_song_t < w_start {
                        continue;
                    }
                    let elapsed = if active.line_synced { 0.3 } else { (self.last_song_t - w_start).max(0.0) as f32 };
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
                            shapes.push(radial_glow_shape(c, rx * 0.88, 8.8, theme::with_alpha(Color32::from_rgb(66, 48, 168), 0.24 * ignite), Color32::TRANSPARENT, 20));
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
                            let base_y = (kw_rect.bottom() + 2.0).min(bar.bottom() - 1.5);
                            let c = pos2(kw_rect.center().x, base_y - 3.0);
                            shapes.push(radial_glow_shape(c, (kw_rect.width() * 0.78).max(26.0) * (1.0 + 0.35 * hit), 11.0 + 4.5 * hit, glow_color(Color32::from_rgb(255, 138, 28), (0.18 + 0.26 * hit) * ignite), Color32::TRANSPARENT, 24));
                            // Flanking symmetric mini equalizer bars along the scrim baseline.
                            let bars_n = 5usize;
                            for side in [-1.0f32, 1.0] {
                                for bi in 0..bars_n {
                                    let x = if side < 0.0 {
                                        kw_rect.left() - 6.0 - bi as f32 * 4.5
                                    } else {
                                        kw_rect.right() + 6.0 + bi as f32 * 4.5
                                    };
                                    if x < bar.left() + 6.0 || x > bar.right() - 18.0 {
                                        continue;
                                    }
                                    let falloff = 1.0 - bi as f32 / (bars_n as f32 + 0.8);
                                    let osc = if reduced {
                                        0.65
                                    } else {
                                        0.35 + 0.65 * (phase * 11.0 + bi as f32 * 1.15).sin().abs()
                                    };
                                    let h = (2.5 + 11.5 * falloff * (0.28 + 0.72 * hit) * osc).min(bar.height() * 0.48);
                                    let rect = Rect::from_min_max(pos2(x - 1.2, base_y - h), pos2(x + 1.2, base_y));
                                    let col = theme::lerp_color(Color32::from_rgb(255, 136, 28), Color32::from_rgb(255, 232, 136), falloff);
                                    shapes.push(Shape::rect_filled(rect, 1.0, theme::with_alpha(col, (0.38 + 0.36 * hit) * ignite)));
                                }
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
                            paint_mercury_wave_mid_back(&mut shapes, kw_rect, bar, ignite, phase, reduced);
                        }
                        EffectKind::Code => {
                            // Horizontal phosphor scan-bar sweeping cleanly across the word.
                            let scan_u = if reduced { 0.5 } else { (phase * 1.4 + gi as f32 * 0.31).fract() };
                            let y = kw_rect.top() + kw_rect.height() * scan_u;
                            let pts = [pos2(kw_rect.left() - 6.0, y), pos2(kw_rect.center().x, y), pos2(kw_rect.right() + 6.0, y)];
                            shapes.push(feathered_ribbon_shape(&pts, |_| 2.0, glow_color(Color32::from_rgb(104, 255, 178), 0.42 * ignite), Color32::TRANSPARENT));
                        }
                        EffectKind::Forest => {
                            paint_forest_vines_mid_back(&mut shapes, kw_rect, bar, elapsed, ignite, phase, reduced);
                        }
                        EffectKind::Ink => {
                            paint_ink_brush_mid_back(&mut shapes, kw_rect, elapsed, ignite, gi, reduced);
                        }
                        _ => {}
                    }
                }
            }
        }
        let _ = painter;
        if shapes.is_empty() { Shape::Noop } else { Shape::Vec(shapes) }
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
        if let Some(active) = &mut self.active
            && active.kind.uses_split_gap()
            && (bar.height() - active.planned_bar_h).abs() > 1.5
        {
            active.planned_bar_h = bar.height();
            let (desired_gap, min_gap) = split_gap_bounds(bar.height());
            active.gap_plan = plan_split_gap(&active.group_widths, active.space_w, active.bar_width, desired_gap, min_gap);
        }
        let clipped = painter.with_clip_rect(fx_clip.intersect(painter.clip_rect()));

        // Drain queued one-shot bursts now that keyword screen rects are known.
        if !self.pending_bursts.is_empty() {
            let bursts = std::mem::take(&mut self.pending_bursts);
            for gi in bursts {
                self.spawn_burst(gi, bar);
            }
        }

        // Gentle ambient particle top-up while an effect line is singing (capped by MAX_PARTICLES).
        if self.playing && !self.reduced_motion && self.ambient_accum >= 0.16 {
            self.ambient_accum -= 0.16;
            self.spawn_ambient(bar, fx_clip);
        }

        // Paint effect-specific foreground motifs & lines.
        if let Some(active) = &self.active {
            let ignite = ease_out_cubic(self.motif_ignite);
            let gap_open = ease_out_cubic(self.gap_eased);
            let phase = self.phase;
            let reduced = self.reduced_motion;
            match active.kind {
                EffectKind::Sun => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_sun_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Heart => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_heart_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::World => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_world_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Moon => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_moon_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Crown => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_crown_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Time => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_time_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Bloom => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_bloom_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Galaxy => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_galaxy_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Halo => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_halo_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Arcane => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_arcane_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Portal => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_portal_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Blackhole => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_blackhole_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Phoenix => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_phoenix_core_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Firework => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        let elapsed_fw = active.ignited_at.map_or(0.3, |t0| (self.last_song_t - t0).max(0.0) as f32);
                        paint_firework_motif(&clipped, c, bar.height(), gap_open, ignite, elapsed_fw, reduced);
                    }
                }
                EffectKind::Butterfly => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_butterfly_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Vinyl => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_vinyl_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Compass => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        let elapsed_c = active.ignited_at.map_or(0.6, |t0| (self.last_song_t - t0).max(0.0) as f32);
                        paint_compass_motif(&clipped, c, bar.height(), gap_open, ignite, elapsed_c, reduced);
                    }
                }
                EffectKind::Euphoria => {
                    if let Some(c) = active.gap_screen_center
                        && gap_open > 0.05
                    {
                        paint_euphoria_motif(&clipped, c, bar.height(), gap_open, ignite, phase, reduced);
                    }
                }
                EffectKind::Chains => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        if !active.line_synced && self.last_song_t < w_start {
                            continue;
                        }
                        let elapsed = if active.line_synced { 0.35 } else { (self.last_song_t - w_start).max(0.0) as f32 };
                        paint_chains_baseline(&clipped, kw_rect, fx_clip, elapsed, ignite, reduced);
                    }
                }
                EffectKind::Mercury => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        if !active.line_synced && self.last_song_t < w_start {
                            continue;
                        }
                        paint_mercury_beads(&clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                    }
                }
                EffectKind::Bass => {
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
                            paint_bass_shockwaves(&clipped, kw_rect, fx_clip, elapsed, reduced);
                        }
                    }
                }
                EffectKind::Slash => {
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
                            paint_slash_arc(&clipped, kw_rect, elapsed, gi, reduced);
                        }
                    }
                }
                EffectKind::Wave | EffectKind::Wind | EffectKind::Speed => {}
                EffectKind::Shatter => {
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
                            paint_shatter_fractures(&clipped, kw_rect, fx_clip, elapsed, gi, reduced);
                        }
                    }
                }
                EffectKind::Abyss => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        if !active.line_synced && self.last_song_t < w_start {
                            continue;
                        }
                        paint_abyss_ripples(&clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                    }
                }
                EffectKind::Lightning => {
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
                            paint_lightning_arc(&clipped, kw_rect, fx_clip, elapsed, gi, reduced);
                        }
                    }
                }
                EffectKind::Glitch => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        if !active.line_synced && self.last_song_t < w_start {
                            continue;
                        }
                        let elapsed = if active.line_synced { 0.35 } else { (self.last_song_t - w_start).max(0.0) as f32 };
                        paint_glitch_scanlines(&clipped, kw_rect, elapsed, phase, gi, ignite, reduced);
                    }
                }
                EffectKind::Crimson => {
                    for &gi in &active.matched_groups {
                        let Some(kw_rect) = active.keyword_rects.get(gi).copied().flatten() else { continue };
                        let (w_start, _) = active.group_times[gi];
                        if !active.line_synced && self.last_song_t < w_start {
                            continue;
                        }
                        paint_crimson_beads(&clipped, kw_rect, fx_clip, phase, gi, ignite, reduced);
                    }
                }
                EffectKind::Stars
                | EffectKind::Disintegrate
                | EffectKind::Float
                | EffectKind::Fire
                | EffectKind::Rain
                | EffectKind::Snow
                | EffectKind::Aurora
                | EffectKind::Ghost
                | EffectKind::Smoke
                | EffectKind::Fortune
                | EffectKind::Sunset
                | EffectKind::City
                | EffectKind::Toxic
                | EffectKind::Party
                | EffectKind::Code
                | EffectKind::Forest
                | EffectKind::Ink
                | EffectKind::Velvet
                | EffectKind::Sandstorm
                | EffectKind::Sleep => {}
            }
        }

        // Rain / Toxic: morph landing raindrops into baseline ripples and rising acid bubbles
        // into popping splash rings in-place (zero extra particle slots consumed).
        if self.playing && !self.reduced_motion {
            let base_y = self
                .active
                .as_ref()
                .and_then(|a| a.row_bounds)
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

        // Paint live particles with smooth fade near top/bottom clip edges (`>= 6 px` always).
        let fade_band = (6.0 + (bar.height() - 38.0).max(0.0) * 0.10).clamp(6.0, 8.6);
        for p in self.particles.items() {
            let life_t = (p.age / p.life.max(0.001)).clamp(0.0, 1.0);
            let env = if life_t < 0.15 { life_t / 0.15 } else { 1.0 - (life_t - 0.15) / 0.85 };
            let twinkle = if p.twinkle > 0.0 {
                let s = (p.age * p.twinkle + p.phase).sin();
                0.35 + 0.65 * s * s
            } else {
                1.0
            };
            let top_fade = ((p.pos.y - fx_clip.top()) / fade_band).clamp(0.0, 1.0);
            let bot_fade = ((fx_clip.bottom() - p.pos.y) / fade_band).clamp(0.0, 1.0);
            let alpha = (env * twinkle * top_fade * bot_fade).clamp(0.0, 1.0);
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
                    let width = (0.72 + (p.size - 4.0) * 0.08).clamp(0.75, 1.35);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.11, width, col, Color32::TRANSPARENT);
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
                    let cool = theme::lerp_color(Color32::from_rgb(255, 246, 198), Color32::from_rgb(228, 108, 22), life_t);
                    draw_velocity_streak(&clipped, p.pos, p.vel, 0.12, 1.5, cool.gamma_multiply(alpha), Color32::TRANSPARENT);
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
                    let r = p.size * (0.85 + 0.45 * life_t);
                    draw_radial_glow_mesh(&clipped, p.pos, r * 1.25, r * 1.25, col.gamma_multiply(0.22), Color32::TRANSPARENT, 12);
                    clipped.circle_stroke(p.pos, r, Stroke::new(1.05, col.gamma_multiply(0.92)));
                    clipped.circle_filled(p.pos + vec2(-r * 0.32, -r * 0.32), (r * 0.24).max(0.55), Color32::WHITE.gamma_multiply(alpha * 0.72));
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

    fn spawn_burst(&mut self, gi: usize, bar: Rect) {
        let Some(active) = &self.active else { return };
        let kind = active.kind;
        let kw_rect = active.keyword_rects.get(gi).copied().flatten().unwrap_or_else(|| Rect::from_center_size(bar.center(), vec2(48.0, 18.0)));
        let gap_c = active.gap_screen_center.unwrap_or_else(|| kw_rect.center());

        match kind {
            EffectKind::Sun => {
                for _ in 0..16 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(10.0, 28.0);
                    let origin = if self.particles.next_f32() < 0.6 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(4.0, 12.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.65 - 4.0),
                        accel: vec2(0.0, -3.0),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.35),
                        size: self.particles.range(2.2, 4.4),
                        color: Color32::from_rgb(255, 224, 128),
                        shape: if self.particles.next_f32() < 0.55 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 7.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wave => {
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left() - 12.0, kw_rect.right() + 16.0);
                    let y = kw_rect.bottom() + self.particles.range(-2.0, 4.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-10.0, 18.0), self.particles.range(4.0, 14.0)),
                        accel: vec2(0.0, 8.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(1.1, 2.2),
                        color: Color32::from_rgb(156, 244, 255),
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
                    let x = self.particles.range(bar.left() + 6.0, bar.right() - 28.0);
                    let y = self.particles.range(bar.top() - 5.0, bar.bottom() + 5.0);
                    let warm = self.particles.next_f32() < 0.55;
                    let color = if warm { Color32::from_rgb(255, 240, 184) } else { Color32::from_rgb(240, 246, 255) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-4.0, 2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 2.1),
                        size: self.particles.range(2.6, 5.4),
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
                for i in 0..15 {
                    let from_gap = i % 3 != 0;
                    let origin = if from_gap { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(self.particles.range(-10.0, 10.0), self.particles.range(-24.0, -11.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: self.particles.range(2.6, 4.4),
                        color: Color32::from_rgb(255, 138, 184),
                        shape: if i % 2 == 0 { ParticleShape::Heart } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Disintegrate => {
                for _ in 0..22 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let y = self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-10.0, 16.0), self.particles.range(6.0, 20.0)),
                        accel: vec2(self.particles.range(-4.0, 6.0), 10.0),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.4),
                        size: self.particles.range(0.9, 1.9),
                        color: Color32::from_rgb(220, 226, 238),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Float => {
                for _ in 0..10 {
                    let x = self.particles.range(kw_rect.left() - 4.0, kw_rect.right() + 4.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-12.0, -4.0)),
                        accel: vec2(0.0, -2.0),
                        age: 0.0,
                        life: self.particles.range(0.8, 1.4),
                        size: self.particles.range(1.2, 2.4),
                        color: Color32::from_rgb(255, 204, 232),
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::World => {
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(6.0, 18.0);
                    let origin = if self.particles.next_f32() < 0.55 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 13.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.6),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.8, 1.45),
                        size: self.particles.range(1.4, 3.0),
                        color: Color32::from_rgb(154, 218, 255),
                        shape: if self.particles.next_f32() < 0.45 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Fire => {
                for _ in 0..20 {
                    let x = self.particles.range(kw_rect.left() - 3.0, kw_rect.right() + 3.0);
                    let y = self.particles.range(kw_rect.center().y, kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-9.0, 9.0), self.particles.range(-30.0, -14.0)),
                        accel: vec2(0.0, -7.0),
                        age: 0.0,
                        life: self.particles.range(0.68, 1.3),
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
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(22.0, 48.0);
                    let p = Particle {
                        pos: kw_rect.center() + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.28, 0.58),
                        size: self.particles.range(1.4, 2.8),
                        color: if self.particles.next_f32() < 0.5 { Color32::from_rgb(232, 250, 255) } else { Color32::from_rgb(108, 224, 255) },
                        shape: if self.particles.next_f32() < 0.45 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 14.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Rain => {
                for i in 0..22 {
                    let layer = i % 3;
                    let (speed_y, len, alpha) = match layer {
                        0 => (self.particles.range(46.0, 58.0), self.particles.range(4.2, 5.6), 0.38),
                        1 => (self.particles.range(64.0, 78.0), self.particles.range(6.0, 7.8), 0.65),
                        _ => (self.particles.range(84.0, 102.0), self.particles.range(8.2, 10.4), 0.90),
                    };
                    let x = self.particles.range(bar.left() + 6.0, bar.right() - 20.0);
                    let y = self.particles.range(bar.top() - 7.0, bar.center().y);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(-speed_y * 0.28, speed_y),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.45, 0.80),
                        size: len,
                        color: theme::with_alpha(Color32::from_rgb(172, 216, 248), alpha),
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
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 24.0);
                    let y = self.particles.range(bar.top() - 7.0, bar.center().y + 4.0);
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
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(4.0, 12.0);
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 13.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55 - 1.5),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: self.particles.range(1.2, 2.4),
                        color: Color32::from_rgb(218, 212, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 4.0,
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
                for _ in 0..14 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(5.0, 15.0);
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(5.0, 12.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.55 - 3.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.5),
                        size: self.particles.range(2.2, 4.0),
                        color: Color32::from_rgb(252, 232, 168),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Aurora => {
                for i in 0..16 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 24.0);
                    let y = self.particles.range(bar.center().y, bar.bottom() + 2.0);
                    let c = aurora_palette((i as f32 / 16.0 + self.particles.next_f32() * 0.12).rem_euclid(1.0));
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-13.0, -6.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.3, 2.2),
                        size: self.particles.range(1.6, 3.8),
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
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left() - 8.0, kw_rect.right() + 8.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(3.0, 14.0), self.particles.range(-12.0, -3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: self.particles.range(3.2, 5.8),
                        color: Color32::from_rgb(206, 218, 234),
                        shape: ParticleShape::WispyMist,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 1.8,
                        sway: 6.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wind => {
                for i in 0..18 {
                    let is_fleck = i % 3 != 0;
                    let x = self.particles.range(bar.left() + 4.0, bar.center().x + 24.0);
                    let y = self.particles.range(bar.top() - 3.0, bar.bottom() + 3.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(48.0, 88.0), self.particles.range(-6.0, 6.0)),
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
                for _ in 0..16 {
                    let origin = if self.particles.next_f32() < 0.72 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-9.0, 9.0), self.particles.range(-7.0, 2.0)),
                        vel: vec2(self.particles.range(-2.5, 2.5), self.particles.range(8.0, 16.0)),
                        accel: vec2(0.0, 4.0),
                        age: 0.0,
                        life: self.particles.range(0.85, 1.5),
                        size: self.particles.range(0.9, 1.8),
                        color: Color32::from_rgb(248, 222, 152),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 3.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Bloom => {
                for _ in 0..16 {
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let warm = self.particles.next_f32() < 0.45;
                    let color = if warm { Color32::from_rgb(255, 228, 234) } else { Color32::from_rgb(255, 166, 204) };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-5.0, 4.0)),
                        vel: vec2(self.particles.range(-8.0, 14.0), self.particles.range(8.0, 16.0)),
                        accel: vec2(0.0, 3.0),
                        age: 0.0,
                        life: self.particles.range(1.05, 1.85),
                        size: self.particles.range(2.2, 3.8),
                        color,
                        shape: ParticleShape::Petal,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: self.particles.range(14.0, 22.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Abyss => {
                for _ in 0..18 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.top() + 2.0, kw_rect.bottom() + 2.0);
                    let silver = self.particles.next_f32() < 0.35;
                    let color = if silver { Color32::from_rgb(196, 204, 236) } else { Color32::from_rgb(122, 108, 236) };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(6.0, 13.0)),
                        accel: vec2(0.0, 18.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: self.particles.range(1.0, 2.0),
                        color,
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 0.0,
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
                for _ in 0..20 {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let spd = self.particles.range(52.0, 118.0);
                    let p = Particle {
                        pos: origin + vec2(ang.cos(), ang.sin()) * self.particles.range(2.0, 7.0),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.52),
                        accel: vec2(-ang.cos() * spd * 1.1, -ang.sin() * spd * 0.55),
                        age: 0.0,
                        life: self.particles.range(0.32, 0.58),
                        size: self.particles.range(6.0, 11.5),
                        color: Color32::from_rgb(255, 214, 112),
                        shape: ParticleShape::BassDash,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Speed => {
                for i in 0usize..20 {
                    let x = self.particles.range(kw_rect.left() - 10.0, bar.right() - 16.0);
                    let y = self.particles.range(bar.top() - 4.0, bar.bottom() + 4.0);
                    let warm = i.is_multiple_of(3);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-230.0, -130.0), self.particles.range(-3.0, 3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.32, 0.62),
                        size: self.particles.range(10.0, 19.0),
                        color: if warm { Color32::from_rgb(255, 118, 68) } else { Color32::from_rgb(174, 244, 255) },
                        shape: ParticleShape::SpeedNeedle,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Slash => {
                // Burst sharp directional needle sparks perpendicular to the diagonal slash.
                let slash_dir = vec2(1.0, -0.34).normalized();
                let perp = vec2(-slash_dir.y, slash_dir.x);
                for i in 0usize..18 {
                    let t = self.particles.range(-0.55, 0.55);
                    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let origin = kw_rect.center() + slash_dir * (kw_rect.width().max(26.0) * t);
                    let spd = self.particles.range(48.0, 108.0);
                    let spread = self.particles.range(-0.45, 0.45);
                    let vdir = (perp * side + slash_dir * spread).normalized();
                    let p = Particle {
                        pos: origin,
                        vel: vdir * spd,
                        accel: vec2(0.0, 62.0),
                        age: 0.0,
                        life: self.particles.range(0.28, 0.54),
                        size: self.particles.range(5.0, 9.5),
                        color: if i % 3 == 0 { Color32::from_rgb(248, 178, 255) } else { Color32::from_rgb(186, 244, 255) },
                        shape: ParticleShape::SlashSpark,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Smoke => {
                for _ in 0..16 {
                    let x = self.particles.range(kw_rect.left() - 8.0, kw_rect.right() + 8.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(4.0, 14.0), self.particles.range(-10.0, -4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.1, 1.85),
                        size: self.particles.range(4.2, 7.0),
                        color: Color32::from_rgb(208, 202, 226),
                        shape: ParticleShape::SmokePlume,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: self.particles.range(6.0, 12.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Fortune => {
                for i in 0usize..18 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.top() - 2.0, kw_rect.bottom());
                    let is_glint = i % 4 == 0;
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-18.0, 18.0), self.particles.range(-26.0, -10.0)),
                        accel: vec2(0.0, 42.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: if is_glint { self.particles.range(2.6, 4.2) } else { self.particles.range(2.6, 3.8) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 224, 108) } else { Color32::from_rgb(246, 188, 56) },
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::CoinQuad },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 8.0 } else { 0.0 },
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Halo => {
                for i in 0usize..18 {
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-14.0, 14.0), self.particles.range(-4.0, 6.0)),
                        vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-16.0, -7.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if i % 4 == 0 { self.particles.range(2.2, 3.4) } else { self.particles.range(1.1, 2.1) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 250, 228) } else { Color32::from_rgb(255, 226, 148) },
                        shape: if i % 4 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 5.0,
                        sway: self.particles.range(5.0, 11.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Arcane => {
                for i in 0usize..20 {
                    let ang = (i as f32 / 20.0) * std::f32::consts::TAU + self.particles.range(-0.15, 0.15);
                    let r0 = self.particles.range(5.0, 11.0);
                    let tang = vec2(-ang.sin(), ang.cos());
                    let rad = vec2(ang.cos(), ang.sin());
                    let p = Particle {
                        pos: gap_c + rad * r0,
                        vel: tang * self.particles.range(14.0, 26.0) + rad * self.particles.range(6.0, 14.0) + vec2(0.0, -6.0),
                        accel: vec2(0.0, -5.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.35),
                        size: if i % 3 == 0 { self.particles.range(2.2, 3.4) } else { self.particles.range(1.2, 2.0) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(232, 162, 255) } else { Color32::from_rgb(255, 214, 255) },
                        shape: if i % 3 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 10.0,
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
                for i in 0..18 {
                    let depth = (i % 3) as f32;
                    let size = 1.8 + depth * 1.15;
                    let parallax = 4.0 + depth * 4.5;
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 194, 102),
                        1 => Color32::from_rgb(108, 222, 255),
                        _ => Color32::from_rgb(255, 148, 186),
                    };
                    let p = Particle {
                        pos: pos2(self.particles.range(bar.left() + 8.0, bar.right() - 24.0), self.particles.range(bar.top() - 4.0, bar.bottom() + 4.0)),
                        vel: vec2(parallax, self.particles.range(-2.5, 2.5)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.2, 2.1),
                        size,
                        color,
                        shape: ParticleShape::Bokeh,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.2,
                        sway: 2.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Portal => {
                for i in 0usize..20 {
                    let ang = (i as f32 / 20.0) * std::f32::consts::TAU + self.particles.range(-0.12, 0.12);
                    let r = self.particles.range(14.0, 23.0);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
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
            }
            EffectKind::Toxic => {
                for i in 0usize..16 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.bottom() - 4.0, kw_rect.bottom() + 2.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-24.0, -13.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.25),
                        size: self.particles.range(2.0, 3.6),
                        color: if i.is_multiple_of(2) { Color32::from_rgb(168, 255, 62) } else { Color32::from_rgb(112, 242, 46) },
                        shape: ParticleShape::AcidBubble,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: self.particles.range(7.0, 14.0),
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Party => {
                for i in 0..24 {
                    let is_glint = i % 6 == 0;
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 22.0);
                    let y = self.particles.range(bar.top() - 4.0, bar.center().y);
                    let color = match i % 5 {
                        0 => Color32::from_rgb(255, 96, 198),
                        1 => Color32::from_rgb(76, 236, 255),
                        2 => Color32::from_rgb(255, 218, 76),
                        3 => Color32::from_rgb(148, 255, 118),
                        _ => Color32::from_rgb(198, 134, 255),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-18.0, 18.0), self.particles.range(-22.0, 4.0)),
                        accel: vec2(0.0, 26.0),
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if is_glint { self.particles.range(2.2, 3.6) } else { self.particles.range(2.4, 3.8) },
                        color: if is_glint { Color32::WHITE } else { color },
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Confetti },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 8.5 } else { 0.0 },
                        sway: if is_glint { 0.0 } else { self.particles.range(10.0, 18.0) },
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Blackhole => {
                for i in 0usize..22 {
                    let ang = (i as f32 / 22.0) * std::f32::consts::TAU + self.particles.range(-0.15, 0.15);
                    let r = self.particles.range(16.0, 26.0);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 224, 152),
                        1 => Color32::from_rgb(218, 178, 255),
                        _ => Color32::from_rgb(255, 168, 92),
                    };
                    let p = Particle {
                        pos: gap_c + rad * r,
                        vel: -rad * 30.0 + tang * 40.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(2.2, 4.0),
                        color,
                        shape: ParticleShape::BlackholeStreak,
                        phase: ang,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Phoenix => {
                for i in 0usize..22 {
                    let is_feather = i % 4 == 0;
                    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
                    let origin = gap_c + vec2(side * self.particles.range(4.0, 18.0), self.particles.range(-4.0, 4.0));
                    let p = Particle {
                        pos: origin,
                        vel: vec2(side * self.particles.range(10.0, 28.0), self.particles.range(-28.0, -12.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.70, 1.30),
                        size: if is_feather { self.particles.range(2.6, 3.8) } else { self.particles.range(1.2, 2.2) },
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
                // Two-stage chrysanthemum starburst fitted inside `fx_clip` with secondary crackle pops on expiry.
                for i in 0usize..24 {
                    let ang = (i as f32 / 24.0) * std::f32::consts::TAU + self.particles.range(-0.08, 0.08);
                    let spd = self.particles.range(28.0, 62.0);
                    let color = match i % 4 {
                        0 => Color32::from_rgb(255, 224, 108),
                        1 => Color32::from_rgb(92, 240, 255),
                        2 => Color32::from_rgb(255, 108, 206),
                        _ => Color32::from_rgb(122, 255, 174),
                    };
                    let p = Particle {
                        pos: gap_c,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.56 - 6.0),
                        accel: vec2(-ang.cos() * spd * 0.65, 36.0),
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
                    let origin = if self.particles.next_f32() < 0.65 { gap_c } else { kw_rect.center() };
                    let color = match i % 3 {
                        0 => Color32::from_rgb(138, 244, 238),
                        1 => Color32::from_rgb(222, 198, 255),
                        _ => Color32::from_rgb(255, 196, 224),
                    };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-14.0, 14.0), self.particles.range(-5.0, 5.0)),
                        vel: vec2(self.particles.range(-10.0, 10.0), self.particles.range(-12.0, -3.0)),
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
                for i in 0usize..12 {
                    let is_note = i % 2 == 0;
                    let origin = if self.particles.next_f32() < 0.7 { gap_c } else { kw_rect.center() };
                    let p = Particle {
                        pos: origin + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(self.particles.range(-6.0, 8.0), self.particles.range(-16.0, -8.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.65),
                        size: if is_note { self.particles.range(3.0, 4.2) } else { self.particles.range(1.3, 2.2) },
                        color: if is_note { Color32::from_rgb(255, 222, 178) } else { Color32::from_rgb(244, 174, 138) },
                        shape: if is_note { ParticleShape::Note } else { ParticleShape::Dust },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_note { 0.0 } else { 4.0 },
                        sway: 10.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Compass => {
                for i in 0usize..16 {
                    let ang = (i as f32 / 16.0) * std::f32::consts::TAU;
                    let spd = self.particles.range(14.0, 32.0);
                    let p = Particle {
                        pos: gap_c + vec2(ang.cos(), ang.sin()) * 6.0,
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.65),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.65, 1.15),
                        size: if i % 4 == 0 { self.particles.range(2.4, 3.6) } else { self.particles.range(1.1, 1.9) },
                        color: if i.is_multiple_of(2) { Color32::from_rgb(255, 232, 152) } else { Color32::from_rgb(236, 108, 92) },
                        shape: if i % 4 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Dot },
                        phase: ang,
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Euphoria => {
                for i in 0usize..22 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 22.0);
                    let y = self.particles.range(bar.top() - 2.0, bar.bottom() + 2.0);
                    let color = match i % 3 {
                        0 => Color32::from_rgb(255, 242, 206),
                        1 => Color32::from_rgb(255, 198, 168),
                        _ => Color32::from_rgb(255, 224, 136),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-8.0, 8.0), self.particles.range(-22.0, -9.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.50),
                        size: if i % 2 == 0 { self.particles.range(2.6, 4.2) } else { self.particles.range(1.6, 2.8) },
                        color,
                        shape: if i % 2 == 0 { ParticleShape::Sparkle4 } else { ParticleShape::Bokeh },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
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
                for _ in 0..14 {
                    let x = self.particles.range(kw_rect.left(), kw_rect.right());
                    let p = Particle {
                        pos: pos2(x, kw_rect.bottom()),
                        vel: vec2(self.particles.range(-8.0, 8.0), self.particles.range(8.0, 18.0)),
                        accel: vec2(0.0, 26.0),
                        age: 0.0,
                        life: self.particles.range(0.65, 1.15),
                        size: self.particles.range(1.8, 3.0),
                        color: Color32::from_rgb(232, 240, 252),
                        shape: ParticleShape::Droplet,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Code => {
                for i in 0usize..20 {
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 6.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-18.0, 18.0), self.particles.range(-20.0, 14.0)),
                        accel: vec2(0.0, 18.0),
                        age: 0.0,
                        life: self.particles.range(0.45, 0.85),
                        size: self.particles.range(1.8, 3.2),
                        color: if i % 3 == 0 { Color32::from_rgb(220, 255, 236) } else { Color32::from_rgb(76, 244, 152) },
                        shape: ParticleShape::Pixel,
                        phase: 0.0,
                        twinkle: 10.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Forest => {
                for i in 0usize..20 {
                    let x = self.particles.range(bar.left() + 10.0, bar.right() - 22.0);
                    let y = self.particles.range(bar.top() - 3.0, bar.bottom() + 3.0);
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(-9.0, 4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.2, 2.1),
                        size: self.particles.range(1.4, 2.5),
                        color: if i.is_multiple_of(2) { Color32::from_rgb(212, 255, 118) } else { Color32::from_rgb(118, 242, 142) },
                        shape: ParticleShape::Dot,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: self.particles.range(3.5, 7.0),
                        sway: 10.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Ink => {
                // Outward dark-indigo & gold-rimmed ink-splatter droplets radiating from the brush tip.
                let tip = pos2(kw_rect.right() + 4.0, kw_rect.center().y);
                for i in 0usize..18 {
                    let ang = self.particles.range(-1.2, 1.2);
                    let spd = self.particles.range(28.0, 82.0);
                    let gold = i % 3 == 0;
                    let p = Particle {
                        pos: tip + vec2(self.particles.range(-8.0, 2.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(ang.cos() * spd, ang.sin() * spd * 0.65),
                        accel: vec2(-ang.cos() * spd * 0.9, 24.0),
                        age: 0.0,
                        life: self.particles.range(0.55, 1.05),
                        size: self.particles.range(1.4, 3.2),
                        color: if gold { Color32::from_rgb(242, 200, 96) } else { Color32::from_rgb(22, 24, 40) },
                        shape: ParticleShape::InkSplatter,
                        phase: 0.0,
                        twinkle: if gold { 0.0 } else { 2.0 },
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Velvet => {
                for i in 0usize..24 {
                    let is_glint = i % 3 != 0;
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 22.0);
                    let y = self.particles.range(bar.top() - 4.0, bar.bottom() + 4.0);
                    let color = match i % 4 {
                        0 => Color32::from_rgb(255, 242, 248),
                        1 => Color32::from_rgb(255, 186, 224),
                        2 => Color32::from_rgb(255, 228, 198),
                        _ => Color32::from_rgb(222, 202, 255),
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(-4.0, 4.0), self.particles.range(-7.0, 3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.75),
                        size: if is_glint { self.particles.range(2.2, 4.0) } else { self.particles.range(1.8, 3.4) },
                        color,
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Bokeh },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 8.5 } else { 2.5 },
                        sway: 5.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sandstorm => {
                for i in 0usize..22 {
                    let x = self.particles.range(bar.left() + 4.0, bar.right() - 18.0);
                    let y = self.particles.range(bar.top() - 3.0, bar.bottom() + 3.0);
                    let color = if i.is_multiple_of(2) {
                        Color32::from_rgb(246, 194, 114)
                    } else {
                        Color32::from_rgb(218, 134, 72)
                    };
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(92.0, 158.0), self.particles.range(-16.0, -4.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.40, 0.78),
                        size: self.particles.range(5.0, 9.0),
                        color,
                        shape: ParticleShape::WindFleck,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sleep => {
                for i in 0usize..14 {
                    let is_z = i % 3 == 0;
                    let x = self.particles.range(kw_rect.left() - 6.0, kw_rect.right() + 12.0);
                    let y = self.particles.range(kw_rect.top(), kw_rect.bottom());
                    let p = Particle {
                        pos: pos2(x, y),
                        vel: vec2(self.particles.range(2.0, 7.0), self.particles.range(-12.0, -6.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(1.2, 2.0),
                        size: if is_z { self.particles.range(3.2, 4.6) } else { self.particles.range(1.8, 3.0) },
                        color: if is_z { Color32::from_rgb(232, 228, 255) } else { Color32::from_rgb(255, 224, 178) },
                        shape: if is_z { ParticleShape::SleepZ } else { ParticleShape::Bokeh },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 2.2,
                        sway: 7.0,
                    };
                    self.particles.spawn(p);
                }
            }
        }
    }

    fn spawn_ambient(&mut self, bar: Rect, fx_clip: Rect) {
        let Some(active) = &self.active else { return };
        match active.kind {
            EffectKind::Stars => {
                let x = self.particles.range(bar.left() + 8.0, bar.right() - 28.0);
                let y = self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0);
                let p = Particle {
                    pos: pos2(x, y),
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
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-9.0, 9.0), self.particles.range(-2.0, 3.0)),
                        vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-18.0, -10.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.7, 1.15),
                        size: self.particles.range(2.4, 3.6),
                        color: Color32::from_rgb(255, 134, 182),
                        shape: ParticleShape::Heart,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sun => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * self.particles.range(7.0, 12.0),
                        vel: vec2(ang.cos() * 10.0, ang.sin() * 8.0 - 3.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.65, 1.1),
                        size: self.particles.range(2.0, 3.4),
                        color: Color32::from_rgb(255, 224, 130),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 7.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wave => {
                let x = self.particles.range(bar.left() + 12.0, bar.right() - 28.0);
                let y = bar.bottom() - 3.0;
                let p = Particle {
                    pos: pos2(x, y),
                    vel: vec2(self.particles.range(-4.0, 10.0), self.particles.range(3.0, 8.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.55, 0.9),
                    size: self.particles.range(1.0, 1.8),
                    color: Color32::from_rgb(168, 246, 255),
                    shape: ParticleShape::Dot,
                    phase: 0.0,
                    twinkle: 4.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Fire => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(-25.0, -14.0)),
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
            }
            EffectKind::Rain => {
                for layer in 0..3 {
                    let (speed_y, len, alpha) = match layer {
                        0 => (self.particles.range(48.0, 60.0), self.particles.range(4.4, 5.8), 0.40),
                        1 => (self.particles.range(66.0, 80.0), self.particles.range(6.2, 7.8), 0.66),
                        _ => (self.particles.range(86.0, 102.0), self.particles.range(8.2, 10.2), 0.88),
                    };
                    let x = self.particles.range(bar.left() + 8.0, bar.right() - 20.0);
                    let p = Particle {
                        pos: pos2(x, fx_clip.top() + 3.0),
                        vel: vec2(-speed_y * 0.28, speed_y),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.45, 0.78),
                        size: len,
                        color: theme::with_alpha(Color32::from_rgb(172, 216, 248), alpha),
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
                let x = self.particles.range(bar.left() + 8.0, bar.right() - 24.0);
                let p = Particle {
                    pos: pos2(x, fx_clip.top() + 3.0),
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
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * self.particles.range(6.0, 13.0),
                        vel: vec2(ang.cos() * 5.0, ang.sin() * 4.0 - 1.5),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.85, 1.4),
                        size: self.particles.range(1.1, 2.0),
                        color: Color32::from_rgb(218, 212, 255),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 4.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crown => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-10.0, 10.0), self.particles.range(-7.0, 5.0)),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-6.0, -2.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.7, 1.2),
                        size: self.particles.range(2.0, 3.4),
                        color: Color32::from_rgb(252, 232, 168),
                        shape: ParticleShape::Sparkle4,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 6.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Crimson => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(0.0, self.particles.range(10.0, 16.0)),
                        accel: vec2(0.0, 12.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.25),
                        size: self.particles.range(2.0, 3.0),
                        color: Color32::from_rgb(210, 28, 52),
                        shape: ParticleShape::Droplet,
                        phase: 0.0,
                        twinkle: 0.0,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Aurora => {
                let x = self.particles.range(bar.left() + 10.0, bar.right() - 24.0);
                let c = aurora_palette(self.particles.next_f32());
                let p = Particle {
                    pos: pos2(x, bar.bottom() - 2.0),
                    vel: vec2(self.particles.range(-2.0, 2.0), self.particles.range(-12.0, -6.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.2, 2.0),
                    size: self.particles.range(1.6, 3.4),
                    color: c,
                    shape: ParticleShape::Bokeh,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.5,
                    sway: 12.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Ghost => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.center().y),
                        vel: vec2(self.particles.range(4.0, 11.0), self.particles.range(-9.0, -3.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.9, 1.5),
                        size: self.particles.range(3.0, 5.0),
                        color: Color32::from_rgb(206, 218, 234),
                        shape: ParticleShape::WispyMist,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 1.5,
                        sway: 5.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Wind => {
                let p = Particle {
                    pos: pos2(bar.left() + 6.0, self.particles.range(bar.top() - 2.0, bar.bottom() + 2.0)),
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
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-8.0, 8.0), -6.0),
                        vel: vec2(self.particles.range(-1.5, 1.5), self.particles.range(8.0, 14.0)),
                        accel: vec2(0.0, 3.0),
                        age: 0.0,
                        life: self.particles.range(0.8, 1.35),
                        size: self.particles.range(0.9, 1.6),
                        color: Color32::from_rgb(248, 222, 152),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 2.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Bloom => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-10.0, 10.0), self.particles.range(-4.0, 2.0)),
                        vel: vec2(self.particles.range(-5.0, 12.0), self.particles.range(8.0, 14.0)),
                        accel: vec2(0.0, 2.0),
                        age: 0.0,
                        life: self.particles.range(1.0, 1.7),
                        size: self.particles.range(2.2, 3.4),
                        color: Color32::from_rgb(255, 178, 212),
                        shape: ParticleShape::Petal,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: 16.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Abyss => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(0.0, self.particles.range(6.0, 11.0)),
                        accel: vec2(0.0, 16.0),
                        age: 0.0,
                        life: self.particles.range(0.7, 1.2),
                        size: self.particles.range(1.0, 1.8),
                        color: Color32::from_rgb(138, 124, 242),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 3.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Galaxy => {
                let x = self.particles.range(bar.left() + 8.0, bar.right() - 24.0);
                let y = self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0);
                let p = Particle {
                    pos: pos2(x, y),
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
                    pos: pos2(bar.right() - 16.0, self.particles.range(bar.top() - 2.0, bar.bottom() + 2.0)),
                    vel: vec2(self.particles.range(-220.0, -140.0), 0.0),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.32, 0.58),
                    size: self.particles.range(10.0, 17.0),
                    color: if self.particles.next_f32() < 0.35 { Color32::from_rgb(255, 118, 68) } else { Color32::from_rgb(174, 244, 255) },
                    shape: ParticleShape::SpeedNeedle,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Smoke => {
                let x = self.particles.range(bar.left() + 10.0, bar.right() - 24.0);
                let p = Particle {
                    pos: pos2(x, bar.bottom() - 2.0),
                    vel: vec2(self.particles.range(4.0, 12.0), self.particles.range(-9.0, -3.5)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.8),
                    size: self.particles.range(4.2, 6.8),
                    color: Color32::from_rgb(206, 200, 224),
                    shape: ParticleShape::SmokePlume,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 0.0,
                    sway: 8.5,
                };
                self.particles.spawn(p);
            }
            EffectKind::Fortune => {
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let is_glint = self.particles.next_f32() < 0.30;
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.top()),
                        vel: vec2(self.particles.range(-10.0, 10.0), self.particles.range(-16.0, -6.0)),
                        accel: vec2(0.0, 32.0),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.25),
                        size: self.particles.range(2.4, 3.6),
                        color: Color32::from_rgb(255, 222, 102),
                        shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::CoinQuad },
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: if is_glint { 7.5 } else { 0.0 },
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Halo => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-12.0, 12.0), 4.0),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-14.0, -7.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.55),
                        size: self.particles.range(1.2, 2.2),
                        color: Color32::from_rgb(255, 244, 198),
                        shape: ParticleShape::Dust,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 4.5,
                        sway: 7.5,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Arcane => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
                    let p = Particle {
                        pos: c + rad * self.particles.range(6.0, 10.0),
                        vel: tang * 18.0 + rad * 8.0 + vec2(0.0, -5.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.75, 1.25),
                        size: self.particles.range(1.8, 3.0),
                        color: Color32::from_rgb(232, 162, 255),
                        shape: ParticleShape::Sparkle4,
                        phase: ang,
                        twinkle: 6.0,
                        sway: 8.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Sunset => {
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 8.0, bar.right() - 24.0), bar.bottom() - 2.0),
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
                let depth = self.particles.next_f32();
                let color = if depth < 0.35 {
                    Color32::from_rgb(255, 194, 102)
                } else if depth < 0.72 {
                    Color32::from_rgb(108, 222, 255)
                } else {
                    Color32::from_rgb(255, 148, 186)
                };
                let p = Particle {
                    pos: pos2(bar.left() + 10.0, self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0)),
                    vel: vec2(5.0 + depth * 9.0, self.particles.range(-2.0, 2.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.3, 2.2),
                    size: 1.8 + depth * 2.3,
                    color,
                    shape: ParticleShape::Bokeh,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.0,
                    sway: 2.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Portal => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let r = self.particles.range(15.0, 22.0);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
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
                if let Some(r) = active.keyword_rects.iter().flatten().next().copied() {
                    let p = Particle {
                        pos: pos2(self.particles.range(r.left(), r.right()), r.bottom()),
                        vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-22.0, -13.0)),
                        accel: vec2(0.0, -3.5),
                        age: 0.0,
                        life: self.particles.range(0.75, 1.2),
                        size: self.particles.range(1.9, 3.2),
                        color: Color32::from_rgb(164, 255, 62),
                        shape: ParticleShape::AcidBubble,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: 9.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Party => {
                let idx = (self.particles.next_f32() * 5.0) as usize;
                let color = match idx {
                    0 => Color32::from_rgb(255, 96, 198),
                    1 => Color32::from_rgb(76, 236, 255),
                    2 => Color32::from_rgb(255, 218, 76),
                    3 => Color32::from_rgb(148, 255, 118),
                    _ => Color32::from_rgb(198, 134, 255),
                };
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 8.0, bar.right() - 22.0), fx_clip.top() + 4.0),
                    vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(14.0, 24.0)),
                    accel: vec2(0.0, 10.0),
                    age: 0.0,
                    life: self.particles.range(1.0, 1.6),
                    size: self.particles.range(2.4, 3.6),
                    color,
                    shape: ParticleShape::Confetti,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 0.0,
                    sway: self.particles.range(10.0, 18.0),
                };
                self.particles.spawn(p);
            }
            EffectKind::Blackhole => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let r = self.particles.range(17.0, 25.0);
                    let rad = vec2(ang.cos(), ang.sin());
                    let tang = vec2(-ang.sin(), ang.cos());
                    let p = Particle {
                        pos: c + rad * r,
                        vel: -rad * 28.0 + tang * 38.0,
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.55, 0.95),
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
                if let Some(c) = active.gap_screen_center {
                    let side = if self.particles.next_f32() < 0.5 { 1.0 } else { -1.0 };
                    let p = Particle {
                        pos: c + vec2(side * self.particles.range(4.0, 14.0), 3.0),
                        vel: vec2(side * self.particles.range(8.0, 18.0), self.particles.range(-24.0, -13.0)),
                        accel: vec2(0.0, -4.0),
                        age: 0.0,
                        life: self.particles.range(0.65, 1.15),
                        size: self.particles.range(1.2, 2.2),
                        color: Color32::from_rgb(255, 214, 98),
                        shape: ParticleShape::Ember,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 10.0,
                        sway: 14.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Butterfly => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-12.0, 12.0), self.particles.range(-4.0, 4.0)),
                        vel: vec2(self.particles.range(-6.0, 6.0), self.particles.range(-10.0, -3.0)),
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
            }
            EffectKind::Vinyl => {
                if let Some(c) = active.gap_screen_center {
                    let p = Particle {
                        pos: c + vec2(self.particles.range(-9.0, 9.0), -2.0),
                        vel: vec2(self.particles.range(-4.0, 6.0), self.particles.range(-15.0, -8.0)),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.95, 1.55),
                        size: self.particles.range(2.8, 3.8),
                        color: Color32::from_rgb(255, 224, 178),
                        shape: ParticleShape::Note,
                        phase: self.particles.range(0.0, std::f32::consts::TAU),
                        twinkle: 0.0,
                        sway: 9.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Compass => {
                if let Some(c) = active.gap_screen_center {
                    let ang = self.particles.range(0.0, std::f32::consts::TAU);
                    let p = Particle {
                        pos: c + vec2(ang.cos(), ang.sin()) * self.particles.range(7.0, 12.0),
                        vel: vec2(ang.cos() * 8.0, ang.sin() * 6.0),
                        accel: Vec2::ZERO,
                        age: 0.0,
                        life: self.particles.range(0.7, 1.15),
                        size: self.particles.range(1.8, 2.8),
                        color: Color32::from_rgb(255, 232, 152),
                        shape: ParticleShape::Sparkle4,
                        phase: ang,
                        twinkle: 5.5,
                        sway: 0.0,
                    };
                    self.particles.spawn(p);
                }
            }
            EffectKind::Euphoria => {
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 10.0, bar.right() - 22.0), bar.bottom() - 2.0),
                    vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-18.0, -9.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.85, 1.45),
                    size: self.particles.range(2.2, 3.6),
                    color: Color32::from_rgb(255, 232, 184),
                    shape: ParticleShape::Sparkle4,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 6.5,
                    sway: 7.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Forest => {
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 10.0, bar.right() - 22.0), self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0)),
                    vel: vec2(self.particles.range(-5.0, 5.0), self.particles.range(-7.0, 3.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.9),
                    size: self.particles.range(1.4, 2.4),
                    color: Color32::from_rgb(212, 255, 118),
                    shape: ParticleShape::Dot,
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 5.5,
                    sway: 9.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Velvet => {
                let is_glint = self.particles.next_f32() < 0.65;
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 8.0, bar.right() - 22.0), self.particles.range(fx_clip.top() + 5.0, fx_clip.bottom() - 5.0)),
                    vel: vec2(self.particles.range(-3.0, 3.0), self.particles.range(-5.0, 2.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.95, 1.65),
                    size: if is_glint { self.particles.range(2.2, 3.6) } else { self.particles.range(1.8, 3.0) },
                    color: Color32::from_rgb(255, 212, 238),
                    shape: if is_glint { ParticleShape::Sparkle4 } else { ParticleShape::Bokeh },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: if is_glint { 8.0 } else { 2.5 },
                    sway: 4.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Sandstorm => {
                let p = Particle {
                    pos: pos2(bar.left() + 4.0, self.particles.range(bar.top() - 2.0, bar.bottom() + 2.0)),
                    vel: vec2(self.particles.range(100.0, 155.0), self.particles.range(-12.0, -3.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(0.40, 0.72),
                    size: self.particles.range(5.0, 8.5),
                    color: Color32::from_rgb(244, 186, 108),
                    shape: ParticleShape::WindFleck,
                    phase: 0.0,
                    twinkle: 0.0,
                    sway: 0.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Sleep => {
                let is_z = self.particles.next_f32() < 0.35;
                let p = Particle {
                    pos: pos2(self.particles.range(bar.left() + 14.0, bar.right() - 24.0), bar.bottom() - 3.0),
                    vel: vec2(self.particles.range(2.0, 6.0), self.particles.range(-11.0, -5.0)),
                    accel: Vec2::ZERO,
                    age: 0.0,
                    life: self.particles.range(1.1, 1.8),
                    size: if is_z { self.particles.range(3.0, 4.2) } else { self.particles.range(1.8, 2.8) },
                    color: if is_z { Color32::from_rgb(232, 228, 255) } else { Color32::from_rgb(255, 224, 178) },
                    shape: if is_z { ParticleShape::SleepZ } else { ParticleShape::Bokeh },
                    phase: self.particles.range(0.0, std::f32::consts::TAU),
                    twinkle: 2.0,
                    sway: 6.0,
                };
                self.particles.spawn(p);
            }
            EffectKind::Disintegrate
            | EffectKind::Float
            | EffectKind::World
            | EffectKind::Lightning
            | EffectKind::Glitch
            | EffectKind::Shatter
            | EffectKind::Bass
            | EffectKind::Slash
            | EffectKind::Firework
            | EffectKind::Chains
            | EffectKind::Mercury
            | EffectKind::Code
            | EffectKind::Ink => {}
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

/// Quantizes `t` to `hz` steps per second (e.g. `18–24 Hz` for crisp electric/glitch motion).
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
fn draw_crescent_arc(
    painter: &egui::Painter,
    center: Pos2,
    r_outer: f32,
    r_inner: f32,
    start_ang: f32,
    end_ang: f32,
    segs: usize,
    col: Color32,
) {
    let n = segs.clamp(6, 36);
    let mut mesh = Mesh::default();
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let ang = start_ang + (end_ang - start_ang) * t;
        let belly = (t * std::f32::consts::PI).sin();
        let ri = r_outer - (r_outer - r_inner) * belly;
        let dir = vec2(ang.cos(), ang.sin());
        mesh.colored_vertex(center + dir * r_outer, col);
        mesh.colored_vertex(center + dir * ri, col.gamma_multiply(0.84));
    }
    for i in 0..n as u32 {
        let b = i * 2;
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b + 1, b + 3, b + 2);
    }
    painter.add(Shape::mesh(mesh));
}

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

/// Smooth band-free bloom disc using a radial fan mesh + additive hot core.
fn draw_bloom_disc(
    painter: &egui::Painter,
    c: Pos2,
    radius: f32,
    outer_col: Color32,
    mid_col: Color32,
    core_col: Color32,
    alpha: f32,
) {
    if alpha <= 0.005 || radius <= 0.1 {
        return;
    }
    draw_radial_glow_mesh(painter, c, radius * 2.5, radius * 2.5, theme::with_alpha(outer_col, 0.24 * alpha), Color32::TRANSPARENT, 22);
    draw_radial_glow_mesh(painter, c, radius * 1.45, radius * 1.45, glow_color(mid_col, 0.45 * alpha), Color32::TRANSPARENT, 18);
    draw_radial_glow_mesh(painter, c, radius * 0.82, radius * 0.82, theme::with_alpha(core_col, 0.92 * alpha), Color32::TRANSPARENT, 16);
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

/// Crisp 4-point diamond lens glint with soft radial halo and bright center pip.
fn draw_diamond_glint(painter: &egui::Painter, c: Pos2, radius: f32, col: Color32) {
    let r = radius.max(1.2);
    let a = col.a() as f32 / 255.0;
    if a <= 0.01 {
        return;
    }
    painter.circle_filled(c, r * 0.72, col.gamma_multiply(0.24));
    let inner = r * 0.20;
    let pts = [
        pos2(c.x, c.y - r),
        pos2(c.x + inner, c.y - inner),
        pos2(c.x + r, c.y),
        pos2(c.x + inner, c.y + inner),
        pos2(c.x, c.y + r),
        pos2(c.x - inner, c.y + inner),
        pos2(c.x - r, c.y),
        pos2(c.x - inner, c.y - inner),
    ];
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, Color32::WHITE.gamma_multiply(a));
    for &pt in &pts {
        mesh.colored_vertex(pt, col);
    }
    for i in 0..8u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % 8);
    }
    painter.add(Shape::mesh(mesh));
}

/// Closed double-pass elliptical shockwave or orbital ring.
fn draw_shock_ring(painter: &egui::Painter, c: Pos2, rx: f32, ry: f32, halo: Stroke, core: Stroke) {
    if rx <= 0.5 || ry <= 0.5 {
        return;
    }
    const SEGS: usize = 28;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let ang = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
        pts.push(pos2(c.x + ang.cos() * rx, c.y + ang.sin() * ry));
    }
    draw_two_pass_polyline(painter, &pts, halo.width, halo.color, core.width, core.color);
}

/// Tapered ribbon mesh along `pts` fading from `tail_col` at index 0 to `head_col` at the tip.
fn draw_tapered_ribbon(
    painter: &egui::Painter,
    pts: &[Pos2],
    max_half_w: f32,
    head_col: Color32,
    tail_col: Color32,
) {
    if pts.len() < 2 || max_half_w <= 0.05 {
        return;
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
        // Swells smoothly from tail to ~80%, then pinches crisply at the head tip.
        let profile = (t.powf(0.75) * (1.0 - (t - 0.82).max(0.0) / 0.18).clamp(0.15, 1.0)).clamp(0.0, 1.0);
        let hw = max_half_w * profile;
        let col = theme::lerp_color(tail_col, head_col, t);
        let a = ((tail_col.a() as f32) * (1.0 - t) + (head_col.a() as f32) * t).round().clamp(0.0, 255.0) as u8;
        let vc = Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a);
        mesh.colored_vertex(p + norm * hw, vc);
        mesh.colored_vertex(p - norm * hw, vc);
    }
    for i in 0..(pts.len() - 1) as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 3);
        mesh.add_triangle(a, a + 3, a + 2);
    }
    painter.add(Shape::mesh(mesh));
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

/// Sun `mid_back`: feathered solar corona + 12 tapered golden ray blades + thin horizontal lens streak.
fn paint_sun_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar: Rect, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar.height());
    let glow_a = open * (0.28 + 0.72 * ignite);
    let breathe = if reduced { 1.0 } else { 1.0 + 0.06 * (phase * (std::f32::consts::TAU / 1.2)).sin() };
    let max_reach = bar.height() * 0.44;
    let r_core = ((6.0 + 2.4 * ignite) * bs * open * breathe).min(max_reach * 0.50);
    shapes.push(radial_glow_shape(c, r_core * 2.9, (r_core * 2.2).min(bar.height() * 0.48), theme::with_alpha(Color32::from_rgb(255, 174, 48), 0.28 * glow_a), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(c, r_core * 1.6, (r_core * 1.5).min(bar.height() * 0.46), glow_color(Color32::from_rgb(255, 206, 86), 0.44 * glow_a), Color32::TRANSPARENT, 22));
    // Thin horizontal solar lens streak across the gap.
    let streak_hw = (bar.width() * 0.16).clamp(28.0, 68.0) * open;
    let streak_pts = [pos2(c.x - streak_hw, c.y), c, pos2(c.x + streak_hw, c.y)];
    shapes.push(feathered_ribbon_shape(&streak_pts, |t| 2.4 * bs.min(1.4) * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(255, 240, 178), 0.42 * glow_a), Color32::TRANSPARENT));

    if ignite <= 0.02 {
        return;
    }
    let rays = 12usize;
    let rot = if reduced { 0.0 } else { phase * 0.35 };
    let max_ray = (max_reach - r_core - 1.4).max(4.0);
    for i in 0..rays {
        let ang = rot + (i as f32 / rays as f32) * std::f32::consts::TAU;
        let pulse = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 4.0 + i as f32 * 0.9).sin() };
        let long = if i.is_multiple_of(2) { 1.0 } else { 0.70 };
        let r0 = r_core + 1.4;
        let r1 = r0 + (8.6 * bs * long * pulse).min(max_ray) * ignite;
        let dir = vec2(ang.cos(), ang.sin());
        let ray_pts = [c + dir * r0, c + dir * ((r0 + r1) * 0.5), c + dir * r1];
        shapes.push(feathered_ribbon_shape(
            &ray_pts,
            |t| (1.45 * bs.min(1.4) * (1.0 - 0.65 * t)) * open,
            glow_color(Color32::from_rgb(255, 224, 118), 0.65 * ignite * open),
            Color32::TRANSPARENT,
        ));
    }
}

fn paint_sun_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let breathe = if reduced { 1.0 } else { 1.0 + 0.05 * (phase * (std::f32::consts::TAU / 1.2)).sin() };
    let glow_a = open * (0.30 + 0.70 * ignite);
    let r_core = ((5.2 + 2.0 * pop) * bs * open * breathe).min(bar_h * 0.23);
    draw_bloom_disc(
        painter,
        c,
        r_core,
        Color32::from_rgb(255, 184, 58),
        Color32::from_rgb(255, 226, 132),
        Color32::from_rgb(255, 252, 232),
        glow_a,
    );
}

fn paint_heart_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h).min(1.52);
    let base_a = open * (0.28 + 0.72 * ignite);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let beat = if reduced { 0.0 } else { heartbeat_pulse(phase) };
    let scale = (0.62 * bs * open * (0.72 + 0.28 * pop) * (1.0 + 0.07 * beat * ignite)).min(bar_h * 0.023);

    // Dotted heart outline (28 luminous dots around the parametric heart curve).
    let dots = 28usize;
    for i in 0..dots {
        let t = (i as f32 / dots as f32) * std::f32::consts::TAU;
        let hx = 16.0 * t.sin().powi(3);
        let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        let pos = c + vec2(hx * scale, (hy + 1.5) * scale);
        let tw = if reduced { 1.0 } else { 0.72 + 0.28 * (phase * 6.0 + i as f32 * 0.5).sin().abs() };
        draw_radial_glow_mesh(painter, pos, 2.8 * bs.min(1.35), 2.8 * bs.min(1.35), glow_color(Color32::from_rgb(255, 92, 152), 0.45 * base_a * tw), Color32::TRANSPARENT, 10);
        painter.circle_filled(pos, 1.25 * bs.min(1.35), theme::with_alpha(Color32::from_rgb(255, 232, 242), 0.92 * base_a * tw));
    }
}

fn paint_world_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let a = open * (0.32 + 0.68 * ignite);
    let breathe = if reduced { 1.0 } else { 1.0 + 0.04 * (phase * 2.6).sin() * ignite };
    let r = ((7.4 + 1.6 * pop) * bs * open * breathe).min(bar_h * 0.31);
    draw_bloom_disc(
        painter,
        c,
        r,
        Color32::from_rgb(76, 176, 255),
        Color32::from_rgb(138, 214, 255),
        Color32::from_rgb(232, 248, 255),
        a,
    );
    draw_shock_ring(
        painter,
        c,
        r * 1.28,
        r * 1.28,
        Stroke::new(2.4, theme::with_alpha(Color32::from_rgb(112, 206, 255), 0.26 * a)),
        Stroke::new(0.95, theme::with_alpha(Color32::from_rgb(212, 244, 255), 0.78 * a)),
    );
    let orb_ang = if reduced { 0.6 } else { phase * 1.2 };
    let orb = c + vec2(orb_ang.cos() * r * 1.28, orb_ang.sin() * r * 1.28);
    draw_radial_glow_mesh(painter, orb, 3.0 * bs.min(1.4), 3.0 * bs.min(1.4), glow_color(Color32::from_rgb(168, 232, 255), 0.75 * a), Color32::TRANSPARENT, 10);
    painter.circle_filled(orb, 1.25 * bs.min(1.4), Color32::WHITE.gamma_multiply(a));
}

/// Wave `mid_back`: dual phase-offset feathered cyan-teal sine ribbons + white crest highlight + edge speed lines.
fn paint_wave_mid_back(shapes: &mut Vec<Shape>, bar: Rect, base_y: f32, ignite: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 8.0;
    let x1 = bar.right() - 24.0;
    if x1 <= x0 + 20.0 {
        return;
    }
    let y_line = base_y.min(bar.bottom() - 2.0);
    let steps = 40usize;
    let amp = if reduced { 1.2 } else { 2.4 };
    let travel = if reduced { 0.0 } else { phase * 3.6 };

    // Secondary deeper teal phase-offset wave ribbon.
    let mut pts_b = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 + (x1 - x0) * f;
        let env = (f * 6.0).min(1.0) * ((1.0 - f) * 6.0).min(1.0);
        let y = y_line + 1.0 + (f * std::f32::consts::TAU * 3.0 - travel * 0.8 + 1.4).sin() * (amp * 0.75) * env;
        pts_b.push(pos2(x, y));
    }
    shapes.push(feathered_ribbon_shape(&pts_b, |_| 3.2, theme::with_alpha(Color32::from_rgb(48, 186, 224), 0.34 * ignite), Color32::TRANSPARENT));

    // Primary iridescent cyan ribbon + bright white crest highlight.
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let f = i as f32 / steps as f32;
        let x = x0 + (x1 - x0) * f;
        let env = (f * 6.0).min(1.0) * ((1.0 - f) * 6.0).min(1.0);
        let y = y_line + (f * std::f32::consts::TAU * 3.5 - travel).sin() * amp * env;
        pts.push(pos2(x, y));
    }
    shapes.push(feathered_ribbon_shape(&pts, |_| 4.2, glow_color(Color32::from_rgb(76, 224, 240), 0.42 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |_| 1.4, theme::with_alpha(Color32::from_rgb(224, 252, 255), 0.86 * ignite), Color32::TRANSPARENT));

    if !reduced {
        let speed_col = glow_color(Color32::from_rgb(206, 246, 255), 0.28 * ignite);
        let shift = (phase * 14.0).sin() * 4.0;
        let cy = bar.center().y;
        for (a, b) in [
            (pos2(bar.left() + 8.0 + shift, cy - 5.0), pos2(bar.left() + 34.0 + shift, cy - 5.0)),
            (pos2(bar.left() + 14.0 - shift * 0.6, cy + 4.0), pos2(bar.left() + 44.0 - shift * 0.6, cy + 4.0)),
            (pos2(x1 - 36.0 + shift * 0.8, cy - 4.0), pos2(x1 - 8.0 + shift * 0.8, cy - 4.0)),
            (pos2(x1 - 24.0 - shift * 0.5, cy + 5.0), pos2(x1 - 2.0 - shift * 0.5, cy + 5.0)),
        ] {
            let mid = pos2((a.x + b.x) * 0.5, a.y);
            shapes.push(feathered_ribbon_shape(&[a, mid, b], |_| 1.1, speed_col, Color32::TRANSPARENT));
        }
    }
}

fn paint_mini_heart(painter: &egui::Painter, c: Pos2, size: f32, color: Color32) {
    let s = size * 0.14;
    let steps = 12usize;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, color);
    for i in 0..steps {
        let t = (i as f32 / steps as f32) * std::f32::consts::TAU;
        let hx = 16.0 * t.sin().powi(3);
        let hy = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
        mesh.colored_vertex(c + vec2(hx * s, hy * s), color);
    }
    for i in 0..steps as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % steps as u32);
    }
    painter.add(Shape::mesh(mesh));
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

fn paint_moon_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let a = open * (0.30 + 0.70 * ignite);
    let sway = if reduced { 0.0 } else { (phase * 1.4).sin() * 0.06 * ignite };
    let r = ((7.8 + 1.5 * pop) * bs * open).min(bar_h * 0.30);

    // Subtle atmospheric ring + crescent mesh via draw_crescent_arc.
    draw_shock_ring(
        painter,
        c,
        r * 1.42,
        r * 1.42,
        Stroke::new(2.0, theme::with_alpha(Color32::from_rgb(176, 168, 248), 0.14 * a)),
        Stroke::new(0.75, theme::with_alpha(Color32::from_rgb(214, 208, 255), 0.28 * a)),
    );
    let tilt = -0.38 + sway;
    let body_col = theme::with_alpha(Color32::from_rgb(238, 234, 255), 0.94 * a);
    draw_crescent_arc(painter, c, r, r * 0.42, std::f32::consts::PI - 2.15 + tilt, std::f32::consts::PI + 2.15 + tilt, 20, body_col);

    // Slow specular glint gliding along the crescent's outer rim.
    if ignite > 0.05 {
        let u_glint = if reduced { -0.35 } else { (phase * 0.65).sin() * 0.68 };
        let theta = std::f32::consts::PI + u_glint * 2.15 + tilt;
        let gp = c + vec2(r * theta.cos(), r * theta.sin());
        let glint_a = (0.55 + 0.45 * if reduced { 1.0 } else { (phase * 2.2).cos().abs() }) * a;
        draw_diamond_glint_bloom(painter, gp, 3.8 * bs.min(1.45) * open, theme::with_alpha(Color32::from_rgb(248, 246, 255), glint_a));
    }

    // Subtle orbiting star-dust dots inside the gap.
    for i in 0..5usize {
        let fi = i as f32;
        let base_ang = fi * (std::f32::consts::TAU / 5.0);
        let spd = 0.55 + (i % 2) as f32 * 0.28;
        let ang = base_ang + if reduced { 0.0 } else { phase * spd };
        let rx = ((11.5 + (i % 3) as f32 * 1.4) * bs * open).min(bar_h * 0.42);
        let ry = ((8.0 + (i % 2) as f32 * 1.6) * bs * open).min(bar_h * 0.34);
        let pos = c + vec2(ang.cos() * rx, ang.sin() * ry);
        let tw = if reduced { 0.7 } else { 0.45 + 0.55 * (phase * 3.8 + fi * 1.7).sin().abs() };
        painter.circle_filled(pos, 1.05 + (i % 2) as f32 * 0.35, theme::with_alpha(Color32::from_rgb(236, 232, 255), 0.72 * a * tw));
    }
}

fn paint_crown_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h).min(1.55);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let a = open * (0.28 + 0.72 * ignite);
    let scale = (open * (0.78 + 0.22 * pop) * bs).min(bar_h * 0.038);

    let p = |x: f32, y: f32| c + vec2(x * scale, y * scale);
    let outline = [
        p(-8.4, 5.2),
        p(-9.4, -3.2),
        p(-4.1, 0.8),
        p(0.0, -6.5),
        p(4.1, 0.8),
        p(9.4, -3.2),
        p(8.4, 5.2),
        p(-8.4, 5.2),
    ];
    let amber_halo = theme::with_alpha(Color32::from_rgb(245, 172, 46), 0.36 * a);
    let champagne_core = theme::with_alpha(Color32::from_rgb(255, 240, 186), 0.94 * a);
    draw_two_pass_polyline(painter, &outline, 4.4, amber_halo, 1.5, champagne_core);
    painter.line_segment([p(-7.3, 3.0), p(7.3, 3.0)], Stroke::new(1.1, champagne_core.gamma_multiply(0.82)));

    // Sequential 4-point lens glints flashing across the 3 peaks left-to-right.
    let peaks = [(-9.4f32, -4.4f32, 0.18f32), (0.0, -7.8, 0.46), (9.4, -4.4, 0.74)];
    let cycle = (phase * 0.74).fract();
    for &(px, py, peak_t) in &peaks {
        let pos = p(px, py);
        painter.circle_filled(pos, 1.35 * scale, champagne_core.gamma_multiply(0.85));
        if ignite > 0.05 {
            let flash = if reduced {
                0.45
            } else {
                let d = (cycle - peak_t).abs();
                let wrap_d = d.min(1.0 - d);
                (1.0 - (wrap_d / 0.16)).clamp(0.0, 1.0).powi(2)
            };
            if flash > 0.02 {
                draw_diamond_glint_bloom(
                    painter,
                    pos,
                    (2.2 + 4.0 * flash) * scale,
                    theme::with_alpha(Color32::from_rgb(255, 248, 214), (0.35 + 0.65 * flash) * a),
                );
            }
        }
    }
}

fn paint_lightning_arc(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let alpha = if reduced {
        0.55
    } else {
        envelope_3phase(elapsed, 0.05, 0.14, 0.24)
    };
    if alpha <= 0.02 {
        return;
    }
    let st = if reduced { 0.0 } else { stepped_time(elapsed, 22.0) };
    let (jx, jy) = lightning_jolt(elapsed, gi + 3, reduced);
    let y_top = (kw_rect.top() - 5.0 + jy).clamp(fx_clip.top() + 2.5, fx_clip.bottom() - 8.0);
    let y_bot = (kw_rect.bottom() + 3.0 + jy).clamp(y_top + 6.0, fx_clip.bottom() - 2.5);
    let h = y_bot - y_top;
    let x_base = kw_rect.right() + 3.0 + jx;
    let flip = if gi.is_multiple_of(2) { 1.0 } else { -1.0 };
    let n1 = (noise_1d(st * 19.0 + gi as f32 * 2.1, 0x1101) - 0.5) * 4.5;
    let n2 = (noise_1d(st * 23.0 + gi as f32 * 3.3, 0x1102) - 0.5) * 4.5;

    let j1 = pos2(x_base + (4.5 + n1) * flip, y_top + h * 0.28);
    let j2 = pos2(x_base + (-2.4 + n2) * flip, y_top + h * 0.50);
    let j3 = pos2(x_base + (5.0 - n1 * 0.7) * flip, y_top + h * 0.76);
    let trunk = [
        pos2(x_base - 3.0 * flip, y_top),
        j1,
        j2,
        j3,
        pos2(x_base + 0.4 * flip, y_bot),
    ];
    let branch_a = [
        j1,
        pos2(j1.x + (4.8 + n2 * 0.5) * flip, (j1.y + h * 0.18).min(fx_clip.bottom() - 2.5)),
        pos2(j1.x + 2.2 * flip, (j1.y + h * 0.32).min(fx_clip.bottom() - 2.5)),
    ];
    let branch_b = [j2, pos2(j2.x - (4.6 - n1 * 0.4) * flip, (j2.y + h * 0.19).min(fx_clip.bottom() - 2.5))];

    // Feathered cyan halo ribbon + sharp white electric core.
    draw_feathered_ribbon(painter, &trunk, |_| 3.8, glow_color(Color32::from_rgb(64, 212, 255), 0.52 * alpha), Color32::TRANSPARENT);
    draw_two_pass_polyline(
        painter,
        &trunk,
        3.2,
        theme::with_alpha(Color32::from_rgb(84, 224, 255), 0.36 * alpha),
        1.15,
        theme::with_alpha(Color32::from_rgb(248, 254, 255), 0.96 * alpha),
    );
    draw_two_pass_polyline(
        painter,
        &branch_a,
        2.4,
        theme::with_alpha(Color32::from_rgb(64, 212, 255), 0.30 * alpha),
        0.75,
        theme::with_alpha(Color32::from_rgb(244, 252, 255), 0.88 * alpha),
    );
    draw_two_pass_polyline(
        painter,
        &branch_b,
        2.2,
        theme::with_alpha(Color32::from_rgb(64, 212, 255), 0.28 * alpha),
        0.75,
        theme::with_alpha(Color32::from_rgb(244, 252, 255), 0.82 * alpha),
    );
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

fn paint_snowflake6(painter: &egui::Painter, c: Pos2, size: f32, angle: f32, color: Color32) {
    let r = size.max(2.2);
    painter.circle_filled(c, r * 0.45, color.gamma_multiply(0.28));
    let stroke = Stroke::new(0.85, color);
    let barb_stroke = Stroke::new(0.65, color.gamma_multiply(0.82));
    for i in 0..3 {
        let a = angle + i as f32 * (std::f32::consts::PI / 3.0);
        let dir = vec2(a.cos(), a.sin());
        painter.line_segment([c - dir * r, c + dir * r], stroke);
        // Tiny crystal barbs near both tips.
        for sign in [-1.0f32, 1.0] {
            let tip_base = c + dir * (r * 0.58 * sign);
            for b_off in [-0.55f32, 0.55] {
                let ba = a + b_off;
                let bdir = vec2(ba.cos(), ba.sin()) * (r * 0.34 * sign);
                painter.line_segment([tip_base, tip_base + bdir], barb_stroke);
            }
        }
    }
}

fn paint_glitch_scanlines(painter: &egui::Painter, kw_rect: Rect, elapsed: f32, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    let trig = if !reduced && elapsed < 0.30 { 1.0 - elapsed / 0.30 } else { 0.0 };
    let base_a = ignite * (0.34 + 0.56 * trig);
    if base_a <= 0.02 {
        return;
    }
    let jitter = if trig > 0.0 { ((elapsed * 45.0 + gi as f32).sin() * 2.4) * trig } else { 0.0 };
    let mag = theme::with_alpha(Color32::from_rgb(255, 62, 198), base_a);
    let cyn = theme::with_alpha(Color32::from_rgb(52, 240, 255), base_a);
    let wht = theme::with_alpha(Color32::from_rgb(238, 252, 255), base_a * 0.8);
    let y0 = kw_rect.top() + kw_rect.height() * 0.25;
    let y1 = kw_rect.top() + kw_rect.height() * 0.55;
    let y2 = kw_rect.top() + kw_rect.height() * 0.80;
    let pulse = if reduced { 0.0 } else { (phase * 8.0 + gi as f32).sin() * 1.2 };
    // Left flanking ticks.
    painter.line_segment([pos2(kw_rect.left() - 10.0 + jitter, y0), pos2(kw_rect.left() - 3.0 + jitter, y0)], Stroke::new(1.0, mag));
    painter.line_segment([pos2(kw_rect.left() - 7.0 - jitter, y2), pos2(kw_rect.left() - 2.0 - jitter, y2)], Stroke::new(1.0, cyn));
    // Right flanking ticks.
    painter.line_segment([pos2(kw_rect.right() + 3.0 - jitter, y1), pos2(kw_rect.right() + 10.5 - jitter + pulse, y1)], Stroke::new(1.0, cyn));
    painter.line_segment([pos2(kw_rect.right() + 2.5 + jitter, y0), pos2(kw_rect.right() + 7.5 + jitter, y0)], Stroke::new(1.0, wht));
}

fn paint_crimson_beads(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    if ignite <= 0.05 {
        return;
    }
    let y_base = kw_rect.bottom() - 1.0;
    let offsets = [0.22f32, 0.54, 0.82];
    for (bi, &frac) in offsets.iter().enumerate() {
        let x = kw_rect.left() + kw_rect.width() * frac;
        let cycle = if reduced { 0.45 } else { (phase * 0.68 + gi as f32 * 0.37 + bi as f32 * 0.31).fract() };
        if cycle < 0.64 {
            // Viscous hanging stage: swells and stretches downward before detaching.
            let p = cycle / 0.64;
            let stretch = 2.0 + 4.8 * ease_out_cubic(p);
            let r = 1.1 + 1.15 * p;
            let bead_y = (y_base + stretch).min(fx_clip.bottom() - 3.0);
            let neck_col = theme::with_alpha(Color32::from_rgb(164, 16, 36), 0.72 * ignite);
            let bead_col = theme::with_alpha(Color32::from_rgb(218, 30, 56), 0.90 * ignite);
            painter.line_segment([pos2(x, y_base), pos2(x, bead_y - r * 0.4)], Stroke::new((1.4 - 0.6 * p).max(0.6), neck_col));
            paint_droplet(painter, pos2(x, bead_y), r, bead_col);
        } else {
            // Detached falling bead dissolving before reaching fx_clip bottom.
            let p = (cycle - 0.64) / 0.36;
            let fall_y = y_base + 6.8 + p * p * 12.0;
            let bot_fade = ((fx_clip.bottom() - fall_y) / 6.0).clamp(0.0, 1.0);
            let a = (1.0 - p) * bot_fade * ignite;
            if a > 0.02 {
                paint_droplet(painter, pos2(x, fall_y), 2.1, theme::with_alpha(Color32::from_rgb(212, 26, 50), a));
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

fn paint_aurora_curtains(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    if w < 40.0 || alpha <= 0.01 {
        return;
    }
    let ribbons = [(0.24f32, 0.0f32, 0.24f32), (0.54, 0.33, 0.28), (0.78, 0.66, 0.22)];
    const SEGS: usize = 14;
    for (ri, &(center_f, hue_off, width_f)) in ribbons.iter().enumerate() {
        let drift = if reduced { 0.0 } else { (phase * 0.55 + ri as f32 * 1.9).sin() * 14.0 };
        let cx = bar.left() + w * center_f + drift;
        let half_w = (w * width_f * 0.5).clamp(24.0, 96.0);
        let col_a = aurora_palette((hue_off + if reduced { 0.0 } else { phase * 0.08 }).rem_euclid(1.0));
        let col_b = aurora_palette((hue_off + 0.28 + if reduced { 0.0 } else { phase * 0.08 }).rem_euclid(1.0));
        let mut mesh = Mesh::default();
        for i in 0..=SEGS {
            let f = i as f32 / SEGS as f32;
            let x = (cx - half_w + 2.0 * half_w * f).clamp(bar.left(), bar.right());
            let edge_env = ((x - bar.left()) / 24.0).clamp(0.0, 1.0) * ((bar.right() - x) / 24.0).clamp(0.0, 1.0);
            let bell = (f * std::f32::consts::PI).sin();
            let wave = if reduced { 0.0 } else { (f * std::f32::consts::TAU + phase * 1.4 + ri as f32).sin() * 3.0 };
            let c = theme::lerp_color(col_a, col_b, f);
            let peak_a = 0.16 * alpha * edge_env * bell;
            mesh.colored_vertex(pos2(x, bar.top() + 1.0 + wave.max(0.0)), Color32::TRANSPARENT);
            mesh.colored_vertex(pos2(x, bar.center().y + wave * 0.4), theme::with_alpha(c, peak_a));
            mesh.colored_vertex(pos2(x, bar.bottom() - 1.0), Color32::TRANSPARENT);
        }
        for i in 0..SEGS as u32 {
            let b = i * 3;
            mesh.add_triangle(b, b + 1, b + 3);
            mesh.add_triangle(b + 1, b + 4, b + 3);
            mesh.add_triangle(b + 1, b + 2, b + 4);
            mesh.add_triangle(b + 2, b + 5, b + 4);
        }
        shapes.push(Shape::mesh(mesh));
    }
}

/// Wind `mid_back`: 4 sleek feathered wind ribbons sweeping left-to-right behind text.
fn paint_wind_mid_back(shapes: &mut Vec<Shape>, bar: Rect, ignite: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 6.0;
    let x1 = bar.right() - 22.0;
    let span = x1 - x0;
    if span < 30.0 {
        return;
    }
    let tracks = [(0.24f32, 0.0f32, 0.65f32), (0.48, 0.35, 0.85), (0.70, 0.68, 0.72), (0.86, 0.18, 0.55)];
    for (ti, &(yf, off, speed)) in tracks.iter().enumerate() {
        let head_f = if reduced { 0.72 } else { (phase * speed + off).fract() };
        let tail_len = 0.36f32;
        let y_base = bar.top() + bar.height() * yf;
        const SEGS: usize = 14;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let xf = head_f - tail_len * (1.0 - u);
            let x = x0 + xf * span;
            let ripple = (xf * std::f32::consts::TAU * 2.0 + ti as f32).sin() * 2.4;
            pts.push(pos2(x, y_base + ripple));
        }
        let edge_fade = (head_f * 5.0).min(1.0) * ((1.0 - head_f) * 4.5 + 0.15).clamp(0.0, 1.0);
        let a = ignite * edge_fade;
        if a <= 0.02 {
            continue;
        }
        shapes.push(feathered_ribbon_shape(&pts, |t| 2.4 * t.powf(0.7), glow_color(Color32::from_rgb(138, 232, 248), 0.38 * a), Color32::TRANSPARENT));
        shapes.push(feathered_ribbon_shape(&pts, |t| 0.9 * t.powf(0.7), theme::with_alpha(Color32::from_rgb(232, 252, 255), 0.56 * a), Color32::TRANSPARENT));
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
    let rays = 5usize;
    let halo_col = theme::with_alpha(Color32::from_rgb(138, 226, 255), 0.30 * alpha);
    let core_col = theme::with_alpha(Color32::from_rgb(248, 253, 255), 0.92 * alpha);
    let grow = if reduced { 1.0 } else { ease_out_cubic((elapsed / 0.10).clamp(0.0, 1.0)) };
    for i in 0..rays {
        let ang = (i as f32 / rays as f32) * std::f32::consts::TAU + (gi as f32 * 0.7) + 0.35;
        let dir = vec2(ang.cos(), ang.sin());
        let perp = vec2(-dir.y, dir.x);
        let len = (11.0 + (i % 3) as f32 * 4.0) * grow;
        let clamp_p = |p: Pos2| pos2(p.x.clamp(fx_clip.left() + 2.0, fx_clip.right() - 2.0), p.y.clamp(fx_clip.top() + 2.0, fx_clip.bottom() - 2.0));
        let p0 = clamp_p(c + dir * 2.0);
        let p1 = clamp_p(c + dir * (len * 0.48) + perp * if i.is_multiple_of(2) { 2.0 } else { -2.0 });
        let p2 = clamp_p(c + dir * len);
        let seg = vec![p0, p1, p2];
        painter.add(Shape::line(seg.clone(), Stroke::new(2.6, halo_col)));
        painter.add(Shape::line(seg, Stroke::new(0.85, core_col)));
    }
}

fn paint_time_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let a = open * (0.30 + 0.70 * ignite);
    let r = ((8.2 + 1.4 * pop) * bs * open).min(bar_h * 0.38);

    // Double-pass outer dial ring.
    let halo_col = theme::with_alpha(Color32::from_rgb(236, 184, 84), 0.34 * a);
    let ring_col = theme::with_alpha(Color32::from_rgb(252, 236, 192), 0.90 * a);
    draw_shock_ring(painter, c, r, r, Stroke::new(3.2, halo_col), Stroke::new(1.2, ring_col));

    // 4 cardinal tick marks (12, 3, 6, 9).
    for i in 0..4 {
        let ang = i as f32 * std::f32::consts::FRAC_PI_2;
        let dir = vec2(ang.cos(), ang.sin());
        painter.line_segment([c + dir * (r - 2.3), c + dir * (r - 0.5)], Stroke::new(1.0, ring_col.gamma_multiply(0.85)));
    }

    // Minute and hour hands sweeping/ticking forward as the line plays.
    let min_ang = if reduced {
        -std::f32::consts::FRAC_PI_2 + 0.65
    } else {
        -std::f32::consts::FRAC_PI_2 + phase * 1.35
    };
    let hr_ang = if reduced {
        -std::f32::consts::FRAC_PI_2 - 0.95
    } else {
        -std::f32::consts::FRAC_PI_2 + phase * 0.22
    };
    let min_end = c + vec2(min_ang.cos(), min_ang.sin()) * (r * 0.68);
    let hr_end = c + vec2(hr_ang.cos(), hr_ang.sin()) * (r * 0.44);
    painter.line_segment([c, min_end], Stroke::new(1.15, ring_col));
    painter.line_segment([c, hr_end], Stroke::new(1.45, theme::with_alpha(Color32::from_rgb(255, 224, 148), 0.92 * a)));
    painter.circle_filled(c, 1.3, ring_col);
}

fn paint_bloom_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let a = open * (0.28 + 0.72 * ignite);
    let unfurl = if reduced { 1.0 } else { 0.35 + 0.65 * spring_overshoot(ignite) };
    let rot_base = if reduced { 0.0 } else { -0.45 * (1.0 - ease_out_cubic(ignite)) + (phase * 0.4).sin() * 0.06 };
    let r = (8.4 * bs).min(bar_h * 0.36) * open * unfurl;

    // 5 luminous oval petals arranged radially.
    let outer_col = theme::with_alpha(Color32::from_rgb(255, 158, 198), 0.86 * a);
    let inner_col = theme::with_alpha(Color32::from_rgb(255, 236, 238), 0.92 * a);
    for i in 0..5 {
        let ang = rot_base + i as f32 * (std::f32::consts::TAU / 5.0) - std::f32::consts::FRAC_PI_2;
        let dir = vec2(ang.cos(), ang.sin());
        let pc = c + dir * (r * 0.56);
        paint_petal(painter, pc, r * 0.55, ang, outer_col);
        paint_petal(painter, c + dir * (r * 0.46), r * 0.34, ang, inner_col);
    }
    // Bright warm cream-gold core.
    draw_bloom_disc(
        painter,
        c,
        (2.4 * open * unfurl).max(1.0),
        Color32::from_rgb(255, 194, 146),
        Color32::from_rgb(255, 236, 178),
        Color32::from_rgb(255, 250, 224),
        a,
    );
}

fn paint_abyss_ripples(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, phase: f32, gi: usize, ignite: f32, reduced: bool) {
    if ignite <= 0.05 {
        return;
    }
    let cx = kw_rect.center().x;
    let base_y = (kw_rect.bottom() + 2.5).min(fx_clip.bottom() - 3.5);
    for ri in 0..2usize {
        let cyc = if reduced { 0.45 + ri as f32 * 0.3 } else { (phase * 0.58 + gi as f32 * 0.25 + ri as f32 * 0.5).fract() };
        let rx = (kw_rect.width() * 0.56).max(16.0) * (1.0 - 0.32 * cyc);
        let ry = (2.6 - 0.9 * cyc).max(0.8);
        let y = (base_y + cyc * 4.5).min(fx_clip.bottom() - 2.0);
        let a = (1.0 - cyc) * (cyc * 4.0).min(1.0) * 0.48 * ignite;
        if a <= 0.02 {
            continue;
        }
        const SEGS: usize = 16;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let ang = (i as f32 / SEGS as f32) * std::f32::consts::TAU;
            pts.push(pos2(cx + ang.cos() * rx, y + ang.sin() * ry));
        }
        painter.add(Shape::line(pts, Stroke::new(1.0, theme::with_alpha(Color32::from_rgb(138, 122, 244), a))));
    }
}

fn paint_galaxy_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h);
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let a = open * (0.30 + 0.70 * ignite);
    let r = ((5.4 + 1.2 * pop) * bs * open).min(bar_h * 0.24);
    let tilt = -0.36f32;
    let (sin_t, cos_t) = tilt.sin_cos();
    let ring_rx = r * 2.15;
    let ring_ry = r * 0.68;
    let orbit_pt = |ang: f32| {
        let lx = ang.cos() * ring_rx;
        let ly = ang.sin() * ring_ry;
        c + vec2(lx * cos_t - ly * sin_t, lx * sin_t + ly * cos_t)
    };

    let halo_col = theme::with_alpha(Color32::from_rgb(168, 118, 255), 0.36 * a);
    let core_col = theme::with_alpha(Color32::from_rgb(188, 242, 255), 0.88 * a);

    // Back half of the orbital ring (behind the planet disc).
    const HALF_SEGS: usize = 14;
    let mut back = Vec::with_capacity(HALF_SEGS + 1);
    for i in 0..=HALF_SEGS {
        let ang = std::f32::consts::PI + (i as f32 / HALF_SEGS as f32) * std::f32::consts::PI;
        back.push(orbit_pt(ang));
    }
    draw_two_pass_polyline(painter, &back, 3.0, halo_col.gamma_multiply(0.75), 1.0, core_col.gamma_multiply(0.70));

    // Glowing planet disc.
    draw_radial_glow_mesh(painter, c, r * 1.15, r * 1.15, theme::with_alpha(Color32::from_rgb(164, 138, 248), 0.92 * a), Color32::TRANSPARENT, 20);
    painter.circle_filled(c, r * 0.88, theme::with_alpha(Color32::from_rgb(164, 138, 248), 0.90 * a));
    draw_radial_glow_mesh(painter, c + vec2(-r * 0.24, -r * 0.24), r * 0.66, r * 0.66, glow_color(Color32::from_rgb(206, 242, 255), 0.72 * a), Color32::TRANSPARENT, 14);

    // Front half of the orbital ring (in front of the planet disc).
    let mut front = Vec::with_capacity(HALF_SEGS + 1);
    for i in 0..=HALF_SEGS {
        let ang = (i as f32 / HALF_SEGS as f32) * std::f32::consts::PI;
        front.push(orbit_pt(ang));
    }
    draw_two_pass_polyline(painter, &front, 3.0, halo_col, 1.1, core_col);

    // Tiny orbiting moon dot tracing the tilted ellipse.
    let moon_ang = if reduced { 0.7 } else { phase * 1.45 };
    let mp = orbit_pt(moon_ang);
    draw_radial_glow_mesh(painter, mp, 2.8 * open, 2.8 * open, glow_color(Color32::from_rgb(174, 236, 255), 0.65 * a), Color32::TRANSPARENT, 10);
    painter.circle_filled(mp, 1.25 * open, theme::with_alpha(Color32::WHITE, 0.94 * a));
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

/// Smoke: slow undulating low-altitude haze blanket across the lower scrim.
fn paint_smoke_haze_band(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    const COLS: usize = 16;
    let mut mesh = Mesh::default();
    let left = bar.left();
    let w = bar.width().max(1.0);
    let base_top = bar.center().y - 1.0;
    let bot = bar.bottom();
    let haze_col = theme::with_alpha(Color32::from_rgb(198, 192, 220), 0.17 * alpha);
    for i in 0..=COLS {
        let u = i as f32 / COLS as f32;
        let x = left + w * u;
        let edge_fade = (u / 0.12).min((1.0 - u) / 0.12).clamp(0.0, 1.0);
        let wave = if reduced { 0.0 } else { (u * std::f32::consts::TAU * 1.5 - phase * 0.9).sin() * 3.0 };
        let top_y = (base_top + wave).clamp(bar.top() + 2.0, bot - 4.0);
        mesh.colored_vertex(pos2(x, top_y), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(x, bot - 2.0), haze_col.gamma_multiply(edge_fade));
    }
    for i in 0..COLS as u32 {
        let a = i * 2;
        mesh.add_triangle(a, a + 1, a + 3);
        mesh.add_triangle(a, a + 3, a + 2);
    }
    shapes.push(Shape::mesh(mesh));
}

/// Sunset: horizon glow band across lower scrim + 3 slanted sunbeam shafts.
fn paint_sunset_scrim(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let feather = (bar.width() * 0.08).clamp(12.0, 24.0);
    let xs = [bar.left(), bar.left() + feather, bar.right() - feather, bar.right()];
    let ys = [bar.center().y - 2.0, bar.bottom() - 7.0, bar.bottom() - 1.0];
    let amber = theme::with_alpha(Color32::from_rgb(255, 184, 72), 0.16 * alpha);
    let coral = theme::with_alpha(Color32::from_rgb(208, 72, 114), 0.20 * alpha);
    let mut mesh = Mesh::default();
    for (yi, &y) in ys.iter().enumerate() {
        for (xi, &x) in xs.iter().enumerate() {
            let vx = if xi == 0 || xi == 3 { 0.0 } else { 1.0 };
            let c = if vx == 0.0 || yi == 0 {
                Color32::TRANSPARENT
            } else if yi == 1 {
                amber
            } else {
                coral
            };
            mesh.colored_vertex(pos2(x, y), c);
        }
    }
    for yi in 0..2u32 {
        for xi in 0..3u32 {
            let i0 = yi * 4 + xi;
            mesh.add_triangle(i0, i0 + 1, i0 + 5);
            mesh.add_triangle(i0, i0 + 5, i0 + 4);
        }
    }
    shapes.push(Shape::mesh(mesh));

    // 3 slanted warm sunbeam shafts drifting gently across the bar.
    for si in 0..3 {
        let base_u = 0.18 + si as f32 * 0.28;
        let drift = if reduced { 0.0 } else { (phase * 0.35 + si as f32 * 1.6).sin() * 0.05 };
        let cx = bar.left() + bar.width() * (base_u + drift);
        let bw = 22.0 + si as f32 * 4.0;
        let slant = 16.0;
        let col = theme::with_alpha(Color32::from_rgb(255, 212, 116), (0.09 + 0.02 * si as f32) * alpha);
        let mut beam = Mesh::default();
        beam.colored_vertex(pos2(cx - bw * 0.5 + slant, bar.top()), col);
        beam.colored_vertex(pos2(cx + bw * 0.5 + slant, bar.top()), col);
        beam.colored_vertex(pos2(cx - bw * 0.65, bar.bottom()), Color32::TRANSPARENT);
        beam.colored_vertex(pos2(cx + bw * 0.65, bar.bottom()), Color32::TRANSPARENT);
        beam.add_triangle(0, 1, 3);
        beam.add_triangle(0, 3, 2);
        shapes.push(Shape::mesh(beam));
    }
}

/// Party: 2 soft angled spotlight cones sweeping gently from opposite corners.
fn paint_party_spotlights(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let swing = if reduced { 0.0 } else { (phase * 1.15).sin() * 34.0 };
    let beams = [
        (pos2(bar.left() + 10.0, bar.top()), pos2(bar.left() + bar.width() * 0.38 + swing, bar.bottom()), Color32::from_rgb(255, 96, 206)),
        (pos2(bar.right() - 18.0, bar.top()), pos2(bar.left() + bar.width() * 0.62 - swing, bar.bottom()), Color32::from_rgb(76, 232, 255)),
    ];
    for (apex, target, hue) in beams {
        let spread = 38.0;
        let mut cone = Mesh::default();
        cone.colored_vertex(apex, theme::with_alpha(hue, 0.17 * alpha));
        cone.colored_vertex(pos2((target.x - spread).max(bar.left()), target.y), Color32::TRANSPARENT);
        cone.colored_vertex(pos2((target.x + spread).min(bar.right()), target.y), Color32::TRANSPARENT);
        cone.add_triangle(0, 1, 2);
        shapes.push(Shape::mesh(cone));
    }
}

/// Halo: 3 faint upward-rising warm golden light shafts fanning inside the gap scrim.
fn paint_halo_shafts(shapes: &mut Vec<Shape>, gc: Pos2, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    shapes.push(radial_glow_shape(gc, 42.0, 15.0, theme::with_alpha(Color32::from_rgb(255, 234, 168), 0.24 * alpha), Color32::TRANSPARENT, 24));
    for si in -1i32..=1 {
        let sway = if reduced { 0.0 } else { (phase * 1.3 + si as f32).sin() * 2.5 };
        let top_x = gc.x + si as f32 * 15.0 + sway;
        let base_w = 5.0;
        let top_w = 11.0;
        let mut shaft = Mesh::default();
        let base_col = theme::with_alpha(Color32::from_rgb(255, 244, 198), 0.16 * alpha);
        shaft.colored_vertex(pos2(gc.x - base_w, gc.y + 6.0), base_col);
        shaft.colored_vertex(pos2(gc.x + base_w, gc.y + 6.0), base_col);
        shaft.colored_vertex(pos2(top_x - top_w, bar.top()), Color32::TRANSPARENT);
        shaft.colored_vertex(pos2(top_x + top_w, bar.top()), Color32::TRANSPARENT);
        shaft.add_triangle(0, 1, 3);
        shaft.add_triangle(0, 3, 2);
        shapes.push(Shape::mesh(shaft));
    }
}

/// Halo split-gap motif: tilted glowing elliptical halo floating above a radiating 4-point star core.
fn paint_halo_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.45 + 0.55 * pop);
    let max_r = (bar_h * 0.40).clamp(9.0, 23.0);
    let bob = if reduced { 0.0 } else { (phase * 2.4).sin() * 1.1 };
    let a = open * (0.28 + 0.72 * ignite);

    // Bright radiating 4-point star core centered in the gap.
    let star_c = c + vec2(0.0, 2.0);
    draw_bloom_disc(
        painter,
        star_c,
        3.6 * scale,
        Color32::from_rgb(255, 214, 118),
        Color32::from_rgb(255, 242, 190),
        Color32::from_rgb(255, 254, 246),
        a,
    );
    draw_diamond_glint(painter, star_c, (max_r * 0.62) * scale, Color32::from_rgb(255, 248, 220).gamma_multiply(a));

    // Tilted glowing elliptical halo ring floating above the core.
    let ring_c = c + vec2(0.0, -max_r * 0.56 + bob);
    let rx = (max_r * 0.84) * scale;
    let ry = (max_r * 0.26) * scale;
    draw_shock_ring(
        painter,
        ring_c,
        rx,
        ry,
        Stroke::new(3.2, theme::with_alpha(Color32::from_rgb(255, 214, 114), 0.34 * a)),
        Stroke::new(1.25, theme::with_alpha(Color32::from_rgb(255, 252, 232), 0.94 * a)),
    );
}

/// Arcane split-gap motif: counter-rotating geometric sigil (concentric rings + inscribed triangles).
fn paint_arcane_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.42 + 0.58 * pop);
    let r = (bar_h * 0.38).clamp(8.5, 22.0) * scale;
    let a = open * (0.28 + 0.72 * ignite);

    draw_bloom_disc(
        painter,
        c,
        r * 0.36,
        Color32::from_rgb(138, 62, 244),
        Color32::from_rgb(212, 136, 255),
        Color32::from_rgb(252, 238, 255),
        a,
    );
    draw_shock_ring(
        painter,
        c,
        r,
        r,
        Stroke::new(2.8, theme::with_alpha(Color32::from_rgb(168, 78, 255), 0.34 * a)),
        Stroke::new(1.05, theme::with_alpha(Color32::from_rgb(236, 198, 255), 0.88 * a)),
    );
    draw_shock_ring(
        painter,
        c,
        r * 0.64,
        r * 0.64,
        Stroke::new(2.0, theme::with_alpha(Color32::from_rgb(228, 128, 255), 0.24 * a)),
        Stroke::new(0.8, theme::with_alpha(Color32::from_rgb(248, 224, 255), 0.72 * a)),
    );

    if ignite > 0.05 {
        let rot1 = if reduced { 0.0 } else { phase * 0.85 };
        let rot2 = if reduced { std::f32::consts::PI } else { -phase * 0.65 + std::f32::consts::PI };
        for (rot, col) in [(rot1, Color32::from_rgb(232, 178, 255)), (rot2, Color32::from_rgb(174, 222, 255))] {
            let mut tri = Vec::with_capacity(4);
            for k in 0..=3 {
                let ang = rot + (k as f32 / 3.0) * std::f32::consts::TAU;
                tri.push(pos2(c.x + ang.cos() * r * 0.92, c.y + ang.sin() * r * 0.92));
            }
            draw_two_pass_polyline(
                painter,
                &tri,
                2.2,
                theme::with_alpha(Color32::from_rgb(162, 74, 255), 0.28 * a * ignite),
                0.95,
                theme::with_alpha(col, 0.86 * a * ignite),
            );
        }
    }
}

/// Portal split-gap motif: 4 spinning elliptical spiral arms pulling into a pinched bloom core.
fn paint_portal_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.42 + 0.58 * pop);
    let r_max = (bar_h * 0.40).clamp(9.0, 23.0) * scale;
    let a = open * (0.30 + 0.70 * ignite);
    let spin = if reduced { 0.0 } else { phase * 3.2 };

    // Outer subtle ring contour.
    draw_shock_ring(
        painter,
        c,
        r_max * 1.12,
        r_max * 0.86,
        Stroke::new(2.6, theme::with_alpha(Color32::from_rgb(84, 218, 255), 0.22 * a)),
        Stroke::new(0.85, theme::with_alpha(Color32::from_rgb(164, 118, 255), 0.45 * a)),
    );

    // 4 spinning spiral arms curving inward.
    const STEPS: usize = 12;
    let mut pts = Vec::with_capacity(STEPS + 1);
    for arm in 0..4 {
        pts.clear();
        let base_ang = spin + (arm as f32 / 4.0) * std::f32::consts::TAU;
        for s in 0..=STEPS {
            let u = s as f32 / STEPS as f32; // 0 = outer rim, 1 = pinched core
            let rad = r_max * (1.0 - 0.84 * u);
            let ang = base_ang + u * 2.35;
            pts.push(pos2(c.x + ang.cos() * rad * 1.12, c.y + ang.sin() * rad * 0.84));
        }
        let head = if arm % 2 == 0 { Color32::from_rgb(154, 248, 255) } else { Color32::from_rgb(206, 152, 255) };
        let tail = if arm % 2 == 0 { Color32::from_rgb(44, 198, 255) } else { Color32::from_rgb(138, 72, 255) };
        draw_tapered_ribbon(painter, &pts, 1.8 * scale, theme::with_alpha(head, 0.88 * a), theme::with_alpha(tail, 0.0));
        draw_two_pass_polyline(
            painter,
            &pts,
            2.4,
            theme::with_alpha(tail, 0.24 * a),
            0.9,
            theme::with_alpha(head, 0.78 * a),
        );
    }

    // Bright pinched core.
    draw_bloom_disc(
        painter,
        c,
        3.2 * scale,
        Color32::from_rgb(112, 182, 255),
        Color32::from_rgb(186, 158, 255),
        Color32::WHITE,
        a,
    );
}

/// Bass foreground: expanding elliptical double-pass shockwave rings radiating from the hit center.
fn paint_bass_shockwaves(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, reduced: bool) {
    let c = kw_rect.center();
    let max_ry = (fx_clip.height() * 0.44).max(12.0);
    for (idx, delay) in [0.0f32, 0.09].iter().enumerate() {
        let local = if reduced { 0.16 + *delay } else { elapsed - *delay };
        if local <= 0.0 || local >= 0.42 {
            continue;
        }
        let u = (local / 0.42).clamp(0.0, 1.0);
        let expand = ease_out_expo(u);
        let fade = (1.0 - u).powf(1.4) * if idx == 0 { 0.92 } else { 0.65 };
        let rx = (kw_rect.width() * 0.45).max(18.0) + 46.0 * expand;
        let ry = (5.0 + (max_ry - 5.0) * expand).min(max_ry);
        draw_shock_ring(
            painter,
            c,
            rx,
            ry,
            Stroke::new(3.2, theme::with_alpha(Color32::from_rgb(255, 134, 24), 0.34 * fade)),
            Stroke::new(1.15, theme::with_alpha(Color32::from_rgb(255, 244, 198), 0.88 * fade)),
        );
    }
}

/// Speed `mid_back`: 4 full-bar horizontal feathered motion-blur speed ribbons shooting leftward.
fn paint_speed_mid_back(shapes: &mut Vec<Shape>, bar: Rect, ignite: f32, phase: f32, reduced: bool) {
    let lanes = [0.18f32, 0.40, 0.68, 0.88];
    let w = bar.width().max(40.0);
    for (li, &yf) in lanes.iter().enumerate() {
        let speed = 1.65 + li as f32 * 0.42;
        let frac = if reduced { 0.35 + li as f32 * 0.15 } else { 1.0 - (phase * speed + li as f32 * 0.31).fract() };
        let head_x = bar.left() - 24.0 + (w + 68.0) * frac;
        let len = 46.0 + li as f32 * 14.0;
        let y = bar.top() + bar.height() * yf;
        let edge_a = ((head_x - bar.left()) / 28.0).min((bar.right() - head_x) / 28.0).clamp(0.15, 1.0);
        let a = ignite * edge_a * 0.62;
        let head_col = if li.is_multiple_of(2) {
            glow_color(Color32::from_rgb(198, 248, 255), a)
        } else {
            glow_color(Color32::from_rgb(255, 134, 72), a)
        };
        let pts = [pos2(head_x + len, y), pos2(head_x + len * 0.45, y), pos2(head_x, y)];
        shapes.push(feathered_ribbon_shape(&pts, |t| 2.0 * t.powf(0.65), head_col, Color32::TRANSPARENT));
    }
}

/// Slash foreground: fast tapered diagonal crescent slash arc whipping across `kw_rect`.
fn paint_slash_arc(painter: &egui::Painter, kw_rect: Rect, elapsed: f32, gi: usize, reduced: bool) {
    let dir_y = if gi.is_multiple_of(2) { -1.0f32 } else { 1.0 };
    let prog = if reduced { 1.0 } else { ease_out_expo((elapsed / 0.14).clamp(0.0, 1.0)) };
    let fade = if reduced { 0.82 } else { envelope_3phase(elapsed, 0.04, 0.08, 0.26) };
    if fade <= 0.01 {
        return;
    }
    let half_w = (kw_rect.width() * 0.62).max(26.0);
    let half_h = (kw_rect.height() * 0.62).max(11.0);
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
        let pt = pos2(
            omt * omt * p0.x + 2.0 * omt * t * ctrl.x + t * t * p2.x,
            omt * omt * p0.y + 2.0 * omt * t * ctrl.y + t * t * p2.y,
        );
        pts.push(pt);
    }
    // Outer cyan-magenta stacked bloom ribbon + blinding white inner core.
    draw_tapered_ribbon(
        painter,
        &pts,
        3.6,
        theme::with_alpha(Color32::from_rgb(168, 240, 255), 0.42 * fade),
        theme::with_alpha(Color32::from_rgb(232, 112, 255), 0.0),
    );
    draw_two_pass_polyline(
        painter,
        &pts,
        3.4,
        theme::with_alpha(Color32::from_rgb(128, 224, 255), 0.40 * fade),
        1.45,
        theme::with_alpha(Color32::WHITE, 0.96 * fade),
    );
    if let Some(&tip) = pts.last()
        && elapsed < 0.20
    {
        draw_diamond_glint_bloom(painter, tip, 5.2 * fade, Color32::WHITE.gamma_multiply(fade));
    }
}

// ------------------------------------------------------------------ Pack 5 cinema painters

/// Blackhole `mid_back`: gravitational lensing top/bottom glow arcs + deep violet-amber outer haze.
fn paint_blackhole_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let r = (bar_h * 0.34).clamp(7.5, 20.0) * open * (0.45 + 0.55 * pop);
    let a = open * (0.30 + 0.70 * ignite);
    shapes.push(radial_glow_shape(c, r * 3.1, r * 1.9, theme::with_alpha(Color32::from_rgb(108, 52, 198), 0.26 * a), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(c, r * 2.1, r * 1.15, glow_color(Color32::from_rgb(255, 168, 72), 0.30 * a), Color32::TRANSPARENT, 22));
    // Delicate top & bottom gravitational lensing arcs arching above/below the event horizon.
    let shimmer = if reduced { 1.0 } else { 0.85 + 0.15 * (phase * 3.0).sin() };
    for sign in [-1.0f32, 1.0] {
        let mut pts = Vec::with_capacity(13);
        for i in 0..=12 {
            let u = i as f32 / 12.0;
            let ang = -2.45 + u * 1.75; // upper arc span
            let lx = (ang + std::f32::consts::FRAC_PI_2).cos() * r * 1.32;
            let ly = sign * (ang + std::f32::consts::FRAC_PI_2).sin().abs() * r * 1.08;
            pts.push(c + vec2(lx, ly));
        }
        shapes.push(feathered_ribbon_shape(&pts, |t| 1.8 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(255, 224, 152), 0.44 * a * shimmer), Color32::TRANSPARENT));
    }
}

/// Blackhole foreground: back accretion disk -> pitch-dark event horizon -> photon ring -> front disk.
fn paint_blackhole_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.45 + 0.55 * pop);
    let r_bh = (bar_h * 0.20).clamp(4.5, 11.0) * scale;
    let a = open * (0.32 + 0.68 * ignite);
    let tilt = -0.24f32;
    let (st, ct) = tilt.sin_cos();
    let rx = r_bh * 2.55;
    let ry = r_bh * 0.62;
    let pt = |ang: f32| {
        let lx = ang.cos() * rx;
        let ly = ang.sin() * ry;
        c + vec2(lx * ct - ly * st, lx * st + ly * ct)
    };
    const SEGS: usize = 16;
    let mut back = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let ang = std::f32::consts::PI + (i as f32 / SEGS as f32) * std::f32::consts::PI;
        back.push(pt(ang));
    }
    draw_feathered_ribbon(painter, &back, |_| 2.6 * scale, theme::with_alpha(Color32::from_rgb(186, 108, 255), 0.45 * a), Color32::TRANSPARENT);
    draw_feathered_ribbon(painter, &back, |_| 1.2 * scale, glow_color(Color32::from_rgb(255, 224, 146), 0.62 * a), Color32::TRANSPARENT);

    // Pitch-dark circular event horizon + crisp white-gold photon ring.
    painter.circle_filled(c, r_bh, theme::with_alpha(Color32::from_rgb(4, 3, 10), 0.96 * open));
    draw_shock_ring(
        painter,
        c,
        r_bh * 1.06,
        r_bh * 1.06,
        Stroke::new(2.4, glow_color(Color32::from_rgb(255, 206, 118), 0.48 * a)),
        Stroke::new(0.95, theme::with_alpha(Color32::from_rgb(255, 246, 214), 0.94 * a)),
    );

    // Front half of tilted doppler-bright accretion disk.
    let mut front = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let ang = (i as f32 / SEGS as f32) * std::f32::consts::PI;
        front.push(pt(ang));
    }
    let pulse = if reduced { 1.0 } else { 0.88 + 0.12 * (phase * 4.5).sin() };
    draw_feathered_ribbon(painter, &front, |_| 3.2 * scale, theme::with_alpha(Color32::from_rgb(246, 146, 62), 0.56 * a * pulse), Color32::TRANSPARENT);
    draw_feathered_ribbon(painter, &front, |_| 1.35 * scale, glow_color(Color32::from_rgb(255, 246, 206), 0.88 * a * pulse), Color32::TRANSPARENT);
}

/// Phoenix `mid_back`: symmetrical layered crimson->tangerine->gold feathered wing blades unfolding in gap.
fn paint_phoenix_wings_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let bs = bar_scale(bar_h).min(1.48);
    let unfold = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.35 + 0.65 * unfold);
    let a = open * (0.28 + 0.72 * ignite);
    let max_h = (bar_h * 0.42).clamp(10.0, 24.0);
    let flap = if reduced { 0.0 } else { (phase * 4.2).sin() * 1.8 * bs };
    shapes.push(radial_glow_shape(c, 32.0 * bs * scale, max_h * 1.10, theme::with_alpha(Color32::from_rgb(236, 56, 22), 0.24 * a), Color32::TRANSPARENT, 24));
    shapes.push(radial_glow_shape(c, 16.0 * bs * scale, max_h * 0.78, glow_color(Color32::from_rgb(255, 194, 62), 0.36 * a), Color32::TRANSPARENT, 20));

    let blades = [
        (0.95f32, -0.78f32, 2.5f32, Color32::from_rgb(232, 48, 26)),
        (0.82, -0.40, 2.2, Color32::from_rgb(255, 118, 28)),
        (0.68, -0.05, 1.9, Color32::from_rgb(255, 186, 54)),
        (0.54, 0.28, 1.5, Color32::from_rgb(255, 238, 136)),
    ];
    for side in [-1.0f32, 1.0] {
        for &(len_k, y_k, w, col) in &blades {
            let span_x = 18.5 * bs * len_k * scale;
            let tip_y = (y_k * max_h + flap * (1.0 - y_k.abs() * 0.4)) * scale;
            let p0 = c + vec2(side * 1.8, 1.0);
            let p1 = c + vec2(side * span_x * 0.56, tip_y * 0.42 - 2.0 * scale);
            let p2 = c + vec2(side * span_x, tip_y);
            shapes.push(feathered_ribbon_shape(&[p0, p1, p2], |t| w * bs.min(1.35) * (1.0 - 0.55 * t) * scale, glow_color(col, 0.72 * a), Color32::TRANSPARENT));
        }
    }
}

fn paint_phoenix_core_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let pulse = if reduced { 1.0 } else { 0.92 + 0.08 * (phase * 5.0).sin() };
    let r = (bar_h * 0.15).clamp(3.6, 8.2) * open * (0.5 + 0.5 * pop) * pulse;
    let a = open * (0.30 + 0.70 * ignite);
    draw_bloom_disc(
        painter,
        c,
        r,
        Color32::from_rgb(255, 84, 24),
        Color32::from_rgb(255, 198, 68),
        Color32::from_rgb(255, 252, 224),
        a,
    );
    draw_diamond_glint_bloom(painter, c + vec2(0.0, -1.5), r * 1.45, Color32::from_rgb(255, 246, 192).gamma_multiply(a));
}

/// Firework `mid_back`: upward launch comet (0..0.16 s) followed by radiant apex detonation bloom.
fn paint_firework_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar: Rect, open: f32, ignite: f32, elapsed: f32, reduced: bool) {
    let a = open * (0.28 + 0.72 * ignite);
    if !reduced && elapsed < 0.16 {
        let u = (elapsed / 0.16).clamp(0.0, 1.0);
        let y_start = bar.bottom() - 2.0;
        let y_head = y_start + (c.y - y_start) * ease_out_cubic(u);
        let pts = [pos2(c.x, y_start), pos2(c.x, (y_start + y_head) * 0.5), pos2(c.x, y_head)];
        shapes.push(feathered_ribbon_shape(&pts, |t| 2.0 * t, glow_color(Color32::from_rgb(255, 224, 118), 0.85 * open), Color32::TRANSPARENT));
    } else {
        let flash = if reduced { 0.55 } else { envelope_3phase((elapsed - 0.14).max(0.0), 0.06, 0.08, 0.42) };
        shapes.push(radial_glow_shape(c, 26.0 * open * (0.7 + 0.6 * flash), 15.0 * open, glow_color(Color32::from_rgb(255, 212, 92), 0.42 * a * (0.35 + 0.65 * flash)), Color32::TRANSPARENT, 22));
        shapes.push(radial_glow_shape(c, 15.0 * open, 10.0 * open, glow_color(Color32::from_rgb(92, 238, 255), 0.28 * a * flash), Color32::TRANSPARENT, 18));
    }
}

fn paint_firework_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, elapsed: f32, reduced: bool) {
    let a = open * (0.30 + 0.70 * ignite);
    let burst_t = if reduced { 0.55 } else { ((elapsed - 0.12).max(0.0) / 0.52).clamp(0.0, 1.0) };
    if burst_t <= 0.01 {
        return;
    }
    let expand = ease_out_expo(burst_t);
    let fade = if reduced { 0.85 } else { (1.0 - burst_t).powf(0.85) };
    let r = (bar_h * 0.38).clamp(8.0, 22.0) * open * expand;
    const RAYS: usize = 12;
    for i in 0..RAYS {
        let ang = (i as f32 / RAYS as f32) * std::f32::consts::TAU;
        let dir = vec2(ang.cos(), ang.sin());
        let p0 = c + dir * (r * 0.24);
        let p1 = c + dir * r + vec2(0.0, burst_t * burst_t * 3.0);
        let col = match i % 3 {
            0 => Color32::from_rgb(255, 228, 118),
            1 => Color32::from_rgb(98, 240, 255),
            _ => Color32::from_rgb(255, 118, 210),
        };
        draw_feathered_ribbon(painter, &[p0, p1], |t| 1.3 * t, glow_color(col, 0.85 * a * fade), Color32::TRANSPARENT);
    }
    if fade > 0.1 {
        draw_diamond_glint_bloom(painter, c, 4.8 * open * fade, Color32::from_rgb(255, 250, 214).gamma_multiply(a * fade));
    }
}

/// Butterfly `mid_back`: iridescent teal->lavender->rose hinged wings with fake-3D `cos(phase)` fold.
fn paint_butterfly_wings_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.45 + 0.55 * pop);
    let flap = if reduced { 0.85 } else { 0.24 + 0.76 * (phase * 6.4).cos().abs() };
    let a = open * (0.28 + 0.72 * ignite);
    let max_r = (bar_h * 0.38).clamp(8.5, 22.0) * scale;
    shapes.push(radial_glow_shape(c, max_r * 2.1, max_r * 1.25, theme::with_alpha(Color32::from_rgb(122, 226, 232), 0.22 * a), Color32::TRANSPARENT, 22));

    for side in [-1.0f32, 1.0] {
        // Upper wing lobe (teal -> lavender)
        let up_c = c + vec2(side * max_r * 0.64 * flap, -max_r * 0.32);
        shapes.push(radial_glow_shape(up_c, max_r * 0.72 * flap, max_r * 0.54, theme::with_alpha(Color32::from_rgb(112, 240, 236), 0.72 * a), Color32::TRANSPARENT, 16));
        shapes.push(radial_glow_shape(up_c + vec2(side * 1.2 * flap, -1.0), max_r * 0.44 * flap, max_r * 0.34, glow_color(Color32::from_rgb(214, 188, 255), 0.55 * a), Color32::TRANSPARENT, 14));
        // Lower wing lobe (lavender -> rose)
        let lo_c = c + vec2(side * max_r * 0.50 * flap, max_r * 0.36);
        shapes.push(radial_glow_shape(lo_c, max_r * 0.54 * flap, max_r * 0.42, theme::with_alpha(Color32::from_rgb(246, 168, 214), 0.68 * a), Color32::TRANSPARENT, 14));
    }
}

fn paint_butterfly_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let scale = open * (0.45 + 0.55 * pop);
    let flap = if reduced { 0.85 } else { 0.24 + 0.76 * (phase * 6.4).cos().abs() };
    let a = open * (0.30 + 0.70 * ignite);
    let r = (bar_h * 0.36).clamp(8.0, 21.0) * scale;
    let rim = theme::with_alpha(Color32::from_rgb(240, 246, 255), 0.88 * a);
    // Crisp luminous body & antennae.
    painter.line_segment([c + vec2(0.0, -r * 0.42), c + vec2(0.0, r * 0.52)], Stroke::new(1.5, rim));
    for side in [-1.0f32, 1.0] {
        painter.line_segment([c + vec2(0.0, -r * 0.40), c + vec2(side * 2.8 * scale, -r * 0.72)], Stroke::new(0.85, rim.gamma_multiply(0.8)));
        // Pearlescent wing edge highlights.
        let arc_pts = [
            c + vec2(side * 1.0, -r * 0.22),
            c + vec2(side * r * 0.92 * flap, -r * 0.58),
            c + vec2(side * r * 1.04 * flap, -r * 0.05),
            c + vec2(side * r * 0.68 * flap, r * 0.55),
            c + vec2(side * 1.0, r * 0.28),
        ];
        draw_two_pass_polyline(
            painter,
            &arc_pts,
            2.2,
            theme::with_alpha(Color32::from_rgb(134, 242, 240), 0.32 * a),
            0.9,
            theme::with_alpha(Color32::from_rgb(246, 244, 255), 0.82 * a),
        );
    }
}

/// Vinyl foreground: spinning miniature glowing vinyl disc with grooves, rose-amber label, and specular wedge.
fn paint_vinyl_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let r = (bar_h * 0.38).clamp(8.5, 22.0) * open * (0.45 + 0.55 * pop);
    let a = open * (0.32 + 0.68 * ignite);
    let spin = if reduced { 0.4 } else { phase * 2.4 };

    // Dark vinyl disc body + thin luminous rim.
    painter.circle_filled(c, r, theme::with_alpha(Color32::from_rgb(18, 16, 24), 0.92 * open));
    draw_shock_ring(
        painter,
        c,
        r,
        r,
        Stroke::new(2.2, theme::with_alpha(Color32::from_rgb(244, 178, 132), 0.30 * a)),
        Stroke::new(0.95, theme::with_alpha(Color32::from_rgb(255, 228, 192), 0.82 * a)),
    );
    // 3 concentric micro-groove rings.
    for g in [0.54f32, 0.72, 0.86] {
        painter.circle_stroke(c, r * g, Stroke::new(0.65, theme::with_alpha(Color32::from_rgb(196, 184, 206), 0.26 * a)));
    }
    // Rotating diagonal specular wedge fan mesh (two opposite wedges).
    for offset in [0.0f32, std::f32::consts::PI] {
        let ang0 = spin + offset - 0.32;
        let ang1 = spin + offset + 0.32;
        let mut wedge = Mesh::default();
        wedge.colored_vertex(c, Color32::TRANSPARENT);
        for s in 0..=6 {
            let u = s as f32 / 6.0;
            let ang = ang0 + (ang1 - ang0) * u;
            let bell = (u * std::f32::consts::PI).sin();
            wedge.colored_vertex(c + vec2(ang.cos() * r * 0.96, ang.sin() * r * 0.96), glow_color(Color32::from_rgb(255, 236, 208), 0.42 * a * bell));
        }
        for s in 0..6u32 {
            wedge.add_triangle(0, 1 + s, 2 + s);
        }
        painter.add(Shape::mesh(wedge));
    }
    // Warm rose-amber center label + crisp spindle hole.
    painter.circle_filled(c, r * 0.36, theme::with_alpha(Color32::from_rgb(232, 114, 102), 0.94 * a));
    painter.circle_stroke(c, r * 0.36, Stroke::new(0.8, theme::with_alpha(Color32::from_rgb(255, 224, 174), 0.88 * a)));
    painter.circle_filled(c, (r * 0.11).max(1.0), theme::with_alpha(Color32::from_rgb(16, 14, 20), 0.95 * open));
}

/// Compass foreground: precision brass ring, 8 ticks, and damped-spring crimson/gold needle settling North.
fn paint_compass_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, elapsed: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let r = (bar_h * 0.38).clamp(8.5, 22.0) * open * (0.45 + 0.55 * pop);
    let a = open * (0.30 + 0.70 * ignite);

    let brass_core = theme::with_alpha(Color32::from_rgb(255, 236, 178), 0.90 * a);
    draw_shock_ring(
        painter,
        c,
        r,
        r,
        Stroke::new(2.8, theme::with_alpha(Color32::from_rgb(226, 174, 76), 0.34 * a)),
        Stroke::new(1.1, brass_core),
    );
    // 8 cardinal & ordinal tick marks.
    for i in 0usize..8 {
        let ang = i as f32 * std::f32::consts::FRAC_PI_4;
        let dir = vec2(ang.cos(), ang.sin());
        let len = if i.is_multiple_of(2) { 2.6 } else { 1.5 };
        painter.line_segment([c + dir * (r - len), c + dir * (r - 0.5)], Stroke::new(if i.is_multiple_of(2) { 1.1 } else { 0.75 }, brass_core.gamma_multiply(0.88)));
    }
    // Damped spring needle settling North (-PI/2).
    let osc = if reduced { 0.0 } else { (-3.4 * elapsed).exp() * (13.5 * elapsed).cos() * 1.15 };
    let needle_ang = -std::f32::consts::FRAC_PI_2 + osc;
    let dir = vec2(needle_ang.cos(), needle_ang.sin());
    let perp = vec2(-dir.y, dir.x);
    let n_tip = c + dir * (r * 0.78);
    let s_tip = c - dir * (r * 0.70);
    let w = 2.0 * open;
    // Crimson North half + Gold South half.
    let mut north = Mesh::default();
    let crimson = theme::with_alpha(Color32::from_rgb(246, 78, 86), 0.95 * a);
    north.colored_vertex(n_tip, crimson);
    north.colored_vertex(c + perp * w, crimson.gamma_multiply(0.8));
    north.colored_vertex(c - perp * w, crimson.gamma_multiply(0.8));
    north.add_triangle(0, 1, 2);
    painter.add(Shape::mesh(north));

    let mut south = Mesh::default();
    let gold = theme::with_alpha(Color32::from_rgb(252, 224, 146), 0.90 * a);
    south.colored_vertex(s_tip, gold);
    south.colored_vertex(c - perp * w, gold.gamma_multiply(0.75));
    south.colored_vertex(c + perp * w, gold.gamma_multiply(0.75));
    south.add_triangle(0, 1, 2);
    painter.add(Shape::mesh(south));
    painter.circle_filled(c, 1.35 * open, Color32::WHITE.gamma_multiply(a));
}

/// Euphoria `mid_back`: champagne-peach-gold prism corona + twin expanding light rings + sweeping prism ribbons.
fn paint_euphoria_mid_back(shapes: &mut Vec<Shape>, c: Pos2, bar: Rect, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let a = open * (0.30 + 0.70 * ignite);
    shapes.push(radial_glow_shape(c, 42.0 * open, 17.0, theme::with_alpha(Color32::from_rgb(255, 194, 148), 0.28 * a), Color32::TRANSPARENT, 26));
    shapes.push(radial_glow_shape(c, 22.0 * open, 11.5, glow_color(Color32::from_rgb(255, 240, 198), 0.42 * a), Color32::TRANSPARENT, 20));
    // Sweeping prism arc ribbons flaring left & right behind the text.
    let span = (bar.width() * 0.28).clamp(36.0, 96.0) * open;
    for side in [-1.0f32, 1.0] {
        let wave = if reduced { 0.0 } else { (phase * 2.8 + side).sin() * 2.5 };
        let pts = [
            c,
            c + vec2(side * span * 0.45, -4.0 + wave),
            c + vec2(side * span, 2.0 - wave * 0.6),
        ];
        shapes.push(feathered_ribbon_shape(&pts, |t| 2.8 * (1.0 - 0.6 * t), glow_color(Color32::from_rgb(255, 222, 168), 0.46 * a), Color32::TRANSPARENT));
    }
}

fn paint_euphoria_motif(painter: &egui::Painter, c: Pos2, bar_h: f32, open: f32, ignite: f32, phase: f32, reduced: bool) {
    let pop = if reduced { 1.0 } else { spring_overshoot(ignite) };
    let r = (bar_h * 0.36).clamp(8.0, 21.0) * open * (0.45 + 0.55 * pop);
    let a = open * (0.30 + 0.70 * ignite);
    // Twin expanding champagne light rings.
    for ri in 0usize..2 {
        let cyc = if reduced { 0.4 + ri as f32 * 0.3 } else { (phase * 0.75 + ri as f32 * 0.5).fract() };
        let rr = r * (0.45 + 0.95 * ease_out_expo(cyc));
        let fade = (1.0 - cyc) * a;
        if fade > 0.02 {
            draw_shock_ring(
                painter,
                c,
                rr,
                rr * 0.85,
                Stroke::new(2.4, glow_color(Color32::from_rgb(255, 206, 152), 0.34 * fade)),
                Stroke::new(0.95, theme::with_alpha(Color32::from_rgb(255, 248, 224), 0.82 * fade)),
            );
        }
    }
    draw_bloom_disc(painter, c, 4.2 * open, Color32::from_rgb(255, 198, 154), Color32::from_rgb(255, 236, 186), Color32::WHITE, a);
    draw_diamond_glint_bloom(painter, c, r * 0.72, Color32::from_rgb(255, 250, 226).gamma_multiply(a));
}

/// Chains foreground: interlocking metallic forged links snapping taut along the keyword baseline.
fn paint_chains_baseline(painter: &egui::Painter, kw_rect: Rect, fx_clip: Rect, elapsed: f32, ignite: f32, reduced: bool) {
    let a = ignite * if reduced { 0.85 } else { ease_out_expo((elapsed / 0.10).clamp(0.0, 1.0)) };
    if a <= 0.02 {
        return;
    }
    let recoil = if !reduced && elapsed < 0.22 {
        2.0 * envelope_3phase(elapsed, 0.03, 0.03, 0.16) * (elapsed * 34.0).cos()
    } else {
        0.0
    };
    let y = (kw_rect.bottom() + 2.5 + recoil).min(fx_clip.bottom() - 3.0);
    let x0 = kw_rect.left() - 4.0;
    let x1 = kw_rect.right() + 4.0;
    let step = 8.5f32;
    let mut x = x0 + 4.0;
    let mut idx = 0usize;
    let dark = theme::with_alpha(Color32::from_rgb(94, 110, 134), 0.88 * a);
    let bright = theme::with_alpha(Color32::from_rgb(232, 240, 252), 0.92 * a);
    while x < x1 {
        if idx.is_multiple_of(2) {
            draw_shock_ring(painter, pos2(x, y), 4.6, 2.2, Stroke::new(2.2, dark), Stroke::new(0.95, bright));
        } else {
            painter.line_segment([pos2(x - 3.6, y), pos2(x + 3.6, y)], Stroke::new(2.0, dark));
            painter.line_segment([pos2(x - 3.2, y - 0.5), pos2(x + 3.2, y - 0.5)], Stroke::new(0.85, bright));
        }
        x += step;
        idx += 1;
    }
}

/// Mercury `mid_back`: gleaming undulating liquid-chrome wave surface beneath the word.
fn paint_mercury_wave_mid_back(shapes: &mut Vec<Shape>, kw_rect: Rect, bar: Rect, ignite: f32, phase: f32, reduced: bool) {
    let x0 = (kw_rect.left() - 12.0).max(bar.left() + 4.0);
    let x1 = (kw_rect.right() + 12.0).min(bar.right() - 18.0);
    if x1 <= x0 + 10.0 {
        return;
    }
    let y_base = (kw_rect.bottom() + 1.5).min(bar.bottom() - 2.0);
    const SEGS: usize = 20;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let f = i as f32 / SEGS as f32;
        let x = x0 + (x1 - x0) * f;
        let w = if reduced { 0.0 } else { (f * std::f32::consts::TAU * 2.5 - phase * 4.2).sin() * 1.9 };
        pts.push(pos2(x, y_base + w));
    }
    shapes.push(feathered_ribbon_shape(&pts, |_| 3.8, theme::with_alpha(Color32::from_rgb(104, 122, 156), 0.46 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |_| 1.4, glow_color(Color32::from_rgb(244, 250, 255), 0.82 * ignite), Color32::TRANSPARENT));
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
            let by = (y_base + stretch).min(fx_clip.bottom() - 3.0);
            painter.line_segment([pos2(x, y_base), pos2(x, by - 0.8)], Stroke::new((1.4 - 0.6 * p).max(0.6), theme::with_alpha(Color32::from_rgb(186, 204, 232), 0.78 * ignite)));
            painter.circle_filled(pos2(x, by), 1.1 + 1.0 * p, theme::with_alpha(Color32::from_rgb(242, 248, 255), 0.92 * ignite));
        } else {
            let p = (cyc - 0.62) / 0.38;
            let fy = y_base + 6.2 + p * p * 11.0;
            let bot_fade = ((fx_clip.bottom() - fy) / 6.0).clamp(0.0, 1.0);
            let a = (1.0 - p) * bot_fade * ignite;
            if a > 0.02 {
                painter.circle_filled(pos2(x, fy), 1.8, theme::with_alpha(Color32::from_rgb(236, 244, 255), a));
            }
        }
    }
}

/// Code `mid_back`: falling digital-rain micro-glyph columns with emerald tails and crisp white heads.
fn paint_code_rain_mid_back(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let w = bar.width();
    if w < 30.0 || alpha <= 0.01 {
        return;
    }
    let cols = ((w / 18.0) as usize).clamp(6, 24);
    let h = bar.height().max(16.0);
    for ci in 0..cols {
        let seed = hash_u32((ci as u32).wrapping_mul(0x9E37_79B9) ^ 0xC0DE);
        let speed = 0.55 + ((seed & 0xFF) as f32 / 255.0) * 0.95;
        let off = ((seed >> 8) & 0xFF) as f32 / 255.0;
        let x = bar.left() + 10.0 + (ci as f32 + 0.5) * ((w - 28.0) / cols as f32);
        let frac = if reduced { off } else { (phase * speed + off).fract() };
        let head_y = bar.top() + frac * h;
        let tail_y = (head_y - 14.0).max(bar.top());
        let pts = [pos2(x, tail_y), pos2(x, (tail_y + head_y) * 0.5), pos2(x, head_y)];
        shapes.push(feathered_ribbon_shape(&pts, |t| 1.25 * t, theme::with_alpha(Color32::from_rgb(64, 240, 146), 0.34 * alpha), Color32::TRANSPARENT));
        shapes.push(Shape::rect_filled(Rect::from_center_size(pos2(x, head_y), vec2(1.8, 1.8)), 0.0, theme::with_alpha(Color32::from_rgb(226, 255, 238), 0.65 * alpha)));
    }
}

/// Forest `mid_back`: parametrically growing curling emerald vine tendrils + unfurling glowing leaves.
fn paint_forest_vines_mid_back(shapes: &mut Vec<Shape>, kw_rect: Rect, bar: Rect, elapsed: f32, ignite: f32, phase: f32, reduced: bool) {
    let grow = if reduced { 1.0 } else { ease_out_expo((elapsed / 0.55).clamp(0.0, 1.0)) };
    let y_base = (kw_rect.bottom() + 1.0).min(bar.bottom() - 2.0);
    let cx = kw_rect.center().x;
    let half_span = ((kw_rect.width() * 0.68).max(26.0)) * grow;
    shapes.push(radial_glow_shape(pos2(cx, y_base - 2.0), half_span * 1.15, 11.0, theme::with_alpha(Color32::from_rgb(56, 196, 102), 0.20 * ignite), Color32::TRANSPARENT, 20));
    for side in [-1.0f32, 1.0] {
        const SEGS: usize = 12;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let u = i as f32 / SEGS as f32;
            let x = (cx + side * half_span * u).clamp(bar.left() + 4.0, bar.right() - 18.0);
            let sway = if reduced { 0.0 } else { (phase * 2.0 + u * 3.0).sin() * 0.7 };
            let curl = (u * std::f32::consts::TAU * 1.25).sin() * 2.4 * u + sway;
            pts.push(pos2(x, y_base - curl));
        }
        shapes.push(feathered_ribbon_shape(&pts, |t| 1.8 * (1.0 - 0.5 * t), theme::with_alpha(Color32::from_rgb(82, 224, 124), 0.72 * ignite), Color32::TRANSPARENT));
        // 2 tiny unfurling glowing leaf blades along each tendril.
        for &li in &[4usize, 9usize] {
            let lp = pts[li];
            let leaf_dir = vec2(side * 2.4, -2.2 * grow);
            shapes.push(feathered_ribbon_shape(&[lp, lp + leaf_dir * 0.5, lp + leaf_dir], |t| 1.5 * (t * std::f32::consts::PI).sin(), glow_color(Color32::from_rgb(168, 255, 152), 0.62 * ignite), Color32::TRANSPARENT));
        }
    }
}

/// Ink `mid_back`: dramatic tapered sumi-e calligraphic brush stroke rimmed with gleaming liquid gold.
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
    // Gleaming liquid-gold outer accent edge behind the deep sumi-e obsidian stroke.
    shapes.push(feathered_ribbon_shape(&pts, |t| (10.5 * (0.4 + 0.6 * (t * std::f32::consts::PI).sin())).max(2.0), glow_color(Color32::from_rgb(242, 198, 86), 0.42 * ignite), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |t| (8.2 * (0.35 + 0.65 * (t * std::f32::consts::PI).sin())).max(1.5), theme::with_alpha(Color32::from_rgb(12, 14, 28), 0.78 * ignite), Color32::TRANSPARENT));
}

/// Velvet `mid_back`: ultra-luxe draped silky rose-champagne-pearl bottom shimmer ribbon.
fn paint_velvet_ribbon_mid_back(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 8.0;
    let x1 = bar.right() - 22.0;
    if x1 <= x0 + 20.0 {
        return;
    }
    let y_base = bar.bottom() - 5.5;
    const SEGS: usize = 28;
    let mut pts = Vec::with_capacity(SEGS + 1);
    for i in 0..=SEGS {
        let f = i as f32 / SEGS as f32;
        let x = x0 + (x1 - x0) * f;
        let drape = if reduced { 0.0 } else { (f * std::f32::consts::TAU * 1.8 - phase * 1.4).sin() * 2.6 };
        pts.push(pos2(x, y_base + drape));
    }
    shapes.push(feathered_ribbon_shape(&pts, |_| 6.5, theme::with_alpha(Color32::from_rgb(232, 134, 192), 0.30 * alpha), Color32::TRANSPARENT));
    shapes.push(feathered_ribbon_shape(&pts, |_| 2.4, glow_color(Color32::from_rgb(255, 224, 238), 0.44 * alpha), Color32::TRANSPARENT));
}

/// Sandstorm `mid_back`: 3 layered warm ochre/terracotta/gold wind-swept sand strata.
fn paint_sandstorm_strata_mid_back(shapes: &mut Vec<Shape>, bar: Rect, alpha: f32, phase: f32, reduced: bool) {
    let x0 = bar.left() + 4.0;
    let x1 = bar.right() - 18.0;
    if x1 <= x0 + 20.0 {
        return;
    }
    let layers = [
        (0.62f32, 1.3f32, Color32::from_rgb(212, 118, 62), 0.24f32),
        (0.76, 1.8, Color32::from_rgb(236, 162, 82), 0.26),
        (0.88, 2.3, Color32::from_rgb(252, 214, 132), 0.22),
    ];
    const SEGS: usize = 20;
    for (li, &(yf, spd, col, a_k)) in layers.iter().enumerate() {
        let y_base = bar.top() + bar.height() * yf;
        let mut pts = Vec::with_capacity(SEGS + 1);
        for i in 0..=SEGS {
            let f = i as f32 / SEGS as f32;
            let x = x0 + (x1 - x0) * f;
            let dune = if reduced { 0.0 } else { (f * std::f32::consts::TAU * 2.0 - phase * spd + li as f32).sin() * 2.0 };
            pts.push(pos2(x, y_base + dune));
        }
        shapes.push(feathered_ribbon_shape(&pts, |_| 4.8, theme::with_alpha(col, a_k * alpha), Color32::TRANSPARENT));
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

    /// Runtime state for cycling all fifty effects on synthetic showcase lines (debug builds only).
    #[derive(Default)]
    pub struct Preview {
        env_checked: bool,
        pub active: bool,
        /// `None` = auto-cycle through all 50; `Some(idx)` = pinned to one showcase line.
        pub pinned: Option<usize>,
        started_at: f64,
    }

    impl Preview {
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
                        self.pinned = match v.as_str() {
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
                        };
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
                self.started_at = now;
            } else if step {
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
            let lyrics = showcase_lyrics();
            let elapsed = (now - self.started_at).max(0.0);
            let t = match self.pinned {
                Some(idx) => idx as f64 * LINE_SECS + (elapsed % LINE_SECS),
                None => elapsed % (EffectKind::ALL.len() as f64 * LINE_SECS),
            };
            Some((lyrics, t))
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

        // Only the 18 center-motif effects open a split gap; the remaining 32 never do.
        let split_gap_effects = [
            EffectKind::Blackhole,
            EffectKind::Phoenix,
            EffectKind::Firework,
            EffectKind::Butterfly,
            EffectKind::Galaxy,
            EffectKind::Halo,
            EffectKind::Arcane,
            EffectKind::Portal,
            EffectKind::Compass,
            EffectKind::Vinyl,
            EffectKind::Euphoria,
            EffectKind::Crown,
            EffectKind::Time,
            EffectKind::Bloom,
            EffectKind::Moon,
            EffectKind::Sun,
            EffectKind::World,
            EffectKind::Heart,
        ];
        let mut split_count = 0usize;
        for kind in EffectKind::ALL {
            let expected = split_gap_effects.contains(&kind);
            assert_eq!(kind.uses_split_gap(), expected, "split-gap mismatch for {kind:?}");
            if expected {
                split_count += 1;
            }
        }
        assert_eq!(split_count, 18);
        assert_eq!(EffectKind::ALL.len() - split_count, 32);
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
        // Normal playback hits "sun" at t=10.6 -> queues burst for group 1 and opens gap.
        st.tick(1.0, 10.6, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        st.tick(1.2, 10.8, true, false, Some("en"), Some((0, 0, 3, &groups, 300.0)), false);
        assert!(st.gap_eased > 0.0);
        assert_eq!(st.pending_bursts, vec![1]);
        // Simulate painting spawning particles.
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
        assert!(st.active.is_none());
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
        // Subtle: 2 lines & 8.0 s — suppressed keyword lines still count toward COOLDOWN_LINES.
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
        assert!(st.active.is_none());

        // Manually seeking back onto missed line 1 at t=11.0 must NOT wipe cooldown and make it appear.
        st.on_seek(11.0);
        st.tick(2.1, 11.0, true, false, Some("en"), Some((1, 0, 1, &line1, 300.0)), false);
        assert!(st.active.is_none(), "seeking back onto a suppressed line must not bypass cooldown");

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
}
