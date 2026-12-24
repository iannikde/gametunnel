//! Windows.Graphics.Capture ausschließlich für das gewählte Spielfenster.
//! Kein Bildschirm-Fallback, keine Dateien, kein Zugriff auf den Zielprozess.
use crate::{
    couch::{GameWindow, StreamOutput},
    crop::{FramePlan, Image, Split},
    limits::output_size,
};
use anyhow::{Context, Result, ensure};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    mpsc::{Receiver, RecvTimeoutError, TryRecvError},
};
use std::time::{Duration, Instant};
use windows::{
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem,
            GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        Imaging::{
            BitmapAlphaMode, BitmapBufferAccessMode, BitmapEncoder, BitmapInterpolationMode,
            BitmapPixelFormat, SoftwareBitmap,
        },
        SizeInt32,
    },
    Storage::Streams::{DataReader, InMemoryRandomAccessStream},
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::{
            Direct3D11::CreateDirect3D11DeviceFromDXGIDevice,
            Graphics::Capture::IGraphicsCaptureItemInterop, IMemoryBufferByteAccess,
            RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize,
        },
    },
    core::{Interface, factory},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const RETRY_INTERVAL: Duration = Duration::from_millis(33);
const POOL_SIZE: i32 = 2;
const MAX_PREVIEW_BYTES: u32 = 1024 * 1024;
const MAX_FRAME_BYTES: u32 = 4 * 1024 * 1024;

// Nur der Bild-Thread startet eine neue Aufnahme. Der Eingabe-Thread kann
// sie auch während der Bildkodierung endgültig für diesen Zyklus sperren.
#[derive(Default)]
pub(crate) struct CaptureGate(AtomicU8);

impl CaptureGate {
    const PAUSED: u8 = 0;
    const WAITING: u8 = 1;
    const READY: u8 = 2;

    fn begin(&self) {
        self.0.store(Self::WAITING, Ordering::Release);
    }

    fn delivered(&self) -> bool {
        self.0
            .compare_exchange(
                Self::WAITING,
                Self::READY,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
    }

    fn paused(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::PAUSED
    }

    pub(crate) fn ready(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::READY
    }

    pub(crate) fn pause(&self) {
        self.0.store(Self::PAUSED, Ordering::Release);
    }
}

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: Eigener Thread, genau ein passendes RoUninitialize durch Drop.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Erst nach erfolgreichem RoInitialize erzeugt. Alle
        // WinRT-Objekte wurden auf diesem Bild-Thread bereits freigegeben.
        unsafe { RoUninitialize() }
    }
}

fn device() -> Result<IDirect3DDevice> {
    let mut device = None;
    // SAFETY: Standard-Grafikkarte, keine Fremdmodule und ein gültiger
    // Ausgabeparameter. Die Windows-Bindings halten die COM-Referenzen.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let dxgi = device
            .context("Keine Direct3D-Grafikkarte gefunden.")?
            .cast::<IDXGIDevice>()?;
        Ok(CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?)
    }
}

struct Recording {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Recording {
    fn start(
        item: &GraphicsCaptureItem,
        device: &IDirect3DDevice,
        split: Option<&Split>,
        active: impl Fn() -> Result<bool>,
    ) -> Result<Self> {
        // Beim Wiederherstellen kann Windows kurz die minimierte Größe melden.
        // Erst nach einer gültigen Größe Bildpuffer reservieren.
        let deadline = Instant::now() + Duration::from_secs(2);
        let size = loop {
            ensure!(active()?, "Bitte das Spiel mit Alt+Tab einblenden.");
            let size = item.Size()?;
            let check = output_size(size.Width, size.Height)
                .context("Bitte das Spiel im Fenstermodus mit höchstens 4K starten.")
                .and_then(|_| {
                    split.map_or(Ok(()), |s| s.check((size.Width as u32, size.Height as u32)))
                });
            if check.is_ok() || Instant::now() >= deadline {
                check?;
                break size;
            }
            std::thread::sleep(RETRY_INTERVAL);
        };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(device, FORMAT, POOL_SIZE, size)?;
        let session = pool.CreateCaptureSession(item)?;
        let recording = Self {
            pool,
            session,
            size,
        };
        recording.session.SetIsCursorCaptureEnabled(false)?;
        recording.session.StartCapture()?;
        Ok(recording)
    }

