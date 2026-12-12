//! The start and end of a mission. Before it starts, its movies (see
//! [`crate::movie`]), and for a mission without a briefing movie its
//! briefing: the original's message box with the mission's objective,
//! under "Mission Objective", and an OK button. At the end, "Mission
//! Accomplished" or "Mission Failed" across the middle of the battlefield,
//! in the original's VCR font, for three seconds (the original also waits
//! for the announcer to finish). After a win come its movie, the score
//! screen and the map of the world (see [`crate::score`]), then the next
//! mission (see [`crate::campaign`]).
//! After a loss, its movie, then the original's message box asks "Would
//! you like to replay this mission?": Yes starts it again (its movies
//! again, but not its briefing), No quits. Left and right move between
//! the buttons and Enter picks one, as in the original.
//!
//! port: SCENARIO.CPP Do_Win, Do_Lose, Restate_Mission; DIALOG.CPP
//! Fancy_Text_Print (TPF_VCR); MSGBOX.CPP CCMessageBox::Process (the input)

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use td_assets::ui::{Canvas, UiArt, message_box};
use td_data::text::{
    TXT_MISSION, TXT_NO, TXT_OBJECTIVE, TXT_OK, TXT_SCENARIO_LOST, TXT_SCENARIO_WON, TXT_TO_REPLAY,
    TXT_YES,
};
use td_formats::Palette;

use crate::live::{Game, cursor_world};
use crate::map_camera::MapCamera;
use crate::movie::{MovieQueue, Start};
use crate::music::Music;
use crate::sidebar::UI_LAYER;
use crate::sound::SoundData;
use td_assets::theme::Song;

/// What the ending needs from the game's data.
#[derive(Resource)]
pub struct EndingArt {
    pub ui: UiArt,
    pub palette: Palette,
}

/// Where the ending has got to.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub enum Ending {
    #[default]
    Playing,
    /// The briefing box is up, the mission waiting for its OK: whether the
    /// mouse is holding the button down.
    Briefing { pressed: Option<usize> },
    /// The banner is up, for this many more seconds.
    Banner { won: bool, left: f32 },
    /// The banner has had its time.
    Over { won: bool },
    /// The score screen or the map of the world is showing, after a win
    /// (see [`crate::score`]).
    Score,
    /// The win is done with: the next mission loads.
    Advance,
    /// Movies are playing (see [`crate::movie`]).
    Movie,
    /// Asking whether to play again: which button is lit, and which (if
    /// any) the mouse is holding down.
    Replay {
        current: usize,
        pressed: Option<usize>,
    },
    /// The title, the main menu or the choice of side (see
    /// [`crate::front`]).
    Front(crate::front::Step),
    /// The campaign's end (see [`crate::finale`]).
    Finale(crate::finale::Step),
    /// The Options menu is up, the game paused (see [`crate::options`]).
    Options,
}

impl Ending {
    /// Whether the mission is under way: ticking, and taking orders.
    pub fn is_playing(&self) -> bool {
        matches!(self, Ending::Playing)
    }
}

/// The banner's sprite.
#[derive(Component)]
pub(crate) struct Banner;

/// The message box's sprite, and its buttons on it.
#[derive(Component)]
struct Dialog {
    buttons: Vec<(i32, i32, i32, i32)>,
    size: Vec2,
    /// Where its middle is, in the world.
    centre: Vec2,
    shown: (usize, Option<usize>),
}

/// The ending's systems, which the next mission's loading follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct EndingSet;

pub struct EndingPlugin;

impl Plugin for EndingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ending>().add_systems(
            Update,
            (
                start_banner,
                keep_banner_centred,
                dialog,
                keep_dialog_centred,
            )
                .chain()
                .in_set(EndingSet),
        );
    }
}

/// The colours the VCR font prints in: white with a black edge, and a run
/// of greys.
///
/// port: DIALOG.CPP Fancy_Text_Print (fontpalette for TPF_VCR, fore WHITE,
/// back TBLACK)
const VCR_COLORS: [u8; 16] = [
    0, 15, 0, 12, 0, 0, 0, 0, 0, 15, 200, 201, 202, 203, 204, 205,
];

/// The banner's two lines as palette indices, each centred, the second 30
/// pixels below the first; and its size.
fn banner(art: &EndingArt, won: bool) -> (usize, usize, Vec<u8>) {
    let ui = &art.ui;
    let lines = [
        ui.strings.get(TXT_MISSION),
        ui.strings.get(if won {
            TXT_SCENARIO_WON
        } else {
            TXT_SCENARIO_LOST
        }),
    ];
    // Fancy_Text_Print's spacing for the VCR font.
    let spacing = 1;
    let width = lines
        .iter()
        .map(|l| ui.vcr.text_width(l, spacing))
        .max()
        .unwrap_or(0)
        .max(1) as usize;
    let height = 30 + usize::from(ui.vcr.height);
    let mut page = vec![0; width * height];
    for (i, line) in lines.iter().enumerate() {
        // Centred: the left edge is half the width left of the middle.
        let x = width as i32 / 2 - (ui.vcr.text_width(line, spacing) >> 1);
        ui.vcr.print(
            &mut page,
            width,
            line,
            (x, 30 * i as i32),
            spacing,
            &VCR_COLORS,
        );
    }
    (width, height, page)
}

