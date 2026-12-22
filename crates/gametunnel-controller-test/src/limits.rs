//! Grenzen des Gastcontrollers, der Vorschau und der Spielbilder.
use crate::controls::{GamepadInput, Sample};

pub fn output_size(w: i32, h: i32) -> Option<(u32, u32)> {
    fit((w, h), (960, 540), None)
}

/// Format und Maßstab richten sich nach dem gesamten Spielfenster.
pub fn stream_size(
    source: (i32, i32),
    height: u32,
    region: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    if !matches!(height, 180 | 360 | 540 | 720 | 1080) {
        return None;
    }
    let width = height * 16 / 9;
    let bounds = if source.0 >= source.1 {
        (width, height)
    } else {
        (height, width)
    };
    fit(source, bounds, region)
}

fn fit(
    (w, h): (i32, i32),
    (max_w, max_h): (u32, u32),
    region: Option<(u32, u32)>,
) -> Option<(u32, u32)> {
    // Vor der ersten GPU-Allokation prüfen, auch bei Größenänderungen.
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 12_000_000 {
        return None;
    }
    let (w, h) = (w as u32, h as u32);
    let (rw, rh) = region.unwrap_or((w, h));
    if !(1..=w).contains(&rw) || !(1..=h).contains(&rh) {
        return None;
    }
    // Als Bruch behalten, damit ein Ausschnitt nur einmal gerundet wird.
    let (target, original) = if w * max_h >= h * max_w {
        (w.min(max_w), w)
    } else {
        (h.min(max_h), h)
    };
    let scale = |edge: u32| (edge * target / original).max(1);
    Some((scale(rw), scale(rh)))
}

#[derive(Default)]
pub struct GuestPad {
    armed: bool,
}

/// Nur die Mitte ausblenden. Bei Kreisbewegungen bleiben beide Komponenten
/// erhalten, auch wenn der Stick nahe an einer einzelnen Achse steht.
fn stick(x: i16, y: i16) -> (i16, i16) {
    const DEAD_ZONE: i64 = 6000;
    if i64::from(x).pow(2) + i64::from(y).pow(2) <= DEAD_ZONE.pow(2) {
        (0, 0)
    } else {
        (x, y)
    }
}

