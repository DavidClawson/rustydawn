//! A looping animation counter: a stage (frame) that advances every `rate`
//! ticks of an object's logic.
//!
//! port: STAGE.H StageClass

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Stage {
    /// The current frame (C++ `Stage`).
    pub stage: u16,
    /// Ticks left until the next frame (C++ `StageTimer`).
    timer: u8,
    /// Ticks per frame; 0 stops the animation (C++ `Rate`).
    rate: u8,
}

impl Stage {
    /// Stopped at `stage`.
    pub fn at(stage: u16) -> Self {
        Self {
            stage,
            ..Self::default()
        }
    }

    pub fn rate(&self) -> u8 {
        self.rate
    }

    /// Restarts the countdown to the next frame as well.
    pub fn set_rate(&mut self, rate: u8) {
        self.rate = rate;
        self.timer = rate;
    }

    /// One tick: returns whether the stage advanced. The caller wraps it.
    ///
    /// port: STAGE.H StageClass::Graphic_Logic
    pub fn graphic_logic(&mut self) -> bool {
        if self.rate != 0 {
            self.timer = self.timer.wrapping_sub(1);
            if self.timer == 0 {
                self.stage = self.stage.wrapping_add(1);
                self.timer = self.rate;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_every_rate_ticks() {
        let mut s = Stage::default();
        assert!(!s.graphic_logic());
        s.set_rate(3);
        let steps: Vec<bool> = (0..6).map(|_| s.graphic_logic()).collect();
        assert_eq!(steps, [false, false, true, false, false, true]);
        assert_eq!(s.stage, 2);
    }
}
