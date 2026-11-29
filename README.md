# Share

For [Horizon](https://playhorizon.dev) (Minecraft: Java Edition 26.3 in Rust). Co-op comforts: no more fighting over drops or chests, a friend to pick you up, items handed over, pets for both. English and Arabic.

## How it plays
- **Loot for each player**: a mob you kill with friends near (32 blocks) drops its items once for each of you, each copy only its player can pick up, and its experience goes to each of you. The killer gets one copy. Alone, nothing changes. Spectators and creative players get none.
- **Chest loot for each**: a structure chest (dungeon, village, temple...) keeps its first opener's loot; when your friend opens it for the first time, their own roll of the same chest pops out of it, only theirs to pick up. A chest a player placed never rolls. Remembered with the world.
- **Revive instead of death**: with a friend online, when your health runs out you are down for 30 seconds instead of dead: slow and unable to hit; your own screen counts down the time left, and your friend sees it on [Team](https://github.com/ameliiom/team)'s card and over you (a withered heart with a bar that fills as they revive you). A friend who holds right-click on you with an empty hand for 3 seconds brings you back. Alone, `/kill` or the void: normal death.
- **Back beside your friend**: die with your friend within 64 blocks and you respawn beside them on safe ground instead of at your bed. Alone, or in another dimension: your bed as always.
- **Throw to a friend**: press Q while looking at a friend (up to 16 blocks): the item goes straight into their inventory, or waits at their feet, only for them.
- **Pets for both**: your friend's wolf, cat or parrot sits or stands when you click it with an empty hand, and follows you while its owner is away. The tamer stays its owner. A tamed wolf does not fight for its owner's friend: the game lets it take a target only from its owner (tried twice, 2026-11-26 and 2026-11-29).
- **Quick Reviver** (a node in [Skills](https://github.com/ameliiom/skills)' Combat tree): you bring a downed friend back in 1.5 seconds instead of 3, with 8 health instead of 4.
- **Downed pets and mounts**: a tamed wolf, cat, parrot, horse, donkey or mule whose health runs out lies down for 60 seconds instead of dying (a wolf or cat sits); either of you holds right-click on it for 3 seconds and it gets up. `/kill` and the void still kill it.
- **Pet perks**: a tamed wolf near you (16 blocks, not sitting) gives +1 attack damage; a parrot on your shoulder makes a mob that goes for you glow for 2 seconds; a tamed cat within 32 blocks keeps phantoms off you.
- **Team hit**: hitting a mob your friend hit in the last 2 seconds does 25% more damage.
- Options > Mods > Share turns each one off.

Pings, friend locations, health cards and hurt alerts come from [Team](https://github.com/ameliiom/team), and the minimap from [Map](https://github.com/ameliiom/map).

## Changes
- **0.4.0**: Quick Reviver (Skills Combat node), downed pets and mounts, pet perks. A held right-click allows a late repeat.
- **0.3.0**: chest loot for each; back beside your friend after a death; revive by holding right-click (sneak keeps the game's meaning); the downed player alone gets a line, friends see the down state on Team's card and over the player; the down effects show no HUD icons. One word for the other player: friend.
- **0.2.1**: the J marks are retired: Team's V pings do the same (one feature, one place). A mark label left in a saved world is removed when it loads.
- **0.2.0**: revive instead of death, throw to a friend, pets for both, team hit.
- **0.1.0**: loot for each player near, J marks.

## Install
Needs [Kit](https://github.com/ameliiom/kit) 0.1.2 or later, the shared code of these mods, installed the same way (`kit.hmod`, `mod.kit:true`).

1. Copy `share.hmod` into `%APPDATA%\horizon\horizon-native-mods\`.
2. Add the line `mod.share:true` to `%APPDATA%\horizon\horizon-mods.txt`.
3. Build: the launcher's Mods page **Build**, or `horizon-launcher native-build --instance horizon --trust-native-code`. A native mod runs with your rights: install it only from a source you trust.

The server and every player need the mod. Built for Horizon Nightly `f037744` (2026-11-21). Design and limits: [docs/design.md](docs/design.md).

## Licence
MIT, see [LICENSE](LICENSE). Not affiliated with the Horizon project.