impl GuestPad {
    pub fn filter(&mut self, playing: bool, input: GamepadInput) -> Sample {
        let (buttons, [lx, ly, rx, ry], [lt, rt]) = input;
        // Nur Spieltasten einschließlich L3/R3, keine Systemtasten.
        let mut buttons = buttons & 0xf3ff;
        for pair in [3, 12] {
            if buttons & pair == pair {
                buttons &= !pair;
            }
        }
        let (lx, ly) = stick(lx, ly);
        let (rx, ry) = stick(rx, ry);
        let sample = Sample {
            buttons,
            lx,
            ly,
            rx,
            ry,
            lt,
            rt,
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
    fn both_sticks_triggers_and_clicks_reach_the_xbox_report_together() {
        use viiper_client::DeviceInput;

        let mut pad = GuestPad::default();
        pad.filter(true, Default::default());
        let sample = pad.filter(true, (0xfff9, [i16::MIN, i16::MAX, -42, 0x4000], [32, 255]));
        assert_eq!(
            sample.report().to_bytes(),
            [
                0xf9, 0xf3, 0, 0, 32, 255, 0, 128, 255, 127, 214, 255, 0, 64, 0, 0, 0, 0, 0, 0,
            ]
        );
        assert_eq!(pad.filter(true, (15, [0; 4], [0; 2])).buttons, 0);
    }

    #[test]
    fn circular_dead_zone_preserves_every_angle_on_each_stick() {
        let mut pad = GuestPad::default();
        pad.filter(true, Default::default());
        for degree in 0..360 {
            let (sin, cos) = f64::from(degree).to_radians().sin_cos();
            let x = (cos * 30000.).round() as i16;
            let y = (sin * 30000.).round() as i16;
            let axes = [x, y, -y, x];
            let sample = pad.filter(true, (0x1100, axes, [0; 2])).report();
            assert_eq!([sample.lx, sample.ly, sample.rx, sample.ry], axes);
            assert_eq!(sample.buttons, 0x1100);
        }
        let sample = pad
            .filter(true, (0, [5000, 5000, 3000, 3000], [0; 2]))
            .report();
        assert_eq!(
            [sample.lx, sample.ly, sample.rx, sample.ry],
            [5000, 5000, 0, 0]
        );
    }

    #[test]
    fn wait_for_neutral_after_start_or_focus_change() {
        let mut pad = GuestPad::default();
        let held = (0x1000, [10000, 0, -12345, 50], [11, 80]);
        let rest = (0, [-42, 315, 531, 12], [0, 0]);
        assert!(pad.filter(true, held) == Sample::default());
        pad.filter(true, rest);
        assert_eq!(pad.filter(true, held).buttons, 0x1000);
        assert!(pad.filter(false, held) == Sample::default());
        assert!(pad.filter(true, held) == Sample::default());
        assert!(pad.filter(true, (0, [0, 0, 0, 12000], [0; 2])) == Sample::default());
        assert!(pad.filter(true, (0, [0; 4], [0, 40])) == Sample::default());
        assert!(pad.filter(true, held) == Sample::default());
        pad.filter(true, rest);
        assert_eq!(pad.filter(true, held).lx, 10000);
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
        assert_eq!(output_size(1080, 1920), Some((303, 540)));
    }

    #[test]
    fn stream_fits_each_quality_in_both_orientations_without_upscaling() {
        for (height, width) in [
            (180, 320),
            (360, 640),
            (540, 960),
            (720, 1280),
            (1080, 1920),
        ] {
            assert_eq!(
                stream_size((1920, 1080), height, None),
                Some((width, height))
            );
            assert_eq!(
                stream_size((1080, 1920), height, None),
                Some((height, width))
            );
            assert_eq!(
                stream_size((1080, 1080), height, None),
                Some((height, height))
            );
        }
        assert_eq!(stream_size((960, 1080), 720, None), Some((720, 810)));
        assert_eq!(stream_size((1920, 540), 720, None), Some((1280, 360)));
        assert_eq!(stream_size((320, 160), 1080, None), Some((320, 160)));
        assert_eq!(stream_size((32, 8192), 180, None), Some((1, 320)));
        assert_eq!(stream_size((8192, 32), 180, None), Some((320, 1)));
    }

    #[test]
    fn split_regions_keep_the_window_scale_even_when_their_orientation_differs() {
        for (region, hd) in [
            ((960, 1080), (640, 720)),
            ((1920, 540), (1280, 360)),
            ((960, 540), (640, 360)),
        ] {
            assert_eq!(stream_size((1920, 1080), 1080, Some(region)), Some(region));
            assert_eq!(stream_size((1920, 1080), 720, Some(region)), Some(hd));
            assert_eq!(
                stream_size((3840, 2160), 1080, Some((region.0 * 2, region.1 * 2))),
                Some(region)
            );
        }
        assert_eq!(
            stream_size((1080, 1920), 720, Some((1080, 960))),
            Some((720, 640))
        );
        assert_eq!(
            stream_size((640, 360), 1080, Some((320, 360))),
            Some((320, 360))
        );
        assert_eq!(
            stream_size((5120, 1440), 1080, Some((2560, 1440))),
            Some((960, 540))
        );
        assert_eq!(
            stream_size((1920, 1080), 720, Some((959, 541))),
            Some((639, 360))
        );
    }

    #[test]
    fn stream_rejects_unknown_qualities_and_unsafe_input_sizes() {
        for invalid in [0, 179, 390, 900, 1081, u32::MAX] {
            assert_eq!(stream_size((1920, 1080), invalid, None), None);
        }
        for (w, h) in [(-1, 400), (400, 0), (8192, 8192), (32, i32::MAX)] {
            assert_eq!(stream_size((w, h), 720, None), None);
        }
        for region in [(0, 32), (32, 0), (1921, 100), (100, u32::MAX)] {
            assert_eq!(stream_size((1920, 1080), 1080, Some(region)), None);
        }
    }
}
