//! What a model and the user hear of a text that Claude Code keeps for later.
//! Who is told that it was sent waits for an answer to it.

use freefall_protocol::brain::Unread;
use freefall_text::tongue::Tongue;

const QUEUED: &str = "Claude Code is busy: what was sent waits in its queue and goes by itself when it is through. Tell \
                      them that, never that it was sent. If they ask for it while it waits there, ctrl+x and then \
                      ctrl+s send it now and break off its answer.";
const COMPACTING: &str = "Claude Code is compacting its conversation: what was sent waits in its queue and goes by \
                          itself when that is done. Tell them that, never that it was sent. No key makes it faster.";
const SENDING: &str = "Claude Code has not taken it: it is still in the box or in the queue. Do not say that it was \
                       sent. Look first.";

/// For the user, where no model says it.
pub fn told_unread(unread: Unread, tongue: Tongue) -> &'static str {
    tongue.pick(match unread {
        Unread::Queued => [
            "Claude Code is busy: it is in the queue and goes by itself.",
            "Claude Code está ocupado: está en la cola y saldrá solo.",
        ],
        Unread::Compacting => [
            "Claude Code is compacting: it is in the queue and goes by itself after that.",
            "Claude Code está compactando: está en la cola y saldrá solo cuando acabe.",
        ],
        Unread::Sending => [
            "It has not gone yet: Claude Code still has it in the box.",
            "Todavía no ha salido: sigue en la caja de Claude Code.",
        ],
    })
}

/// For a model.
pub fn why_unread(unread: Unread) -> &'static str {
    match unread {
        Unread::Queued => QUEUED,
        Unread::Compacting => COMPACTING,
        Unread::Sending => SENDING,
    }
}
