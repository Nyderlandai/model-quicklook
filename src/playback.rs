pub struct Playback {
    pub clip: usize,
    pub time: f32,
    pub playing: bool,
    pub looping: bool,
    pub speed: f32,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            clip: 0,
            time: 0.0,
            playing: false,
            looping: true,
            speed: 1.0,
        }
    }
}

impl Playback {
    pub fn select(&mut self, clip: usize) {
        self.clip = clip;
        self.time = 0.0;
    }

    pub fn seek(&mut self, time: f32, duration: f32) {
        self.time = time.clamp(0.0, duration);
        self.playing = false;
    }

    pub fn toggle(&mut self, duration: f32) {
        if duration > 0.0 {
            self.playing = !self.playing;
            if self.playing && self.time >= duration {
                self.time = 0.0;
            }
        }
    }

    pub fn advance(&mut self, elapsed: f32, duration: f32) {
        if !self.playing || duration <= 0.0 {
            return;
        }
        self.time += elapsed * self.speed;
        if self.time >= duration {
            if self.looping {
                self.time %= duration;
            } else {
                self.time = duration;
                self.playing = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_scrubs_loops_and_restarts() {
        let mut player = Playback::default();
        player.seek(1.8, 2.0);
        player.speed = 2.0;
        player.toggle(2.0);
        player.advance(0.2, 2.0);
        assert!((player.time - 0.2).abs() < 1e-5);
        player.looping = false;
        player.advance(1.0, 2.0);
        assert_eq!(player.time, 2.0);
        assert!(!player.playing);
        player.toggle(2.0);
        assert_eq!(player.time, 0.0);
        assert!(player.playing);
    }
}
