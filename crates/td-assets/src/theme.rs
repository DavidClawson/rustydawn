//! The music: which piece plays, what follows it, and when it changes.
//!
//! The game queues a piece (or silence); the current one fades out over a
//! second, and once it has stopped the queued one starts. When a piece ends
//! the next is picked: the same again for those that always repeat (the
//! score screen's and the map's), else the next in the list that the
//! campaign plays (the original's default, without shuffle or repeat).
//!
//! The 1995 game shuffles with `Sim_Random_Pick`, a draw on the simulation's
//! random numbers. The Remaster's DLL never plays music, so the simulation
//! here (which follows the DLL) doesn't draw for it; shuffling, when it is
//! offered, uses a generator of its own.
//!
//! Not in the original: the Remaster's recordings (see [`crate::jukebox`])
//! can be picked from instead, always at random, each once before any comes
//! again. The score screen and the map of the world keep their own.
//!
//! port: THEME.CPP ThemeClass

/// One piece of music (C++ `ThemeControl`).
#[derive(Debug, Clone, Copy)]
pub struct ThemeControl {
    /// The file name, without `.AUD`.
    pub name: &'static str,
    /// The mission it is first heard in, in the variation option's
    /// playlist.
    pub scenario: u8,
    /// Its length in seconds.
    pub duration: u16,
    /// Played in the normal game.
    pub normal: bool,
    /// Has a `.VAR` variation.
    pub variation: bool,
    /// Plays again and again.
    pub repeat: bool,
}

const fn theme(
    name: &'static str,
    scenario: u8,
    duration: u16,
    normal: bool,
    variation: bool,
    repeat: bool,
) -> ThemeControl {
    ThemeControl {
        name,
        scenario,
        duration,
        normal,
        variation,
        repeat,
    }
}

/// The music, in the original's order (C++ `ThemeClass::_themes`).
#[rustfmt::skip]
pub const THEMES: [ThemeControl; 37] = [
    theme("AIRSTRIK", 0, 200, false, false, false),
    theme("80MX226M", 0, 248, false, false, false),
    theme("CHRG226M", 0, 256, true, false, false),
    theme("CREP226M", 0, 222, true, false, false),
    theme("DRIL226M", 0, 272, true, false, false),
    theme("DRON226M", 0, 275, true, false, false),
    theme("FIST226M", 0, 212, true, false, false),
    theme("RECN226M", 0, 261, true, false, false),
    theme("VOIC226M", 0, 306, true, false, false),
    theme("HEAVYG", 0, 180, true, false, false),
    theme("J1", 4, 187, true, false, false),
    theme("JDI_V2", 5, 183, true, false, false),
    theme("RADIO", 6, 183, true, false, false),
    theme("RAIN", 7, 156, true, false, false),
    theme("AOI", 0, 168, true, true, false),
    theme("CCTHANG", 12, 193, true, false, false),
    theme("DIE", 11, 162, false, false, false),
    theme("FWP", 10, 53, true, false, false),
    theme("IND", 1, 175, true, false, false),
    theme("IND2", 1, 38, true, false, false),
    theme("JUSTDOIT", 9, 142, true, false, false),
    theme("LINEFIRE", 8, 125, true, false, false),
    theme("MARCH", 7, 157, true, false, false),
    theme("TARGET", 0, 173, true, false, false),
    theme("NOMERCY", 2, 204, true, false, false),
    theme("OTP", 3, 182, true, false, false),
    theme("PRP", 4, 211, true, false, false),
    theme("ROUT", 12, 121, false, true, false),
    theme("HEART", 5, 206, false, true, false),
    theme("STOPTHEM", 0, 190, true, false, false),
    theme("TROUBLE", 6, 191, true, true, false),
    theme("WARFARE", 0, 182, true, false, false),
    theme("BEFEARED", 13, 164, false, true, false),
    theme("I_AM", 6, 161, false, false, false),
    theme("WIN1", 0, 41, false, true, true),
    theme("MAP1", 0, 61, false, false, true),
    theme("VALKYRIE", 0, 306, false, false, true),
];

