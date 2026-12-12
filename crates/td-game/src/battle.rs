//! Showing a battle between two brains (`--battle`): the same one, to the
//! last shot, as `td-headless brains` fights. Or one brain against the
//! player.
//!
//! Over the top of the map is who leads each side, and how much of it is
//! left; and from each soldier and vehicle a thin line to where its brain
//! sent it, which `B` hides. Nobody's orders but the brains' count, unless
//! one side is the player's.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use td_assets::scenario_map::CELL_PIXELS;
use td_brains::battle::{Commanders, Roster};
use td_sim::command::Command;
use td_sim::house::House;
use td_sim::layer::ObjectRef;
use td_sim::report::Order as Told;
use td_sim::sprites::coord_pixel;
use td_sim::world::World;

use crate::ending::{Ending, EndingArt, picture};
use crate::live::{Game, LiveSet};
use crate::map_camera::{MARKS_LAYER, MapCamera, MapSize};
use crate::render::{MapRender, world_at};
use crate::sidebar::UI_LAYER;

/// Ticks in a second.
const SECOND: u32 = 15;

/// The battle being shown.
pub struct Battle {
    /// Who leads GDI's side and Nod's.
    names: [&'static str; 2],
    /// Nobody plays.
    is_watched: bool,
    commanders: Commanders,
    roster: Roster,
    /// As they were at the start.
    first: (Commanders, Roster),
    /// The side that won, and after how many seconds.
    won: Option<(usize, u32)>,
}

impl Battle {
    pub fn restart(&mut self) {
        (self.commanders, self.roster) = self.first.clone();
        self.won = None;
    }

    pub fn before_tick(&mut self, world: &mut World, commands: &mut Vec<Command>) {
        if self.is_watched {
            commands.clear();
        }
        self.commanders.before_tick(world);
    }

    pub fn after_tick(&mut self, world: &World) {
        self.roster.after_tick(world);
        if self.won.is_none()
            && let Some(side) = self.roster.winner()
        {
            let seconds = world.frame / SECOND;
            info!("{} wins after {seconds} seconds", self.names[side]);
            self.won = Some((side, seconds));
        }
    }

