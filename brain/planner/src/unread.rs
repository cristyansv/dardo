//! What a model hears of a text that Claude Code keeps for later. Who is told that it was sent waits for an answer to it.

use freefall_protocol::brain::Unread;

const QUEUED: &str = "Claude Code is busy: what was sent waits in its queue and goes by itself when it is through. Tell \
                      them that, never that it was sent. If they ask for it while it waits there, ctrl+x and then \
                      ctrl+s send it now and break off its answer.";
const COMPACTING: &str = "Claude Code is compacting its conversation: what was sent waits in its queue and goes by \
                          itself when that is done. Tell them that, never that it was sent. No key makes it faster.";
const SENDING: &str = "Claude Code has not taken it: it is still in the box or in the queue. Do not say that it was \
                       sent. Look first.";

pub fn why_unread(unread: Unread) -> &'static str {
    match unread {
        Unread::Queued => QUEUED,
        Unread::Compacting => COMPACTING,
        Unread::Sending => SENDING,
    }
}
