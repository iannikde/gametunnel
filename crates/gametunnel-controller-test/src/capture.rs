//! Windows.Graphics.Capture ausschließlich für das gewählte Spielfenster.
//! Kein Bildschirm-Fallback, keine Dateien, kein Zugriff auf den Zielprozess.
use crate::{couch::GameWindow, limits::output_size};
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
        Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapInterpolationMode, SoftwareBitmap},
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
            Graphics::Capture::IGraphicsCaptureItemInterop, RO_INIT_MULTITHREADED, RoInitialize,
            RoUninitialize,
        },
    },
    core::{Interface, factory},
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;
const INTERVAL: Duration = Duration::from_millis(40);

struct Apartment;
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

    fn next(&mut self, device: &IDirect3DDevice) -> Result<Option<Vec<u8>>> {
        let frame = match self.pool.TryGetNextFrame() {
            Ok(frame) => frame,
            // WinRT liefert bei leerer Warteschlange S_OK und ein Nullobjekt.
            Err(e) if e.code().is_ok() => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let size = frame.ContentSize()?;
        let target = output_size(size.Width, size.Height)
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
        let bytes = jpeg(&bitmap, target)?;
        bitmap.Close()?;
        Ok(Some(bytes))
    }
}

fn jpeg(bitmap: &SoftwareBitmap, (w, h): (u32, u32)) -> Result<Vec<u8>> {
    let output = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(BitmapEncoder::JpegEncoderId()?, &output)?.join()?;
    encoder.SetSoftwareBitmap(bitmap)?;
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

pub(crate) fn stream(
    game: &GameWindow,
    stopped: Receiver<()>,
    ready: &AtomicBool,
    frame: impl Fn(Vec<u8>),
    status: impl Fn(String),
) -> Result<()> {
    // SAFETY: Eigener Thread, genau ein passendes RoUninitialize durch Drop.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    ensure!(
        GraphicsCaptureSession::IsSupported()?,
        "Windows erlaubt keine Fensteraufnahme."
    );
    let device = device().context("Die Grafikkarte unterstützt die Fensteraufnahme nicht.")?;
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    game.foreground()?;
    // SAFETY: Ein einzelnes HWND der geprüften Auswahl. WinRT bindet
    // das Aufnahmeobjekt an dieses Fenster, auch nach einem Fokuswechsel.
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(HWND(game.hwnd())) }
        .context("Das Fenster lässt sich nicht aufnehmen. Bitte Fenstermodus wählen.")?;
    let mut recording: Option<Recording> = None;
    let mut waiting = None;
    loop {
        let tick = Instant::now();
        if game.foreground()? {
            if recording.is_none() {
                recording = Some(Recording::start(&item, &device).context(
                    "Aufnahme fehlgeschlagen. Prüfe den Fenstermodus und die Windows-Freigabe.",
                )?);
            }
            if let Some(recording) = &mut recording
                && let Some(bytes) = recording
                    .next(&device)
                    .context("Das Spielfenster konnte nicht übertragen werden.")?
                && game.foreground()?
                && stopped.try_recv() == Err(std::sync::mpsc::TryRecvError::Empty)
            {
                frame(bytes);
                if !ready.swap(true, Ordering::AcqRel) {
                    status("Koop aktiv. Der Gast kann jetzt mit Start beitreten.".into());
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
    use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat};
    use windows::Storage::Streams::DataWriter;

    // Läuft auch in der Windows-CI ohne Desktop, Spieler und Treiber.
    #[test]
    fn scales_a_synthetic_game_frame_and_decodes_the_jpeg() -> Result<()> {
        // SAFETY: Exakt ein RoUninitialize nach dem letzten COM-Objekt.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        let _apartment = Apartment;
        let image = SoftwareBitmap::CreateWithAlpha(
            BitmapPixelFormat::Bgra8,
            1280,
            720,
            BitmapAlphaMode::Ignore,
        )?;
        let data = jpeg(&image, (960, 540))?;
        assert!(data.starts_with(&[0xff, 0xd8]));
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(&data)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoded = BitmapDecoder::CreateAsync(&stream)?.join()?;
        assert_eq!((decoded.PixelWidth()?, decoded.PixelHeight()?), (960, 540));
        Ok(())
    }
}
