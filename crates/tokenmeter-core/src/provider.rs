use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use tokscale_core::ClientId;

/// The wire ID is shared with the v2 journal, server and mobile clients.
#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(from = "String")]
pub struct Provider(Cow<'static, str>);

#[allow(non_upper_case_globals)]
impl Provider {
    pub const Antigravity: Self = Self(Cow::Borrowed("antigravity"));
    pub const ClaudeCode: Self = Self(Cow::Borrowed("claude_code"));
    pub const Codex: Self = Self(Cow::Borrowed("codex"));
    pub const Dsh: Self = Self(Cow::Borrowed("dsh"));

    pub fn new(raw: &str) -> Self {
        let id = raw.trim().to_ascii_lowercase().replace(
            |c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'),
            "-",
        );
        let id = id.trim_matches(['-', '_']);
        match id {
            "codex" | "codex-cli" => Self::Codex,
            "claude" | "claude-code" | "claude_code" | "claude-desktop" => Self::ClaudeCode,
            "antigravity" | "antigravity-cli" | "antigravity-extension" => Self::Antigravity,
            "dsh" => Self::Dsh,
            "" | "all" => Self(Cow::Borrowed("unknown")),
            _ => Self(Cow::Owned(id.to_owned())),
        }
    }

    pub fn id(&self) -> &str {
        &self.0
    }

    pub fn display_name(&self) -> String {
        match self.id() {
            "codex" => "Codex",
            "claude_code" => "Claude Code",
            "antigravity" => "Antigravity",
            "dsh" => "DSH (DeepSeek)",
            "cursor" => "Cursor IDE",
            "gemini" => "Gemini CLI",
            "copilot" => "GitHub Copilot",
            "roocode" => "Roo Code",
            "kilocode" => "Kilo Code",
            "kilo" => "Kilo CLI",
            "zed" => "Zed Agent",
            "qwen" => "Qwen CLI",
            "kimi" => "Kimi CLI",
            "hermes" => "Hermes Agent",
            "augment" => "Augment Code",
            "vibe" => "Mistral Vibe",
            "grok" => "Grok Build",
            "mcode" => "MiniMax Code",
            "micode" => "MiMo Code",
            id => match ClientId::from_str(id) {
                Some(client) => client.display_name(),
                None => {
                    return id
                        .split(['-', '_'])
                        .filter(|s| !s.is_empty())
                        .map(|s| {
                            let mut word = s.to_owned();
                            word[..1].make_ascii_uppercase();
                            word
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                }
            },
        }
        .to_owned()
    }
}
impl From<String> for Provider {
    fn from(id: String) -> Self {
        Self::new(&id)
    }
}