/// The banner, for its three seconds; then the mission's win or lose
/// movie, before the score screen or the replay question.
///
/// port: SCENARIO.CPP Do_Win, Do_Lose (the banner, `Play_Movie(WinMovie)`,
/// `Play_Movie(LoseMovie)`)
#[allow(clippy::too_many_arguments)]
fn start_banner(
    mut commands: Commands,
    game: Res<Game>,
    art: Res<EndingArt>,
    time: Res<Time>,
    mut ending: ResMut<Ending>,
    mut images: ResMut<Assets<Image>>,
    mut queue: ResMut<MovieQueue>,
    mut music: ResMut<Music>,
    sound: Res<SoundData>,
) {
    match *ending {
        Ending::Playing => {
            let Some(won) = game.world.game_over else {
                return;
            };
            info!("mission {}", if won { "accomplished" } else { "failed" });
            let (width, height, page) = banner(&art, won);
            let image = picture(&art.palette, width, height, &page);
            commands.spawn((
                Sprite::from_image(images.add(image)),
                bevy::sprite::Anchor::TOP_CENTER,
                // Above the map, below the cursor; with the sidebar, so the
                // night doesn't darken it.
                Transform::from_xyz(0.0, 0.0, 9.0),
                RenderLayers::layer(UI_LAYER),
                Banner,
            ));
            // CountDownTimer.Set(TIMER_SECOND * 3)
            *ending = Ending::Banner { won, left: 3.0 };
        }
        Ending::Banner { won, left } => {
            let left = left - time.delta_secs();
            *ending = if left > 0.0 {
                Ending::Banner { won, left }
            } else if won {
                // Play_Movie fades the music, the movie there or not.
                music.queue(Song::None);
                queue.play(
                    &sound.data,
                    vec![game.movies.win.clone()],
                    Ending::Over { won },
                )
            } else {
                // CCMessageBox lights its first button.
                let replay = Ending::Replay {
                    current: 0,
                    pressed: None,
                };
                music.queue(Song::None);
                queue.play(&sound.data, vec![game.movies.lose.clone()], replay)
            };
        }
        Ending::Briefing { .. }
        | Ending::Over { .. }
        | Ending::Replay { .. }
        | Ending::Score
        | Ending::Advance
        | Ending::Movie
        | Ending::Front(_)
        | Ending::Finale(_)
        | Ending::Options => {}
    }
}