    fn next(
        &mut self,
        device: &IDirect3DDevice,
        split: Option<&Split>,
    ) -> Result<Option<SoftwareBitmap>> {
        // Höchstens den vorhandenen Puffer leeren. Auch übersprungene Bilder
        // auf Größenwechsel prüfen, aber nur das jüngste von der GPU kopieren.
        let mut latest: Option<Direct3D11CaptureFrame> = None;
        for _ in 0..POOL_SIZE {
            let frame = match self.pool.TryGetNextFrame() {
                Ok(frame) => frame,
                // WinRT liefert bei leerer Warteschlange S_OK und ein Nullobjekt.
                Err(e) if e.code().is_ok() => break,
                Err(e) => return Err(e.into()),
            };
            if let Some(previous) = latest.take() {
                previous.Close()?;
            }
            let size = frame.ContentSize()?;
            if let Some(split) = split {
                split.check((size.Width as u32, size.Height as u32))?;
            }
            output_size(size.Width, size.Height)
                .context("Die Bildgröße ist ungültig. Bitte Fenstermodus wählen.")?;
            if size != self.size {
                // Der Rest einer alten Textur darf nie im neuen Bild enthalten sein.
                frame.Close()?;
                self.pool.Recreate(device, FORMAT, POOL_SIZE, size)?;
                self.size = size;
                return Ok(None);
            }
            latest = Some(frame);
        }
        let Some(frame) = latest else {
            return Ok(None);
        };
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromSurfaceAsync(
            &frame.Surface()?,
            BitmapAlphaMode::Ignore,
        )?
        .join()?;
        frame.Close()?;
        ensure!(
            bitmap.PixelWidth()? == self.size.Width && bitmap.PixelHeight()? == self.size.Height,
            "Die Größe der Fensteraufnahme stimmt nicht."
        );
        Ok(Some(bitmap))
    }
}

fn jpeg(bitmap: &SoftwareBitmap, size: (u32, u32), limit: u32) -> Result<Vec<u8>> {
    encode(size, limit, |encoder| encoder.SetSoftwareBitmap(bitmap))
}

fn encode(
    (w, h): (u32, u32),
    limit: u32,
    load: impl FnOnce(&BitmapEncoder) -> windows::core::Result<()>,
) -> Result<Vec<u8>> {
    let output = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &output)?.join()?;
    load(&encoder)?;
    let transform = encoder.BitmapTransform()?;
    transform.SetInterpolationMode(BitmapInterpolationMode::Linear)?;
    transform.SetScaledWidth(w)?;
    transform.SetScaledHeight(h)?;
    encoder.FlushAsync()?.join()?;
    let size = u32::try_from(output.Size()?)?;
    ensure!(
        (1..=limit).contains(&size),
        "Das Spielbild ist zu groß. Wähle eine kleinere Auflösung."
    );
    let reader = DataReader::CreateDataReader(&output.GetInputStreamAt(0)?)?;
    ensure!(
        reader.LoadAsync(size)?.join()? == size,
        "Das Bild ist unvollständig."
    );
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

fn open(game: &GameWindow) -> Result<(IDirect3DDevice, GraphicsCaptureItem)> {
    ensure!(
        GraphicsCaptureSession::IsSupported()?,
        "Windows erlaubt keine Fensteraufnahme."
    );
    let device = device().context("Die Grafikkarte unterstützt die Fensteraufnahme nicht.")?;
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    ensure!(
        game.visible_selection()?,
        "Bitte das Spiel mit Alt+Tab einblenden."
    );
    // SAFETY: Ein einzelnes HWND der geprüften Auswahl. WinRT bindet
    // das Aufnahmeobjekt an dieses Fenster, auch nach einem Fokuswechsel.
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(game.hwnd())) }
        .context("Das Fenster lässt sich nicht aufnehmen. Bitte Fenstermodus wählen.")?;
    Ok((device, item))
}

