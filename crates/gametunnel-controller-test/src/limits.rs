//! Grenzen des Gastcontrollers und der Vorschau.
use crate::controls::Sample;

pub fn output_size(w: i32, h: i32) -> Option<(u32, u32)> {
    // Vor der ersten GPU-Allokation prüfen, auch bei Größenänderungen.
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 12_000_000 {
        return None;
    }
    let (w, h) = (w as u32, h as u32);
    Some(if w <= 960 && h <= 540 {
        (w, h)
    } else if w * 540 >= h * 960 {
        (960, (h * 960 / w).max(1))
    } else {
        ((w * 540 / h).max(1), 540)
    })
}

#[derive(Default)]
pub struct GuestPad {
    armed: bool,
}

impl GuestPad {
    pub fn filter(&mut self, playing: bool, (buttons, x, y): (u16, i16, i16)) -> Sample {
        // Nur Kreuz, Start, Zurück, Schultertasten und ABXY. Keine Systemtasten.
        let mut buttons = buttons & 0xf33f;
        for pair in [3, 12] {
            if buttons & pair == pair {
                buttons &= !pair;
            }
        }
        // Stickdrift darf die erneute Freigabe nach einem Fokuswechsel nicht verhindern.
        let dead_zone = |v: i16| if v.unsigned_abs() <= 6000 { 0 } else { v };
        let sample = Sample {
            buttons,
            x: dead_zone(x),
            y: dead_zone(y),
        };
        if !playing || !self.armed {
            self.armed = playing && sample == Sample::default();
            return Sample::default();
        }
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_supported_buttons_and_left_stick() {
        let mut pad = GuestPad::default();
        pad.filter(true, (0, 0, 0));
        let sample = pad.filter(true, (0xfff9, i16::MIN, i16::MAX));
        assert_eq!(sample.buttons, 0xf339);
        assert_eq!((sample.x, sample.y), (i16::MIN, i16::MAX));
        assert_eq!(pad.filter(true, (15, 0, 0)).buttons, 0);
    }

    #[test]
    fn wait_for_neutral_after_start_or_focus_change() {
        let mut pad = GuestPad::default();
        let held = (0x1000, 10000, 0);
        let rest = (0, -42, 315);
        assert!(pad.filter(true, held) == Sample::default());
        pad.filter(true, rest);
        assert_eq!(pad.filter(true, held).buttons, 0x1000);
        assert!(pad.filter(false, held) == Sample::default());
        assert!(pad.filter(true, held) == Sample::default());
        pad.filter(true, rest);
        assert_eq!(pad.filter(true, held).x, 10000);
    }

    #[test]
    fn downscale_only_and_limit_input_memory() {
        assert_eq!(output_size(0, 480), None);
        assert_eq!(output_size(-1, 720), None);
        assert_eq!(output_size(8192, 8192), None);
        assert_eq!(output_size(640, 480), Some((640, 480)));
        assert_eq!(output_size(3840, 2160), Some((960, 540)));
        assert_eq!(output_size(1920, 1440), Some((720, 540)));
        assert_eq!(output_size(5120, 1440), Some((960, 270)));
    }
}
