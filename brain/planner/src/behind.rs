//! What a model and the user hear of an app that opened behind their windows.
//! In Background none comes to the front, and who asked to see it sees nothing.

use freefall_text::tongue::Tongue;

/// For a model, beside the line that opened it.
pub const STAYED_BEHIND: &str = "ok, but it stays behind the other windows: Background is on. No line brings it to the \
                                 front. Work in it there. To see it, the user turns Background off in the menu of \
                                 Freefall: tell them that if they asked to see it";

/// For the same, when the user was told already.
pub const WHY_BEHIND: &str = "That is open, but behind the other windows: Background is on, and no line brings it to \
                              the front. The user can turn Background off in the menu of Freefall.";

/// For the user, where no model says it.
pub fn told_behind(tongue: Tongue) -> &'static str {
    tongue.pick([
        "It is open, but behind your windows, because Background is on. To see it, turn Background off in the menu of \
         Freefall.",
        "Está abierto, pero detrás de tus ventanas, porque Background está activado. Para verlo, desactiva Background \
         en el menú de Freefall.",
    ])
}
