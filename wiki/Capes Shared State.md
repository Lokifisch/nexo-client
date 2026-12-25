# Capes Shared State

The launcher and the game share cape state through `capes-shared/<dashless uuid>.json`: what the account wears plus uploads still waiting. One file per account so two programs on different accounts cannot race; each side watches it once a second and writes only on change. The game toasts when a waiting upload is decided.

Writers and readers: [[Capes Screen]] and `nexo_capes.rs` in the launcher; [[Capes]] and the [[Title Screen]] in the mod. Backend: [[Emote Service]]. See also [[Options Sync]].
