//! Who the bots are and what they say: generic mob nicknames, each with one of the profile icons
//! humans pick (webapp `src/data/profileIcons.ts`), and short canned lines. None of the names is
//! a Sopranos character or shares a first name / nickname with one (webapp `game/nicknames.ts`),
//! so bots never take a character an agent could play and `/dm <name>` never matches two players.

use super::policy::Rng;

/// (display name, profile icon id). One icon per name: the 8 bots a game may have all look
/// different (`limits::MAX_BOTS` ≤ this list's length).
pub const BOTS: [(&str, &str); 12] = [
    ("Joey Meatballs", "pizza"),
    ("Big Lou Marino", "briefcase"),
    ("Nicky Knuckles", "dice"),
    ("Tommy Pinstripes", "martini"),
    ("Mickey Ravioli", "crown"),
    ("Lenny the Lip", "spade"),
    ("Connie Bones", "gem"),
    ("Dino Biscotti", "car"),
    ("Gino Fedora", "flame"),
    ("Rocco Lasagna", "anchor"),
    ("Vic Calamari", "fish"),
    ("Rosie Rigatoni", "landmark"),
];

/// Replies in a DM (to the pitch of a request it accepted, or the other player's last message).
pub const DM_REPLIES: [&str; 12] = [
    "Fuhgeddaboudit.",
    "I hear you. Let me think on it.",
    "Business is business, my friend.",
    "You want something, you make me an offer.",
    "We'll see. I got a lot on my plate.",
    "Capisce. Talk soon.",
    "Don't take it personal. It's just real estate.",
    "My cousin knows a guy. I'll ask around.",
    "Not today. Maybe tomorrow.",
    "Ehh, I'm listening.",
    "That's a lot of words. What's the number?",
    "You and me, we're good. For now.",
];

/// Replies at a sitdown.
pub const SITDOWN_REPLIES: [&str; 8] = [
    "Let's keep this civil.",
    "I'm here. Say what you came to say.",
    "Everybody calm down.",
    "I respect the table.",
    "Nobody's getting whacked over a parking lot.",
    "We settle this like gentlemen.",
    "I didn't come here to make friends.",
    "Agreed. Let's move on.",
];

/// The pitch of the one DM request a bot may send to say hello (at most `dms::MAX_PITCH` chars).
pub const PITCHES: [&str; 4] = [
    "Hey, new in the neighborhood. Got a minute to talk business?",
    "Word is you're buying. Maybe we can help each other out.",
    "Friendly hello from across the river. Let's talk.",
    "I like your properties. Let's have a conversation.",
];

/// One of `lines`, picked with `rng`.
pub fn pick<'a>(lines: &[&'a str], rng: Rng) -> &'a str {
    lines[index(lines.len(), rng)]
}

/// A random index below `len` (> 0).
pub fn index(len: usize, rng: Rng) -> usize {
    ((rng() * len as f64) as usize).min(len - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_icons_are_distinct_and_pitches_fit() {
        let names: std::collections::HashSet<_> = BOTS.iter().map(|(n, _)| n).collect();
        let icons: std::collections::HashSet<_> = BOTS.iter().map(|(_, i)| i).collect();
        assert_eq!(names.len(), BOTS.len());
        assert_eq!(icons.len(), BOTS.len());
        assert!(crate::limits::MAX_BOTS as usize <= BOTS.len());
        assert!(
            PITCHES
                .iter()
                .all(|p| p.chars().count() <= crate::social::dms::MAX_PITCH)
        );
    }

    #[test]
    fn pick_covers_the_list_and_never_overflows() {
        assert_eq!(pick(&DM_REPLIES, &mut || 0.0), DM_REPLIES[0]);
        assert_eq!(pick(&DM_REPLIES, &mut || 0.999_999), DM_REPLIES[11]);
        assert_eq!(index(3, &mut || 1.0), 2); // rng is [0, 1), but stay in range anyway
    }
}
