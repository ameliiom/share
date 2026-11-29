//! Back beside your friend: a player who died with a friend within 64 blocks respawns beside
//! that friend, on safe ground, instead of at the bed. Alone, across dimensions, or with no safe
//! spot by the friend: the bed (or world spawn) as always.
use crate::coop;
use crate::world;
use mod_api::{Host, LevelDimension, LevelKey, LevelRef, PlayerRef, PlayerRespawnPositionEvent, ServerHost, Text};
#[allow(unused_imports)]
use mod_api::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// Who died near whom: the dead player's UUID to (friend's UUID, dimension of the death).
static DIED: Mutex<Option<HashMap<u128, (u128, String)>>> = Mutex::new(None);
/// Lines owed to players who respawned beside a friend: sent on the next tick, once they are in.
static TOLD: Mutex<Vec<(u128, String)>> = Mutex::new(Vec::new());

fn died<R>(f: impl FnOnce(&mut HashMap<u128, (u128, String)>) -> R) -> R {
    f(DIED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Blocks a player must not stand in, or on.
const BAD_FEET: [&str; 7] = [
    "minecraft:fire",
    "minecraft:soul_fire",
    "minecraft:lava",
    "minecraft:powder_snow",
    "minecraft:sweet_berry_bush",
    "minecraft:cobweb",
    "minecraft:wither_rose",
];
const BAD_GROUND: [&str; 5] =
    ["minecraft:magma_block", "minecraft:campfire", "minecraft:soul_campfire", "minecraft:cactus", "minecraft:pointed_dripstone"];

/// A player really died (not downed): remember the nearest playing friend within reach.
pub fn death(host: &mut dyn ServerHost, entity: u32) {
    if !world::is_player_id(entity) || !crate::enabled(&*host, crate::setting::RESPAWN) {
        return;
    }
    let Some(p) = world::by_id(host, entity) else { return };
    let players = host.players().server_players();
    let read: &dyn Host = &*host;
    let (Some(at), Some(dim)) = (p.entity().position(read), p.dimension(read)) else { return };
    let near = players
        .iter()
        .filter(|f| f.uuid() != p.uuid() && world::playing(read, **f) && f.dimension(read).as_ref() == Some(&dim))
        .filter_map(|f| f.entity().position(read).map(|q| (f.uuid(), world::distance(q, at))))
        .filter(|(_, d)| *d <= coop::BESIDE_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    died(|d| match near {
        Some((friend, _)) => d.insert(p.uuid(), (friend, dim.to_string())),
        None => d.remove(&p.uuid()),
    });
}

/// Where the player respawns: beside the friend they died near, if that friend still plays in
/// the same dimension and has safe ground next to them.
pub fn position(host: &mut dyn ServerHost, event: &mut PlayerRespawnPositionEvent<'_>) {
    let Some((friend, dim)) = died(|d| d.remove(&event.player.uuid())) else { return };
    if !crate::enabled(&*host, crate::setting::RESPAWN) {
        return;
    }
    let read: &dyn Host = &*host;
    let Some(f) = world::by_uuid(host, friend) else { return };
    let alive = read.living(f.entity()).and_then(|l| l.health(read)).is_some_and(|h| h > 0.0);
    if !alive || !world::playing(read, f) || crate::revive::is_down(friend) || f.dimension(read).is_none_or(|d| d.to_string() != dim) {
        return;
    }
    let (Some(level), Some(feet), Ok(key)) = (f.level(read), f.entity().position(read), LevelKey::parse(&dim)) else { return };
    let block = feet.map(|v| v.floor() as i32);
    let Some(spot) = coop::beside(block, |pos| safe(read, level, pos)) else { return };
    *event.level = LevelDimension::of_level(key);
    *event.position = [spot[0] as f64 + 0.5, spot[1] as f64, spot[2] as f64 + 0.5];
    let name = f.name(read).unwrap_or_default();
    TOLD.lock().unwrap_or_else(|e| e.into_inner()).push((event.player.uuid(), name));
}

/// Standing room at `pos` (feet block): nothing solid in a player's box, solid ground under it,
/// no fluid at the feet, head or ground, and no fire, cactus or the like.
fn safe(read: &dyn Host, level: LevelRef, [x, y, z]: [i32; 3]) -> bool {
    let (x0, y0, z0) = (x as f64, y as f64, z as f64);
    let body = [x0 + 0.2, y0 + 0.01, z0 + 0.2, x0 + 0.8, y0 + 1.8, z0 + 0.8];
    let under = [x0 + 0.2, y0 - 0.2, z0 + 0.2, x0 + 0.8, y0, z0 + 0.8];
    let clear = level.collision_boxes(read, body).is_some_and(|b| b.is_empty());
    let ground = level.collision_boxes(read, under).is_some_and(|b| !b.is_empty());
    let dry = [y - 1, y, y + 1].iter().all(|&h| level.fluid_state(read, [x, h, z]).is_some_and(|f| f.amount == 0));
    let id = |h: i32| level.block(read, [x, h, z]).map(|k| k.id(read)).unwrap_or_default();
    let harmless = !BAD_FEET.contains(&id(y).as_str()) && !BAD_FEET.contains(&id(y + 1).as_str()) && !BAD_GROUND.contains(&id(y - 1).as_str());
    clear && ground && dry && harmless
}

/// Each tick: tell those who came back beside a friend.
pub fn tick(host: &mut dyn ServerHost) {
    let owed: Vec<(u128, String)> = std::mem::take(&mut *TOLD.lock().unwrap_or_else(|e| e.into_inner()));
    for (uuid, name) in owed {
        if let Some(p) = world::by_uuid(host, uuid) {
            tell(host, p, &name);
        }
    }
}

fn tell(host: &mut dyn ServerHost, p: PlayerRef, friend: &str) {
    let _ = p.action_bar(host, Text::translate("share.respawned", vec![Text::literal(friend)]));
}

pub fn forget(player: u128) {
    died(|d| d.remove(&player));
}
