//! The front of the game, when no scenario is named: Westwood's logo, then
//! the title with the main menu over it (see [`td_assets::front`]) and its
//! music. Start New Game goes on to choosing a side, then that side's
//! first briefing and its first mission. Intro & Sneak Peek plays the
//! introduction and the trailers, then comes back to the menu. Exit Game
//! fades out and quits. Load Mission puts up the list of saved games over
//! the title, and goes on with the one picked. The buttons for what isn't
//! here yet (the Covert Operations, the internet, multiplayer) say so.
//!
//! The first time the game is run it goes straight from the introduction
//! to choosing a side, as the original does after it's installed; a note
//! in the user's data folder (`CONQUER.INI`, `PlayIntro=No`, as the
//! original wrote) says it has been.
//!
//! Not yet: the attract mode (a recorded game, after a while at the menu
//! untouched), the version number in the corner, and the pictures shown
//! between the trailers (`ATTRACT2.CPS`, which isn't in the data).
//!
//! port: INIT.CPP Init_Game (`Play_Intro`), Select_Game; STARTUP.CPP
//! (`PlayIntro`); INTRO.CPP Choose_Side

use std::sync::Arc;

use anyhow::Result;
use bevy::prelude::*;
use td_assets::GameData;
use td_assets::front::{
    MenuArt, MenuChoice, SideArt, choose_side, fade_in_title, fade_out_menu, main_menu, notice,
};
use td_assets::show::Host;
use td_assets::theme::{MAP1, Song};
use td_assets::ui::UiArt;
use td_formats::StringTable;
use td_sim::house::House;

use crate::campaign::Campaign;
use crate::ending::Ending;
use crate::movie::MovieQueue;
use crate::music::Music;
use crate::score::{ScoreSet, ScreenSprite, ShowDone, start_show, user_file};
use crate::sound::SoundData;

/// How a front of the game's show ended.
pub enum Outcome {
    /// A button on the main menu.
    Menu(MenuChoice),
    /// The side chosen.
    Side(House),
    /// A saved game, to go on with.
    Load(Box<(td_assets::save::SaveInfo, td_assets::save::SavedGame)>),
    /// The menu has faded out: the game quits.
    Quit,
}

/// Where the front of the game has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The title and menu are to come up, fading in from black or not.
    Title { fade: bool },
    /// The choice of side is to come up.
    Sides,
    /// A show is on (see [`crate::score::start_show`]).
    Showing,
}

/// What the front of the game shows.
pub struct Art {
    menu: MenuArt,
    sides: SideArt,
    ui: UiArt,
    options: td_assets::options::OptionsArt,
}

#[derive(Resource, Clone)]
pub struct FrontArt(Arc<Art>);

impl FrontArt {
    pub fn load(data: &mut GameData) -> Result<Self> {
        let strings = StringTable::from_bytes(data.read("CONQUER.ENG")?);
        Ok(Self(Arc::new(Art {
            menu: MenuArt::load(data, &strings)?,
            sides: SideArt::load(data, &strings)?,
            ui: UiArt::load(data)?,
            options: td_assets::options::OptionsArt::load(data)?,
        })))
    }
}

/// The trailers after the introduction, as many as the data has.
///
/// port: INIT.CPP Select_Game (SEL_INTRO)
const TRAILERS: [&str; 5] = ["INTRO2", "TRAILER", "SIZZLE", "SIZZLE2", "CC2TEASE"];

/// Where the game starts: the introduction then the choice of side the
/// first time, else the logo then the title.
///
/// port: INIT.CPP Init_Game (`Play_Intro(true)`), Select_Game
/// (`Special.IsFromInstall`); STARTUP.CPP (`PlayIntro`)
pub fn start(queue: &mut MovieQueue, data: &GameData) -> Ending {
    if first_run() {
        queue.play(data, vec!["INTRO2".into()], Ending::Front(Step::Sides))
    } else {
        queue.play(
            data,
            vec!["LOGO".into()],
            Ending::Front(Step::Title { fade: true }),
        )
    }
}

/// Whether the game hasn't been run before; from now on, it has.
fn first_run() -> bool {
    let Some(path) = user_file("CONQUER.INI") else {
        return false;
    };
    let text = std::fs::read(&path).unwrap_or_default();
    let ini = td_formats::profile::Profile::new(&text);
    let first = !ini
        .string("Intro", "PlayIntro", 16)
        .is_some_and(|v| v.eq_ignore_ascii_case("No"));
    if first {
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, noting_intro(&text)));
        if let Err(e) = written {
            warn!("couldn't note the first run in {}: {e}", path.display());
        }
    }
    first
}