    /// What the banner says.
    fn says(&self) -> Vec<(String, Option<House>)> {
        let houses = [House::Good, House::Bad];
        if let Some((side, seconds)) = self.won {
            let wins = if self.names[side] == "You" {
                "win"
            } else {
                "wins"
            };
            let time = format!(" {wins} in {}:{:02}", seconds / 60, seconds % 60);
            return vec![
                (self.names[side].to_string(), Some(houses[side])),
                (time, None),
            ];
        }
        let left = self.roster.left();
        let side = |i: usize| (format!("{} {}", self.names[i], left[i]), Some(houses[i]));
        vec![side(0), ("  v  ".to_string(), None), side(1)]
    }
}

pub use setup::Setup;

pub struct BattlePlugin;

impl Plugin for BattlePlugin {
    fn build(&self, app: &mut App) {
        app.init_gizmo_group::<Plans>()
            .add_systems(Startup, (spawn, set_lines))
            .add_systems(PostStartup, look_at_it.after(crate::campaign::look_home))
            .add_systems(Update, (draw_plans, draw_banner).after(LiveSet));
    }
}

/// The lines to where each was sent.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct Plans;

fn set_lines(mut store: ResMut<GizmoConfigStore>) {
    let (config, _) = store.config_mut::<Plans>();
    config.render_layers = RenderLayers::layer(MARKS_LAYER);
    config.line.width = 1.5;
}

#[derive(Component)]
struct Banner;

fn spawn(mut commands: Commands) {
    commands.spawn((
        Sprite::default(),
        bevy::sprite::Anchor::TOP_CENTER,
        Transform::from_xyz(0.0, 0.0, 2.0),
        Visibility::Hidden,
        RenderLayers::layer(UI_LAYER),
        Banner,
    ));
}

/// The view starts between the two sides, or on the player's.
fn look_at_it(
    game: Res<Game>,
    map_size: Res<MapSize>,
    mut cameras: Query<&mut Transform, With<MapCamera>>,
) {
    let Some(battle) = &game.battle else {
        return;
    };
    let mut middle = Vec2::splat(32.5 * CELL_PIXELS as f32);
    if !battle.is_watched {
        // (The first force is GDI's: see `Setup::new`.)
        let own = battle.roster.0.iter().filter(|f| f.force == 0);
        let places: Vec<Vec2> = own
            .map(|f| coord_pixel(game.world.center_coord_of(f.object)))
            .map(|(x, y)| Vec2::new(x as f32, y as f32))
            .collect();
        middle = places.iter().sum::<Vec2>() / places.len().max(1) as f32;
    }
    let at = world_at(middle, &game.world.bounds, map_size.0);
    for mut transform in &mut cameras {
        transform.translation.x = at.x;
        transform.translation.y = at.y;
    }
}

/// A thin line from each to where it was sent, in its side's colour.
#[allow(clippy::too_many_arguments)]
fn draw_plans(
    game: Res<Game>,
    ending: Res<Ending>,
    keys: Res<ButtonInput<KeyCode>>,
    map_size: Res<MapSize>,
    render: Res<MapRender>,
    fixed: Res<Time<Fixed>>,
    mut hidden: Local<bool>,
    mut gizmos: Gizmos<Plans>,
) {
    let Some(battle) = &game.battle else {
        return;
    };
    if keys.just_pressed(KeyCode::KeyB) {
        *hidden = !*hidden;
    }
    // (What the player is up against is for them to find out.)
    if *hidden || !battle.is_watched || battle.won.is_some() || !ending.is_playing() {
        return;
    }
    let world = &game.world;
    let fraction = crate::flares::tick_fraction(&game, &ending, &fixed);
    let at = |pixel: Vec2| world_at(pixel, &world.bounds, map_size.0);
    let place = |object: ObjectRef| {
        let (x, y) = coord_pixel(world.center_coord_of(object));
        Vec2::new(x as f32, y as f32) - render.still_to_go(object, fraction)
    };
    for (house, brain) in &battle.commanders.sides {
        let colour = match house {
            House::Good => Color::srgb(1.0, 0.85, 0.35),
            _ => Color::srgb(1.0, 0.35, 0.3),
        };
        for (object, order) in brain.orders() {
            if !battle.roster.0.iter().any(|f| f.object == object) {
                continue;
            }
            let (Told::Move(cell) | Told::March(cell) | Told::Form(cell)) = order else {
                continue;
            };
            let cell = Vec2::new(f32::from(cell % 64), f32::from(cell / 64)) + 0.5;
            let (from, to) = (place(object), cell * CELL_PIXELS as f32);
            if from.distance(to) < 1.5 * CELL_PIXELS as f32 {
                continue;
            }
            gizmos.line_2d(at(from), at(to), colour.with_alpha(0.3));
            gizmos.rect_2d(at(to), Vec2::splat(4.0), colour.with_alpha(0.6));
        }
    }
}

/// Who leads, and what's left of each side; or who won.
fn draw_banner(
    game: Res<Game>,
    art: Res<EndingArt>,
    window: Single<&Window>,
    mut images: ResMut<Assets<Image>>,
    banner: Single<(&mut Sprite, &mut Transform, &mut Visibility), With<Banner>>,
    mut said: Local<Vec<(String, Option<House>)>>,
) {
    let (mut sprite, mut transform, mut visibility) = banner.into_inner();
    let Some(battle) = &game.battle else {
        *visibility = Visibility::Hidden;
        return;
    };
    // (On whole pixels, or the letters blur.)
    transform.translation.y = (window.height() / 2.0).floor() - 32.0;
    let says = battle.says();
    if *said == says {
        return;
    }
    let parts: Vec<_> = says.iter().map(|(s, h)| (s.as_str(), *h)).collect();
    let canvas = td_assets::ui::banner(&art.ui, &parts);
    let (w, h) = (canvas.width as usize, canvas.height as usize);
    sprite.image = images.add(picture(&art.palette, w, h, &canvas.pixels));
    sprite.custom_size = Some(Vec2::new(w as f32, h as f32) * 2.0);
    *visibility = Visibility::Visible;
    *said = says;
}

/// Reading what's asked for. (On its own, as Bevy's prelude and anyhow both
/// have a `context`.)
mod setup {
    use anyhow::{Context, Result, bail};
    use td_brains::Doctrine;
    use td_brains::battle::{Commanders, Force, Order, Roster, WAYS, Way, map, matches, seed};
    use td_sim::fog::Rules;
    use td_sim::world::World;