pub(crate) fn preview(game: &GameWindow) -> Result<(Vec<u8>, u32, u32)> {
    let _apartment = Apartment::new()?;
    let (device, item) = open(game)?;
    let mut recording = Recording::start(&item, &device, None, || game.visible_selection())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        ensure!(
            game.visible_selection()?,
            "Bitte das Spielfenster einblenden."
        );
        if let Some(bitmap) = recording.next(&device, None)? {
            let (w, h) = (bitmap.PixelWidth()?, bitmap.PixelHeight()?);
            let bytes = jpeg(
                &bitmap,
                output_size(w, h).context("Ungültige Vorschaugröße.")?,
                MAX_PREVIEW_BYTES,
            )?;
            bitmap.Close()?;
            ensure!(
                game.visible_selection()?,
                "Bitte das Spielfenster einblenden."
            );
            return Ok((bytes, w as u32, h as u32));
        }
        ensure!(
            Instant::now() < deadline,
            "Keine Vorschau verfügbar. Wechsle im Spiel in den Fenstermodus."
        );
        std::thread::sleep(RETRY_INTERVAL);
    }
}

fn regions(
    bitmap: &SoftwareBitmap,
    split: &Split,
    include: impl Fn(usize) -> bool,
) -> Result<Vec<Image>> {
    ensure!(
        bitmap.BitmapPixelFormat()? == BitmapPixelFormat::Bgra8,
        "Unerwartetes Bildformat."
    );
    let buffer = bitmap.LockBuffer(BitmapBufferAccessMode::Read)?;
    let plane = buffer.GetPlaneDescription(0)?;
    let size = (plane.Width as u32, plane.Height as u32);
    split.check(size)?;
    let reference = buffer.CreateReference()?;
    let access = reference.cast::<IMemoryBufferByteAccess>()?;
    let (mut data, mut capacity) = (std::ptr::null_mut(), 0u32);
    // SAFETY: Gültige Ausgabeparameter, die Referenz hält das Bild gesperrt.
    unsafe { access.GetBuffer(&mut data, &mut capacity)? };
    let offset = usize::try_from(plane.StartIndex)?;
    let stride = usize::try_from(plane.Stride)?;
    let width = size.0 as usize * 4;
    let end = offset as u64 + (size.1 as u64 - 1) * stride as u64 + width as u64;
    ensure!(
        !data.is_null()
            && stride >= width
            && end <= u64::from(capacity)
            && end <= isize::MAX as u64,
        "Der Bildspeicher ist unvollständig."
    );
    let images = split.crop(size, include, |line| {
        // SAFETY: Zeilen und Breite sind vor dem Zugriff gegen die ursprüngliche
        // Größe und die Kapazität geprüft. Die Zeilen enthalten kein Padding.
        // Nur die ausgewählten Pixel werden kopiert, keine Referenz entkommt.
        unsafe { std::slice::from_raw_parts(data.add(offset + line * stride), width) }
    })?;
    reference.Close()?;
    buffer.Close()?;
    Ok(images)
}

