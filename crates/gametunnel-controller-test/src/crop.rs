//! Exakte BGRA-Ausschnitte. Erst aus dem Original kopieren, dann jeden Platz
//! getrennt skalieren. Dadurch kann kein Filter fremde Randpixel einmischen.
use crate::limits::{output_size, stream_size};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Split {
    size: (u32, u32),
    regions: Vec<[u16; 4]>,
}

pub struct Image {
    pub seat: usize,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Default)]
pub struct FramePlan {
    /// Sitz → Zielgröße des eigenen Ausschnitts.
    pub crops: BTreeMap<usize, (u32, u32)>,
    /// Zielgröße → Gäste mit Freigabe für dasselbe ganze Fenster.
    pub whole: BTreeMap<(u32, u32), Vec<usize>>,
}

impl FramePlan {
    pub fn new(
        source: (i32, i32),
        split: Option<&Split>,
        full_window: &[bool],
        height: impl Fn(usize) -> Option<u32>,
    ) -> Result<Self> {
        if let Some(split) = split {
            // Auch bei Freigabe des ganzen Fensters bleibt die Auswahl gebunden.
            split.check((source.0 as u32, source.1 as u32))?;
        }
        let mut plan = Self::default();
        for seat in 1..=split.map_or(1, Split::guests) {
            let Some(height) = height(seat) else { continue };
            // Nur eine ausdrückliche Freigabe des Hosts hebt den Zuschnitt auf.
            let region = split
                .filter(|_| full_window.get(seat - 1) != Some(&true))
                .map(|layout| {
                    let [_, _, w, h] = layout.regions[seat];
                    (u32::from(w), u32::from(h))
                });
            let target = stream_size(source, height, region).context("Ungültige Bildgröße.")?;
            if region.is_some() {
                plan.crops.insert(seat, target);
            } else {
                plan.whole.entry(target).or_default().push(seat);
            }
        }
        Ok(plan)
    }
}

impl Split {
    pub fn new(size: (u32, u32), regions: Vec<[u16; 4]>) -> Result<Self> {
        ensure!(
            output_size(size.0 as i32, size.1 as i32).is_some(),
            "Die Vorschaugröße ist ungültig."
        );
        ensure!(
            (2..=4).contains(&regions.len()),
            "Wähle zwei bis vier Spielbereiche."
        );
        for (seat, bounds) in regions.iter().enumerate() {
            let [x, y, w, h] = bounds.map(u32::from);
            ensure!(
                w >= 32 && h >= 32 && x + w <= size.0 && y + h <= size.1,
                "Jeder Bereich muss mindestens 32 × 32 Pixel groß sein und im Bild liegen."
            );
            for other in &regions[..seat] {
                let [left, top, width, height] = other.map(u32::from);
                ensure!(
                    x + w <= left || left + width <= x || y + h <= top || top + height <= y,
                    "Die Spielbereiche dürfen sich nicht überschneiden."
                );
            }
        }
        Ok(Self { size, regions })
    }

    pub fn guests(&self) -> usize {
        self.regions.len() - 1
    }

    pub fn check(&self, size: (u32, u32)) -> Result<()> {
        ensure!(
            size == self.size,
            "Die Fenstergröße hat sich geändert. Bitte die Bereiche neu festlegen."
        );
        Ok(())
    }