/// Each piece's full name, as the sound controls list it: an index into
/// the strings (C++ `ThemeControl::Fullname`). `MAP1` shares `WIN1`'s.
#[rustfmt::skip]
pub const THEME_NAMES: [usize; THEMES.len()] = [
    627, 716, 712, 715, 717, 713, 714, 719, 720, 628, 629, 630,
    631, 632, 191, 201, 205, 204, 193, 633, 197, 198, 199, 207,
    206, 195, 196, 194, 634, 200, 192, 203, 202, 208, 209, 209, 645,
];

/// "Act on Instinct", which a mission starts with when it names no music
/// of its own (C++ `THEME_AOI`).
pub const AOI: usize = 14;
/// The score screen's (C++ `THEME_WIN1`).
pub const WIN1: usize = 34;
/// The map of the world's (C++ `THEME_MAP1`).
pub const MAP1: usize = 35;

/// What to play (C++ `ThemeType` and its two special values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Song {
    /// Silence.
    None,
    /// Whatever comes next.
    PickAnother,
    /// One of [`THEMES`].
    Theme(usize),
    /// Not in the original: one of [`crate::jukebox::Jukebox::tunes`].
    Tune(usize),
}

impl Song {
    /// A piece of music by its file name (`AOI`), ignoring case; silence
    /// for anything else (the campaign's missions all say `No theme`).
    ///
    /// Not yet: the original's second try, a match within the pieces'
    /// full names as the sound options list them.
    ///
    /// port: THEME.CPP ThemeClass::From_Name
    pub fn from_name(name: &str) -> Song {
        THEMES
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
            .map_or(Song::None, Song::Theme)
    }
}

/// The music's state (C++ `ThemeClass` and its options).
#[derive(Debug, Clone)]
pub struct Theme {
    /// The piece last started (C++ `Score`): it stays after a fade.
    score: Song,
    /// What plays once the current piece stops (C++ `Pending`).
    pending: Song,
    /// Which pieces the game data has (C++ `Available`).
    available: [bool; THEMES.len()],
    /// The music volume option, 0 to 255 (C++ `Options.ScoreVolume`).
    pub volume: u8,
    /// Play the same piece again and again (C++ `Options.IsScoreRepeat`).
    pub repeat: bool,
    /// Pick the next piece at random (C++ `Options.IsScoreShuffle`).
    pub shuffle: bool,
    /// For shuffling.
    random: u32,
    /// Not in the original: the Remaster's pieces to pick from instead of
    /// the playlist, if any.
    tunes: Vec<usize>,
    /// Those of them still to come before any comes again, last first.
    to_come: Vec<usize>,
}

impl Theme {
    /// `has` says whether the game data has a file. The options are
    /// CONQUER.INI's defaults: full volume, no repeat, no shuffle.
    ///
    /// port: THEME.CPP ThemeClass::ThemeClass, ThemeClass::Scan;
    /// OPTIONS.CPP Load_Settings (ScoreVolume, IsScoreRepeat,
    /// IsScoreShuffle)
    pub fn new(has: impl Fn(&str) -> bool, seed: u32) -> Self {
        Theme {
            score: Song::None,
            pending: Song::None,
            available: THEMES.map(|t| has(&file_name(t))),
            volume: 0xFF,
            repeat: false,
            shuffle: false,
            random: seed | 1,
            tunes: Vec::new(),
            to_come: Vec::new(),
        }
    }

    /// Not in the original: picks from these pieces of the Remaster's from
    /// now on, or with none, from the playlist.
    pub fn pick_from(&mut self, tunes: Vec<usize>) {
        self.tunes = tunes;
        self.to_come.clear();
    }

    /// What a mission that names no music of its own starts with: "Act on
    /// Instinct", or any of the Remaster's pieces if it's they that play.
    pub fn opening(&mut self) -> Song {
        self.pick_tune().unwrap_or(Song::Theme(AOI))
    }

    /// The next of the Remaster's pieces, if it's they that play.
    fn pick_tune(&mut self) -> Option<Song> {
        if self.to_come.is_empty() {
            self.to_come.clone_from(&self.tunes);
            for i in (1..self.to_come.len()).rev() {
                let other = self.roll() % (i + 1);
                self.to_come.swap(i, other);
            }
            // Not the last one again, the first of the new round.
            if let [first, .., last] = &mut self.to_come[..]
                && self.score == Song::Tune(*last)
            {
                std::mem::swap(first, last);
            }
        }
        self.to_come.pop().map(Song::Tune)
    }

