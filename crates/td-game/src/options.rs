//! The Options menu during a mission: the tab bar's Options tab, or Space
//! or Escape, pauses the game and puts it up (see
//! [`td_assets::options`]), the game showing through behind it. Saved
//! games go in the user's data folder (`rustydawn/saves`).
//!
//! Game Controls changes the settings as it goes (see [`crate::prefs`]);
//! they're written when the menu closes.
//!
//! What it comes to: back to the game; the briefing movie again; a saved
//! game loaded in its place (through [`crate::campaign`], as a mission
//! is); the mission aborted, back to the main menu ("Battle control
//! terminated"); or the mission started again.
//!
//! port: GOPTIONS.CPP GameOptionsClass::Process; CONQUER.CPP
//! Keyboard_Process (KN_SPACE, KN_ESC: `Queue_Options`); TAB.CPP
//! TabClass::Set_Active (0); EVENT.CPP EventClass::Execute (OPTIONS, EXIT);
//! SCENARIO.CPP Do_Restart

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use td_assets::GameData;
use td_assets::controls::Controls;
use td_assets::options::{Choice, Mission, OptionsArt, Playing, game_options};
use td_assets::save::{FORMAT, SaveInfo, SavedGame};
use td_assets::sidebar::Hit;
use td_assets::theme::Song;
use td_assets::ui::UiArt;

use crate::campaign::Campaign;
use crate::ending::Ending;
use crate::live::Game;
use crate::movie::{MovieQueue, Start};
use crate::music::Music;
use crate::prefs::Prefs;
use crate::score::{ScoreSet, ScreenSprite, ShowDone, start_overlay, user_file};
use crate::sidebar::Sidebar;
use crate::sound::{SoundData, UiSounds};

/// What the menu is drawn with.
pub struct Art {
    pub ui: UiArt,
    pub options: OptionsArt,
}

#[derive(Resource, Clone)]
pub struct OptionsRes(pub Arc<Art>);

impl OptionsRes {
    pub fn load(data: &mut GameData) -> Result<Self> {
        Ok(Self(Arc::new(Art {
            ui: UiArt::load(data)?,
            options: OptionsArt::load(data)?,
        })))
    }
}

/// Where games are saved.
pub fn saves_dir() -> PathBuf {
    user_file("saves").unwrap_or_else(|| PathBuf::from("saves"))
}

pub struct OptionsPlugin;

impl Plugin for OptionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (open.before(crate::live::LiveSet), finish.after(ScoreSet)),
        );
    }
}

