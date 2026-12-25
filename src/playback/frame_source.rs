use crate::media::ffmpeg::FfmpegEngine;
use crate::project::model::{MediaAsset, MediaKind};
use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};

#[derive(Clone)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub struct FfmpegFrameReader {
    pub file_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub current_sec: f64,
    pub fps: f64,
    child: Option<Child>,
    stdout: Option<ChildStdout>,
}

impl FfmpegFrameReader {
    pub fn new(path: &Path, width: u32, height: u32, fps: f64) -> Self {
        Self {
            file_path: path.to_path_buf(),
            width: width.max(2),
            height: height.max(2),
            current_sec: -1.0,
            fps: if fps > 0.1 { fps } else { 30.0 },
            child: None,
            stdout: None,
        }
    }

    pub fn start(&mut self, start_sec: f64) -> Result<(), String> {
        self.stop();

        let safe_start = start_sec.max(0.0);
        let mut cmd = FfmpegEngine::frame_server_command(
            &self.file_path,
            safe_start,
            self.width,
            self.height,
        );
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start ffmpeg frame server: {}", e))?;
        self.stdout = child.stdout.take();
        self.child = Some(child);
        self.current_sec = safe_start;
        Ok(())
    }

    pub fn read_next_frame(&mut self) -> Result<FrameBuffer, String> {
        let frame_bytes = (self.width * self.height * 4) as usize;
        let mut buffer = vec![0u8; frame_bytes];

        if let Some(ref mut stdout) = self.stdout {
            stdout
                .read_exact(&mut buffer)
                .map_err(|e| format!("Error reading raw frame: {}", e))?;
            self.current_sec += 1.0 / self.fps;
            Ok(FrameBuffer {
                width: self.width,
                height: self.height,
                data: buffer,
            })
        } else {
            Err("Frame reader not started".to_string())
        }
    }

    pub fn get_frame_at(&mut self, target_sec: f64) -> Result<FrameBuffer, String> {
        let dt = target_sec - self.current_sec;
        // Reuse running pipe if target is sequentially ahead by <= 4 frames
        let frame_dur = 1.0 / self.fps;
        if self.stdout.is_some() && dt >= -frame_dur * 0.4 && dt <= frame_dur * 4.5 {
            let steps = ((dt / frame_dur).round() as i32).max(1);
            let mut latest = None;
            for _ in 0..steps {
                match self.read_next_frame() {
                    Ok(fb) => latest = Some(fb),
                    Err(e) => {
                        if let Some(fb) = latest {
                            return Ok(fb);
                        }
                        return Err(e);
                    }
                }
            }
            if let Some(fb) = latest {
                return Ok(fb);
            }
        }

        // Otherwise seek by restarting the pipe
        self.start(target_sec)?;
        self.read_next_frame()
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.stdout = None;
        self.current_sec = -1.0;
    }
}

impl Drop for FfmpegFrameReader {
    fn drop(&mut self) {
        self.stop();
    }
}

#[derive(Hash, PartialEq, Eq, Clone)]
struct FrameCacheKey {
    asset_id: String,
    frame_idx: i64,
    width: u32,
    height: u32,
}

pub struct FrameDecoderPool {
    readers: HashMap<(String, u32, u32), FfmpegFrameReader>,
    image_cache: HashMap<(String, u32, u32), FrameBuffer>,
    frame_cache: HashMap<FrameCacheKey, FrameBuffer>,
    lru_order: VecDeque<FrameCacheKey>,
    max_cached_frames: usize,
}

impl Default for FrameDecoderPool {
    fn default() -> Self {
        Self::new(150)
    }
}

impl FrameDecoderPool {
    pub fn new(max_cached_frames: usize) -> Self {
        Self {
            readers: HashMap::new(),
            image_cache: HashMap::new(),
            frame_cache: HashMap::new(),
            lru_order: VecDeque::new(),
            max_cached_frames: max_cached_frames.max(16),
        }
    }

    pub fn decode_asset_frame(
        &mut self,
        asset: &MediaAsset,
        source_time_us: i64,
        target_w: u32,
        target_h: u32,
        prefer_proxy: bool,
    ) -> Result<FrameBuffer, String> {
        let w = (target_w.max(2) / 2) * 2;
        let h = (target_h.max(2) / 2) * 2;

        if asset.kind == MediaKind::Image {
            let img_key = (asset.id.clone(), w, h);
            if let Some(cached) = self.image_cache.get(&img_key) {
                return Ok(cached.clone());
            }
            let img = image::open(&asset.path)
                .map_err(|e| format!("Image load failed ({}): {}", asset.path.display(), e))?;
            let resized = img.resize_exact(w, h, image::imageops::FilterType::Triangle).to_rgba8();
            let fb = FrameBuffer {
                width: w,
                height: h,
                data: resized.into_raw(),
            };
            self.image_cache.insert(img_key, fb.clone());
            return Ok(fb);
        }

        if asset.kind == MediaKind::Audio {
            return Err("Audio asset has no video frames".to_string());
        }

        let fps = if asset.fps > 0.1 { asset.fps } else { 30.0 };
        let frame_idx = ((source_time_us.max(0) as f64 / 1_000_000.0) * fps).floor() as i64;
        let cache_key = FrameCacheKey {
            asset_id: asset.id.clone(),
            frame_idx,
            width: w,
            height: h,
        };

        if let Some(cached) = self.frame_cache.get(&cache_key) {
            return Ok(cached.clone());
        }

        let source_path = if prefer_proxy {
            asset
                .proxy_path
                .as_ref()
                .filter(|p| p.exists())
                .unwrap_or(&asset.path)
        } else {
            &asset.path
        };

        let reader_key = (asset.id.clone(), w, h);
        let reader = self
            .readers
            .entry(reader_key)
            .or_insert_with(|| FfmpegFrameReader::new(source_path, w, h, fps));

        if reader.file_path != *source_path {
            *reader = FfmpegFrameReader::new(source_path, w, h, fps);
        }

        let sec = (source_time_us.max(0) as f64) / 1_000_000.0;
        let fb = reader.get_frame_at(sec)?;

        if self.frame_cache.len() >= self.max_cached_frames {
            if let Some(oldest) = self.lru_order.pop_front() {
                self.frame_cache.remove(&oldest);
            }
        }
        self.lru_order.push_back(cache_key.clone());
        self.frame_cache.insert(cache_key, fb.clone());

        Ok(fb)
    }
}
