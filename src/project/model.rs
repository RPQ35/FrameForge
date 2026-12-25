use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub created: i64,
    pub modified: i64,
    pub settings: TimelineSettings,
    pub tracks: Vec<Track>,
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub beat_markers_us: Vec<i64>,
    #[serde(default)]
    pub captions: CaptionTrack,
    pub media: Vec<MediaAsset>,
}

impl Default for Project {
    fn default() -> Self {
        let now = chrono::Utc::now().timestamp_micros();
        Self {
            version: 1,
            name: "Untitled Project".to_string(),
            created: now,
            modified: now,
            settings: TimelineSettings::default(),
            tracks: vec![
                Track::new(TrackKind::Video, "Video 1"),
                Track::new(TrackKind::Audio, "Audio 1"),
                Track::new(TrackKind::Text, "Text 1"),
            ],
            markers: Vec::new(),
            beat_markers_us: Vec::new(),
            captions: CaptionTrack::default(),
            media: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimelineSettings {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub background_color: [f32; 4],
}

impl Default for TimelineSettings {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1080,
            fps: 30.0,
            background_color: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

#[allow(clippy::upper_case_acronyms)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaKind {
    Video,
    Image,
    Audio,
    GIF,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaAsset {
    pub id: String,
    #[serde(default)]
    pub name: String,
    pub path: PathBuf,
    pub kind: MediaKind,
    pub duration_us: i64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    pub codec: String,
    #[serde(default)]
    pub sample_rate: u32,
    #[serde(default)]
    pub channels: u16,
    pub thumbnail_path: Option<PathBuf>,
    #[serde(default)]
    pub contact_sheet_path: Option<PathBuf>,
    #[serde(default)]
    pub waveform_path: Option<PathBuf>,
    pub proxy_path: Option<PathBuf>,
}

impl MediaAsset {
    pub fn display_name(&self) -> String {
        if !self.name.is_empty() {
            self.name.clone()
        } else {
            self.path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Media")
                .to_string()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Video,
    Audio,
    Text,
    Sticker,
    Adjustment,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    pub muted: bool,
    #[serde(default)]
    pub solo: bool,
    pub locked: bool,
    pub hidden: bool,
    #[serde(default)]
    pub collapsed: bool,
    pub volume_db: f32,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(kind: TrackKind, name: impl Into<String>) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            kind,
            name: name.into(),
            muted: false,
            solo: false,
            locked: false,
            hidden: false,
            collapsed: false,
            volume_db: 0.0,
            clips: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub enum BlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    SoftLight,
    HardLight,
    Lighten,
    Darken,
    Add,
    Difference,
}


#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpeedPoint {
    pub time_ratio: f32, // 0.0 .. 1.0
    pub rate: f32,       // 0.1 .. 10.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum SpeedMode {
    Constant { rate: f32 },
    Curve { points: Vec<SpeedPoint> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FreezeFrame {
    pub timeline_pos_us: i64,
    pub duration_us: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpeedSpec {
    pub mode: SpeedMode,
    pub reverse: bool,
    pub freeze_frames: Vec<FreezeFrame>,
    #[serde(default = "default_preserve_pitch")]
    pub preserve_pitch: bool,
}

fn default_preserve_pitch() -> bool {
    true
}

impl Default for SpeedSpec {
    fn default() -> Self {
        Self {
            mode: SpeedMode::Constant { rate: 1.0 },
            reverse: false,
            freeze_frames: Vec::new(),
            preserve_pitch: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Transform {
    pub x: f32, // Percentage (-100.0 .. 100.0)
    pub y: f32, // Percentage (-100.0 .. 100.0)
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotation_deg: f32,
    pub anchor_x: f32,
    pub anchor_y: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            flip_h: false,
            flip_v: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PropertyId {
    PositionX,
    PositionY,
    ScaleX,
    ScaleY,
    Rotation,
    Opacity,
    VolumeDb,
    SpeedRate,
    Custom(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum PropertyValue {
    Float(f32),
    Int(i64),
    Bool(bool),
    Color([f32; 4]),
    String(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Easing {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    Hold,
    CubicBezier { cp1x: f32, cp1y: f32, cp2x: f32, cp2y: f32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Keyframe {
    pub property: PropertyId,
    pub time_us: i64,
    pub value: PropertyValue,
    pub easing: Easing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EffectInstance {
    pub effect_id: String,
    pub enabled: bool,
    pub intensity: f32, // 0.0 .. 1.0
    pub params: HashMap<String, PropertyValue>,
    pub keyframes: Vec<Keyframe>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAnimation {
    #[default]
    None,
    Fade,
    Typewriter,
    SlideUp,
    SlideLeft,
    Bounce,
    Pop,
    Wavy,
    Glitch,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextBlock {
    pub text: String,
    pub font_id: String,
    pub size: f32,
    pub color: [f32; 4],
    pub stroke_color: Option<[f32; 4]>,
    pub stroke_width: f32,
    pub shadow_color: Option<[f32; 4]>,
    pub shadow_offset: [f32; 2],
    pub shadow_blur: f32,
    pub background_color: Option<[f32; 4]>,
    pub background_radius: f32,
    pub background_padding: f32,
    pub gradient: Option<([f32; 4], [f32; 4])>,
    pub align: String, // "left", "center", "right"
    pub line_spacing: f32,
    pub letter_spacing: f32,
    pub animation: TextAnimation,
    pub in_duration_us: i64,
    pub out_duration_us: i64,
}

impl Default for TextBlock {
    fn default() -> Self {
        Self {
            text: "Heading".to_string(),
            font_id: "Manrope".to_string(),
            size: 48.0,
            color: [1.0, 1.0, 1.0, 1.0],
            stroke_color: None,
            stroke_width: 0.0,
            shadow_color: Some([0.0, 0.0, 0.0, 0.6]),
            shadow_offset: [2.0, 2.0],
            shadow_blur: 4.0,
            background_color: None,
            background_radius: 0.0,
            background_padding: 0.0,
            gradient: None,
            align: "center".to_string(),
            line_spacing: 1.2,
            letter_spacing: 0.0,
            animation: TextAnimation::None,
            in_duration_us: 500_000,
            out_duration_us: 500_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextSpec {
    pub blocks: Vec<TextBlock>,
}

impl Default for TextSpec {
    fn default() -> Self {
        Self {
            blocks: vec![TextBlock::default()],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StickerSpec {
    pub sticker_id: String,
    pub path: PathBuf,
    pub is_animated: bool,
    pub fps: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TransitionSpec {
    pub transition_id: String,
    pub duration_us: i64,
    pub direction: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub id: String,
    pub asset_id: Option<String>,
    pub timeline_start_us: i64,
    pub duration_us: i64,
    pub source_in_us: i64,
    pub source_out_us: i64,
    pub speed: SpeedSpec,
    pub transform: Transform,
    pub opacity: f32,
    pub blend_mode: BlendMode,
    pub effects: Vec<EffectInstance>,
    pub keyframes: Vec<Keyframe>,
    pub text: Option<TextSpec>,
    pub sticker: Option<StickerSpec>,
    pub transition_in: Option<TransitionSpec>,
    pub transition_out: Option<TransitionSpec>,
    
    // UI state only - ignored in serde serialization
    #[serde(skip)]
    pub is_selected: bool,
}

impl Clip {
    pub fn new_video(asset_id: impl Into<String>, duration_us: i64) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            asset_id: Some(asset_id.into()),
            timeline_start_us: 0,
            duration_us,
            source_in_us: 0,
            source_out_us: duration_us,
            speed: SpeedSpec::default(),
            transform: Transform::default(),
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            effects: Vec::new(),
            keyframes: Vec::new(),
            text: None,
            sticker: None,
            transition_in: None,
            transition_out: None,
            is_selected: false,
        }
    }

    pub fn new_text(text: impl Into<String>, duration_us: i64) -> Self {
        let block = TextBlock {
            text: text.into(),
            ..Default::default()
        };
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            asset_id: None,
            timeline_start_us: 0,
            duration_us,
            source_in_us: 0,
            source_out_us: duration_us,
            speed: SpeedSpec::default(),
            transform: Transform::default(),
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            effects: Vec::new(),
            keyframes: Vec::new(),
            text: Some(TextSpec { blocks: vec![block] }),
            sticker: None,
            transition_in: None,
            transition_out: None,
            is_selected: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Marker {
    pub id: String,
    pub time_us: i64,
    pub name: String,
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CaptionSegment {
    pub start_us: i64,
    pub end_us: i64,
    pub text: String,
    pub style: TextBlock,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CaptionTrack {
    pub segments: Vec<CaptionSegment>,
}
