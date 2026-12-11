//! The campaign: loading a mission, and after a win (and the score screen
//! and the map of the world where the player picks the next, see
//! [`crate::score`]) going on to it, with the player's money carried over
//! as the mission allows (see [`td_sim::campaign`]). The new mission
//! starts with its movies and briefing (see [`crate::movie`]).
//!
//! Not yet: after the campaign's last mission (GDI's 15, Nod's 13), where
//! the original plays its ending, the game quits.
//!
//! port: SCENARIO.CPP Do_Win, Start_Scenario

use std::cell::RefCell;

use anyhow::Result;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use td_assets::GameData;
use td_assets::radar::RadarArt;
use td_assets::scenario_map::{TheaterArt, briefing, load_map, movies, playable_rgba, render_view};
use td_assets::sidebar::SidebarArt;
use td_formats::StringTable;
use td_sim::house::House;
use td_sim::world::World;

use crate::cursor::{CursorShapes, cursor_frames};
use crate::ending::{Banner, Ending, EndingArt};
use crate::live::{Game, MapImage, MapSprite};
use crate::map_camera::{MapCamera, MapSize};
use crate::movie::{MovieQueue, Start};
use crate::music::Music;
use crate::score::ScreenSprite;
use crate::sidebar::Sidebar;
use crate::sound::SoundData;

/// A mission loaded: the world, its theater's art, and the map's picture.
pub struct Mission {
    pub name: String,
    pub world: World,
    pub art: TheaterArt,
    pub sidebar_art: SidebarArt,
    pub radar_art: RadarArt,
    /// The playable area's picture: width, height and RGBA.
    pub picture: (u32, u32, Vec<u8>),
    /// The mission's objective.
    pub briefing: String,
    pub movies: td_sim::campaign::Movies,
}

/// Loads a mission (a campaign name, or a path to a scenario's `.INI`
/// file), the player starting with `carry` more money as the mission
/// allows.
///
/// port: SCENARIO.CPP Start_Scenario, INI.CPP Read_Scenario_Ini (the carry
/// over)
pub fn load_mission(
    data: &mut GameData,
    strings: &StringTable,
    scenario: &str,
    seed: u32,
    carry: i32,
) -> Result<Mission> {
    let (mut world, art) = load_map(data, scenario, seed)?;
    world.add_carry_over(carry);
    let briefing = briefing(data, scenario)?;
    let movies = movies(data, scenario)?;
    let sidebar_art = SidebarArt::load(data, &world, &art.palette, strings)?;
    let radar_art = RadarArt::new(&art, world.theater);
    let page = render_view(&world, &art, Some(world.scenario.player));
    let picture = playable_rgba(&page, &world.bounds, &art.palette);
    Ok(Mission {
        name: scenario.to_string(),
        world,
        art,
        sidebar_art,
        radar_art,
        picture,
        briefing,
        movies,
    })
}

/// The map's picture as an image.
pub fn map_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

/// What the next mission is loaded with.
#[derive(Resource)]
pub struct Campaign {
    /// The C runtime `rand()`'s starting state, as the first mission's.
    pub seed: u32,
    /// The country picked on the map of the world: an index into
    /// [`td_sim::campaign::next_missions`] (C++ `ScenVar` and `ScenDir`).
    pub choice: usize,
    /// A new game, begun by choosing this side: its first mission is next.
    pub new_game: Option<House>,
}

pub struct CampaignPlugin;

impl Plugin for CampaignPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, advance.after(crate::score::ScoreSet));
    }
}

