//! Downed pets and mounts: a tamed wolf, cat, parrot or horse (donkey, mule) whose health runs
//! out lies down for 60 s instead of dying; either player holding right-click on it with an
//! empty hand for 3 s brings it back, the same gesture as a downed friend. `/kill` and the void
//! still kill it; time up is death.
use crate::coop::{self, Down};
use crate::world;
use mod_api::{ActiveEffect, Compound, EntityInteractEvent, EntityRef, Hand, Host, InteractionResult, LivingDeathEvent, ServerHost, SoundSource, Tag, Text};
#[allow(unused_imports)]
use mod_api::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

struct Downed {
    until: u64,
    progress: u32,
    owner: Option<u128>,
}

static DOWN: Mutex<Option<HashMap<u32, Downed>>> = Mutex::new(None);
/// Players holding right-click on a downed pet: (player, pet id, tick of the last repeat).
static HOLDS: Mutex<Vec<(u128, u32, u64)>> = Mutex::new(Vec::new());
const HOLD: u64 = coop::HOLD;

fn with<R>(f: impl FnOnce(&mut HashMap<u32, Downed>) -> R) -> R {
    f(DOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// Lying still and unhurt (resistance V) while down; no particles, no icons.
const EFFECTS: [(&str, i32); 2] = [("minecraft:slowness", 9), ("minecraft:resistance", 4)];

fn effects(host: &mut dyn ServerHost, e: EntityRef, on: bool) {
    let Some(living) = (&*host as &dyn Host).living(e) else { return };
    for (id, amp) in EFFECTS {
        let Some(key) = (&*host as &dyn Host).effect_key(id) else { continue };
        if on {
            living.add_effect(host, &ActiveEffect::new(key, coop::PET_DOWN_TICKS as i32 + 20, amp, false, false, false));
        } else {
            living.remove_effect(host, key);
        }
    }
}

/// A wolf or cat lies down by sitting (the game's own pose); the others stand still.
fn sit(host: &mut dyn ServerHost, e: EntityRef, kind: &str, on: bool) {
    if matches!(kind, "minecraft:wolf" | "minecraft:cat") {
        let nbt: Compound = [("Sitting".into(), Tag::Byte(i8::from(on)))].into_iter().collect();
        e.merge_nbt(host, nbt);
    }
}

fn tamed(host: &mut dyn ServerHost, e: EntityRef) -> (bool, Option<u128>) {
    let owner = crate::pets::owner_of(host, e);
    let read: &dyn Host = &*host;
    if read.living(e).and_then(|l| l.is_tamed(read)) == Some(true) || owner.is_some() {
        return (true, owner);
    }
    // Horses keep their own flag.
    let tame = e.nbt(host).is_some_and(|n| matches!(n.get(&"Tame".into()), Some(Tag::Byte(b)) if *b != 0));
    (tame, owner)
}

/// A pet's health ran out: down instead of dead, when tamed.
pub fn death(host: &mut dyn ServerHost, event: &LivingDeathEvent<'_>) -> bool {
    if !crate::enabled(&*host, crate::setting::PETS_DOWN) {
        return false;
    }
    let already = with(|d| d.contains_key(&event.entity));
    let Some(e) = (&*host as &dyn Host).entity(event.entity) else { return false };
    if !coop::is_pet_or_mount(event.kind) {
        return false;
    }
    let (is_tamed, owner) = tamed(host, e);
    if !coop::pet_goes_down(event.kind, is_tamed, event.source.damage_type, already) {
        if already {
            with(|d| d.remove(&event.entity));
        }
        return false;
    }
    let Some(living) = (&*host as &dyn Host).living(e) else { return false };
    living.set_health(host, 1.0);
    effects(host, e, true);
    sit(host, e, event.kind, true);
    if let Some(mob) = (&*host as &dyn Host).mob(e) {
        mob.set_target(host, None);
    }
    with(|d| d.insert(event.entity, Downed { until: world::now() + coop::PET_DOWN_TICKS, progress: 0, owner }));
    if let Some(p) = owner.and_then(|o| world::by_uuid(host, o)) {
        let _ = p.action_bar(host, Text::translate("share.pet.down", vec![]));
    }
    true
}

pub fn is_down(id: u32) -> bool {
    with(|d| d.contains_key(&id))
}

/// Right-click with an empty hand on a downed pet: a repeat of the hold that brings it back.
pub fn interact(host: &mut dyn ServerHost, event: &EntityInteractEvent<'_>) -> Option<InteractionResult> {
    let id = u32::try_from(event.entity).ok()?;
    if !is_down(id) {
        return None;
    }
    // A downed pet takes no other use (no sitting, riding or feeding while down).
    if event.hand != Hand::Main || event.stack.is_some_and(|s| s.count() > 0) {
        return Some(InteractionResult::SuccessServer);
    }
    let p = host.players().acting_player()?;
    let mut holds = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    holds.retain(|(who, pet, _)| !(*who == p.uuid() && *pet == id));
    holds.push((p.uuid(), id, world::now()));
    Some(InteractionResult::SuccessServer)
}

/// Each tick: holds revive, time up is death.
pub fn tick(host: &mut dyn ServerHost) {
    let downed: Vec<u32> = with(|d| d.keys().copied().collect());
    if downed.is_empty() {
        return;
    }
    let now = world::now();
    let holds: Vec<(u128, u32)> = {
        let mut h = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
        h.retain(|(_, _, at)| now.saturating_sub(*at) <= HOLD);
        h.iter().map(|(p, id, _)| (*p, *id)).collect()
    };
    for id in downed {
        let read: &dyn Host = &*host;
        let Some(e) = read.entity(id) else {
            with(|d| d.remove(&id));
            continue;
        };
        let Some(at) = e.position(read) else { continue };
        let reviver = holds
            .iter()
            .filter(|(_, pet)| *pet == id)
            .filter_map(|(p, _)| world::by_uuid(host, *p))
            .find(|p| world::playing(read, *p) && p.entity().position(read).is_some_and(|q| world::distance(q, at) <= coop::REVIVE_REACH));
        let quick = reviver.is_some_and(|f| {
            crate::kit::comforts::read(read, crate::MOD_ID, f, |tags, all| all || crate::kit::comforts::has(tags, coop::QUICK_TAG))
        });
        let step = match (reviver.is_some(), quick) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => coop::QUICK_STEP,
        };
        let (progress, until) = with(|d| d.get(&id).map(|x| (x.progress, x.until))).unwrap_or((0, now));
        let kind = e.kind(read).map(|k| k.id(read)).unwrap_or_default();
        match coop::down_tick(progress, step, now, until) {
            Down::Waiting { progress: next } => {
                with(|d| {
                    if let Some(x) = d.get_mut(&id) {
                        x.progress = next;
                    }
                });
                if let Some(f) = reviver
                    && next.is_multiple_of(10)
                {
                    let pct = next * 100 / coop::REVIVE_TICKS;
                    let _ = f.action_bar(host, Text::translate("share.pet.reviving", vec![Text::literal(format!("{pct}"))]));
                }
            }
            Down::Revived => {
                let owner = with(|d| d.remove(&id)).and_then(|x| x.owner);
                effects(host, e, false);
                sit(host, e, &kind, false);
                if let Some(living) = (&*host as &dyn Host).living(e) {
                    living.set_health(host, if quick { coop::QUICK_HEALTH } else { coop::REVIVED_HEALTH * 2.0 });
                }
                for p in reviver.into_iter().chain(owner.and_then(|o| world::by_uuid(host, o))) {
                    let _ = p.action_bar(host, Text::literal(""));
                    p.play_sound(host, "minecraft:entity.player.levelup", SoundSource::Neutral, 0.6, 1.4);
                }
            }
            Down::Dies => {
                with(|d| d.remove(&id));
                effects(host, e, false);
                let _ = e.hurt(host, "minecraft:generic_kill", f32::MAX, None, None);
            }
        }
    }
}

pub fn gone(id: u32) {
    with(|d| d.remove(&id));
}
