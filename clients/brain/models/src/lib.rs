//! Adapters for the `Model` port.

mod anthropic;
pub mod claude_code;
pub mod claude_process;
mod codex;
mod computer_use;
mod endpoint;
pub mod fake;
mod gemini;
pub mod grounder;
mod image;
mod openai_compatible;
mod openai_responses;
mod openrouter;
pub mod program;
mod prompt;
#[cfg(test)]
mod testing;