/// Once a won mission's banner has had its time, loads the next mission
/// in its place and shows its briefing; or, for a new game, the chosen
/// side's first.
///
/// port: SCENARIO.CPP Do_Win (`CarryOverMoney`, `Set_Scenario_Name`,
/// `Start_Scenario`); INIT.CPP Select_Game (SEL_START_NEW_GAME)
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn advance(
    mut commands: Commands,
    mut ending: ResMut<Ending>,
    mut game: ResMut<Game>,
    mut sound: ResMut<SoundData>,
    mut ending_art: ResMut<EndingArt>,
    mut sidebar: ResMut<Sidebar>,
    mut map_size: ResMut<MapSize>,
    mut map_image_handle: ResMut<MapImage>,
    mut map_sprites: Query<&mut Sprite, With<MapSprite>>,
    shapes: Res<CursorShapes>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<&mut Transform, With<MapCamera>>,
    banners: Query<Entity, With<Banner>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    (mut campaign, mut queue, mut music, screens): (
        ResMut<Campaign>,
        ResMut<MovieQueue>,
        ResMut<Music>,
        Query<Entity, With<ScreenSprite>>,
    ),
    mut exit: MessageWriter<AppExit>,
) {
    if *ending != Ending::Advance {
        return;
    }
    // The original picks at random where the map leaves it to chance (none
    // of the campaign's own choices do).
    let mut state = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() | 1);
    let mut pick = |low: i32, high: i32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        low + (state % (high - low + 1).max(1) as u32) as i32
    };
    let new_game = campaign.new_game.take();
    let names = match new_game {
        // Scenario 1, east (INIT.CPP: `ScenDir = SCEN_DIR_EAST`).
        Some(House::Good) => vec!["SCG01EA".to_string()],
        Some(_) => vec!["SCB01EA".to_string()],
        None => {
            let data = RefCell::new(&mut sound.data);
            let exists = |name: &str| data.borrow_mut().try_read(name).ok().flatten().is_some();
            td_sim::campaign::next_missions(&game.world.scenario, &exists, &mut pick)
        }
    };
    let Some(name) = names.get(campaign.choice).or(names.first()) else {
        info!("the campaign is over");
        exit.write(AppExit::Success);
        return;
    };
    let carry = if new_game.is_some() {
        0
    } else {
        game.world.carry_over_money()
    };
    info!("on to {name}, carrying over {carry} credits");
    let mission = match load_mission(
        &mut sound.data,
        &ending_art.ui.strings,
        name,
        campaign.seed,
        carry,
    ) {
        Ok(mission) => mission,
        Err(e) => {
            error!("loading {name}: {e:#}");
            exit.write(AppExit::error());
            return;
        }
    };

    for banner in &banners {
        commands.entity(banner).despawn();
    }
    // The choice of side's last picture, still up.
    for entity in &screens {
        commands.entity(entity).despawn();
    }
    let (width, height, rgba) = mission.picture;
    // A new image (replacing the old one in place, at another size, leaves
    // the old picture on screen).
    let old = std::mem::replace(
        &mut map_image_handle.0,
        images.add(map_image(width, height, rgba)),
    );
    images.remove(&old);
    for mut sprite in &mut map_sprites {
        sprite.image = map_image_handle.0.clone();
    }
    map_size.0 = Vec2::new(width as f32, height as f32);
    for mut transform in &mut cameras {
        transform.translation.x = 0.0;
        transform.translation.y = 0.0;
    }
    sidebar.reload(&mission.world, mission.sidebar_art, mission.radar_art);
    ending_art.palette = mission.art.palette.clone();
    commands.insert_resource(cursor_frames(&shapes.0, &mission.art.palette, &mut images));
    if let Ok(mut window) = windows.single_mut() {
        window.title = format!("rustydawn: {}", mission.name);
    }
    game.initial = mission.world.clone();
    game.scenario = mission.name.clone();
    game.carry = carry;
    game.world = mission.world;
    game.art = mission.art;
    game.briefing = mission.briefing;
    game.movies = mission.movies;
    game.pending.clear();
    game.log = None;
    game.ticks = 0;
    game.dirty = true;
    *ending = queue.mission_start(
        &mut music,
        &sound.data,
        &game.movies,
        (&game.world.scenario, &game.briefing),
        if new_game.is_some() {
            Start::ChoseSide
        } else {
            Start::Mission
        },
    );
}
