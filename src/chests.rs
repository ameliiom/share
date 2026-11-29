//! Chest loot for each: a structure chest (one with a loot table) keeps its first opener's roll;
//! every other player who opens it for the first time gets their own roll of the same table,
//! popping out of the chest as items only they can pick up. A chest a player placed has no loot
//! table, so it never rolls. The claims are kept in the world folder (`share-chests.txt`, Kit's `WorldFile`), capped.
use crate::kit::world_file::{WorldFile, WorldText};
use crate::world;
use mod_api::{ContainerLootFilledEvent, Host, PlayerContainerOpenEvent, ServerHost};
#[allow(unused_imports)]
use mod_api::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
/// The most chests remembered; past it the oldest claims are dropped (that chest then rolls for
/// no one new, never twice for the same player within the cap).
pub const MAX_CHESTS: usize = 4096;
/// The most players one chest rolls for.
pub const MAX_CLAIMS: usize = 16;

/// One structure chest: its table and who has had a roll of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chest {
    pub table: String,
    pub claimed: Vec<u128>,
    /// When it was first filled, in fills counted by this world: the oldest go first.
    pub order: u64,
}

/// Every chest's claims, keyed by `dimension x y z`.
#[derive(Default, Debug, PartialEq)]
pub struct Claims {
    pub chests: BTreeMap<String, Chest>,
    next: u64,
    pub dirty: bool,
}

pub fn key(dimension: &str, [x, y, z]: [i32; 3]) -> String {
    format!("{dimension} {x} {y} {z}")
}

impl Claims {
    /// A chest's loot was rolled for `opener` (none when a hopper or a break filled it).
    pub fn filled(&mut self, key: String, table: &str, opener: Option<u128>) {
        let order = self.next;
        self.next += 1;
        self.chests.insert(key, Chest { table: table.to_owned(), claimed: opener.into_iter().collect(), order });
        while self.chests.len() > MAX_CHESTS {
            let Some(oldest) = self.chests.iter().min_by_key(|(_, c)| c.order).map(|(k, _)| k.clone()) else { break };
            self.chests.remove(&oldest);
        }
        self.dirty = true;
    }

    /// `player` opened the chest at `key`: the table to roll for them, once; none for the first
    /// opener, a player who had theirs, a chest with no loot table, or a full chest.
    pub fn opened(&mut self, key: &str, player: u128) -> Option<String> {
        let chest = self.chests.get_mut(key)?;
        if chest.claimed.contains(&player) || chest.claimed.len() >= MAX_CLAIMS {
            return None;
        }
        chest.claimed.push(player);
        self.dirty = true;
        Some(chest.table.clone())
    }

    /// One line per chest: `dimension x y z<TAB>table<TAB>order<TAB>uuid,uuid`.
    fn write(&self) -> String {
        let mut out = String::new();
        for (k, c) in &self.chests {
            let who: Vec<String> = c.claimed.iter().map(|u| format!("{u:032x}")).collect();
            out.push_str(&format!("{k}\t{}\t{}\t{}\n", c.table, c.order, who.join(",")));
        }
        out
    }

