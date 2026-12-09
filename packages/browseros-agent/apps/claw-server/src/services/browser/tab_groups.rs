pub use crate::services::sessions::TabGroupColor;

const TAB_GROUP_COLORS: [TabGroupColor; 8] = [
    TabGroupColor::Grey,
    TabGroupColor::Blue,
    TabGroupColor::Yellow,
    TabGroupColor::Green,
    TabGroupColor::Pink,
    TabGroupColor::Purple,
    TabGroupColor::Cyan,
    TabGroupColor::Orange,
];

impl TabGroupColor {
    /// Hex twin of the browser tab-group colour (TS TAB_GROUP_HEX) so the
    /// cockpit card border matches the tab strip.
    #[must_use]
    pub fn hex(self) -> &'static str {
        match self {
            Self::Grey => "#6B7280",
            Self::Blue => "#2F6FE0",
            Self::Red => "#DC2626",
            Self::Yellow => "#F59E0B",
            Self::Green => "#10A37F",
            Self::Pink => "#DB2777",
            Self::Purple => "#7A5AF8",
            Self::Cyan => "#0EA5E9",
            Self::Orange => "#F26B2A",
        }
    }
}

/// Hex colour for an agent slug; stable across processes and releases.
#[must_use]
pub fn hex_for_slug(slug: &str) -> &'static str {
    color_for_slug(slug).hex()
}

/// An agent's own brand colour, nearest of the browser's tab-group colours, so its
/// tabs, card and on-page bar look like it: Claude orange, Codex grey, VS Code blue.
fn brand_color(slug: &str) -> Option<TabGroupColor> {
    let flat: String = slug
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let starts = |names: &[&str]| names.iter().any(|name| flat.starts_with(name));
    if starts(&["claude", "anthropic"]) {
        Some(TabGroupColor::Orange)
    } else if starts(&["codex", "openai", "chatgpt", "cursor"]) {
        Some(TabGroupColor::Grey)
    } else if starts(&["vscode", "copilot", "gemini", "antigravity"]) {
        Some(TabGroupColor::Blue)
    } else {
        None
    }
}

/// Selects the tab-group colour for an agent slug: its brand colour when Juno knows the
/// agent, otherwise a stable colour picked from the slug.
#[must_use]
pub fn color_for_slug(slug: &str) -> TabGroupColor {
    if let Some(color) = brand_color(slug) {
        return color;
    }
    let idx = usize::try_from(fnv1a(slug) % u32::try_from(TAB_GROUP_COLORS.len()).unwrap_or(1))
        .unwrap_or(0);
    TAB_GROUP_COLORS
        .get(idx)
        .copied()
        .unwrap_or(TabGroupColor::Grey)
}

fn fnv1a(input: &str) -> u32 {
    let mut hash = 0x811c9dc5_u32;
    for byte in input.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_add(
            (hash << 1)
                .wrapping_add(hash << 4)
                .wrapping_add(hash << 7)
                .wrapping_add(hash << 8)
                .wrapping_add(hash << 24),
        );
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::{TAB_GROUP_COLORS, TabGroupColor, color_for_slug};

    #[test]
    fn automatic_palette_excludes_red_and_keeps_order() {
        assert_eq!(
            TAB_GROUP_COLORS,
            [
                TabGroupColor::Grey,
                TabGroupColor::Blue,
                TabGroupColor::Yellow,
                TabGroupColor::Green,
                TabGroupColor::Pink,
                TabGroupColor::Purple,
                TabGroupColor::Cyan,
                TabGroupColor::Orange,
            ]
        );
    }

    #[test]
    fn color_for_slug_matches_tab_group_palette() {
        assert_eq!(color_for_slug("support"), TabGroupColor::Grey);
        assert_eq!(color_for_slug("finance"), color_for_slug("finance"));
    }

    #[test]
    fn known_agents_wear_their_own_colour() {
        assert_eq!(color_for_slug("claude-code"), TabGroupColor::Orange);
        assert_eq!(color_for_slug("Claude"), TabGroupColor::Orange);
        assert_eq!(color_for_slug("codex"), TabGroupColor::Grey);
        assert_eq!(color_for_slug("vscode"), TabGroupColor::Blue);
    }

    #[test]
    fn hex_for_slug_matches_ts_tab_group_hex() {
        assert_eq!(super::hex_for_slug("claude-code"), "#F26B2A");
        assert_eq!(super::hex_for_slug("support"), "#6B7280");
    }
}
