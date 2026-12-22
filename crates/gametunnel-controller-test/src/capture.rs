//! Windows.Graphics.Capture ausschließlich für das gewählte Spielfenster.
//! Kein Bildschirm-Fallback, keine Dateien, kein Zugriff auf den Zielprozess.
use crate::{
    couch::GameWindow,
    crop::{Image, Split},
    limits::output_size,
};
use anyhow::{Context, Result, ensure};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, RecvTimeoutError},
};
use std::time::{Duration, Instant};
use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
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
const INTERVAL: Duration = Duration::from_millis(40);
pub(crate) type HostView = dyn Fn(&[u8]) -> bool + Sync;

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
    fn start(item: &GraphicsCaptureItem, device: &IDirect3DDevice) -> Result<Self> {
        let size = item.Size()?;
        output_size(size.Width, size.Height)
            .context("Bitte das Spiel im Fenstermodus mit höchstens 4K starten.")?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(device, FORMAT, 2, size)?;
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
        let frame = match self.pool.TryGetNextFrame() {
            Ok(frame) => frame,
            // WinRT liefert bei leerer Warteschlange S_OK und ein Nullobjekt.
            Err(e) if e.code().is_ok() => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let size = frame.ContentSize()?;
        if let Some(split) = split {
            split.check((size.Width as u32, size.Height as u32))?;
        }
        output_size(size.Width, size.Height)
            .context("Die Bildgröße ist ungültig. Bitte Fenstermodus wählen.")?;
        if size != self.size {
            // Der Rest einer alten Textur darf nie im neuen Bild enthalten sein.
            frame.Close()?;
            self.pool.Recreate(device, FORMAT, 2, size)?;
            self.size = size;
            return Ok(None);
        }
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromSurfaceAsync(
            &frame.Surface()?,
            BitmapAlphaMode::Ignore,
        )?
        .join()?;
        frame.Close()?;
        ensure!(
            bitmap.PixelWidth()? == size.Width && bitmap.PixelHeight()? == size.Height,
            "Die Größe der Fensteraufnahme stimmt nicht."
        );
        Ok(Some(bitmap))
    }
}

fn jpeg(bitmap: &SoftwareBitmap, (w, h): (u32, u32)) -> Result<Vec<u8>> {
    encode((w, h), |encoder| encoder.SetSoftwareBitmap(bitmap))
}

fn encode(
    (w, h): (u32, u32),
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
        (1..=1024 * 1024).contains(&size),
        "Unerwartete Größe des Spielbilds."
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
    game.visible_selection()?;
    // SAFETY: Ein einzelnes HWND der geprüften Auswahl. WinRT bindet
    // das Aufnahmeobjekt an dieses Fenster, auch nach einem Fokuswechsel.
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(game.hwnd())) }
        .context("Das Fenster lässt sich nicht aufnehmen. Bitte Fenstermodus wählen.")?;
    Ok((device, item))
}

pub(crate) fn preview(game: &GameWindow) -> Result<(Vec<u8>, u32, u32)> {
    let _apartment = Apartment::new()?;
    let (device, item) = open(game)?;
    let mut recording = Recording::start(&item, &device)?;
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
        std::thread::sleep(INTERVAL);
    }
}

