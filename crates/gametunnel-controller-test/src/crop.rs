//! Exakte BGRA-Ausschnitte. Erst aus dem Original kopieren, dann jeden Platz
//! getrennt skalieren. Dadurch kann kein Filter fremde Randpixel einmischen.
use crate::limits::output_size;
use anyhow::{Result, ensure};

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
        include_host: bool,
        mut row: impl FnMut(usize) -> &'a [u8],
    ) -> Result<Vec<Image>> {
        self.check(size)?;
        let mut images = Vec::with_capacity(self.regions.len());
        for (seat, bounds) in self
            .regions
            .iter()
            .enumerate()
            .skip(usize::from(!include_host))
        {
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
            .crop(size, true, |y| &pixels[y * stride..(y + 1) * stride])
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
                    .crop(size, true, |_| panic!(
                        "Falsche Größe darf keine Pixel lesen"
                    ))
                    .is_err()
            );
        }
        assert!(split.crop((96, 32), true, |_| &[0; 96 * 4 - 1]).is_err());
    }

    #[test]
    fn no_host_view_does_not_even_read_host_rows() {
        let split = Split::new((32, 64), vec![[0, 0, 32, 32], [0, 32, 32, 32]]).unwrap();
        let guests = split
            .crop((32, 64), false, |y| {
                assert!(y >= 32);
                &[5; 128]
            })
            .unwrap();
        assert_eq!(guests.len(), 1);
        assert_eq!(guests[0].seat, 1);
        assert!(guests[0].pixels.iter().all(|v| *v == 5));
    }
}