fn deliver(
    bitmap: &SoftwareBitmap,
    split: Option<&Split>,
    output: &StreamOutput,
    active: impl Fn() -> Result<bool>,
) -> Result<bool> {
    let source = (bitmap.PixelWidth()?, bitmap.PixelHeight()?);
    let plan = FramePlan::new(source, split, &output.height)?;
    if let Some(split) = split
        && !plan.crops.is_empty()
    {
        for image in regions(bitmap, split, |seat| plan.crops.contains_key(&seat))? {
            if !active()? {
                return Ok(false);
            }
            // Für einen Ausschnitt bekommt der Encoder ausschließlich dessen Pixel.
            let target = plan.crops[&image.seat];
            let jpeg = encode(target, MAX_FRAME_BYTES, |encoder| {
                encoder.SetPixelData(
                    BitmapPixelFormat::Bgra8,
                    BitmapAlphaMode::Ignore,
                    image.width,
                    image.height,
                    96.,
                    96.,
                    &image.pixels,
                )
            })?;
            if !active()? {
                return Ok(false);
            }
            (output.frame)(image.seat, jpeg);
        }
    }
    for (target, mut seats) in plan.whole {
        let Some(last) = seats.pop() else { continue };
        if !active()? {
            return Ok(false);
        }
        let bytes = jpeg(bitmap, target, MAX_FRAME_BYTES)?;
        for seat in seats {
            if !active()? {
                return Ok(false);
            }
            (output.frame)(seat, bytes.clone());
        }
        if !active()? {
            return Ok(false);
        }
        (output.frame)(last, bytes);
    }
    Ok(true)
}