    fn roll(&mut self) -> usize {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 17;
        self.random ^= self.random << 5;
        self.random as usize
    }

    /// The piece last started, whether or not it is still heard (C++
    /// `What_Is_Playing`).
    pub fn what_is_playing(&self) -> Song {
        self.score
    }

    /// Queues `song` to follow the current piece, unless something is
    /// queued already; returns whether the current piece should fade out
    /// (over a second).
    ///
    /// port: THEME.CPP ThemeClass::Queue_Song
    pub fn queue(&mut self, song: Song) -> bool {
        if !matches!(self.pending, Song::None | Song::PickAnother) {
            return false;
        }
        if self.volume == 0 && song != Song::None {
            return false;
        }
        self.pending = song;
        true
    }

    /// Once the current piece has stopped (`playing` false), the queued
    /// one: returns the piece to start, if any. Call it every frame, but
    /// not while a movie plays.
    ///
    /// port: THEME.CPP ThemeClass::AI, ThemeClass::Play_Song
    pub fn ai(&mut self, playing: bool) -> Option<Song> {
        if self.volume == 0 || playing || self.pending == Song::None {
            return None;
        }
        if self.pending == Song::PickAnother {
            self.pending = self.next_song(self.score);
        }
        let song = self.pending;
        self.score = song;
        self.pending = Song::PickAnother;
        matches!(song, Song::Theme(_) | Song::Tune(_)).then_some(song)
    }

    /// Stops the music for good (C++ `Stop`): nothing is playing or queued.
    pub fn stop(&mut self) {
        self.score = Song::None;
        self.pending = Song::None;
    }

    /// What follows `song`: itself if it repeats, else the next allowed
    /// piece in the list (or, shuffling, any other at random).
    ///
    /// port: THEME.CPP ThemeClass::Next_Song
    pub fn next_song(&mut self, song: Song) -> Song {
        let current = match song {
            Song::None => return self.next_song(Song::PickAnother),
            Song::PickAnother => None,
            Song::Theme(index) => {
                if THEMES[index].repeat || self.repeat {
                    return song;
                }
                Some(index)
            }
            Song::Tune(_) if self.repeat => return song,
            Song::Tune(_) => None,
        };
        if let Some(tune) = self.pick_tune() {
            return tune;
        }
        if !(0..THEMES.len()).any(|i| self.is_allowed(i)) {
            return Song::None;
        }
        if self.shuffle {
            loop {
                let pick = self.roll() % THEMES.len();
                if Some(pick) != current && self.is_allowed(pick) {
                    return Song::Theme(pick);
                }
            }
        }
        // From THEME_PICK_ANOTHER the original counts up through
        // THEME_NONE (reading before the table); that entry is taken as
        // not allowed.
        let mut index = current.map_or(0, |i| (i + 1) % THEMES.len());
        while !self.is_allowed(index) {
            index = (index + 1) % THEMES.len();
        }
        Song::Theme(index)
    }

    /// Whether a piece is in the normal game's playlist and the data has
    /// it. (The variation option's playlist isn't offered.)
    ///
    /// port: THEME.CPP ThemeClass::Is_Allowed
    pub fn is_allowed(&self, index: usize) -> bool {
        self.available[index] && THEMES[index].normal
    }
}