fn regions(bitmap: &SoftwareBitmap, split: &Split, include_host: bool) -> Result<Vec<Image>> {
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
    let images = split.crop(size, include_host, |line| {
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
    host: Option<&HostView>,
    frame: &impl Fn(usize, Vec<u8>),
    active: impl Fn() -> Result<bool>,
) -> Result<bool> {
    if let Some(split) = split {
        for image in regions(bitmap, split, host.is_some())? {
            if !active()? {
                return Ok(false);
            }
            if image.seat == 0 {
                if let Some(host) = host {
                    ensure!(
                        host(&image.pixels),
                        "Die eigene Ansicht ist ausgefallen. Versuche es ohne Vergrößerung."
                    );
                }
                continue;
            }
            // Der Encoder erhält bei geteilter Ansicht nie das Gesamtbild.
            let target = output_size(image.width as i32, image.height as i32)
                .context("Ungültige Bereichsgröße.")?;
            let jpeg = encode(target, |encoder| {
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
            frame(image.seat, jpeg);
        }
    } else {
        let target = output_size(bitmap.PixelWidth()?, bitmap.PixelHeight()?)
            .context("Ungültige Bildgröße.")?;
        let bytes = jpeg(bitmap, target)?;
        if !active()? {
            return Ok(false);
        }
        frame(1, bytes);
    }
    Ok(true)
}

pub(crate) fn stream(
    game: &GameWindow,
    stopped: Receiver<()>,
    ready: &AtomicBool,
    frame: impl Fn(usize, Vec<u8>),
    status: impl Fn(String),
    split: Option<&Split>,
    host: Option<&HostView>,
) -> Result<()> {
    let _apartment = Apartment::new()?;
    let (device, item) = open(game)?;
    let active = || -> Result<bool> {
        if let Some(split) = split {
            let size = item.Size()?;
            split.check((size.Width as u32, size.Height as u32))?;
        }
        Ok(game.foreground()? && stopped.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty))
    };
    let mut recording: Option<Recording> = None;
    let mut waiting = None;
    loop {
        let tick = Instant::now();
        if active()? {
            if recording.is_none() {
                recording = Some(Recording::start(&item, &device).context(
                    "Aufnahme fehlgeschlagen. Prüfe den Fenstermodus und die Windows-Freigabe.",
                )?);
            }
            if let Some(recording) = &mut recording
                && let Some(bitmap) = recording.next(&device, split)?
            {
                let delivered = deliver(&bitmap, split, host, &frame, active)?;
                bitmap.Close()?;
                if delivered && !ready.swap(true, Ordering::AcqRel) {
                    status("Koop aktiv. Gäste können jetzt mit Start beitreten.".into());
                }
            }
            if ready.load(Ordering::Acquire) {
                waiting = None;
            } else {
                ensure!(
                    waiting.get_or_insert(tick).elapsed() < Duration::from_secs(8),
                    "Kein Spielbild empfangen. Bitte das Spiel im Fenstermodus starten."
                );
            }
        } else if recording.take().is_some() {
            waiting = None;
            ready.store(false, Ordering::Release);
            status("Pausiert. Wechsle zurück ins Spiel und lass kurz alle Tasten los.".into());
        }
        if stopped.recv_timeout(INTERVAL.saturating_sub(tick.elapsed()))
            != Err(RecvTimeoutError::Timeout)
        {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, sync::Arc};
    use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat};
    use windows::Storage::Streams::DataWriter;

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
        let data = jpeg(&image, (960, 540))?;
        assert!(data.starts_with(&[0xff, 0xd8]));
        let decoded = decode(&data)?;
        assert_eq!((decoded.PixelWidth()?, decoded.PixelHeight()?), (960, 540));
        Ok(())
    }

    #[test]
    fn sends_only_guest_jpeg_and_keeps_host_bgra_at_original_size() -> Result<()> {
        let _apartment = Apartment::new()?;
        let split = Split::new((1985, 128), vec![[0, 0, 961, 128], [961, 0, 1024, 128]])?;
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
        let seen = Arc::new(AtomicBool::new(false));
        let local = seen.clone();
        let host = move |pixels: &[u8]| {
            assert_eq!(pixels, [255u8, 0, 0, 255].repeat(961 * 128));
            local.store(true, Ordering::Relaxed);
            true
        };
        let frames = RefCell::new(Vec::new());
        let send = |seat, data| frames.borrow_mut().push((seat, data));
        assert!(deliver(&bitmap, Some(&split), Some(&|_| false), &send, || Ok(true)).is_err());
        assert!(frames.borrow().is_empty());
        assert!(deliver(&bitmap, Some(&split), Some(&host), &send, || Ok(
            true
        ))?);
        assert!(seen.load(Ordering::Relaxed));
        let frames = frames.into_inner();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].0, 1);
        let guest = decode(&frames[0].1)?
            .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore)?
            .join()?;
        assert_eq!((guest.PixelWidth()?, guest.PixelHeight()?), (960, 120));
        let halves = Split::new((960, 120), vec![[0, 0, 480, 120], [480, 0, 480, 120]])?;
        for half in regions(&guest, &halves, true)? {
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
