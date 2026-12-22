//! Adapters for the `Model` and `Conversation` ports.

pub mod accounts;
mod anthropic;
pub mod catalog;
mod claude_code;
pub mod claude_process;
mod codex;
mod computer_use;
mod endpoint;
mod fake;
pub mod first_model;
mod gemini;
mod json;
pub mod key_check;
mod make;
mod openai_compatible;
mod openai_responses;
mod openrouter;
mod program;
mod prompt;
pub mod servers;
#[cfg(test)]
mod testing;

pub use make::make;
