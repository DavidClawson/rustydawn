//! The player's settings (see [`td_assets::settings`]), kept in
//! `CONQUER.INI` in the user's data folder, and put into effect: the game
//! speed, the scroll rate (read where the map scrolls), the volumes and
//! the music's shuffle and repeat, and the palette's visual controls
//! (the map, the sidebar, the cursor and the dialogs drawn again in the
//! adjusted palette).
//!
//! The settings change in the Options menu's Game Controls, and the game
//! speed with `[` and `]` too. They're written when the Options menu
//! closes, if the controls changed them.
//!
//! port: OPTIONS.CPP OptionsClass::Load_Settings, Save_Settings,
//! Set_Score_Volume, Set_Sound_Volume, Set_Brightness (and the other
//! visual controls' `Set_`)

use std::path::PathBuf;

use bevy::prelude::*;
use td_assets::settings::Settings;

use crate::cursor::{CursorShapes, cursor_frames};
use crate::ending::EndingArt;
use crate::live::Game;
use crate::music::Music;
use crate::render::MapRender;
use crate::score::{ScoreSet, user_file};
use crate::sidebar::Sidebar;
use crate::sound::SoundData;

#[derive(Resource)]
pub struct Prefs {
    pub settings: Settings,
    /// As the game has them now.
    applied: Settings,
    /// The controls changed them since they were last written.
    pub touched: bool,
}

fn path() -> Option<PathBuf> {
    user_file("CONQUER.INI")
}

impl Prefs {
    /// The settings as last written, or the defaults.
    pub fn load() -> Self {
        let settings = path()
            .and_then(|p| std::fs::read(p).ok())
            .map_or_else(Settings::default, |text| Settings::from_ini(&text));
        Self {
            settings,
            applied: settings,
            touched: false,
        }
    }

    /// Takes the settings as in effect already.
    pub fn mark_applied(&mut self) {
        self.applied = self.settings;
    }

    /// Writes them, if the controls changed them, keeping the rest of the
    /// file.
    pub fn save(&mut self) {
        if !self.touched {
            return;
        }
        self.touched = false;
        let Some(path) = path() else {
            return;
        };
        let existing = std::fs::read(&path).unwrap_or_default();
        let text = self.settings.to_ini(&existing);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, text));
        match written {
            Ok(()) => info!("settings saved to {}", path.display()),
            Err(e) => warn!("saving the settings to {}: {e}", path.display()),
        }
    }
}

pub struct PrefsPlugin;

impl Plugin for PrefsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, apply.after(ScoreSet).before(crate::live::LiveSet));
    }
}

/// Puts changed settings into effect.
#[allow(clippy::too_many_arguments)]
fn apply(
    mut commands: Commands,
    mut prefs: ResMut<Prefs>,
    mut game: ResMut<Game>,
    mut sound: ResMut<SoundData>,
    mut music: ResMut<Music>,
    mut ending_art: ResMut<EndingArt>,
    mut sidebar: ResMut<Sidebar>,
    mut render: ResMut<MapRender>,
    shapes: Res<CursorShapes>,
    mut images: ResMut<Assets<Image>>,
) {
    let (now, was) = (prefs.settings, prefs.applied);
    if now == was {
        return;
    }
    prefs.applied = now;
    if now.game_speed != was.game_speed {
        game.speed = now.game_speed;
    }
    if now.volume != was.volume {
        sound.audio.volume = now.volume;
    }
    if (now.score_volume, now.repeat, now.shuffle) != (was.score_volume, was.repeat, was.shuffle) {
        music.set_options(now.score_volume, now.repeat, now.shuffle);
    }
    let visual = |s: &Settings| (s.brightness, s.color, s.contrast, s.tint);
    if visual(&now) != visual(&was) {
        let palette = now.adjust_palette(&game.base_palette);
        commands.insert_resource(cursor_frames(&shapes.0, &palette, &mut images));
        ending_art.palette = palette.clone();
        game.art.palette = palette;
        game.dirty = true;
        sidebar.dirty = true;
        render.redraw();
    }
}