/// The settings file's text with `PlayIntro=No` in its `[Intro]`, the
/// rest kept (the settings are in `[Options]`).
fn noting_intro(existing: &[u8]) -> String {
    let mut out = String::from("[Intro]\r\nPlayIntro=No\r\n");
    let mut in_intro = false;
    for line in String::from_utf8_lossy(existing).lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_intro = trimmed.eq_ignore_ascii_case("[Intro]");
            if !in_intro {
                out.push_str("\r\n");
            }
        }
        if !in_intro && !trimmed.is_empty() {
            out.push_str(line);
            out.push_str("\r\n");
        }
    }
    out
}

pub struct FrontPlugin;

impl Plugin for FrontPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (begin, finish).chain().after(ScoreSet));
    }
}

/// Puts the title and menu up, or the choice of side.
fn begin(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    art: Option<Res<FrontArt>>,
    mut images: ResMut<Assets<Image>>,
    mut music: ResMut<Music>,
    screens: Query<Entity, With<ScreenSprite>>,
) {
    let Ending::Front(step) = *ending else {
        return;
    };
    let Some(art) = art else {
        return;
    };
    let art = art.0.clone();
    match step {
        Step::Title { fade } => {
            // The map's theme, as the menu first comes up (and after the
            // trailers).
            if fade {
                music.queue(Song::Theme(MAP1));
            }
            start_show(&mut commands, &mut images, &screens, move |host| {
                if fade {
                    fade_in_title(&art.menu, host);
                }
                crate::score::Outcome::Front(menu(&art, host))
            });
        }
        Step::Sides => {
            start_show(&mut commands, &mut images, &screens, move |host| {
                crate::score::Outcome::Front(Outcome::Side(choose_side(&art.sides, host)))
            });
        }
        Step::Showing => return,
    }
    *ending = Ending::Front(Step::Showing);
}

/// The main menu until a button that leads somewhere is pressed.
///
/// port: INIT.CPP Select_Game (the menu's loop)
fn menu(art: &Art, host: &mut dyn Host) -> Outcome {
    loop {
        let choice = main_menu(&art.menu, &art.ui, host);
        match choice {
            MenuChoice::StartNewGame | MenuChoice::Intro => {
                // Theme.Fade_Out()
                host.theme(Song::None);
                return Outcome::Menu(choice);
            }
            MenuChoice::Exit => {
                host.theme(Song::None);
                fade_out_menu(&art.menu, &art.ui, host);
                return Outcome::Quit;
            }
            MenuChoice::LoadMission => {
                let palette = art.menu.palette();
                let look = td_assets::options::Look {
                    ui: &art.ui,
                    art: &art.options,
                    palette: &palette,
                    in_main_loop: false,
                    behind: &art.menu.title.pixels,
                };
                let dir = crate::options::saves_dir();
                if let Some(loaded) = td_assets::options::load_from_menu(&look, &dir, host) {
                    host.theme(Song::None);
                    return Outcome::Load(loaded);
                }
            }
            MenuChoice::NewMissions | MenuChoice::Internet | MenuChoice::Multiplayer => {
                notice(&art.menu, &art.ui, b"Not available yet.", host);
            }
        }
    }
}

/// Acts on what a show came to.
fn finish(
    mut commands: Commands,
    done: Option<ResMut<ShowDone>>,
    mut ending: ResMut<Ending>,
    mut queue: ResMut<MovieQueue>,
    sound: Res<SoundData>,
    mut campaign: ResMut<Campaign>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut done) = done else {
        return;
    };
    let ShowDone::Front(outcome) = &mut *done else {
        return;
    };
    let outcome = std::mem::replace(outcome, Outcome::Quit);
    commands.remove_resource::<ShowDone>();
    match outcome {
        Outcome::Menu(MenuChoice::StartNewGame) => *ending = Ending::Front(Step::Sides),
        Outcome::Menu(_) => {
            let names = TRAILERS.iter().map(|n| n.to_string()).collect();
            *ending = queue.play(
                &sound.data,
                names,
                Ending::Front(Step::Title { fade: true }),
            );
        }
        Outcome::Side(house) => {
            info!("chose {house:?}");
            campaign.new_game = Some(house);
            *ending = Ending::Advance;
        }
        Outcome::Load(loaded) => {
            campaign.load = Some(loaded);
            *ending = Ending::Advance;
        }
        Outcome::Quit => {
            exit.write(AppExit::Success);
        }
    }
}
