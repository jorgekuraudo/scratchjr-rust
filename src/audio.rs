//! Audio playback (rodio) and microphone recording (cpal).
//!
//! Playback is wired into the engine through [`AudioBackend`].  Recording is a
//! simple mono 16-bit PCM WAV capture from the default input device, saved as
//! project media by the editor.

use crate::engine::AudioBackend;
use crate::storage::AppStore;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Cursor;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// Context shared with the editor so `AudioBackend::play(key)` can resolve
/// project media + bundled library sounds without knowing about projects.
#[derive(Clone, Default)]
pub struct SoundContext {
    pub project_id: Option<String>,
    pub store: Option<AppStore>,
}

impl SoundContext {
    pub fn resolve(&self, key: &str) -> Option<Vec<u8>> {
        if let (Some(id), Some(store)) = (&self.project_id, &self.store) {
            if let Some((_, bytes)) = store.read_project_media(id, key) {
                return Some(bytes);
            }
            if let Some(path) = store.library_asset_path(key) {
                if let Ok(bytes) = std::fs::read(path) {
                    return Some(bytes);
                }
            }
        }
        None
    }
}

pub struct AppAudio {
    _stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    sinks: HashMap<u64, Sink>,
    next_handle: u64,
    ctx: Arc<Mutex<SoundContext>>,
    pub init_error: Option<String>,
}

impl AppAudio {
    pub fn new() -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Self {
                _stream: Some(stream),
                handle: Some(handle),
                sinks: HashMap::new(),
                next_handle: 0,
                ctx: Arc::new(Mutex::new(SoundContext::default())),
                init_error: None,
            },
            Err(e) => Self {
                _stream: None,
                handle: None,
                sinks: HashMap::new(),
                next_handle: 0,
                ctx: Arc::new(Mutex::new(SoundContext::default())),
                init_error: Some(format!("audio output unavailable: {e}")),
            },
        }
    }

    pub fn context(&self) -> Arc<Mutex<SoundContext>> {
        Arc::clone(&self.ctx)
    }

    /// Tell the engine-facing resolver which project's media is active.
    pub fn set_project(&self, project_id: Option<String>, store: Option<AppStore>) {
        if let Ok(mut c) = self.ctx.lock() {
            c.project_id = project_id;
            c.store = store;
        }
    }

    /// Play raw bytes (MP3/WAV/OGG/FLAC supported by rodio's decoders).
    pub fn play_bytes(&mut self, bytes: Vec<u8>) -> Option<u64> {
        let handle = self.handle.as_ref()?;
        let cursor = Cursor::new(bytes);
        let decoder = Decoder::new(cursor).ok()?;
        let sink = Sink::try_new(handle).ok()?;
        sink.append(decoder);
        sink.play();
        self.next_handle += 1;
        let id = self.next_handle;
        self.sinks.insert(id, sink);
        Some(id)
    }

    /// Play a library sound or project sound through the shared resolver.
    pub fn play_key(&mut self, key: &str) -> Option<u64> {
        let bytes = self.ctx.lock().ok()?.resolve(key)?;
        self.play_bytes(bytes)
    }

    /// UI feedback sounds (`tap.wav`, `snap.wav`, `cut.wav`, ...) from the
    /// bundled `sounds/` folder, independent of the active project.
    pub fn play_ui(&mut self, filename: &str) {
        let path = self.ctx.lock().ok().and_then(|c| {
            c.store
                .as_ref()
                .and_then(|s| s.library_asset_path(filename))
        });
        if let Some(path) = path {
            if let Ok(bytes) = std::fs::read(path) {
                let _ = self.play_bytes(bytes);
            }
        }
    }

    pub fn is_playing(&mut self, handle: u64) -> bool {
        let done = self.sinks.get(&handle).map(|s| s.empty()).unwrap_or(true);
        if done {
            self.sinks.remove(&handle);
        }
        !done
    }

    pub fn stop_handle(&mut self, handle: u64) {
        self.sinks.remove(&handle);
    }
}

/// Engine-facing handle that keeps the single `AppAudio` owned by the app so
/// both the execution runtime and UI feedback sounds share one output stream.
pub struct SharedAppAudio(pub Rc<RefCell<AppAudio>>);

impl AudioBackend for SharedAppAudio {
    fn play(&mut self, key: &str) -> Option<u64> {
        self.0.borrow_mut().play_key(key)
    }

    fn is_done(&mut self, handle: u64) -> bool {
        !self.0.borrow_mut().is_playing(handle)
    }

    fn stop(&mut self, handle: u64) {
        self.0.borrow_mut().stop_handle(handle);
    }

    fn tick(&mut self) {}
}

impl Default for AppAudio {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioBackend for AppAudio {
    fn play(&mut self, key: &str) -> Option<u64> {
        self.play_key(key)
    }

    fn is_done(&mut self, handle: u64) -> bool {
        !self.is_playing(handle)
    }

    fn stop(&mut self, handle: u64) {
        self.stop_handle(handle);
    }
}

/// Encode mono f32 samples in [-1, 1] as 16-bit PCM WAV.
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_valid_and_sized() {
        let wav = encode_wav(&[0.0, 0.5, -0.5], 44_100);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 6);
        assert_eq!(i16::from_le_bytes(wav[44..46].try_into().unwrap()), 0);
        assert_eq!(i16::from_le_bytes(wav[46..48].try_into().unwrap()), 16384);
    }
}
