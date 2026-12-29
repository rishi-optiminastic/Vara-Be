//! Inputs for the assistant chats.

use serde::Deserialize;

use crate::dto::ensure;
use crate::error::AppResult;

/// Longest message accepted, in characters.
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// Chat titles are the first message, cut to this many characters.
const MAX_TITLE_CHARS: usize = 80;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MessageInput {
    pub content: String,
}

impl MessageInput {
    /// The message, trimmed and checked: not empty, not too long.
    pub fn clean(&self) -> AppResult<String> {
        let content = self.content.trim();
        ensure(!content.is_empty(), "Write a message first")?;
        ensure(
            content.chars().count() <= MAX_MESSAGE_CHARS,
            "Messages can be at most 4000 characters",
        )?;
        Ok(content.to_string())
    }
}

/// A chat's title: the first line of its first message, on one line and cut short.
pub fn title_from(message: &str) -> String {
    let line: String = message.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_TITLE_CHARS {
        return line;
    }
    let cut: String = line.chars().take(MAX_TITLE_CHARS - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn input(s: &str) -> MessageInput {
        MessageInput { content: s.to_string() }
    }

    #[test]
    fn messages_are_trimmed_and_must_not_be_empty() {
        assert_eq!(input("  hi  ").clean().unwrap(), "hi");
        assert!(input("   \n ").clean().is_err());
        assert!(input(&"a".repeat(MAX_MESSAGE_CHARS + 1)).clean().is_err());
        assert!(input(&"é".repeat(MAX_MESSAGE_CHARS)).clean().is_ok());
    }

    #[test]
    fn titles_are_one_line_and_short() {
        assert_eq!(title_from("Plan my\n  Diwali   campaign"), "Plan my Diwali campaign");
        let long = title_from(&"word ".repeat(40));
        assert!(long.chars().count() <= MAX_TITLE_CHARS);
        assert!(long.ends_with('…'));
    }
}
