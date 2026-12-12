//! The campaign: loading a mission, and after a win (and the score screen
//! and the map of the world where the player picks the next, see
//! [`crate::score`]) going on to it, with the player's money carried over
//! as the mission allows (see [`td_sim::campaign`]). The new mission
//! starts with its movies and briefing (see [`crate::movie`]). After the
//! campaign's last mission (GDI's 15, Nod's 13), the ending comes instead
//! (see [`crate::finale`]).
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
use td_assets::save::{SaveInfo, SavedGame};
use td_assets::scenario_map::{CELL_PIXELS, TheaterArt, briefing, load_map, movies};
use td_assets::sidebar::SidebarArt;
use td_formats::StringTable;
use td_sim::house::House;
use td_sim::map::MapBounds;
use td_sim::trigger::WAYPT_HOME;
use td_sim::world::World;

use crate::cursor::{CursorShapes, cursor_frames};
use crate::ending::{Banner, Ending, EndingArt};
use crate::live::Game;
use crate::map_camera::{MapCamera, MapSize};
use crate::movie::{MovieQueue, Start};
use crate::music::Music;
use crate::score::ScreenSprite;
use crate::sidebar::Sidebar;
use crate::sound::SoundData;

/// A mission loaded: the world, its theater's art, and the size of its
/// playable area.
pub struct Mission {
    pub name: String,
    pub world: World,
    pub art: TheaterArt,
    pub sidebar_art: SidebarArt,
    pub radar_art: RadarArt,
    /// The playable area's width and height in pixels.
    pub size: (u32, u32),
    /// The mission's objective.
    pub briefing: String,
    pub movies: td_sim::campaign::Movies,
}

/// Where the camera starts a mission: the scenario's home waypoint is the
/// top-left cell of the original's view, 20×16 cells kept on the map; the
/// window's, which may be bigger, has the same middle.
///
/// port: DISPLAY.CPP DisplayClass::Read_INI (the Waypoints part),
/// DisplayClass::Set_Tactical_Position
fn start_view(home: i32, b: &MapBounds) -> [f32; 2] {
    const VIEW: (i32, i32) = (20, 16);
    // The view's left or top edge, from the playable area's.
    let edge = |at: i32, size: i32, view: i32| at.min(size - view).max(0);
    let left = edge(home % 64 - b.x, b.width, VIEW.0);
    let top = edge(home / 64 - b.y, b.height, VIEW.1);
    // The map is drawn centred on the origin, y up.
    let middle = |edge: i32, view: i32, size: i32| {
        (edge as f32 + (view.min(size) - size) as f32 / 2.0) * CELL_PIXELS as f32
    };
    [
        middle(left, VIEW.0, b.width),
        -middle(top, VIEW.1, b.height),
    ]
}

