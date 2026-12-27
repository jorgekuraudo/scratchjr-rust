//! Local microphone recording using cpal (default input device, channel 0
//! down-mixed to mono, 16-bit WAV via [`crate::audio::encode_wav`]).

use crate::audio::encode_wav;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const MAX_SECONDS: f32 = 30.0;

pub struct Recorder {
    stream: Option<Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    started: Option<Instant>,
    pub error: Option<String>,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Self {
        Self {
            stream: None,
            samples: Arc::new(Mutex::new(Vec::new())),
            sample_rate: 44_100,
            started: None,
            error: None,
        }
    }

    pub fn is_recording(&self) -> bool {
        self.started.is_some()
    }

    /// Peak amplitude snapshot across `buckets` equal time slices, used for
    /// the live waveform while recording.
    pub fn snapshot_peaks(&self, buckets: usize) -> Vec<f32> {
        let buckets = buckets.max(1);
        let Ok(samples) = self.samples.lock() else {
            return vec![0.0; buckets];
        };
        if samples.is_empty() {
            return vec![0.0; buckets];
        }
        let mut out = vec![0.0f32; buckets];
        for (i, &s) in samples.iter().enumerate() {
            let b = i * buckets / samples.len();
            if b < buckets {
                out[b] = out[b].max(s.abs());
            }
        }
        out
    }

    /// Current input peak in the most recent ~50 ms, for the level meter.
    pub fn current_level(&self) -> f32 {
        let Ok(samples) = self.samples.lock() else {
            return 0.0;
        };
        let window = (self.sample_rate as usize / 20).max(1);
        let start = samples.len().saturating_sub(window);
        samples[start..].iter().fold(0.0f32, |m, &s| m.max(s.abs()))
    }

    pub fn elapsed_seconds(&self) -> f32 {
        self.started
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or(0.0)
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.stop_stream();
        self.error = None;
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| "no microphone input device is available".to_string())?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("cannot query microphone format: {e}"))?;
        let sample_format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let channels = config.channels.max(1) as usize;
        let sample_rate = config.sample_rate.0;
        let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(
            sample_rate as usize * 2,
        )));
        let max_len = (sample_rate as f32 * MAX_SECONDS) as usize;
        let err_flag = Arc::new(Mutex::new(false));

        macro_rules! build {
            ($t:ty, $convert:expr) => {{
                let buf = Arc::clone(&samples);
                let err_flag_cb = Arc::clone(&err_flag);
                let convert: fn($t) -> f32 = $convert;
                device.build_input_stream::<$t, _, _>(
                    &config,
                    move |data: &[$t], _| {
                        if let Ok(mut v) = buf.lock() {
                            if v.len() >= max_len {
                                return;
                            }
                            for frame in data.chunks(channels) {
                                v.push(convert(frame[0]));
                                if v.len() >= max_len {
                                    break;
                                }
                            }
                        }
                    },
                    move |_err| {
                        if let Ok(mut e) = err_flag_cb.lock() {
                            *e = true;
                        }
                    },
                    None,
                )
            }};
        }

        let stream = match sample_format {
            SampleFormat::F32 => build!(f32, |v| v),
            SampleFormat::I16 => build!(i16, |v| v as f32 / 32768.0),
            SampleFormat::U16 => build!(u16, |v| (v as f32 - 32768.0) / 32768.0),
            SampleFormat::I32 => build!(i32, |v| v as f32 / 2_147_483_648.0),
            other => {
                return Err(format!("unsupported microphone sample format: {other:?}"));
            }
        }
        .map_err(|e| format!("cannot open microphone stream: {e}"))?;
        stream
            .play()
            .map_err(|e| format!("cannot start microphone stream: {e}"))?;

        self.samples = samples;
        self.sample_rate = sample_rate;
        self.stream = Some(stream);
        self.started = Some(Instant::now());
        Ok(())
    }

    fn stop_stream(&mut self) {
        self.stream = None;
        self.started = None;
        if let Ok(mut s) = self.samples.lock() {
            s.clear();
        }
    }

    pub fn cancel(&mut self) {
        self.stop_stream();
    }

    /// Stop the microphone and return a mono 16-bit WAV, or `None` when no
    /// samples were captured.
    pub fn stop(&mut self) -> Option<Vec<u8>> {
        self.stream = None;
        self.started = None;
        let samples: Vec<f32> = self
            .samples
            .lock()
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default();
        if samples.is_empty() {
            return None;
        }
        Some(encode_wav(&samples, self.sample_rate))
    }

    /// Stop the microphone and hand back the raw mono samples so the UI can
    /// show a waveform and let the user trim before committing the sound.
    pub fn stop_samples(&mut self) -> Option<(Vec<f32>, u32)> {
        self.stream = None;
        self.started = None;
        let samples: Vec<f32> = self
            .samples
            .lock()
            .map(|mut s| std::mem::take(&mut *s))
            .unwrap_or_default();
        if samples.is_empty() {
            None
        } else {
            Some((samples, self.sample_rate))
        }
    }

    /// Encode the `[start, end]` fraction of `samples` as a mono 16-bit WAV.
    pub fn encode_trimmed(
        samples: &[f32],
        sample_rate: u32,
        start: f32,
        end: f32,
    ) -> Option<Vec<u8>> {
        let (s, e) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let s = (s.clamp(0.0, 1.0) * samples.len() as f32).floor() as usize;
        let e = ((e.clamp(0.0, 1.0) * samples.len() as f32).ceil() as usize).min(samples.len());
        if e <= s {
            return None;
        }
        Some(encode_wav(&samples[s..e], sample_rate))
    }
}
