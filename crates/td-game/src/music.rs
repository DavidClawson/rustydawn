//! The music (see [`td_assets::theme`]): a mission starts with "Act on
//! Instinct" (or the piece its INI names) once its movies are over, and
//! the playlist carries on from there; each movie fades the music out; the
//! score screen and the map of the world have their own. A piece is
//! decoded on a thread of its own, then played through the mixer's music
//! track at the music volume option (full, as CONQUER.INI's default). M
//! mutes it with the sounds.
//!
//! Not in the original: with `--music`, or the Extras dialog's Music, the
//! Remaster's recordings play instead, in random order (see
//! [`td_assets::jukebox`]). They're read from its install, and decoded as
//! they play.
//!
//! port: THEME.CPP ThemeClass; CONQUER.CPP Main_Loop (a piece picked when
//! none is playing), Play_Movie (`Theme.Queue_Song`); SCENARIO.CPP
//! Start_Scenario (`THEME_AOI`)

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bevy::prelude::*;
use td_assets::GameData;
use td_assets::audio::Pcm;
use td_assets::controls::ListedTune;
use td_assets::jukebox::{Jukebox, Playlist};
use td_assets::theme::{Song, THEMES, Theme, file_name};
use td_formats::{Aud, MsAdpcm};
use td_sim::campaign::Movies;
use td_sim::scenario::ScenarioInfo;

use crate::ending::{Ending, EndingSet};
use crate::sound::{SharedMixer, SoundData};

/// How long the music takes to fade out (C++ `THEME_DELAY`, a second).
const FADE: f32 = 1.0;

/// The music's state, and the piece being decoded.
#[derive(Resource)]
pub struct Music {
    theme: Theme,
    /// The current piece is to fade out.
    fade: bool,
    loading: Option<Mutex<Receiver<Sound>>>,
    /// The Remaster's music, if it's there.
    jukebox: Option<Jukebox>,
    playlist: Playlist,
}

/// A piece ready to play.
enum Sound {
    Classic(Pcm),
    /// With its loudness.
    Remastered(MsAdpcm, f32),
}

impl Music {
    pub fn new(data: &GameData) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.subsec_nanos());
        Music {
            theme: Theme::new(|name| data.has(name), seed),
            fade: false,
            loading: None,
            jukebox: None,
            playlist: Playlist::Classic,
        }
    }

    /// The Remaster's music, to choose from.
    pub fn set_jukebox(&mut self, jukebox: Option<Jukebox>) {
        self.jukebox = jukebox;
    }

    /// Whether the Remaster's music is there.
    pub fn has_tunes(&self) -> bool {
        self.jukebox.is_some()
    }

    /// The Remaster's music, for the sound controls.
    pub fn listed(&self) -> Vec<ListedTune> {
        self.jukebox.as_ref().map_or_else(Vec::new, ListedTune::all)
    }

    /// Which music plays from the next piece on (the classic, if the
    /// Remaster's isn't there).
    pub fn set_playlist(&mut self, playlist: Playlist) {
        self.playlist = playlist;
        let tunes = self.jukebox.as_ref().map_or(&[][..], |j| &j.tunes);
        let picked = (0..tunes.len()).filter(|&i| playlist.has(&tunes[i]));
        self.theme.pick_from(picked.collect());
    }

    /// Plays what a mission with no music of its own starts with.
    pub fn queue_opening(&mut self) {
        let song = self.theme.opening();
        self.queue(song);
    }

    /// The music's state.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The music options: its volume, and whether a piece repeats or the
    /// next is picked at random.
    pub fn set_options(&mut self, volume: u8, repeat: bool, shuffle: bool) {
        self.theme.volume = volume;
        self.theme.repeat = repeat;
        self.theme.shuffle = shuffle;
    }

    /// Queues a piece (or silence) to follow the current one, which fades
    /// out.
    ///
    /// port: THEME.CPP ThemeClass::Queue_Song
    pub fn queue(&mut self, song: Song) {
        if self.theme.queue(song) {
            self.fade = true;
        }
    }

    /// Plays whatever comes next. (Of the Remaster's, even after a piece
    /// that always plays again, as the map of the world's does.)
    pub fn queue_another(&mut self) {
        match self.playlist {
            Playlist::Classic => self.queue(Song::PickAnother),
            _ => self.queue_opening(),
        }
    }

    /// The music as a mission starts: each of Start_Scenario's movies
    /// fades it (whether or not the movie is there), the action movie
    /// queues the mission's own piece, and without one "Act on Instinct"
    /// follows. `briefing` is false for a replay; `briefed` says whether
    /// the briefing movie is there.
    ///
    /// port: SCENARIO.CPP Start_Scenario, CONQUER.CPP Play_Movie
    pub fn mission_start(
        &mut self,
        info: &ScenarioInfo,
        movies: &Movies,
        briefing: bool,
        briefed: bool,
    ) {
        let transit = Song::from_name(&movies.theme);
        if info.number < 20 {
            if info.number != 1 || info.player == td_sim::house::House::Good {
                self.queue(Song::None);
            }
            if briefing {
                self.queue(Song::None);
            }
            self.queue(transit);
            if transit == Song::None {
                self.queue_opening();
            }
        } else {
            self.queue(Song::None);
            self.queue(transit);
            // NEWMENU: after the briefing box, for a mission without a
            // briefing movie.
            if !briefed && transit == Song::None {
                self.queue_opening();
            }
        }
    }
}