/// A piece's file: `AOI.AUD`. (Its `.VAR` variation is for the variation
/// option, not offered.)
///
/// port: THEME.CPP ThemeClass::Theme_File_Name
pub fn file_name(theme: ThemeControl) -> String {
    format!("{}.AUD", theme.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Theme {
        Theme::new(|_| true, 1)
    }

    #[test]
    fn names_are_the_files() {
        assert_eq!(Song::from_name("aoi"), Song::Theme(AOI));
        assert_eq!(Song::from_name("No theme"), Song::None);
        assert_eq!(THEMES[WIN1].name, "WIN1");
        assert_eq!(THEMES[MAP1].name, "MAP1");
    }

    #[test]
    fn a_queued_piece_follows_once_the_current_one_stops() {
        let mut theme = all();
        assert!(theme.queue(Song::Theme(AOI)));
        assert_eq!(theme.ai(true), None);
        assert_eq!(theme.ai(false), Some(Song::Theme(AOI)));
        assert_eq!(theme.what_is_playing(), Song::Theme(AOI));
        // While it plays nothing changes; then the next in the list.
        assert_eq!(theme.ai(true), None);
        assert_eq!(theme.ai(false), Some(Song::Theme(15)));
        assert_eq!(
            theme.ai(false),
            Some(Song::Theme(17)),
            "DIE isn't in the playlist"
        );
    }

    #[test]
    fn silence_fades_the_piece_and_it_is_not_replaced() {
        let mut theme = all();
        theme.queue(Song::Theme(AOI));
        theme.ai(false);
        assert!(theme.queue(Song::None));
        // Something queued already keeps its place.
        assert!(theme.queue(Song::Theme(WIN1)));
        assert!(!theme.queue(Song::Theme(MAP1)));
        assert_eq!(theme.ai(false), Some(Song::Theme(WIN1)));
        assert!(theme.queue(Song::None));
        assert_eq!(theme.ai(false), None);
        // The faded piece is still what was playing.
        assert_eq!(theme.what_is_playing(), Song::Theme(WIN1));
    }

    #[test]
    fn some_pieces_repeat() {
        let mut theme = all();
        theme.queue(Song::Theme(MAP1));
        assert_eq!(theme.ai(false), Some(Song::Theme(MAP1)));
        assert_eq!(theme.ai(false), Some(Song::Theme(MAP1)));
    }

    #[test]
    fn the_first_pick_is_the_first_allowed_piece() {
        let mut theme = all();
        theme.queue(Song::PickAnother);
        assert_eq!(theme.ai(false), Some(Song::Theme(2)));
        // Without the Covert Operations music, HEAVYG.
        let mut theme = Theme::new(|name| !name.contains("226M"), 1);
        theme.queue(Song::PickAnother);
        assert_eq!(theme.ai(false), Some(Song::Theme(9)));
        // The list wraps round after WARFARE.
        assert_eq!(theme.next_song(Song::Theme(31)), Song::Theme(9));
    }

    #[test]
    fn shuffling_never_picks_the_same_piece_twice_running() {
        let mut theme = all();
        theme.shuffle = true;
        let mut song = Song::Theme(AOI);
        for _ in 0..100 {
            let next = theme.next_song(song);
            assert_ne!(next, song);
            let Song::Theme(index) = next else { panic!() };
            assert!(theme.is_allowed(index));
            song = next;
        }
    }

    #[test]
    fn the_remaster_s_pieces_each_come_once_before_any_comes_again() {
        let mut theme = all();
        theme.pick_from(vec![3, 5, 8, 13]);
        let first = theme.opening();
        theme.queue(first);
        let mut heard = vec![theme.ai(false).unwrap()];
        for _ in 1..40 {
            heard.push(theme.ai(false).unwrap());
        }
        assert_eq!(heard[0], first);
        assert!(heard.windows(2).all(|w| w[0] != w[1]));
        for round in heard.chunks(4) {
            for tune in [3, 5, 8, 13] {
                assert!(round.contains(&Song::Tune(tune)), "{round:?}");
            }
        }
        // The map of the world's still plays on, and the repeat option
        // holds for these too.
        assert_eq!(theme.next_song(Song::Theme(MAP1)), Song::Theme(MAP1));
        theme.repeat = true;
        assert_eq!(theme.next_song(Song::Tune(5)), Song::Tune(5));
        // Back to the playlist.
        theme.repeat = false;
        theme.pick_from(Vec::new());
        assert_eq!(theme.opening(), Song::Theme(AOI));
        assert_eq!(theme.next_song(Song::Tune(5)), Song::Theme(2));
    }

    #[test]
    fn no_volume_no_music() {
        let mut theme = all();
        theme.volume = 0;
        assert!(!theme.queue(Song::Theme(AOI)));
        assert!(theme.queue(Song::None));
        assert_eq!(theme.ai(false), None);
    }
}
