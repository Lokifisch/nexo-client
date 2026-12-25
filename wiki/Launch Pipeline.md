# Launch Pipeline

What happens on Play:
1. Java is found or downloaded from Adoptium (`java/`), choosing by Minecraft version ([[Settings]]).
2. The Mojang pipeline downloads the version manifest, libraries and assets (shared between [[Instances]]); live-API checks guard those JSON shapes ([[Client Testing]]).
3. Fabric loader is installed when needed.
4. The launch command is built and the process started and tailed.
5. `play_as` updates the Nexo mod first if due, never blocking the launch ([[Nexo Mod Install Policy]]).

Needs a signed-in account ([[Microsoft Accounts]]). Part of [[Architecture]].
