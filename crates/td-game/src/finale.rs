//! The end of a campaign, after GDI's fifteenth mission or Nod's
//! thirteenth.
//!
//! GDI: the final movie (`GDIFINA`, or `GDIFINB` if the temple fell to
//! the ion cannon), the score screen, the ending (`GDIEND1` or `GDIEND2`),
//! then the trailers. Nod: the score screen, the final movie (`NODFINAL`),
//! the choice of a target (see [`td_assets::finale`]), that target's
//! ending (`NODEND1` to `NODEND4`), then the trailers. Then back to the
//! title and the main menu; or, if the game was started on a mission
//! named on the command line, it quits.
//!
//! Not yet: the picture shown before each trailer (`ATTRACT2.CPS`, which
//! isn't in the data), and the ion cannon, so GDI's finale is always
//! `GDIFINA`.
//!
//! port: SCENARIO.CPP Do_Win (the last missions); ENDING.CPP GDI_Ending,
//! Nod_Ending

use bevy::prelude::*;
use td_assets::finale::{TargetArt, choose_target};
use td_sim::house::House;
use td_sim::scenario::ScenarioInfo;

use crate::ending::{Ending, EndingArt};
use crate::front::FrontArt;
use crate::live::Game;
use crate::movie::MovieQueue;
use crate::score::{ScoreSet, ScreenSprite, ShowDone, finale_score_screen, start_show};
use crate::sound::SoundData;

/// Whether the mission is its campaign's last.
pub fn is_last(info: &ScenarioInfo) -> bool {
    match info.player {
        House::Good => info.number == 15,
        House::Bad => info.number == 13,
        _ => false,
    }
}

/// Where the finale has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The mission's won: GDI's final movie comes first, Nod's score.
    Start,
    /// The score screen is to come up.
    Score,
    /// Nod's choice of target is to come up.
    Targets,
    /// A show is on (see [`crate::score::start_show`]).
    Showing,
    /// Over: back to the title, or quit.
    Done,
}

/// How one of the finale's shows ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The score screen is over (the hall of fame kept).
    Scored,
    /// Nod's target, 1 to 4.
    Target(u8),
}

/// The trailers after the endings, as many as the data has.
///
/// port: ENDING.CPP GDI_Ending, Nod_Ending (the end of each)
const TRAILERS: [&str; 2] = ["TRAILER", "CC2TEASE"];

/// The ending's movie and then the trailers.
fn ending_movies(first: String) -> Vec<String> {
    std::iter::once(first)
        .chain(TRAILERS.iter().map(|n| n.to_string()))
        .collect()
}

pub struct FinalePlugin;

impl Plugin for FinalePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (begin, finish).chain().after(ScoreSet));
    }
}

/// Starts each step of the finale.
#[allow(clippy::too_many_arguments)]
fn begin(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    game: Res<Game>,
    mut sound: ResMut<SoundData>,
    ending_art: Res<EndingArt>,
    mut queue: ResMut<MovieQueue>,
    mut images: ResMut<Assets<Image>>,
    screens: Query<Entity, With<ScreenSprite>>,
    (front, mut exit): (Option<Res<FrontArt>>, MessageWriter<AppExit>),
) {
    let Ending::Finale(step) = *ending else {
        return;
    };
    let gdi = game.world.scenario.player == House::Good;
    let next = match step {
        Step::Start if gdi => {
            info!("the end of GDI's campaign");
            let movie = if game.world.temple_ioned {
                "GDIFINB"
            } else {
                "GDIFINA"
            };
            queue.play(
                &sound.data,
                vec![movie.to_string()],
                Ending::Finale(Step::Score),
            )
        }
        Step::Start => {
            info!("the end of Nod's campaign");
            Ending::Finale(Step::Score)
        }
        Step::Score => {
            let strings = &ending_art.ui.strings;
            match finale_score_screen(&mut sound.data, strings, &game.world) {
                Some(show) => {
                    start_show(&mut commands, &mut images, &screens, move |host| {
                        show(host);
                        crate::score::Outcome::Finale(Outcome::Scored)
                    });
                    Ending::Finale(Step::Showing)
                }
                None => after_score(&mut queue, &sound, gdi, game.world.temple_ioned),
            }
        }
        Step::Targets => {
            let strings = &ending_art.ui.strings;
            match TargetArt::load(&mut sound.data, strings) {
                Ok(art) => {
                    start_show(&mut commands, &mut images, &screens, move |host| {
                        crate::score::Outcome::Finale(Outcome::Target(choose_target(&art, host)))
                    });
                    Ending::Finale(Step::Showing)
                }
                Err(e) => {
                    warn!("no choice of target: {e:#}");
                    queue.play(
                        &sound.data,
                        ending_movies("NODEND1".into()),
                        Ending::Finale(Step::Done),
                    )
                }
            }
        }
        Step::Showing => return,
        Step::Done => {
            for entity in &screens {
                commands.entity(entity).despawn();
            }
            if front.is_some() {
                Ending::Front(crate::front::Step::Title { fade: true })
            } else {
                info!("the campaign is over");
                exit.write(AppExit::Success);
                Ending::Finale(Step::Showing)
            }
        }
    };
    *ending = next;
}

/// After the score screen: GDI's ending, or Nod's final movie and then the
/// choice of target.
fn after_score(queue: &mut MovieQueue, sound: &SoundData, gdi: bool, temple_ioned: bool) -> Ending {
    if gdi {
        let movie = if temple_ioned { "GDIEND2" } else { "GDIEND1" };
        queue.play(
            &sound.data,
            ending_movies(movie.into()),
            Ending::Finale(Step::Done),
        )
    } else {
        queue.play(
            &sound.data,
            vec!["NODFINAL".into()],
            Ending::Finale(Step::Targets),
        )
    }
}

/// Acts on what one of the finale's shows came to.
fn finish(
    mut commands: Commands,
    done: Option<Res<ShowDone>>,
    mut ending: ResMut<Ending>,
    mut queue: ResMut<MovieQueue>,
    sound: Res<SoundData>,
    game: Res<Game>,
) {
    let Some(ShowDone::Finale(outcome)) = done.as_deref() else {
        return;
    };
    commands.remove_resource::<ShowDone>();
    *ending = match *outcome {
        Outcome::Scored => after_score(
            &mut queue,
            &sound,
            game.world.scenario.player == House::Good,
            game.world.temple_ioned,
        ),
        Outcome::Target(target) => {
            info!("chose target {target}");
            queue.play(
                &sound.data,
                ending_movies(format!("NODEND{target}")),
                Ending::Finale(Step::Done),
            )
        }
    };
}
