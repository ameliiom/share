//! Share: co-op comforts for players together. See `docs/design.md`.
//!
//! - **The rules** (`rules.rs` for loot, `coop.rs` for the rest): every decision on plain values, unit tested.
//! - **World** (`world.rs`): the clock and the players, read one way for all parts.
//! - **Loot** (`loot.rs`): a mob's drops and experience once for each player near.
//! - **Chests** (`chests.rs`): a structure chest rolls once more for each other player who opens it.
//! - **Revive** (`revive.rs`): down for 30 s instead of dead while a friend can come.
//! - **Throw** (`throw.rs`): Q while looking at a friend hands them the item.
//! - **Respawn** (`respawn.rs`): died near a friend, back beside them instead of at the bed.
//! - **Downed pets** (`pet_down.rs`): a tamed pet or mount lies down 60 s instead of dying.
//! - **Pet perks** (`perks.rs`): a wolf near you hits harder, a shoulder parrot shows who comes, a cat keeps phantoms off.
//! - **Pets** (`pets.rs`): a friend's pets obey you too; team hit on a mob a friend just hit.
// Kit (ameliiom/kit), the shared code: the installed Kit mod, or its source in place for
// local builds (`kit_local`, horizon-mods/.cargo/config.toml).
#[cfg(kit_local)]
#[allow(dead_code)]
#[path = "../../kit/src/lib.rs"]
mod kit;
#[cfg(not(kit_local))]
use ::kit;
mod chests;
pub mod coop;
mod loot;
mod perks;
mod pet_down;
mod pets;
mod respawn;
mod revive;
pub mod rules;
mod throw;
mod world;

use mod_api::{
    AttackEntityEvent, EntityInteractEvent, EntityJoinLevelEvent, EntityLeaveLevelEvent, EntityTameEvent, Flow,
    Hooks, Host, HostSide, InteractionResult, ItemTossEvent, LevelRandomHost, LivingDamagePostEvent,
    LivingChangeTargetEvent, LivingDamagePreEvent, LivingDeathEvent, LivingDeathPostEvent, PlayerRespawnPositionEvent, ContainerLootFilledEvent, LevelHost, PlayerContainerOpenEvent, PlayerLoadFromFileEvent, ServerStoppingEvent, WorldSavedEvent, LivingDropsEvent, LivingExperienceDropEvent, PlayerLoggedOutEvent, Registrar,
    RegistrationContext, ServerHost, ServerTickEvent, ServerTickPhase,
};
#[allow(unused_imports)]
use mod_api::prelude::*;


pub(crate) const MOD_ID: &str = "share";
/// Settings (Options > Mods > Share), each on by default.
pub(crate) mod setting {
    use crate::kit::setting::Toggle;
    pub const LOOT: Toggle = Toggle::on("loot");
    pub const REVIVE: Toggle = Toggle::on("revive");
    pub const THROW: Toggle = Toggle::on("throw");
    pub const PETS: Toggle = Toggle::on("pets");
    pub const TEAM_HIT: Toggle = Toggle::on("team_hit");
    pub const RESPAWN: Toggle = Toggle::on("respawn");
    pub const CHESTS: Toggle = Toggle::on("chests");
    pub const PETS_DOWN: Toggle = Toggle::on("pets_down");
    pub const PET_PERKS: Toggle = Toggle::on("pet_perks");
    /// Every setting, labelled `share.config.<key>`.
    pub const ALL: [Toggle; 9] = [LOOT, CHESTS, REVIVE, RESPAWN, THROW, PETS, PETS_DOWN, PET_PERKS, TEAM_HIT];
}

/// Whether the setting `key` is on.
pub(crate) fn enabled(host: &dyn Host, key: kit::setting::Toggle) -> bool {
    key.read(host, MOD_ID)
}

/// The name labels of the marks of 0.1–0.2.0 (J), retired for Team's pings: one left in a saved
/// world (a server stopped within a mark's 30 s) is removed when it loads.
const OLD_MARK_TAG: &str = "share.mark";

fn retire_mark_label(host: &mut dyn ServerHost, id: u32, kind: &str) {
    if kind != "minecraft:text_display" {
        return;
    }
    let read: &dyn Host = &*host;
    if let Some(e) = read.entity(id)
        && e.tags(read).is_some_and(|t| t.iter().any(|t| t == OLD_MARK_TAG))
    {
        e.discard(host);
    }
}