    fn read(text: &str) -> Self {
        let mut claims = Claims::default();
        for line in text.lines() {
            let mut parts = line.split('\t');
            let (Some(k), Some(table), Some(order), Some(who)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
            let Ok(order) = order.parse::<u64>() else { continue };
            let claimed = who.split(',').filter(|s| !s.is_empty()).filter_map(|s| u128::from_str_radix(s, 16).ok()).collect();
            claims.next = claims.next.max(order + 1);
            claims.chests.insert(k.to_owned(), Chest { table: table.to_owned(), claimed, order });
        }
        claims
    }
}

impl WorldText for Claims {
    fn from_text(text: &str) -> Option<Self> {
        Some(Claims::read(text))
    }
    fn to_text(&self) -> String {
        self.write()
    }
    fn dirty(&self) -> bool {
        self.dirty
    }
    fn saved(&mut self) {
        self.dirty = false;
    }
}

/// The claims, in the world's folder.
static CLAIMS: WorldFile<Claims> = WorldFile::new("share-chests.txt");

pub fn world(directory: &Path) {
    CLAIMS.world(directory);
}

pub fn save() {
    CLAIMS.save();
}

pub fn stop() {
    CLAIMS.stop();
}

/// A block container's loot table was rolled: remember the table and its opener.
pub fn filled(event: &ContainerLootFilledEvent<'_>) {
    let cx = event.context;
    let Some(pos) = cx.block else { return };
    CLAIMS.with(|c| c.filled(key(cx.dimension, pos), cx.table, cx.opener));
}

/// A player opened a block's menu: their own roll of a structure chest they never had.
pub fn opened(host: &mut dyn ServerHost, event: &PlayerContainerOpenEvent<'_>) {
    let Some(pos) = event.pos else { return };
    if !crate::enabled(&*host, crate::setting::CHESTS) {
        return;
    }
    let Some(p) = world::by_uuid(host, event.player) else { return };
    if !world::playing(&*host, p) {
        return;
    }
    let Some(table) = CLAIMS.with(|c| c.opened(&key(event.dimension, pos), event.player)).flatten() else { return };
    let Some(level) = p.level(&*host) else { return };
    let origin = [pos[0] as f64 + 0.5, pos[1] as f64 + 0.5, pos[2] as f64 + 0.5];
    let stacks = match level.roll_loot(host, &table, origin, None, Some(p.entity())) {
        Ok(Some(stacks)) => stacks,
        other => {
            eprintln!("[share] rolling {table}: {other:?}");
            return;
        }
    };
    for (i, stack) in stacks.into_iter().enumerate() {
        // Out of the chest's top, fanned a little, as a chest's contents pop when broken.
        let turn = i as f64 * 2.4;
        let motion = [turn.cos() * 0.08, 0.25, turn.sin() * 0.08];
        let spawned = level.spawn_item_with_motion(host, origin[0], pos[1] as f64 + 1.1, origin[2], stack, motion, 10);
        if let Ok(Some(e)) = spawned
            && let Some(item) = (&*host as &dyn Host).item_entity(e)
        {
            item.set_target(host, Some(event.player));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u128 = 0xA;
    const B: u128 = 0xB;

    #[test]
    fn the_opener_never_rolls_again_and_each_other_player_once() {
        let mut c = Claims::default();
        let k = key("minecraft:overworld", [1, 64, 2]);
        c.filled(k.clone(), "minecraft:chests/simple_dungeon", Some(A));
        assert_eq!(c.opened(&k, A), None);
        assert_eq!(c.opened(&k, B).as_deref(), Some("minecraft:chests/simple_dungeon"));
        assert_eq!(c.opened(&k, B), None);
    }

    #[test]
    fn a_chest_without_a_loot_table_never_rolls() {
        let mut c = Claims::default();
        assert_eq!(c.opened(&key("minecraft:overworld", [0, 0, 0]), A), None);
    }

    #[test]
    fn claims_survive_the_world_file() {
        let mut c = Claims::default();
        let k = key("minecraft:the_nether", [-5, 40, 9]);
        c.filled(k.clone(), "minecraft:chests/nether_bridge", Some(A));
        c.opened(&k, B);
        let mut back = Claims::read(&c.write());
        assert_eq!(back.chests, c.chests);
        assert_eq!(back.opened(&k, B), None);
        // New chests after a reload still come after the old ones.
        back.filled(key("minecraft:overworld", [0, 0, 0]), "t", None);
        assert!(back.chests.values().map(|c| c.order).max() > Some(0));
    }

    #[test]
    fn the_oldest_chest_goes_past_the_cap() {
        let mut c = Claims::default();
        for i in 0..=MAX_CHESTS as i32 {
            c.filled(key("o", [i, 0, 0]), "t", Some(A));
        }
        assert_eq!(c.chests.len(), MAX_CHESTS);
        assert!(!c.chests.contains_key(&key("o", [0, 0, 0])));
        assert!(c.chests.contains_key(&key("o", [MAX_CHESTS as i32, 0, 0])));
    }

    #[test]
    fn a_chest_rolls_for_at_most_the_cap() {
        let mut c = Claims::default();
        let k = key("o", [0, 0, 0]);
        c.filled(k.clone(), "t", None);
        let rolled = (1..=40u128).filter(|p| c.opened(&k, *p).is_some()).count();
        assert_eq!(rolled, MAX_CLAIMS);
    }
}
