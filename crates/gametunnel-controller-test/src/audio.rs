//! WASAPI-Prozessaufnahme für das lokal gewählte Spiel und seine Kindprozesse.
//! Kein Ausweichen auf ein Mikrofon oder die gesamte Windows-Wiedergabe.

#[cfg(windows)]
pub(crate) use native::start_game_audio;

const SAMPLE_RATE: u32 = 24_000;
const CHUNK: usize = SAMPLE_RATE as usize / 50;

/// Ein angefangener und höchstens ein fertiger 20-ms-Block. Nach einem
/// Rückstau schicken wir nur den jüngsten vollständigen Block.
#[derive(Default)]
struct Chunks {
    partial: Vec<i16>,
    latest: Option<Vec<i16>>,
}

impl Chunks {
    fn push_pcm(&mut self, bytes: &[u8]) {
        self.push(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes),
        );
    }

    fn push(&mut self, samples: impl Iterator<Item = i16>) {
        for sample in samples {
            self.partial.push(sample);
            if self.partial.len() == CHUNK {
                self.latest = Some(std::mem::replace(
                    &mut self.partial,
                    Vec::with_capacity(CHUNK),
                ));
            }
        }
    }

    fn clear(&mut self) {
        self.partial.clear();
        self.latest = None;
    }
}

