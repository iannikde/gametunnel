//! Fremde Texte dürfen weder das Terminal steuern noch weitere Zeilen vortäuschen.

pub(crate) fn safe_text(text: &str) -> String {
    text.chars()
        .take(200)
        .map(|c| {
            if c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '�'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_readable_text_but_neutralizes_terminal_and_direction_controls() {
        assert_eq!(
            safe_text("Flöße 🌊\r\n\x1b[2J\u{009b}\u{202e}\u{2066}"),
            "Flöße 🌊���[2J���"
        );
        assert_eq!(safe_text(&"ä".repeat(300)), "ä".repeat(200));
    }
}
