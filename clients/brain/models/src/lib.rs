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
mod image;
mod json;
mod make;
mod openai_compatible;
mod openai_responses;
mod openrouter;
mod program;
mod prompt;
#[cfg(test)]
mod testing;

pub use make::make;