#[cfg(windows)]
mod native {
    use super::{Chunks, SAMPLE_RATE};
    use crate::couch::{CurrentGeneration, GameWindow};
    use anyhow::{Context, Result, ensure};
    use std::{
        mem::ManuallyDrop,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::{self, JoinHandle},
        time::Duration,
    };
    use windows::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
            AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
            IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVE_FORMAT_PCM, WAVEFORMATEX,
        },
        System::{
            Com::{
                BLOB, COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Threading::{CreateEventW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
            Variant::VT_BLOB,
        },
    };
    use windows_core::{HRESULT, Interface, Owned, Ref, implement};

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: Auf dem aufrufenden Thread nach allen COM-Objekten.
            unsafe { CoUninitialize() };
        }
    }

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Activation {
        ready: mpsc::SyncSender<()>,
        params: AUDIOCLIENT_ACTIVATION_PARAMS,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for Activation_Impl {
        fn ActivateCompleted(
            &self,
            _: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
        ) -> windows_core::Result<()> {
            let _ = self.ready.try_send(());
            Ok(())
        }
    }

    fn process_loopback(pid: u32) -> AUDIOCLIENT_ACTIVATION_PARAMS {
        AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        }
    }

    fn activate(pid: u32) -> Result<IAudioClient> {
        let (ready, done) = mpsc::sync_channel(1);
        let handler = windows_core::ComObject::new(Activation {
            ready,
            params: process_loopback(pid),
        });
        // Der BLOB leiht die Speicheradresse vom COM-Handler. PropVariantClear
        // darf diesen Speicher daher nicht selbst über CoTaskMemFree freigeben.
        let params = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: (&raw const handler.params).cast_mut().cast(),
                        },
                    },
                    ..Default::default()
                }),
            },
        });
        let callback = handler.to_interface::<IActivateAudioInterfaceCompletionHandler>();
        // SAFETY: Ausschließlich die virtuelle Prozessschnittstelle. Windows
        // liest die Parameter und hält den Handler bis zum Abschluss am Leben.
        let operation = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*params),
                &callback,
            )?
        };
        done.recv_timeout(Duration::from_secs(5))
            .context("Windows konnte den Spielton nicht rechtzeitig freigeben.")?;
        let mut status = HRESULT::default();
        let mut interface = None;
        // SAFETY: Erst nach der Abschlussmeldung, beide Ausgaben sind gültig.
        unsafe { operation.GetActivateResult(&mut status, &mut interface)? };
        status.ok()?;
        Ok(interface
            .context("Die Spieltonaufnahme ist nicht verfügbar.")?
            .cast()?)
    }

    struct Capture {
        reader: IAudioCaptureClient,
        client: IAudioClient,
        event: Owned<HANDLE>,
        process: Owned<HANDLE>,
        game: GameWindow,
        max_frames: u32,
        generation: CurrentGeneration,
        running: Option<u64>,
        chunks: Chunks,
        // Rust gibt die Felder in Deklarationsreihenfolge frei.
        _apartment: Apartment,
    }

    impl Capture {
        fn open(game: GameWindow, generation: CurrentGeneration) -> Result<Self> {
            // SAFETY: Eigener Aufnahmethread. Apartment räumt auch bei Fehlern auf.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
            let apartment = Apartment;
            // SAFETY: Nur auf Prozessende warten. Das nicht vererbbare Handle
            // gehört diesem Thread und wird genau einmal geschlossen.
            let process = unsafe { Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, game.pid)?) };
            game.foreground()?;
            // SAFETY: Privates, automatisch zurückgesetztes Ereignis.
            let event = unsafe { Owned::new(CreateEventW(None, false, false, None)?) };
            let client = activate(game.pid)?;
            // WASAPI wandelt die Quellkanäle und die Abtastrate in dieses
            // feste PCM-Format um, auch bei 44,1 oder 48 kHz Stereo.
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: SAMPLE_RATE,
                nAvgBytesPerSec: SAMPLE_RATE * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // SAFETY: Festes 16-Bit-Monoformat, gültiges Ereignis bis nach
            // der Freigabe des Clients, keine gemeinsame Nutzung mit Threads.
            let (max_frames, reader) = unsafe {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None)?;
                let frames = client.GetBufferSize()?;
                let reader = client.GetService::<IAudioCaptureClient>()?;
                client.SetEventHandle(*event)?;
                (frames, reader)
            };
            let mut capture = Self {
                reader,
                client,
                event,
                process,
                game,
                max_frames,
                generation,
                running: None,
                chunks: Chunks::default(),
                _apartment: apartment,
            };
            capture.update_focus()?;
            Ok(capture)
        }

        fn update_focus(&mut self) -> Result<Option<u64>> {
            // SAFETY: Das Prozesshandle bleibt bis zum Ende der Aufnahme offen.
            ensure!(
                unsafe { WaitForSingleObject(*self.process, 0) } == WAIT_TIMEOUT,
                "Der Spielprozess wurde beendet."
            );
            let active = if self.game.foreground()? {
                (self.generation)()
            } else {
                None
            };
            if active != self.running {
                self.chunks.clear();
                // SAFETY: Alle Aufrufe auf diesem Thread, Reset nur nach Stop.
                // Auch bei einer kurzen Pause zwischen zwei Abfragen darf
                // der alte Ton aus dem Windows-Puffer nicht mitgesendet werden.
                unsafe {
                    if self.running.is_some() {
                        self.client.Stop()?;
                        self.client.Reset()?;
                    }
                    if active.is_some() {
                        self.client.Start()?;
                    }
                }
                self.running = active;
            }
            Ok(active)
        }

        fn read_packet(&mut self) -> Result<bool> {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            // SAFETY: Dieser Thread ist der einzige Leser. Solange keine
            // Frames vorliegen, gibt es auch keinen Puffer freizugeben.
            unsafe {
                self.reader
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?
            };
            if frames == 0 {
                return Ok(false);
            }
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let valid = frames <= self.max_frames && (silent || !data.is_null());
            if flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0 {
                self.chunks.clear();
            }
            if valid && silent {
                self.chunks.push(std::iter::repeat_n(0, frames as usize));
            } else if valid {
                // SAFETY: GetBuffer garantiert genau zwei Bytes je Frame im
                // angeforderten PCM-Format. Kopieren vor ReleaseBuffer.
                let bytes = unsafe { std::slice::from_raw_parts(data, frames as usize * 2) };
                self.chunks.push_pcm(bytes);
            }
            // SAFETY: Für jeden nichtleeren Puffer genau einmal, auf demselben Thread.
            unsafe { self.reader.ReleaseBuffer(frames)? };
            ensure!(valid, "Ungültiger Spieltonpuffer.");
            Ok(true)
        }

        fn run(&mut self, stopped: &AtomicBool, emit: impl Fn(Vec<i16>)) -> Result<()> {
            while !stopped.load(Ordering::Acquire) {
                let Some(generation) = self.update_focus()? else {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                };
                // SAFETY: Kurze Wartezeit am eigenen Ereignis, damit auch
                // bei Stille Fokuswechsel und Abbruch erkannt werden.
                match unsafe { WaitForSingleObject(*self.event, 20) } {
                    WAIT_TIMEOUT => continue,
                    WAIT_OBJECT_0 => {}
                    _ => anyhow::bail!("Die Spieltonaufnahme wurde unterbrochen."),
                }
                while !stopped.load(Ordering::Acquire) && self.read_packet()? {}
                if let Some(chunk) = self.chunks.latest.take()
                    && self.update_focus()? == Some(generation)
                    && !stopped.load(Ordering::Acquire)
                {
                    emit(chunk);
                }
            }
            Ok(())
        }
    }

    impl Drop for Capture {
        fn drop(&mut self) {
            if self.running.is_some() {
                // SAFETY: Der Client ist noch gültig und auf seinem Aufnahmethread.
                let _ = unsafe { self.client.Stop() };
            }
        }
    }

    #[must_use]
    pub(crate) struct GameAudio {
        stopped: Arc<AtomicBool>,
        worker: Option<JoinHandle<()>>,
    }

    impl GameAudio {
        pub(crate) fn is_finished(&self) -> bool {
            self.worker.as_ref().is_none_or(JoinHandle::is_finished)
        }
    }

    impl Drop for GameAudio {
        fn drop(&mut self) {
            self.stopped.store(true, Ordering::Release);
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    /// Nur für ein lokal ausgewähltes Spielfenster. Der Empfänger darf
    /// den Aufnahmethread nicht blockieren. Drop beendet die Aufnahme.
    pub(crate) fn start_game_audio(
        game: GameWindow,
        generation: CurrentGeneration,
        emit: impl Fn(Vec<i16>) + Send + 'static,
    ) -> Result<GameAudio> {
        let (ready, started) = mpsc::sync_channel(0);
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let worker = thread::Builder::new()
            .name("spielton".into())
            .spawn(move || match Capture::open(game, generation) {
                Ok(mut capture) => {
                    if ready.send(Ok(())).is_ok() {
                        let _ = capture.run(&stop, emit);
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })?;
        started
            .recv_timeout(Duration::from_secs(6))
            .context("Spielton konnte nicht gestartet werden.")??;
        Ok(GameAudio {
            stopped,
            worker: Some(worker),
        })
    }

    #[test]
    fn loopback_includes_only_the_selected_process_tree() {
        let activation = process_loopback(1234);
        assert_eq!(
            activation.ActivationType,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK
        );
        // SAFETY: Der gerade geprüfte Typ kennzeichnet dieses Union-Feld.
        let target = unsafe { activation.Anonymous.ProcessLoopbackParams };
        assert_eq!(target.TargetProcessId, 1234);
        assert_eq!(
            target.ProcessLoopbackMode,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_arbitrary_packets_into_exact_20_ms_blocks() {
        let mut chunks = Chunks::default();
        chunks.push_pcm(&[0x00, 0x80].repeat(239));
        assert!(chunks.latest.is_none());
        chunks.push_pcm(&[0xff, 0x7f].repeat(242));
        let block = chunks.latest.take().unwrap();
        assert_eq!(block.len(), 480);
        assert_eq!(block[..239], [i16::MIN; 239]);
        assert_eq!(block[239..], [i16::MAX; 241]);
        assert_eq!(chunks.partial, [i16::MAX]);
    }

    #[test]
    fn reset_discards_ready_and_unfinished_audio() {
        let mut chunks = Chunks::default();
        chunks.push(std::iter::repeat_n(23, CHUNK + 200));
        chunks.clear();
        assert!(chunks.latest.is_none());
        chunks.push(std::iter::repeat_n(0, CHUNK));
        assert_eq!(chunks.latest.unwrap(), vec![0; CHUNK]);
        assert!(chunks.partial.is_empty());
    }

    #[test]
    fn backlog_keeps_only_the_most_recent_block() {
        let mut chunks = Chunks::default();
        chunks.push(std::iter::repeat_n(1, CHUNK * 4));
        chunks.push(std::iter::repeat_n(-8, CHUNK));
        assert_eq!(chunks.latest.unwrap(), vec![-8; CHUNK]);
    }
}
