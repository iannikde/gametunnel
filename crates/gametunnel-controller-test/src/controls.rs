use viiper_client::devices::xbox360::Xbox360Input;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Sample {
    pub buttons: u16,
    pub x: i16,
    pub y: i16,
}
pub type Slots = [Option<Sample>; 4];
// Zwei kleine Ausschläge unter der üblichen XInput-Totzone, ohne Tastendruck.
pub const PROBE: Sample = Sample {
    buttons: 0,
    x: 2837,
    y: -1931,
};

#[derive(Default)]
pub struct Keys {
    armed: bool,
}

impl Sample {
    pub fn report(self) -> Xbox360Input {
        Xbox360Input {
            buttons: self.buttons.into(),
            lx: self.x,
            ly: self.y,
            ..Default::default()
        }
    }
}

/// Nur genau ein zuvor freier Platz mit der erwarteten Bewegung zählt.
pub fn identify(before: Slots, current: Slots) -> Option<usize> {
    let mut found = (0..4).filter(|&i| before[i].is_none() && current[i] == Some(PROBE));
    let slot = found.next()?;
    found.next().is_none().then_some(slot)
}

impl Keys {
    /// Bei Fokuswechsel alle Tasten loslassen und auf eine neutrale Tastatur warten.
    pub fn poll(&mut self, focused: bool, down: impl Fn(u8) -> bool) -> u16 {
        if !focused {
            self.armed = false;
            return 0;
        }
        let [up, left, down, right, a, b] = (*b"IJKLUO").map(down);
        if !self.armed {
            self.armed = !(up || left || down || right || a || b);
            return 0;
        }
        // XInput-Belegung für Steuerkreuz und A/B.
        u16::from(up && !down)
            | u16::from(down && !up) << 1
            | u16::from(left && !right) << 2
            | u16::from(right && !left) << 3
            | u16::from(a) << 12
            | u16::from(b) << 13
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use viiper_client::DeviceInput;

    #[test]
    fn rejects_existing_or_unrelated_controllers() {
        let neutral = Sample::default();
        let old = [Some(neutral), None, None, None];
        assert_eq!(identify(old, [Some(PROBE), None, None, None]), None);
        assert_eq!(
            identify(old, [Some(neutral), Some(neutral), None, None]),
            None
        );
        assert_eq!(
            identify(old, [Some(neutral), None, Some(PROBE), None]),
            Some(2)
        );
        assert_eq!(identify(old, [None, Some(PROBE), Some(PROBE), None]), None);
        assert_eq!(
            identify([None; 4], [Some(PROBE), None, None, None]),
            Some(0)
        );
    }

    #[test]
    fn only_reads_game_keys_when_active_and_releases_on_focus_loss() {
        let mut keys = Keys::default();
        assert_eq!(keys.poll(false, |_| panic!("kein Fensterfokus")), 0);
        assert_eq!(keys.poll(true, |v| v == b'U'), 0);
        assert_eq!(keys.poll(true, |_| false), 0);
        assert_eq!(keys.poll(true, |v| matches!(v, b'U' | b'J' | b'I')), 0x1005);
        assert_eq!(keys.poll(false, |_| panic!("kein Fensterfokus")), 0);
        assert_eq!(keys.poll(true, |v| v == b'J'), 0);
        assert_eq!(keys.poll(true, |_| false), 0);
        assert_eq!(keys.poll(true, |v| matches!(v, b'O' | b'K' | b'L')), 0x200a);
    }

    #[test]
    fn contradictory_directions_cancel_and_host_keys_are_ignored() {
        let mut keys = Keys::default();
        keys.poll(true, |_| false);
        assert_eq!(keys.poll(true, |v| b"IJKLX".contains(&v)), 0);
    }

    #[test]
    fn actual_reports_fit_the_xbox360_wire_format() {
        assert_eq!(Sample::default().report().to_bytes(), [0; 20]);
        let input = PROBE.report().to_bytes();
        assert_eq!(input.len(), 20);
        assert_eq!(&input[..6], &[0; 6]);
        assert_eq!(&input[6..8], &PROBE.x.to_le_bytes());
        assert_eq!(&input[8..10], &PROBE.y.to_le_bytes());
    }
}