/// The first mission's view, as the game opens.
pub(crate) fn look_home(game: Res<Game>, mut cameras: Query<&mut Transform, With<MapCamera>>) {
    let [x, y] = start_view(game.world.waypoints[WAYPT_HOME], &game.world.bounds);
    for mut transform in &mut cameras {
        transform.translation.x = x;
        transform.translation.y = y;
    }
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
    let cell = CELL_PIXELS as u32;
    let size = (
        world.bounds.width.max(0) as u32 * cell,
        world.bounds.height.max(0) as u32 * cell,
    );
    Ok(Mission {
        name: scenario.to_string(),
        world,
        art,
        sidebar_art,
        radar_art,
        size,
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
    /// A saved game, to go on with next.
    pub load: Option<Box<(SaveInfo, SavedGame)>>,
}

pub struct CampaignPlugin;

impl Plugin for CampaignPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostStartup, look_home)
            .add_systems(Update, advance.after(crate::score::ScoreSet));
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
    shapes: Res<CursorShapes>,
    mut images: ResMut<Assets<Image>>,
    mut cameras: Query<&mut Transform, With<MapCamera>>,
    banners: Query<Entity, With<Banner>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    (mut campaign, mut queue, mut music, screens, prefs): (
        ResMut<Campaign>,
        ResMut<MovieQueue>,
        ResMut<Music>,
        Query<Entity, With<ScreenSprite>>,
        Res<crate::prefs::Prefs>,
    ),
    rules: Res<crate::fog::GameRules>,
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
    let loaded = campaign.load.take();
    if let Some(loaded) = &loaded {
        campaign.seed = loaded.1.seed;
    }
    let names = match (&loaded, new_game) {
        (Some(loaded), _) => vec![loaded.0.scenario.clone()],
        (None, new_game) => match new_game {
            // Scenario 1, east (INIT.CPP: `ScenDir = SCEN_DIR_EAST`).
            Some(House::Good) => vec!["SCG01EA".to_string()],
            Some(_) => vec!["SCB01EA".to_string()],
            None => {
                let data = RefCell::new(&mut sound.data);
                let exists = |name: &str| data.borrow_mut().try_read(name).ok().flatten().is_some();
                td_sim::campaign::next_missions(&game.world.scenario, &exists, &mut pick)
            }
        },
    };
    let Some(name) = names.get(campaign.choice).or(names.first()) else {
        info!("the campaign is over");
        exit.write(AppExit::Success);
        return;
    };
    let carry = match (&loaded, new_game) {
        (Some(loaded), _) => loaded.1.carry,
        (None, Some(_)) => 0,
        (None, None) => game.world.carry_over_money(),
    };
    match &loaded {
        Some(loaded) => info!(
            "loading {:?}: {name} at tick {}",
            loaded.0.description, loaded.1.ticks
        ),
        None => info!("on to {name}, carrying over {carry} credits"),
    }
    let mut mission = match load_mission(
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

    // The mission as it starts, to start again from; a saved game in its
    // place, its sidebar's pictures for what it can build.
    mission.world.set_rules(rules.0);
    let initial = mission.world.clone();
    let mut ticks = 0;
    let mut view = None;
    let resumed = loaded.is_some();
    if let Some(loaded) = loaded {
        let (_, saved) = *loaded;
        ticks = saved.ticks;
        view = saved.view;
        mission.world = saved.world;
        match SidebarArt::load(
            &mut sound.data,
            &mission.world,
            &mission.art.palette,
            &ending_art.ui.strings,
        ) {
            Ok(art) => mission.sidebar_art = art,
            Err(e) => warn!("the sidebar's pictures for the saved game: {e:#}"),
        }
    }
    for banner in &banners {
        commands.entity(banner).despawn();
    }
    // The choice of side's last picture, still up.
    for entity in &screens {
        commands.entity(entity).despawn();
    }
    let (width, height) = mission.size;
    map_size.0 = Vec2::new(width as f32, height as f32);
    for mut transform in &mut cameras {
        let [x, y] = view.unwrap_or_else(|| {
            start_view(mission.world.waypoints[WAYPT_HOME], &mission.world.bounds)
        });
        transform.translation.x = x;
        transform.translation.y = y;
    }
    sidebar.reload(&mission.world, mission.sidebar_art, mission.radar_art);
    // The theater's palette, with the visual controls' settings.
    let base_palette = mission.art.palette.clone();
    mission.art.palette = prefs.settings.adjust_palette(&base_palette);
    ending_art.palette = mission.art.palette.clone();
    commands.insert_resource(cursor_frames(&shapes.0, &mission.art.palette, &mut images));
    if let Ok(mut window) = windows.single_mut() {
        window.title = format!("rustydawn: {}", mission.name);
    }
    game.initial = initial;
    game.battle = None;
    game.scenario = mission.name.clone();
    game.carry = carry;
    game.world = mission.world;
    game.looked_at = None;
    game.art = mission.art;
    game.base_palette = base_palette;
    game.briefing = mission.briefing;
    game.movies = mission.movies;
    game.pending.clear();
    game.log = None;
    game.ticks = ticks;
    game.dirty = true;
    if resumed {
        // A saved game goes on where it was, with whatever music comes.
        music.queue_another();
        *ending = Ending::Playing;
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mission_starts_at_its_home_waypoint() {
        let bounds = MapBounds {
            x: 10,
            y: 5,
            width: 40,
            height: 30,
        };
        let view = |x: i32, y: i32| start_view(y * 64 + x, &bounds);
        // The map's middle is 20 cells across and 15 down; a view from its
        // corner has its middle at 10 and 8.
        assert_eq!(view(10, 5), [-240.0, 168.0]);
        // Five cells right and two down of that.
        assert_eq!(view(15, 7), [-120.0, 120.0]);
        // Kept on the map.
        assert_eq!(view(49, 34), [240.0, -168.0]);
    }
}
