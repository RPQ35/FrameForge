pub mod frame_source;
pub mod audio_out;
pub mod engine;

pub use audio_out::*;
pub use engine::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShuttleSpeed {
    Reverse4x,
    Reverse2x,
    Reverse1x,
    ReverseHalf,
    Pause,
    ForwardHalf,
    Forward1x,
    Forward2x,
    Forward4x,
}

impl ShuttleSpeed {
    pub fn rate(&self) -> f64 {
        match self {
            ShuttleSpeed::Reverse4x => -4.0,
            ShuttleSpeed::Reverse2x => -2.0,
            ShuttleSpeed::Reverse1x => -1.0,
            ShuttleSpeed::ReverseHalf => -0.5,
            ShuttleSpeed::Pause => 0.0,
            ShuttleSpeed::ForwardHalf => 0.5,
            ShuttleSpeed::Forward1x => 1.0,
            ShuttleSpeed::Forward2x => 2.0,
            ShuttleSpeed::Forward4x => 4.0,
        }
    }
}

pub struct Playhead {
    pub time_us: i64,
    pub is_playing: bool,
    pub shuttle: ShuttleSpeed,
    pub in_point_us: Option<i64>,
    pub out_point_us: Option<i64>,
}

impl Default for Playhead {
    fn default() -> Self {
        Self {
            time_us: 0,
            is_playing: false,
            shuttle: ShuttleSpeed::Pause,
            in_point_us: None,
            out_point_us: None,
        }
    }
}

impl Playhead {
    pub fn toggle_play(&mut self) {
        self.is_playing = !self.is_playing;
        self.shuttle = if self.is_playing {
            ShuttleSpeed::Forward1x
        } else {
            ShuttleSpeed::Pause
        };
    }

    pub fn shuttle_j(&mut self) {
        self.shuttle = match self.shuttle {
            ShuttleSpeed::Forward4x => ShuttleSpeed::Forward2x,
            ShuttleSpeed::Forward2x => ShuttleSpeed::Forward1x,
            ShuttleSpeed::Forward1x => ShuttleSpeed::ForwardHalf,
            ShuttleSpeed::ForwardHalf => ShuttleSpeed::Pause,
            ShuttleSpeed::Pause => ShuttleSpeed::ReverseHalf,
            ShuttleSpeed::ReverseHalf => ShuttleSpeed::Reverse1x,
            ShuttleSpeed::Reverse1x => ShuttleSpeed::Reverse2x,
            _ => ShuttleSpeed::Reverse4x,
        };
        self.is_playing = self.shuttle != ShuttleSpeed::Pause;
    }

    pub fn shuttle_k(&mut self) {
        self.shuttle = ShuttleSpeed::Pause;
        self.is_playing = false;
    }

    pub fn shuttle_l(&mut self) {
        self.shuttle = match self.shuttle {
            ShuttleSpeed::Reverse4x => ShuttleSpeed::Reverse2x,
            ShuttleSpeed::Reverse2x => ShuttleSpeed::Reverse1x,
            ShuttleSpeed::Reverse1x => ShuttleSpeed::ReverseHalf,
            ShuttleSpeed::ReverseHalf => ShuttleSpeed::Pause,
            ShuttleSpeed::Pause => ShuttleSpeed::ForwardHalf,
            ShuttleSpeed::ForwardHalf => ShuttleSpeed::Forward1x,
            ShuttleSpeed::Forward1x => ShuttleSpeed::Forward2x,
            _ => ShuttleSpeed::Forward4x,
        };
        self.is_playing = self.shuttle != ShuttleSpeed::Pause;
    }
}
