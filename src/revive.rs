//! Revive instead of death: with a friend online, a player whose health runs out is down for 30 s
//! (slowed, weak, unhurt by anything but `/kill` and the void) instead of dying; a friend
//! holding right-click on them for 3 s brings them back at 4 health. Alone, or when time is up, death.
use crate::coop::{self, Down};
use crate::world;
use mod_api::{ActiveEffect, EntityInteractEvent, Hand, Host, InteractionResult, LivingDeathEvent, PlayerRef, ServerHost, SoundSource, Text};
#[allow(unused_imports)]
use mod_api::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

struct Downed {
    until: u64,
    progress: u32,
}

static DOWN: Mutex<Option<HashMap<u128, Downed>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut HashMap<u128, Downed>) -> R) -> R {
    f(DOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}

/// The effects of being down, with no HUD icons (the action bar line says it once): (effect, amplifier). Resistance 5 takes every hurt but `/kill` and
/// the void; weakness keeps their blows harmless.
const EFFECTS: [(&str, i32); 4] =
    [("minecraft:slowness", 5), ("minecraft:weakness", 9), ("minecraft:resistance", 4), ("minecraft:mining_fatigue", 4)];

/// Friends holding right-click on a downed player: (friend, downed) to the tick of the last
/// repeat. The game repeats a held use every 4 ticks; a repeat within `HOLD` keeps the hold (room for a late packet).
static HOLDS: Mutex<Vec<(u128, u128, u64)>> = Mutex::new(Vec::new());
const HOLD: u64 = coop::HOLD;

fn holding(friend: u128, downed: u128, now: u64) -> bool {
    let mut holds = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    holds.retain(|(_, _, at)| now.saturating_sub(*at) <= HOLD);
    holds.iter().any(|(f, d, _)| *f == friend && *d == downed)
}

/// Right-click with an empty hand on a downed friend: a repeat of the hold that revives them
/// (sneak keeps its one meaning across the mods: the game's own way).
pub fn interact(host: &mut dyn ServerHost, event: &EntityInteractEvent<'_>) -> Option<InteractionResult> {
    if event.hand != Hand::Main || event.stack.is_some_and(|s| s.count() > 0) || event.kind != "minecraft:player" {
        return None;
    }
    let target = world::by_id(host, u32::try_from(event.entity).ok()?)?;
    let friend = host.players().acting_player()?;
    if friend.uuid() == target.uuid() || !is_down(target.uuid()) || is_down(friend.uuid()) {
        return None;
    }
    let mut holds = HOLDS.lock().unwrap_or_else(|e| e.into_inner());
    holds.retain(|(f, d, _)| !(*f == friend.uuid() && *d == target.uuid()));
    holds.push((friend.uuid(), target.uuid(), world::now()));
    Some(InteractionResult::SuccessServer)
}

pub fn is_down(player: u128) -> bool {
    with(|d| d.contains_key(&player))
}

fn effects(host: &mut dyn ServerHost, p: PlayerRef, on: bool) {
    let Some(living) = (&*host as &dyn Host).living(p.entity()) else { return };
    for (id, amp) in EFFECTS {
        let Some(key) = (&*host as &dyn Host).effect_key(id) else { continue };
        if on {
            let ticks = coop::DOWN_TICKS as i32 + 20;
            living.add_effect(host, &ActiveEffect::new(key, ticks, amp, false, false, false));
        } else {
            living.remove_effect(host, key);
        }
    }
}

/// The downed player's own line, their only one: how long a friend has left, or how far the
/// friend reviving them got. Friends see the down state on Team's card (withered hearts filling
/// up), read from the tags below, so no line repeats it to them.
fn tell_downed(host: &mut dyn ServerHost, p: PlayerRef, ticks_left: u64, reviving: Option<u32>) {
    let line = match reviving {
        Some(pct) => Text::translate("share.down.reviving", vec![Text::literal(format!("{pct}"))]),
        None => Text::translate("share.down.wait", vec![Text::literal(format!("{}", ticks_left.div_ceil(20)))]),
    };
    let _ = p.action_bar(host, line);
}

/// The tags other mods read (Team's card): `share.down` while down, `share.revive.<percent>`
/// while a friend revives them.
const DOWN_TAG: &str = "share.down";
const REVIVE_TAG: &str = "share.revive.";

fn tag_progress(host: &mut dyn ServerHost, p: PlayerRef, pct: Option<u32>) {
    let read: &dyn Host = &*host;
    let old: Vec<String> = p.entity().tags(read).unwrap_or_default().into_iter().filter(|t| t.starts_with(REVIVE_TAG)).collect();
    let new = pct.map(|v| format!("{REVIVE_TAG}{v}"));
    for t in old.iter().filter(|t| Some(*t) != new.as_ref()) {
        p.entity().remove_tag(host, t);
    }
    if let Some(t) = new.filter(|t| !old.contains(t)) {
        p.entity().add_tag(host, &t);
    }
}

fn untag(host: &mut dyn ServerHost, p: PlayerRef) {
    tag_progress(host, p, None);
    p.entity().remove_tag(host, DOWN_TAG);
}

/// A player's health ran out: down instead of dead, if a friend can come.
pub fn death(host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> bool {
    if event.kind != "minecraft:player" || !crate::enabled(&*host, crate::setting::REVIVE) {
        return false;
    }
    let Some(p) = world::by_id(host, event.entity) else { return false };
    let read: &dyn Host = &*host;
    let friends = host.players().server_players().into_iter().filter(|f| f.uuid() != p.uuid() && world::playing(read, *f)).count();
    if !coop::goes_down(event.source.damage_type, world::playing(read, p), is_down(p.uuid()), friends) {
        if is_down(p.uuid()) {
            with(|d| d.remove(&p.uuid()));
        }
        return false;
    }
    let Some(living) = read.living(p.entity()) else { return false };
    living.set_health(host, 1.0);
    effects(host, p, true);
    with(|d| d.insert(p.uuid(), Downed { until: world::now() + coop::DOWN_TICKS, progress: 0 }));
    p.entity().add_tag(host, DOWN_TAG);
    tell_downed(host, p, coop::DOWN_TICKS, None);
    p.play_sound(host, "minecraft:entity.player.hurt", SoundSource::Players, 1.0, 0.6);
    true
}

/// Each tick: friends holding right-click on a downed player revive them; time up is death.
pub fn tick(host: &mut dyn ServerHost) {
    let downed: Vec<u128> = with(|d| d.keys().copied().collect());
    let players = host.players().server_players();
    let now = world::now();
    // A player who logged out while down comes back up: their file kept the tag and the down
    // effects (resistance V would leave them unhurt by anything).
    if now.is_multiple_of(20) {
        for p in &players {
            let read: &dyn Host = &*host;
            if !downed.contains(&p.uuid()) && p.entity().tags(read).is_some_and(|t| t.iter().any(|t| t == DOWN_TAG)) {
                untag(host, *p);
                effects(host, *p, false);
            }
        }
    }
    for uuid in downed {
        let Some(p) = players.iter().copied().find(|x| x.uuid() == uuid) else {
            with(|d| d.remove(&uuid));
            continue;
        };
        let read: &dyn Host = &*host;
        let (Some(at), level) = (p.entity().position(read), p.level(read)) else { continue };
        let reviver = players.iter().copied().find(|f| {
            f.uuid() != uuid
                && !is_down(f.uuid())
                && world::playing(read, *f)
                && f.level(read) == level
                && holding(f.uuid(), uuid, now)
                && f.entity().position(read).is_some_and(|q| world::distance(q, at) <= coop::REVIVE_REACH)
        });
        let (progress, until) = with(|d| d.get(&uuid).map(|x| (x.progress, x.until))).unwrap_or((0, now));
        let quick = reviver.is_some_and(|f| {
            crate::kit::comforts::read(read, crate::MOD_ID, f, |tags, all| all || crate::kit::comforts::has(tags, coop::QUICK_TAG))
        });
        let step = match (reviver.is_some(), quick) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => coop::QUICK_STEP,
        };
        match coop::down_tick(progress, step, now, until) {
            Down::Waiting { progress: next } => {
                with(|d| { if let Some(x) = d.get_mut(&uuid) { x.progress = next; } });
                let pct = (next > 0).then(|| next * 100 / coop::REVIVE_TICKS);
                if next.is_multiple_of(10) && (next > 0 || progress > 0) {
                    tag_progress(host, p, pct);
                }
                if (next > 0 && next.is_multiple_of(10)) || now.is_multiple_of(20) {
                    tell_downed(host, p, until.saturating_sub(now), pct);
                }
            }
            Down::Revived => {
                with(|d| d.remove(&uuid));
                effects(host, p, false);
                if let Some(living) = (&*host as &dyn Host).living(p.entity()) {
                    living.set_health(host, if quick { coop::QUICK_HEALTH } else { coop::REVIVED_HEALTH });
                }
                untag(host, p);
                let _ = p.action_bar(host, Text::literal(""));
                p.play_sound(host, "minecraft:entity.player.levelup", SoundSource::Players, 1.0, 1.2);
            }
            Down::Dies => {
                with(|d| d.remove(&uuid));
                effects(host, p, false);
                untag(host, p);
                let _ = p.entity().hurt(host, "minecraft:generic_kill", f32::MAX, None, None);
            }
        }
    }
}

pub fn forget(player: u128) {
    with(|d| d.remove(&player));
}
