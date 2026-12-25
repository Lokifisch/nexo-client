# Animated Widgets

Screens must use the animated widgets from `crate::lively` (`button`, `text_input`, `checkbox`, `toggler`, vertical `scrollable`) and `crate::dropdown`. Stock iced widgets snap and `pick_list` looks wrong. Each widget eases toward the style it is given and drives itself from `RedrawRequested`, so `App` holds no animation state and an idle window requests no frames.

Helpers: `.tinted`, `appear`, `meter`, `working`, `changed(key, text)`, `ticking` for live numbers. Page motion lives in `motion.rs`; `screens::arrive` staggers rows. Reduced motion: `motion::set_reduced`. Styles come from [[Themes and Fonts]]. Part of [[Architecture]].
