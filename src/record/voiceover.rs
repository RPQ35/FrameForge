use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub struct VoiceoverRecorder {
    pub is_recording: Arc<AtomicBool>,
    pub live_meter_peak: Arc<Mutex<f32>>,
    pub captured_samples: Arc<Mutex<Vec<f32>>>,
    pub sample_rate: Arc<Mutex<u32>>,
    stream: Option<cpal::Stream>,
}

impl Default for VoiceoverRecorder {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceoverRecorder {
    pub fn new() -> Self {
        Self {
            is_recording: Arc::new(AtomicBool::new(false)),
            live_meter_peak: Arc::new(Mutex::new(0.0)),
            captured_samples: Arc::new(Mutex::new(Vec::new())),
            sample_rate: Arc::new(Mutex::new(48000)),
            stream: None,
        }
    }

    pub fn start_recording(&mut self) -> Result<(), String> {
        self.stop_stream_only();
        self.captured_samples.lock().clear();

        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| "No microphone input device available".to_string())?;
        let supported = device
            .default_input_config()
            .map_err(|e| format!("Failed reading mic config: {}", e))?;
        let sr = supported.sample_rate().0;
        let ch = supported.channels() as usize;
        *self.sample_rate.lock() = sr;
        let config: cpal::StreamConfig = supported.into();

        self.is_recording.store(true, Ordering::SeqCst);
        let flag = self.is_recording.clone();
        let peak_mtx = self.live_meter_peak.clone();
        let buf_mtx = self.captured_samples.clone();

        let stream = device
            .build_input_stream(
                &config,
                move |data: &[f32], _| {
                    if !flag.load(Ordering::Relaxed) {
                        return;
                    }
                    let mut peak = 0.0f32;
                    let mut buf = buf_mtx.lock();
                    for frame in data.chunks(ch.max(1)) {
                        let l = frame[0];
                        let r = if ch >= 2 { frame[1] } else { l };
                        peak = peak.max(l.abs()).max(r.abs());
                        buf.push(l);
                        buf.push(r);
                    }
                    *peak_mtx.lock() = peak;
                },
                |err| log::error!("Voiceover cpal input error: {}", err),
                None,
            )
            .map_err(|e| format!("Failed opening mic input stream: {}", e))?;

        stream
            .play()
            .map_err(|e| format!("Failed starting mic input stream: {}", e))?;
        self.stream = Some(stream);
        Ok(())
    }

    fn stop_stream_only(&mut self) {
        self.is_recording.store(false, Ordering::SeqCst);
        self.stream = None;
        *self.live_meter_peak.lock() = 0.0;
    }

    pub fn stop_and_save_wav(&mut self, out_wav: &Path) -> Result<usize, String> {
        self.stop_stream_only();
        let samples = self.captured_samples.lock().clone();
        let sr = *self.sample_rate.lock();
        write_stereo_f32_to_wav_16bit(out_wav, &samples, sr)?;
        Ok(samples.len() / 2)
    }

    pub fn is_recording(&self) -> bool {
        self.is_recording.load(Ordering::SeqCst)
    }

    pub fn get_peak_level(&self) -> f32 {
        *self.live_meter_peak.lock()
    }
}

pub fn write_stereo_f32_to_wav_16bit(
    path: &Path,
    stereo_f32: &[f32],
    sample_rate: u32,
) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = File::create(path).map_err(|e| format!("Failed creating wav: {}", e))?;
    let mut w = BufWriter::new(file);

    let num_samples = stereo_f32.len() as u32;
    let byte_rate = sample_rate * 2 * 2;
    let data_bytes = num_samples * 2;
    let riff_size = 36 + data_bytes;

    let write_all = |w: &mut BufWriter<File>| -> std::io::Result<()> {
        w.write_all(b"RIFF")?;
        w.write_all(&riff_size.to_le_bytes())?;
        w.write_all(b"WAVE")?;
        w.write_all(b"fmt ")?;
        w.write_all(&16u32.to_le_bytes())?; // PCM chunk size
        w.write_all(&1u16.to_le_bytes())?;  // PCM format
        w.write_all(&2u16.to_le_bytes())?;  // Stereo
        w.write_all(&sample_rate.to_le_bytes())?;
        w.write_all(&byte_rate.to_le_bytes())?;
        w.write_all(&4u16.to_le_bytes())?;  // Block align
        w.write_all(&16u16.to_le_bytes())?; // Bits per sample
        w.write_all(b"data")?;
        w.write_all(&data_bytes.to_le_bytes())?;
        for &s in stereo_f32 {
            let i = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            w.write_all(&i.to_le_bytes())?;
        }
        w.flush()
    };

    write_all(&mut w).map_err(|e| format!("Failed writing wav: {}", e))
}
