# Themes and Fonts

Colours are functions (`theme::muted()` and so on) that read from the selected palette. **Never add a colour constant to a screen.** Ten built-in palettes in `theme::PALETTES`, each paired with a backdrop effect (nebula and chrome are fragment shaders in `sky.rs`, in linear colour). Custom themes hold seven colours and derive the rest; saved in `appearance.txt`.

Default font: Monocraft; Standard Galactic and any disk font are selectable. Both fonts ship in the binary under the OFL and the licences are shown at the bottom of Appearance ([[Third-party and Licences]]).

The game reads the same appearance: [[Options Sync]] and [[Menu Skin and Themes]]. Used by every widget in [[Animated Widgets]].