pub(crate) fn stream(
    game: &GameWindow,
    stopped: Receiver<()>,
    gate: &CaptureGate,
    output: &StreamOutput,
    status: impl Fn(String),
    split: Option<&Split>,
) -> Result<()> {
    let _apartment = Apartment::new()?;
    let active = |generation| -> Result<bool> {
        Ok((output.generation)() == Some(generation)
            && !gate.paused()
            && stopped.try_recv() == Err(TryRecvError::Empty)
            && game.foreground()?)
    };
    let record = |generation| -> Result<()> {
        let active = || active(generation);
        // Neuer Aufnahmepuffer nach jedem Fokuswechsel und jeder Pause.
        let (device, item) = open(game)?;
        let mut recording = Recording::start(&item, &device, split, active)?;
        let current = || -> Result<bool> {
            if !active()? {
                return Ok(false);
            }
            if let Some(split) = split {
                let size = item.Size()?;
                split.check((size.Width as u32, size.Height as u32))?;
            }
            Ok(true)
        };
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut next_frame = Instant::now();
        while current()? {
            if let Some(bitmap) = recording.next(&device, split)? {
                let delivered = deliver(&bitmap, split, output, current)?;
                bitmap.Close()?;
                if !delivered {
                    break;
                }
                if gate.delivered() {
                    status("Spiel läuft.".into());
                }
            }
            ensure!(
                gate.ready() || Instant::now() < deadline,
                "Kein Spielbild empfangen. Bitte das Spiel im Fenstermodus starten."
            );
            // Fester Takt einschließlich der Kodierzeit. Nach einem langsamen
            // Bild direkt das neueste holen, keine alten Bilder nachholen.
            let now = Instant::now();
            next_frame = (next_frame + (output.frame_interval)()).max(now);
            std::thread::sleep(next_frame - now);
        }
        Ok(())
    };
    while stopped.try_recv() == Err(TryRecvError::Empty) {
        if let Some(generation) = (output.generation)()
            && game.foreground()?
        {
            gate.begin();
            let result = record(generation);
            // Ein Minimieren während einer WinRT-Abfrage kann einen Fehler
            // auslösen. Im Vordergrund gelten Größen- und Aufnahmefehler weiter.
            if active(generation)? {
                result?;
            }
            gate.pause();
            if (output.generation)().is_none() {
                status("Stream pausiert.".into());
            } else {
                status("Pausiert. Wechsle zurück ins Spiel und lass kurz alle Tasten los.".into());
            }
        }
        if stopped.recv_timeout(RETRY_INTERVAL) != Err(RecvTimeoutError::Timeout) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat};
    use windows::Storage::Streams::DataWriter;

    #[test]
    fn blur_cancels_the_current_frame_even_if_focus_returns_during_encoding() {
        let gate = CaptureGate::default();
        assert!(gate.paused());
        gate.begin();
        assert!(!gate.ready());
        gate.pause();
        assert!(!gate.delivered());
        assert!(!gate.ready());
        gate.begin();
        assert!(!gate.ready());
        assert!(gate.delivered());
        assert!(gate.ready());
        gate.pause();
        assert!(!gate.ready());
        assert!(!gate.delivered());
        assert!(gate.paused());
    }

    fn decode(data: &[u8]) -> Result<BitmapDecoder> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(data)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        Ok(BitmapDecoder::CreateAsync(&stream)?.join()?)
    }

    // Läuft auch in der Windows-CI ohne Desktop, Spieler und Treiber.
    #[test]
    fn scales_a_synthetic_game_frame_and_decodes_the_jpeg() -> Result<()> {
        let _apartment = Apartment::new()?;
        let image = SoftwareBitmap::CreateWithAlpha(
            BitmapPixelFormat::Bgra8,
            1280,
            720,
            BitmapAlphaMode::Ignore,
        )?;
        let data = jpeg(&image, (960, 540), MAX_PREVIEW_BYTES)?;
        assert!(data.starts_with(&[0xff, 0xd8]));
        let decoded = decode(&data)?;
        assert_eq!((decoded.PixelWidth()?, decoded.PixelHeight()?), (960, 540));
        let limit = data.len() as u32 - 1;
        // Kein automatisches Halbieren eines zu großen Spielbilds.
        assert!(jpeg(&image, (960, 540), limit).is_err());
        Ok(())
    }

    #[test]
    fn encodes_only_requested_seats_at_their_own_resolution() -> Result<()> {
        let _apartment = Apartment::new()?;
        let bitmap = SoftwareBitmap::CreateWithAlpha(
            BitmapPixelFormat::Bgra8,
            1920,
            1080,
            BitmapAlphaMode::Ignore,
        )?;
        let split = Split::new(
            (1920, 1080),
            vec![
                Some([960, 0, 960, 540]),
                Some([0, 540, 960, 540]),
                Some([960, 540, 960, 540]),
            ],
            &[false; 3],
        )?;
        let (sender, frames) = mpsc::channel();
        let mut output = StreamOutput {
            full_window: vec![false; 3],
            generation: std::sync::Arc::new(|| Some(0)),
            frame_interval: Box::new(|| Duration::from_secs(1) / 30),
            height: Box::new(|seat| match seat {
                1 => Some(1080),
                2 => None,
                3 => Some(720),
                _ => panic!("Ungültiger Gastplatz"),
            }),
            frame: Box::new(move |seat, data| sender.send((seat, data)).unwrap()),
            sound: None,
        };
        assert!(deliver(&bitmap, Some(&split), &output, || Ok(true))?);
        for (seat, size) in [(1, (960, 540)), (3, (640, 360))] {
            let (index, data) = frames.try_recv()?;
            assert_eq!(index, seat);
            let decoded = decode(&data)?;
            assert_eq!((decoded.PixelWidth()?, decoded.PixelHeight()?), size);
        }
        assert!(frames.try_recv().is_err());
        output.height = Box::new(|_| None);
        assert!(deliver(&bitmap, None, &output, || Ok(true))?);
        assert!(frames.try_recv().is_err());
        output.height = Box::new(|_| Some(1080));
        assert!(deliver(&bitmap, None, &output, || Ok(true))?);
        let (seat, data) = frames.try_recv()?;
        assert_eq!(seat, 1);
        let decoded = decode(&data)?;
        assert_eq!(
            (decoded.PixelWidth()?, decoded.PixelHeight()?),
            (1920, 1080)
        );
        Ok(())
    }

    #[test]
    fn sends_the_whole_window_only_to_explicitly_selected_guests() -> Result<()> {
        let _apartment = Apartment::new()?;
        let bitmap = SoftwareBitmap::CreateWithAlpha(
            BitmapPixelFormat::Bgra8,
            1920,
            1080,
            BitmapAlphaMode::Ignore,
        )?;
        let (sender, frames) = mpsc::channel();
        let mut output = StreamOutput {
            full_window: vec![true, false],
            generation: std::sync::Arc::new(|| Some(0)),
            frame_interval: Box::new(|| Duration::from_secs(1) / 30),
            height: Box::new(|_| Some(720)),
            frame: Box::new(move |seat, data| sender.send((seat, data)).unwrap()),
            sound: None,
        };
        let split = Split::new(
            (1920, 1080),
            vec![None, Some([960, 0, 960, 1080])],
            &output.full_window,
        )?;
        assert!(deliver(&bitmap, Some(&split), &output, || Ok(true))?);
        let mut mixed = frames.try_iter().collect::<Vec<_>>();
        mixed.sort_by_key(|(seat, _)| *seat);
        assert_eq!(mixed.len(), 2);
        for ((seat, data), (expected, size)) in
            mixed.iter().zip([(1, (1280, 720)), (2, (640, 720))])
        {
            assert_eq!(*seat, expected);
            let decoded = decode(data)?;
            assert_eq!((decoded.PixelWidth()?, decoded.PixelHeight()?), size);
        }
        output.full_window = vec![true, true];
        output.height = Box::new(|_| Some(1080));
        let split = Split::new((1920, 1080), vec![None; 2], &output.full_window)?;
        assert!(deliver(&bitmap, Some(&split), &output, || Ok(true))?);
        let (first, data) = frames.try_recv()?;
        let (second, other) = frames.try_recv()?;
        assert_eq!((first, second), (1, 2));
        assert_eq!(data, other);
        let decoded = decode(&data)?;
        assert_eq!(
            (decoded.PixelWidth()?, decoded.PixelHeight()?),
            (1920, 1080)
        );
        let resized = Split::new((1280, 720), vec![None; 2], &output.full_window)?;
        assert!(deliver(&bitmap, Some(&resized), &output, || Ok(true)).is_err());
        assert!(frames.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn sends_only_the_guest_crop_and_leaves_the_original_bitmap_intact() -> Result<()> {
        let _apartment = Apartment::new()?;
        let split = Split::new((1985, 128), vec![Some([961, 0, 1024, 128])], &[false])?;
        let mut row = [255, 0, 0, 255].repeat(961);
        row.extend([0, 255, 0, 255].repeat(1024));
        let writer = DataWriter::new()?;
        writer.WriteBytes(&row.repeat(128))?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            1985,
            128,
            BitmapAlphaMode::Ignore,
        )?;
        let (sender, frames) = mpsc::channel();
        let output = StreamOutput {
            full_window: vec![false],
            generation: std::sync::Arc::new(|| Some(0)),
            frame_interval: Box::new(|| Duration::from_secs(1) / 30),
            height: Box::new(|_| Some(540)),
            frame: Box::new(move |seat, data| sender.send((seat, data)).unwrap()),
            sound: None,
        };
        assert!(!deliver(&bitmap, Some(&split), &output, || Ok(false))?);
        assert!(frames.try_recv().is_err());
        assert!(deliver(&bitmap, Some(&split), &output, || Ok(true))?);
        let entire = Split::new((1985, 128), vec![Some([0, 0, 1985, 128])], &[false])?;
        assert_eq!(
            regions(&bitmap, &entire, |_| true)?[0].pixels,
            row.repeat(128)
        );
        let (seat, data) = frames.try_recv()?;
        assert!(frames.try_recv().is_err());
        assert_eq!(seat, 1);
        let guest = decode(&data)?
            .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)?
            .join()?;
        assert_eq!((guest.PixelWidth()?, guest.PixelHeight()?), (495, 61));
        let halves = Split::new(
            (495, 61),
            vec![Some([0, 0, 247, 61]), Some([247, 0, 248, 61])],
            &[false; 2],
        )?;
        for half in regions(&guest, &halves, |_| true)? {
            assert!(
                half.pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[0] < 16 && p[1] > 239 && p[2] < 16)
            );
        }
        Ok(())
    }
}