    pub fn crop<'a>(
        &self,
        size: (u32, u32),
        include: impl Fn(usize) -> bool,
        mut row: impl FnMut(usize) -> &'a [u8],
    ) -> Result<Vec<Image>> {
        self.check(size)?;
        let mut images = Vec::with_capacity(self.regions.len());
        for (seat, bounds) in self.regions.iter().enumerate() {
            if !include(seat) {
                continue;
            }
            let [x, y, w, h] = bounds.map(usize::from);
            let mut pixels = Vec::with_capacity(4 * w * h);
            for line in y..y + h {
                let bytes = row(line);
                ensure!(
                    bytes.len() >= size.0 as usize * 4,
                    "Das Spielbild ist unvollständig."
                );
                pixels.extend_from_slice(&bytes[x * 4..(x + w) * 4]);
            }
            images.push(Image {
                seat,
                width: w as u32,
                height: h as u32,
                pixels,
            });
        }
        Ok(images)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_window_is_independent_for_each_seat_and_defaults_to_crop() {
        let split = Split::new(
            (1920, 1080),
            vec![[0, 0, 960, 540], [0, 540, 960, 540], [960, 0, 960, 1080]],
        )
        .unwrap();
        let plan = FramePlan::new((1920, 1080), Some(&split), &[true], |_| Some(720)).unwrap();
        assert_eq!(plan.whole, BTreeMap::from([((1280, 720), vec![1])]));
        assert_eq!(plan.crops, BTreeMap::from([(2, (640, 720))]));
        let plan = FramePlan::new((1920, 1080), Some(&split), &[false, true], |seat| {
            (seat == 1).then_some(1080)
        })
        .unwrap();
        assert!(plan.whole.is_empty());
        assert_eq!(plan.crops, BTreeMap::from([(1, (960, 540))]));
    }

    #[test]
    fn whole_windows_group_by_output_size_and_still_reject_a_resized_source() {
        let split = Split::new(
            (1920, 1080),
            vec![
                [0, 0, 960, 540],
                [960, 0, 960, 540],
                [0, 540, 960, 540],
                [960, 540, 960, 540],
            ],
        )
        .unwrap();
        let plan = FramePlan::new((1920, 1080), Some(&split), &[true; 3], |seat| {
            Some(if seat == 2 { 720 } else { 1080 })
        })
        .unwrap();
        assert!(plan.crops.is_empty());
        assert_eq!(
            plan.whole,
            BTreeMap::from([((1920, 1080), vec![1, 3]), ((1280, 720), vec![2])])
        );
        assert!(FramePlan::new((1280, 720), Some(&split), &[true; 3], |_| Some(720)).is_err());
        let shared = FramePlan::new((1920, 1080), None, &[], |_| Some(1080)).unwrap();
        assert_eq!(shared.whole, BTreeMap::from([((1920, 1080), vec![1])]));
    }

    #[test]
    fn rejects_empty_overlapping_and_out_of_bounds_regions() {
        let a = [0, 0, 32, 32];
        let b = [32, 0, 32, 32];
        for invalid in [
            vec![],
            vec![a],
            vec![a, a],
            vec![a, [31, 0, 32, 32]],
            vec![a, [32, 1, 32, 32]],
            vec![a, [33, 0, 32, 32]],
            vec![a, [32, 0, 31, 32]],
            vec![a, [32, 0, 32, 31]],
            vec![a, [u16::MAX, 0, 32, 32]],
            vec![a, [0, 0, 64, 32]],
            vec![a, [32, 0, 0, 32]],
        ] {
            assert!(Split::new((64, 32), invalid).is_err());
        }
        let regions = vec![a, b];
        for invalid in [(u32::MAX, 32), (8192, 8192), (64, 0)] {
            assert!(Split::new(invalid, regions.clone()).is_err());
        }
        assert!(Split::new((160, 32), (0..5).map(|i| [i * 32, 0, 32, 32]).collect()).is_err());
        assert_eq!(Split::new((64, 32), regions).unwrap().guests(), 1);
    }

    #[test]
    fn exact_original_columns_without_neighbor_or_padding() {
        // Ungerade Spaltenkante, versetzte Reihen, verschiedene Höhen
        // und ein nicht belegter Bereich zwischen den beiden unteren Plätzen.
        let regions = vec![
            [0, 0, 33, 32],
            [33, 0, 42, 32],
            [6, 33, 32, 35],
            [39, 34, 36, 32],
        ];
        let size = (75, 68);
        let split = Split::new(size, regions.clone()).unwrap();
        assert_eq!(split.guests(), 3);
        let stride = 75 * 4 + 16;
        let mut pixels = vec![0xee; stride * 68];
        for y in 0..68 {
            for x in 0..75 {
                let start = y * stride + 4 * x;
                pixels[start..start + 4].copy_from_slice(&[x as u8, y as u8, 17, 255]);
            }
        }
        let images = split
            .crop(size, |_| true, |y| &pixels[y * stride..(y + 1) * stride])
            .unwrap();
        assert_eq!(images.len(), 4);
        for (seat, (image, [x, y, w, h])) in images.iter().zip(regions).enumerate() {
            assert_eq!(image.seat, seat);
            assert_eq!((image.width, image.height), (w.into(), h.into()));
            let expected: Vec<u8> = (y..y + h)
                .flat_map(|py| (x..x + w).flat_map(move |px| [px as u8, py as u8, 17, 255]))
                .collect();
            assert_eq!(image.pixels, expected);
        }
    }

    #[test]
    fn resize_or_short_source_never_returns_partial_images() {
        let split = Split::new(
            (96, 32),
            vec![[0, 0, 32, 32], [32, 0, 32, 32], [64, 0, 32, 32]],
        )
        .unwrap();
        assert_eq!(split.guests(), 2);
        for size in [(95, 32), (97, 32), (96, 33), (96, 31)] {
            assert!(split.check(size).is_err());
            assert!(
                split
                    .crop(
                        size,
                        |_| true,
                        |_| panic!("Falsche Größe darf keine Pixel lesen")
                    )
                    .is_err()
            );
        }
        assert!(
            split
                .crop((96, 32), |_| true, |_| &[0; 96 * 4 - 1])
                .is_err()
        );
    }

    #[test]
    fn no_host_view_does_not_even_read_host_rows() {
        let split = Split::new((32, 64), vec![[0, 0, 32, 32], [0, 32, 32, 32]]).unwrap();
        let guests = split
            .crop(
                (32, 64),
                |seat| seat != 0,
                |y| {
                    assert!(y >= 32);
                    &[5; 128]
                },
            )
            .unwrap();
        assert_eq!(guests.len(), 1);
        assert_eq!(guests[0].seat, 1);
        assert!(guests[0].pixels.iter().all(|v| *v == 5));
    }
}