/// Opens the menu: the game paused, a copy of it for Save.
#[allow(clippy::too_many_arguments)]
fn open(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    game: Res<Game>,
    campaign: Res<Campaign>,
    art: Option<Res<OptionsRes>>,
    prefs: Res<Prefs>,
    music: Res<Music>,
    sound: Res<SoundData>,
    sidebar: Res<Sidebar>,
    cameras: Query<&Transform, With<crate::map_camera::MapCamera>>,
    (keys, mouse): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>),
    window: Single<&Window, With<PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    screens: Query<Entity, With<ScreenSprite>>,
    mut flare_aim: ResMut<crate::flares::FlareAim>,
    (lighting, rules): (
        Res<crate::lighting::LightingSettings>,
        Res<crate::fog::GameRules>,
    ),
) {
    let Some(art) = art else {
        return;
    };
    if !ending.is_playing() || game.world.game_over.is_some() {
        return;
    }
    let on_tab = mouse.just_pressed(MouseButton::Left)
        && window.cursor_position().is_some_and(|at| {
            let (x, y) = ((at.x / sidebar.scale) as i32, (at.y / sidebar.scale) as i32);
            sidebar.view.hit(sidebar.size.0, x, y) == Hit::OptionsTab
        });
    // Escape first stops aiming a flare.
    if flare_aim.active && !on_tab && keys.just_pressed(KeyCode::Escape) {
        flare_aim.active = false;
        return;
    }
    if !on_tab && !keys.any_just_pressed([KeyCode::Space, KeyCode::Escape]) {
        return;
    }
    info!("the options menu");
    let world = &game.world;
    let info = SaveInfo {
        format: FORMAT,
        description: String::new(),
        scenario: game.scenario.clone(),
        number: world.scenario.number,
        house: world.scenario.player,
    };
    let saved = SavedGame {
        seed: campaign.seed,
        carry: game.carry,
        ticks: game.ticks,
        world: world.clone(),
        view: cameras
            .single()
            .ok()
            .map(|t| [t.translation.x, t.translation.y]),
    };
    let movies = &game.movies;
    let has_movie = [&movies.brief, &movies.action]
        .iter()
        .any(|m| !m.is_empty() && sound.data.has(&format!("{m}.VQA")));
    let briefing = game.briefing.clone();
    // The game speed as it is (`[` and `]` change it too).
    let mut settings = prefs.settings;
    settings.game_speed = game.speed;
    let theme = music.theme();
    let tracks = (0..td_assets::theme::THEMES.len())
        .filter(|&i| theme.is_allowed(i))
        .collect();
    let mut controls = Controls::new(
        settings,
        game.base_palette.clone(),
        tracks,
        theme.what_is_playing(),
    );
    // The extras as the game has them now (`L`, the flags), which the
    // dialog starts from.
    let extras = crate::fog::current_extras(world, &rules.0, lighting.mode);
    controls.extras = Some(extras);
    let art = art.0.clone();
    let dir = saves_dir();
    start_overlay(&mut commands, &mut images, &screens, move |host| {
        let mission = Mission {
            playing: Playing { info, game: &saved },
            briefing: briefing.as_bytes(),
            has_movie,
        };
        let choice = game_options(&art.ui, &art.options, &mut controls, &dir, &mission, host);
        crate::score::Outcome::Options(choice)
    });
    *ending = Ending::Options;
}

/// Acts on what the menu came to.
#[allow(clippy::too_many_arguments)]
fn finish(
    mut commands: Commands,
    done: Option<ResMut<ShowDone>>,
    mut ending: ResMut<Ending>,
    mut game: ResMut<Game>,
    mut campaign: ResMut<Campaign>,
    mut queue: ResMut<MovieQueue>,
    mut music: ResMut<Music>,
    sound: Res<SoundData>,
    mut ui_sounds: ResMut<UiSounds>,
    mut prefs: ResMut<Prefs>,
    front: Option<Res<crate::front::FrontArt>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut done) = done else {
        return;
    };
    let ShowDone::Options(choice) = &mut *done else {
        return;
    };
    let choice = std::mem::replace(choice, Choice::Resume);
    commands.remove_resource::<ShowDone>();
    prefs.save();
    match choice {
        Choice::Resume => *ending = Ending::Playing,
        Choice::Restate => {
            // Restate_Mission: the briefing movie if there is one, else the
            // action movie.
            let movies = &game.movies;
            let brief = format!("{}.VQA", movies.brief);
            let name = if sound.data.has(&brief) {
                movies.brief.clone()
            } else {
                movies.action.clone()
            };
            *ending = queue.play(&sound.data, vec![name], Ending::Playing);
            music.queue(Song::PickAnother);
        }
        Choice::Load(loaded) => {
            campaign.load = Some(loaded);
            *ending = Ending::Advance;
        }
        Choice::Abort => {
            // EventClass::EXIT: the music stops, "Battle control terminated",
            // and back to the menu.
            info!("the mission is aborted");
            music.queue(Song::None);
            ui_sounds.speak("CONTROL_EXIT");
            if front.is_some() {
                *ending = Ending::Front(crate::front::Step::Title { fade: true });
            } else {
                exit.write(AppExit::Success);
            }
        }
        Choice::Restart => {
            info!("the mission starts again");
            game.restart();
            // Start_Scenario(ScenarioName, false): no briefing.
            *ending = queue.mission_start(
                &mut music,
                &sound.data,
                &game.movies,
                (&game.world.scenario, &game.briefing),
                Start::Replay,
            );
        }
    }
}