    use super::Battle;

    /// A battle to show, as asked for.
    pub struct Setup {
        forces: [Force; 2],
        /// GDI's and Nod's; none where the player leads.
        pub(super) brains: [Option<Doctrine>; 2],
        pub(super) number: usize,
        apart: i32,
        rules: Rules,
    }

    impl Setup {
        pub fn new(
            name: &str,
            brains: &str,
            (number, apart): (usize, i32),
            rules: Rules,
        ) -> Result<Self> {
            let all = matches();
            let names: Vec<_> = all.iter().map(|m| m.0).collect();
            let (_, forces) = all
                .iter()
                .find(|m| m.0.eq_ignore_ascii_case(name.trim()))
                .with_context(|| format!("no battle {name}; there are {}", names.join(", ")))?;
            let Some((gdi, nod)) = brains.split_once(',') else {
                bail!("--brains takes two, for GDI and Nod, e.g. Together,Flank");
            };
            let brain = |name: &str| {
                td_brains::named(name.trim()).with_context(|| {
                    let all: Vec<_> = td_brains::ALL.iter().map(|d| d.name).collect();
                    format!("no brain {name}; there are {}", all.join(", "))
                })
            };
            let gdi = if gdi.trim().eq_ignore_ascii_case("me") {
                None
            } else {
                Some(brain(gdi)?)
            };
            Ok(Self {
                forces: forces.clone(),
                brains: [gdi, Some(brain(nod)?)],
                // (Of the ways the league fights each, those with the first
                // force GDI's.)
                number: number / WAYS * 2 * WAYS + number % WAYS,
                apart,
                rules,
            })
        }

        pub fn seed(&self) -> u32 {
            seed(self.number)
        }

        /// Writes its map where the game keeps its own files, until it's loaded,
        /// and returns where. (Each window has its own.)
        pub fn write(&self) -> Result<String> {
            let player = match self.brains[0] {
                Some(_) => td_brains::battle::bystander(self.rules),
                None => "GoodGuy",
            };
            let way = Way::new(self.number);
            let hold = [Order::Hold; 2];
            let text = map(&self.forces, hold, self.apart, way, player, self.number);
            let name = format!("BATTLE-{}.INI", std::process::id());
            let path = crate::score::user_file(&name).context("no folder for the map")?;
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)
                    .with_context(|| format!("making {}", dir.display()))?;
            }
            std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
            Ok(path.to_string_lossy().into_owned())
        }

        /// The battle, on its map as loaded.
        pub fn start(self, world: &mut World) -> Battle {
            let way = Way::new(self.number);
            let commanders = Commanders::new(self.brains, way, self.apart);
            commanders.start(world);
            let is_watched = self.brains[0].is_some();
            world.is_watched = is_watched;
            Battle {
                names: self.brains.map(|b| b.map_or("You", |b| b.name)),
                is_watched,
                first: (commanders.clone(), Roster::new(world, way)),
                roster: Roster::new(world, way),
                commanders,
                won: None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use td_brains::battle::Way;
    use td_sim::fog::Rules;

    #[test]
    fn what_can_be_asked_for() {
        let setup = |name, brains| Setup::new(name, brains, (5, 30), Rules::default());
        let ok = setup("combined ARMS", "me, flank").unwrap();
        assert_eq!(ok.brains.map(|b| b.map(|b| b.name)), [None, Some("Flank")]);
        assert_eq!(Way::new(ok.number).gdi, 0);
        assert!(setup("Chess", "Hunt,Hunt").is_err());
        assert!(setup("Armour", "Hunt").is_err());
        assert!(setup("Armour", "Hunt,me").is_err());
    }
}
