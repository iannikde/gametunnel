//! Exakte BGRA-Ausschnitte. Erst aus dem Original kopieren, dann jeden Platz
//! getrennt skalieren. Dadurch kann kein Filter fremde Randpixel einmischen.
use crate::limits::{output_size, stream_size};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct Split {
    size: (u32, u32),
    // Ein Eintrag je Gast. Nur bei ausdrücklicher Vollbildfreigabe fehlt das Rechteck.
    regions: Vec<Option<[u16; 4]>>,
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
        height: impl Fn(usize) -> Option<u32>,
    ) -> Result<Self> {
        if let Some(split) = split {
            // Auch bei Freigabe des ganzen Fensters bleibt die Auswahl gebunden.
            split.check((source.0 as u32, source.1 as u32))?;
        }
        let mut plan = Self::default();
        for seat in 1..=split.map_or(1, Split::guests) {
            let Some(height) = height(seat) else { continue };
            let region = split
                .and_then(|layout| layout.regions[seat - 1])
                .map(|[_, _, w, h]| (u32::from(w), u32::from(h)));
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
    pub fn new(
        size: (u32, u32),
        regions: Vec<Option<[u16; 4]>>,
        full_window: &[bool],
    ) -> Result<Self> {
        ensure!(
            output_size(size.0 as i32, size.1 as i32).is_some(),
            "Die Vorschaugröße ist ungültig."
        );
        ensure!(
            (1..=3).contains(&regions.len()) && full_window.len() == regions.len(),
            "Wähle für jeden Gast genau eine Ansicht."
        );
        for (index, bounds) in regions.iter().enumerate() {
            ensure!(
                bounds.is_none() == full_window[index],
                "Prüfe, wer das ganze Spielbild sehen darf."
            );
            let Some(bounds) = bounds else { continue };
            let [x, y, w, h] = bounds.map(u32::from);
            ensure!(
                w >= 32 && h >= 32 && x + w <= size.0 && y + h <= size.1,
                "Jeder Bereich muss mindestens 32 × 32 Pixel groß sein und im Bild liegen."
            );
            for other in regions[..index].iter().flatten() {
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
        self.regions.len()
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
        for (index, bounds) in self.regions.iter().enumerate() {
            let Some(bounds) = bounds else { continue };
            let seat = index + 1;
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
    fn full_window_requires_matching_permission_for_every_guest_before_capture() {
        let size = (1920, 1080);
        let views = vec![None, Some([960, 0, 960, 1080])];
        for invalid in [
            &[][..],
            &[true],
            &[true, false, false],
            &[false, false],
            &[false, true],
            &[true, true],
        ] {
            assert!(Split::new(size, views.clone(), invalid).is_err());
        }
        assert!(Split::new(size, views, &[true, false]).is_ok());
    }

    #[test]
    fn mixed_views_keep_their_guest_slots_and_skip_inactive_guests() {
        let split = Split::new(
            (1920, 1080),
            vec![None, Some([960, 0, 960, 1080]), Some([0, 540, 960, 540])],
            &[true, false, false],
        )
        .unwrap();
        let plan = FramePlan::new((1920, 1080), Some(&split), |seat| {
            assert!((1..=3).contains(&seat));
            (seat != 3).then_some(720)
        })
        .unwrap();
        assert_eq!(plan.whole, BTreeMap::from([((1280, 720), vec![1])]));
        assert_eq!(plan.crops, BTreeMap::from([(2, (640, 720))]));
        let plan = FramePlan::new((1920, 1080), Some(&split), |seat| {
            (seat == 3).then_some(1080)
        })
        .unwrap();
        assert!(plan.whole.is_empty());
        assert_eq!(plan.crops, BTreeMap::from([(3, (960, 540))]));
    }

    #[test]
    fn whole_windows_group_by_output_size_and_still_reject_a_resized_source() {
        let split = Split::new((1920, 1080), vec![None; 3], &[true; 3]).unwrap();
        let plan = FramePlan::new((1920, 1080), Some(&split), |seat| {
            Some(if seat == 2 { 720 } else { 1080 })
        })
        .unwrap();
        assert!(plan.crops.is_empty());
        assert_eq!(
            plan.whole,
            BTreeMap::from([((1920, 1080), vec![1, 3]), ((1280, 720), vec![2])])
        );
        assert!(FramePlan::new((1280, 720), Some(&split), |_| Some(720)).is_err());
        let shared = FramePlan::new((1920, 1080), None, |_| Some(1080)).unwrap();
        assert_eq!(shared.whole, BTreeMap::from([((1920, 1080), vec![1])]));
    }

    #[test]
    fn rejects_empty_overlapping_and_out_of_bounds_regions() {
        let a = [0, 0, 32, 32];
        let b = [32, 0, 32, 32];
        for invalid in [
            vec![],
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
            let permissions = vec![false; invalid.len()];
            assert!(
                Split::new(
                    (64, 32),
                    invalid.into_iter().map(Some).collect(),
                    &permissions
                )
                .is_err()
            );
        }
        assert!(
            Split::new(
                (64, 32),
                vec![Some(a), None, Some(a)],
                &[false, true, false]
            )
            .is_err()
        );
        let regions = vec![Some(a), Some(b)];
        for invalid in [(u32::MAX, 32), (8192, 8192), (64, 0)] {
            assert!(Split::new(invalid, regions.clone(), &[false; 2]).is_err());
        }
        assert!(Split::new((160, 32), vec![None; 4], &[true; 4]).is_err());
        assert_eq!(
            Split::new((64, 32), regions, &[false; 2]).unwrap().guests(),
            2
        );
    }

    #[test]
    fn exact_original_columns_without_neighbor_or_padding() {
        // Ungerade Spaltenkante, versetzte Reihen, verschiedene Höhen
        // und ein nicht belegter Bereich zwischen den beiden unteren Plätzen.
        let regions = [[33, 0, 42, 32], [6, 33, 32, 35], [39, 34, 36, 32]];
        let size = (75, 68);
        let split = Split::new(size, regions.map(Some).into(), &[false; 3]).unwrap();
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
        assert_eq!(images.len(), 3);
        for (seat, (image, [x, y, w, h])) in images.iter().zip(regions).enumerate() {
            assert_eq!(image.seat, seat + 1);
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
            vec![Some([32, 0, 32, 32]), Some([64, 0, 32, 32])],
            &[false; 2],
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
    fn single_guest_reads_only_the_requested_half_without_a_local_slot() {
        let split = Split::new((32, 64), vec![Some([0, 32, 32, 32])], &[false]).unwrap();
        let guests = split
            .crop(
                (32, 64),
                |seat| {
                    assert_eq!(seat, 1);
                    true
                },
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

    #[test]
    fn full_window_guests_do_not_shift_neighboring_crops() {
        let split = Split::new(
            (64, 32),
            vec![None, Some([0, 0, 32, 32]), None],
            &[true, false, true],
        )
        .unwrap();
        let images = split.crop((64, 32), |_| true, |_| &[5; 256]).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].seat, 2);
    }
}