pub struct MusicPlugin;

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (follow_choice, play).chain().after(EndingSet));
    }
}

/// The Extras dialog's choice of music, at once: what's playing fades out
/// for a piece of the new choice.
fn follow_choice(prefs: Res<crate::prefs::Prefs>, mut music: ResMut<Music>) {
    let wanted = prefs.extras.music;
    if wanted != music.playlist {
        music.set_playlist(wanted);
        if music.has_tunes() {
            music.queue_opening();
        }
    }
}

/// Fades, starts the next piece once the last has stopped, and keeps the
/// volume.
fn play(
    mut music: ResMut<Music>,
    mut sound: ResMut<SoundData>,
    mixer: Res<SharedMixer>,
    ending: Res<Ending>,
) {
    // The game's loop starts a piece when there's none.
    if ending.is_playing() && music.theme.what_is_playing() == Song::None {
        music.queue(Song::PickAnother);
    }
    let Ok(mut mixer) = mixer.0.lock() else {
        return;
    };
    if std::mem::take(&mut music.fade) {
        mixer.fade_music(FADE);
    }
    let muted = sound.audio.volume == 0;
    let volume = if muted { 0 } else { music.theme.volume };
    let received = music.loading.as_ref().map(|loading| {
        loading
            .lock()
            .map_or(Err(TryRecvError::Disconnected), |r| r.try_recv())
    });
    match received {
        Some(Ok(piece)) => {
            match piece {
                Sound::Classic(pcm) => mixer.play_music(&pcm, volume),
                Sound::Remastered(sound, loudness) => mixer.play_tune(sound, volume, loudness),
            }
            music.loading = None;
        }
        Some(Err(TryRecvError::Disconnected)) => music.loading = None,
        Some(Err(TryRecvError::Empty)) | None => {}
    }
    mixer.set_music_volume(volume);
    // Nothing new starts while a movie plays.
    if *ending == Ending::Movie {
        return;
    }
    let playing = mixer.music_playing() || music.loading.is_some();
    let Some(song) = music.theme.ai(playing) else {
        return;
    };
    mixer.stop_music();
    drop(mixer);
    let index = match song {
        Song::Theme(index) => index,
        Song::Tune(tune) => {
            let Some(jukebox) = music.jukebox.clone() else {
                return;
            };
            info!("music {}", jukebox.tunes[tune].title);
            let (to_main, from_thread) = channel();
            std::thread::spawn(move || match jukebox.read(tune) {
                Ok(sound) => {
                    let _ = to_main.send(Sound::Remastered(sound, jukebox.tunes[tune].loudness));
                }
                Err(e) => warn!("can't play it: {e:#}"),
            });
            music.loading = Some(Mutex::new(from_thread));
            return;
        }
        Song::None | Song::PickAnother => return,
    };
    let name = file_name(THEMES[index]);
    let bytes = match sound.data.try_read(&name) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return,
        Err(e) => {
            warn!("can't play {name}: {e:#}");
            return;
        }
    };
    info!("music {}", THEMES[index].name);
    let (to_main, from_thread) = channel();
    std::thread::spawn(move || match Aud::from_bytes(&bytes) {
        Ok(aud) => {
            let _ = to_main.send(Sound::Classic(Pcm::from_aud(&aud)));
        }
        Err(e) => warn!("can't play {name}: {e}"),
    });
    music.loading = Some(Mutex::new(from_thread));
}