#[derive(Default)]
pub struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        for key in setting::ALL.into_iter().chain([kit::comforts::ALL]) {
            if let Err(e) = r.register_setting(key.spec(MOD_ID)) {
                eprintln!("[share] setting {}: {e:?}", key.key);
            }
        }
    }

    /// A dying mob's items: one copy for each player near.
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        loot::drops(host, event);
        Flow::Continue
    }

    /// A dying mob's experience: the same points for each player near.
    fn living_experience_drop(&self, host: &mut dyn ServerHost, event: &mut LivingExperienceDropEvent<'_>) -> Flow {
        loot::experience(host, event);
        Flow::Continue
    }

    /// A structure chest's loot was rolled: remember who had it.
    fn container_loot_filled(&self, _: &dyn LevelHost, event: &mut ContainerLootFilledEvent<'_>) {
        chests::filled(event);
    }

    /// A chest opened: a roll of its table for a player who never had one.
    fn player_container_open(&self, host: &mut dyn ServerHost, event: &mut PlayerContainerOpenEvent<'_>) {
        chests::opened(host, event);
    }

    /// The world's folder, from a player's file: the chest claims load.
    fn player_load_from_file(&self, _: &mut dyn ServerHost, event: &mut PlayerLoadFromFileEvent<'_>) {
        chests::world(event.directory);
    }

    fn world_saved(&self, _: &mut dyn ServerHost, _: &mut WorldSavedEvent) {
        chests::save();
    }

    fn server_stopping(&self, _: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        chests::stop();
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
        retire_mark_label(host, event.entity, event.kind);
        pets::seen(host, event.entity, event.kind);
        Flow::Continue
    }

    fn entity_leave_level(&self, _: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
        pets::gone(event.entity);
        pet_down::gone(event.entity);
    }

    fn entity_tame(&self, _: &mut dyn ServerHost, event: &mut EntityTameEvent<'_>) {
        pets::tamed(event.entity, event.kind, event.owner);
    }

    fn entity_interact(&self, host: HostSide, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
        match host {
            HostSide::Server(host) => revive::interact(host, event).or_else(|| pet_down::interact(host, event)).or_else(|| pets::interact(host, event)),
            HostSide::Client(_) => None,
        }
    }

    /// A player's health ran out: down instead, while a friend can come.
    fn living_death(&self, host: &mut dyn ServerHost, event: &mut LivingDeathEvent<'_>) -> Flow {
        if revive::death(host, event) || pet_down::death(host, event) { Flow::Cancel } else { Flow::Continue }
    }

    /// A player really died: remember the friend near them.
    fn living_death_post(&self, host: &mut dyn ServerHost, event: &mut LivingDeathPostEvent<'_>) {
        respawn::death(host, event.entity);
    }

    /// Respawn beside the friend they died near.
    fn player_respawn_position(&self, host: &mut dyn ServerHost, event: &mut PlayerRespawnPositionEvent<'_>) {
        respawn::position(host, event);
    }

    /// A downed player's blows do nothing.
    fn attack_entity(&self, host: &mut dyn ServerHost, _: &mut AttackEntityEvent<'_>) -> Flow {
        if host.players().acting_player().is_some_and(|p| revive::is_down(p.uuid())) { Flow::Cancel } else { Flow::Continue }
    }

    /// Q while looking at a friend hands them the item.
    fn item_toss(&self, host: &mut dyn ServerHost, event: &mut ItemTossEvent) -> Flow {
        throw::tossed(host, event);
        Flow::Continue
    }

    /// Phantoms leave a player near a tamed cat; a mob going for a player with a shoulder parrot glows.
    fn living_change_target(&self, host: &dyn Host, event: &mut LivingChangeTargetEvent<'_>) -> Flow {
        perks::target(host, event);
        Flow::Continue
    }

    fn living_damage_pre(&self, _: &mut dyn LevelRandomHost, event: &mut LivingDamagePreEvent<'_>) {
        pets::damage(event);
    }

    fn living_damage_post(&self, _: &mut dyn LevelRandomHost, event: &mut LivingDamagePostEvent<'_>) {
        pets::damaged(event);
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            world::tick(host);
            loot::tick(host);
            revive::tick(host);
            pet_down::tick(host);
            perks::tick(host);
            respawn::tick(host);
            pets::tick(host);
        }
    }

    fn player_logged_out(&self, _: &mut dyn ServerHost, event: &mut PlayerLoggedOutEvent<'_>) {
        revive::forget(event.player);
        respawn::forget(event.player);
        perks::forget(event.player);
    }
}
