# Nexo Mod Install Policy

How the launcher installs and updates the mod ([[Mod Home]]).

- Home's one button creates a `Nexo` instance on the newest release's Minecraft version with the manifest's default edition, then launches ([[Home Screen]], [[Two Editions]]).
- Release selection: `NexoMod::latest_for(game_version)` takes the newest complete release whose manifest `minecraft_version` equals the instance's ([[Version Support]], [[Release Process]]).
- `play_as` updates the mod on Play (setting `auto_update_mod`), never blocking launch, strictly newer only.
- `InstalledMod.sha256` records what the launcher wrote; a jar that no longer matches (a hand-copied dev jar) is left alone.
- For Minecraft above 26.3.x the launcher also installs Player Animation Library from Modrinth ([[Emotes]]); this is trusted only by Modrinth's hash, an open hardening item.
- **The GitHub releases are effectively a remote update channel to every player with no signing**: the manifest's hash comes from the same place.

Page counterpart: [[Website]]. Settings: [[Settings]]. Per-instance state: [[Instances]]. Theme sync: [[Options Sync]].
