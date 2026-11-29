//! Pet perks: a pet near you helps.
//! - a tamed wolf following you (yours or your friend's, within 16 blocks, not sitting or down)
//!   gives +1 attack damage;
//! - a parrot on your shoulder makes a mob that goes for you within 16 blocks glow for 2 s;
//! - a tamed cat within 32 blocks of you keeps phantoms off you, so a cat at home keeps them off
//!   both of you there.
use crate::world;
use mod_api::{ActiveEffect, AttributeModifier, AttributeOperation, Host, Identifier, LivingChangeTargetEvent, ModifierLifetime, ServerHost, Tag};
#[allow(unused_imports)]
use mod_api::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const WOLF_REACH: f64 = 16.0;
const PARROT_REACH: f64 = 16.0;
const CAT_REACH: f64 = 32.0;
const GLOW_TICKS: i32 = 40;
const WOLF_BONUS: f64 = 1.0;

/// Players who have the wolf's bonus now.
static HELPED: Mutex<Option<HashSet<u128>>> = Mutex::new(None);
/// Mobs that just went for a player: (mob id, player id), glowing on the next tick.
static NOTICED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// The perks setting, read each tick for the target hook (it gets no setting reads).
static ON: AtomicBool = AtomicBool::new(true);

fn wolf_id() -> Option<Identifier> {
    Identifier::parse("share:wolf_help").ok()
}

/// A mob picked a target: phantoms leave a player near a tamed cat; any other mob going for a
/// player is remembered for the shoulder parrot's glow.
pub fn target(host: &dyn Host, event: &mut LivingChangeTargetEvent<'_>) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let Some(new) = *event.new_target else { return };
    let player = new.entity().id();
    if !world::is_player_id(player) {
        return;
    }
    let mob = event.mob.entity();
    let kind = mob.kind(host).map(|k| k.id(host)).unwrap_or_default();
    if kind == "minecraft:phantom" {
        let Some(at) = new.entity().position(host) else { return };
        let level = new.entity().level(host);
        let cat_near = crate::pets::of_kind("minecraft:cat").into_iter().any(|(id, _)| {
            host.entity(id).is_some_and(|c| c.level(host) == level && c.position(host).is_some_and(|q| world::distance(q, at) <= CAT_REACH))
        });
        if cat_near {
            *event.new_target = None;
        }
        return;
    }
    NOTICED.lock().unwrap_or_else(|e| e.into_inner()).push((mob.id(), player));
}

fn shoulder_parrot(host: &mut dyn ServerHost, player: u32) -> bool {
    let Some(e) = (&*host as &dyn Host).entity(player) else { return false };
    e.nbt(host).is_some_and(|n| {
        ["ShoulderEntityLeft", "ShoulderEntityRight"]
            .iter()
            .any(|k| matches!(n.get(&(*k).into()), Some(Tag::Compound(c)) if !c.is_empty()))
    })
}

/// Each tick: glows for noticed mobs; every second, the wolves' bonus.
pub fn tick(host: &mut dyn ServerHost) {
    let on = crate::enabled(&*host, crate::setting::PET_PERKS);
    ON.store(on, Ordering::Relaxed);
    let noticed: Vec<(u32, u32)> = std::mem::take(&mut *NOTICED.lock().unwrap_or_else(|e| e.into_inner()));
    if on {
        for (mob, player) in noticed {
            if !shoulder_parrot(host, player) {
                continue;
            }
            let read: &dyn Host = &*host;
            let (Some(m), Some(p)) = (read.entity(mob), read.entity(player)) else { continue };
            let near = m.position(read).zip(p.position(read)).is_some_and(|(a, b)| world::distance(a, b) <= PARROT_REACH);
            let glowing = read.effect_key("minecraft:glowing");
            if let (true, Some(living), Some(key)) = (near, read.living(m), glowing) {
                living.add_effect(host, &ActiveEffect::new(key, GLOW_TICKS, 0, false, false, false));
            }
        }
    }
    if world::now().is_multiple_of(20) {
        wolves(host, on);
    }
}

fn wolves(host: &mut dyn ServerHost, on: bool) {
    let Some(id) = wolf_id() else { return };
    let wolves = crate::pets::of_kind("minecraft:wolf");
    let players = host.players().server_players();
    let mut helped = HELPED.lock().unwrap_or_else(|e| e.into_inner());
    let helped = helped.get_or_insert_with(HashSet::new);
    for p in players {
        let read: &dyn Host = &*host;
        let (Some(at), level) = (p.entity().position(read), p.level(read)) else { continue };
        let playing = world::playing(read, p);
        let close: Vec<u32> = wolves
            .iter()
            .map(|(wolf, _)| *wolf)
            .filter(|wolf| {
                !crate::pet_down::is_down(*wolf)
                    && read.entity(*wolf).is_some_and(|w| w.level(read) == level && w.position(read).is_some_and(|q| world::distance(q, at) <= WOLF_REACH))
            })
            .collect();
        let near = on && playing && close.into_iter().any(|wolf| !crate::pets::is_sitting(host, wolf));
        let Some(living) = (&*host as &dyn Host).living(p.entity()) else { continue };
        let had = helped.contains(&p.uuid());
        if near && !had {
            let bonus = AttributeModifier::new(id.clone(), WOLF_BONUS, AttributeOperation::AddValue);
            living.replace_attribute_modifier(host, "minecraft:attack_damage", bonus, ModifierLifetime::Transient);
            helped.insert(p.uuid());
        } else if !near && had {
            living.remove_attribute_modifier(host, "minecraft:attack_damage", &id);
            helped.remove(&p.uuid());
        }
    }
}

pub fn forget(player: u128) {
    if let Some(h) = HELPED.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        h.remove(&player);
    }
}