/// A picture of palette indices as an image, colour 0 see-through.
pub(crate) fn picture(palette: &Palette, width: usize, height: usize, pixels: &[u8]) -> Image {
    Image::new(
        Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        palette.to_rgba(pixels, true),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// The briefing or the replay question: draws the box (again, when a
/// button lights up or is pushed), and takes the answer. The briefing's OK
/// starts the mission. Yes plays the mission again from the start; No
/// quits.
///
/// port: SCENARIO.CPP Restate_Mission (`CCMessageBox(TXT_OBJECTIVE)
/// .Process(BriefingText, TXT_OK, TXT_NONE)`), Do_Lose
/// (`CCMessageBox().Process(TXT_TO_REPLAY, TXT_YES, TXT_NO)`), MSGBOX.CPP
/// CCMessageBox::Process
#[allow(clippy::too_many_arguments)]
fn dialog(
    mut commands: Commands,
    art: Res<EndingArt>,
    mut ending: ResMut<Ending>,
    mut game: ResMut<Game>,
    mut images: ResMut<Assets<Image>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MapCamera>>,
    mut dialogs: Query<(Entity, &mut Dialog, &mut Sprite)>,
    banners: Query<Entity, With<Banner>>,
    mut queue: ResMut<MovieQueue>,
    mut music: ResMut<Music>,
    sound: Res<SoundData>,
    mut exit: MessageWriter<AppExit>,
) {
    let (briefing, mut current, mut pressed) = match *ending {
        Ending::Briefing { pressed } => (true, 0, pressed),
        Ending::Replay { current, pressed } => (false, current, pressed),
        _ => return,
    };
    let text = game.briefing.clone();
    let draw = |current: usize, pressed: Option<usize>| {
        let ui = &art.ui;
        if briefing {
            message_box(
                ui,
                Some(ui.strings.get(TXT_OBJECTIVE)),
                text.as_bytes(),
                &[ui.strings.get(TXT_OK)],
                current,
                pressed,
                true,
            )
        } else {
            let labels = [ui.strings.get(TXT_YES), ui.strings.get(TXT_NO)];
            message_box(
                ui,
                None,
                ui.strings.get(TXT_TO_REPLAY),
                &labels,
                current,
                pressed,
                true,
            )
        }
    };
    let image = |images: &mut Assets<Image>, canvas: &Canvas| {
        let (w, h) = (canvas.width as usize, canvas.height as usize);
        images.add(picture(&art.palette, w, h, &canvas.pixels))
    };
    let Ok((entity, mut dialog, mut sprite)) = dialogs.single_mut() else {
        let drawn = draw(current, pressed);
        commands.spawn((
            Sprite::from_image(image(&mut images, &drawn.canvas)),
            Transform::from_xyz(0.0, 0.0, 9.5),
            RenderLayers::layer(UI_LAYER),
            Dialog {
                buttons: drawn.buttons,
                size: Vec2::new(drawn.canvas.width as f32, drawn.canvas.height as f32),
                centre: Vec2::ZERO,
                shown: (current, pressed),
            },
        ));
        return;
    };

    // The mouse, on the box's own pixels.
    let on_box = windows
        .single()
        .ok()
        .zip(cameras.single().ok())
        .and_then(|(window, (camera, transform))| cursor_world(window, camera, transform))
        .map(|world| {
            let centre = dialog.centre;
            Vec2::new(
                world.x - (centre.x - dialog.size.x / 2.0),
                (centre.y + dialog.size.y / 2.0) - world.y,
            )
        });
    let under = on_box.and_then(|p| {
        dialog.buttons.iter().position(|&(x, y, w, h)| {
            p.x >= x as f32 && p.x < (x + w) as f32 && p.y >= y as f32 && p.y < (y + h) as f32
        })
    });

    let mut answer = None;
    let count = dialog.buttons.len();
    if keys.just_pressed(KeyCode::ArrowLeft) {
        current = (current + 1) % count;
    }
    if keys.just_pressed(KeyCode::ArrowRight) {
        current = (current + 1) % count;
    }
    if keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        answer = Some(current);
    }
    if mouse.just_pressed(MouseButton::Left) {
        pressed = under;
    }
    if mouse.just_released(MouseButton::Left) {
        if pressed.is_some() && pressed == under {
            answer = pressed;
        }
        pressed = None;
    }

    match answer {
        Some(_) if briefing => {
            info!("the mission starts");
            commands.entity(entity).despawn();
            *ending = Ending::Playing;
        }
        Some(0) => {
            info!("replaying the mission");
            game.restart();
            commands.entity(entity).despawn();
            for banner in &banners {
                commands.entity(banner).despawn();
            }
            // Start_Scenario(ScenarioName, false): no briefing.
            *ending = queue.mission_start(
                &mut music,
                &sound.data,
                &game.movies,
                (&game.world.scenario, &game.briefing),
                Start::Replay,
            );
        }
        Some(_) => {
            exit.write(AppExit::Success);
        }
        None => {
            if dialog.shown != (current, pressed) {
                let drawn = draw(current, pressed);
                sprite.image = image(&mut images, &drawn.canvas);
                dialog.shown = (current, pressed);
            }
            *ending = if briefing {
                Ending::Briefing { pressed }
            } else {
                Ending::Replay { current, pressed }
            };
        }
    }
}

/// Where the middle of the map's view is on the sidebar's layer, whose
/// camera has the window's middle at its origin, and how large the view
/// shows a map pixel.
fn view_centre(window: &Window, camera: &Camera, at: &GlobalTransform) -> Option<(Vec2, f32)> {
    let middle = at.translation();
    let on_window = |world| camera.world_to_viewport(at, world).ok();
    let (centre, beside) = (on_window(middle)?, on_window(middle + Vec3::X)?);
    let centre = Vec2::new(
        centre.x - window.width() / 2.0,
        window.height() / 2.0 - centre.y,
    );
    Some((centre, beside.x - on_window(middle)?.x))
}

/// The box sits in the middle of the view (the original centres it on the
/// screen).
fn keep_dialog_centred(
    window: Single<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MapCamera>>,
    mut dialogs: Query<(&mut Transform, &mut Dialog)>,
) {
    let Ok((camera, at)) = cameras.single() else {
        return;
    };
    let Some((centre, scale)) = view_centre(&window, camera, at) else {
        return;
    };
    for (mut transform, mut dialog) in &mut dialogs {
        dialog.centre = at.translation().truncate();
        transform.translation = centre.extend(transform.translation.z);
        transform.scale = Vec3::new(scale, scale, 1.0);
    }
}

/// The banner stays in the middle of the view, its top 32 pixels above the
/// middle (in map pixels, which the view zooms).
///
/// port: SCENARIO.CPP Do_Win (`y = ... TacLeptonHeight/2 - 32`)
fn keep_banner_centred(
    window: Single<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &GlobalTransform), With<MapCamera>>,
    mut banners: Query<&mut Transform, With<Banner>>,
) {
    let Ok((camera, at)) = cameras.single() else {
        return;
    };
    let Some((centre, scale)) = view_centre(&window, camera, at) else {
        return;
    };
    for mut transform in &mut banners {
        // World y points up.
        let top = centre + Vec2::new(0.0, 32.0 * scale);
        transform.translation = top.extend(transform.translation.z);
        transform.scale = Vec3::new(scale, scale, 1.0);
    }
}
