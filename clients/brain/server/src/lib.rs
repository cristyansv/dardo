//! The brain's sessions: an app connects over a local WebSocket, shows its
//! screen, hands on what the user types and says, and runs the lines that
//! come back. One thing acts at a time, whoever asked for it.

mod session;
