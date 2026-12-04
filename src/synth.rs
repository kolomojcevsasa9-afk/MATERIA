//! Mathematical sound synthesis engine.
//!
//! Pure math, no hardware: oscillators (sine / square / triangle / saw)
//! built on a Taylor-series sine with range reduction, an envelope stage
//! and a mixer. Voices are scheduled by *absolute stream sample index*, so
//! the DMA ring can render any buffer range independently and always gets
//! the same, gap-free audio.
//!
//! Output: mono render duplicated into interleaved 16-bit stereo frames
//! (48 kHz), which is exactly what the HD Audio stream expects.

pub const SAMPLE_RATE: u32 = 48_000;

/// Scheduling lead-in (samples). Events are scheduled this far ahead of
/// the playback position so the note always lands in a DMA buffer that has
/// not been rendered yet (2 buffers = ~170 ms).
pub const SCHED_LEAD: u64 = 8192;

const TAU: f32 = core::f32::consts::PI * 2.0;
const MAX_VOICES: usize = 8;

#[derive(Clone, Copy, PartialEq)]
pub enum Wave {
    Sine,
    Triangle,
    Square,
    Saw,
}

/// One scheduled sound event. `start_sample` / `end_sample` are absolute
/// stream positions, so rendering is position-based, not wall-clock based.
#[derive(Clone, Copy)]
struct Voice {
    used: bool,
    start_sample: u64,
    end_sample: u64,
    freq: f32,
    amp: f32,
    wave: Wave,
    /// Overtone mix: 2nd and 3rd harmonic amplitudes (0 = pure wave).
    mix2: f32,
    mix3: f32,
    /// Frequency modulation: depth (ratio) and rate (Hz). 0 = none.
    vib_depth: f32,
    vib_hz: f32,
    /// Envelope: attack and release time in seconds (linear ramps).
    attack: f32,
    release: f32,
}

impl Voice {
    const fn unused() -> Self {
        Voice {
            used: false,
            start_sample: 0,
            end_sample: 0,
            freq: 0.0,
            amp: 0.0,
            wave: Wave::Sine,
            mix2: 0.0,
            mix3: 0.0,
            vib_depth: 0.0,
            vib_hz: 0.0,
            attack: 0.0,
            release: 0.0,
        }
    }

    /// Sample value at absolute time `t` (seconds), 0 when inactive.
    fn value(&self, t: f32) -> f32 {
        let t0 = self.start_sample as u32 as f32 / SAMPLE_RATE as f32;
        let t_end = self.end_sample as u32 as f32 / SAMPLE_RATE as f32;
        if t < t0 || t >= t_end {
            return 0.0;
        }
        let dt = t - t0;
        let dur = t_end - t0;

        // Phase in cycles; FM integrated analytically so the pitch bends
        // smoothly: extra cycles = f * depth * sin(TAU*vib*dt) / (TAU*vib).
        let mut cycles = self.freq * dt;
        if self.vib_depth > 0.0 && self.vib_hz > 0.0 {
            cycles += self.freq * self.vib_depth * sin(TAU * self.vib_hz * dt) / (TAU * self.vib_hz);
        }
        let frac = cycles - floor(cycles);
        let mut v = match self.wave {
            Wave::Sine => sin(TAU * frac),
            Wave::Square => {
                let s = sin(TAU * frac);
                if s > 0.0 { 1.0 } else { -1.0 }
            }
            Wave::Saw => 2.0 * frac - 1.0,
            Wave::Triangle => 4.0 * f32_abs(frac - 0.5) - 1.0,
        };
        // Add overtones (harmless for non-sine waves, used for timbre).
        if self.mix2 > 0.0 {
            v += self.mix2 * sin(TAU * 2.0 * frac);
        }
        if self.mix3 > 0.0 {
            v += self.mix3 * sin(TAU * 3.0 * frac);
        }

        // Envelope: linear attack, flat, linear release.
        let env = if dt < self.attack {
            dt / f32_max(self.attack, 1e-6)
        } else if dt > dur - self.release {
            f32_max((dur - dt) / f32_max(self.release, 1e-6), 0.0)
        } else {
            1.0
        };
        v * self.amp * env
    }
}

/// The engine: a small voice pool plus the absolute position of the
/// stream (kept in sync with the HD Audio DMA position by the caller).
pub struct Synth {
    voices: [Voice; MAX_VOICES],
    pub gain: f32,
    /// Absolute stream sample of the next once-per-second heartbeat beep
    /// (u64::MAX = disabled).
    next_beep_sample: u64,
}

impl Synth {
    pub fn new() -> Self {
        Synth {
            voices: [Voice::unused(); MAX_VOICES],
            gain: 0.9,
            next_beep_sample: u64::MAX,
        }
    }

    /// Enable the once-per-second heartbeat beep. `now` is the current
    /// playback position; the first beep sounds one second after it.
    pub fn enable_heartbeat(&mut self, now: u64) {
        self.next_beep_sample = now + SAMPLE_RATE as u64;
    }

    /// One short sine beep at absolute stream sample `t` — the "pic":
    /// v(t) = amp * env(t) * sin(2*pi*f*(t - t0)), f = 880 Hz, 120 ms.
    fn schedule_beep(&mut self, t: u64) {
        self.schedule_full(t, 880.0, 0.12, 0.35, Wave::Sine, 0.1, 0.0, 0.0, 0.0, 0.004);
    }

    /// Keeps the heartbeat beep scheduled about one second ahead of the
    /// playback position. Call every frame with the played-sample count;
    /// a no-op until `enable_heartbeat()` was called.
    ///
    /// The scheduling horizon is only SCHED_LEAD (~170 ms), NOT a full
    /// second: `schedule()` recycles a voice slot as soon as the new note's
    /// start lies past the old voice's end. With a 1 s horizon the next
    /// beep would be scheduled while the pending one had not been rendered
    /// into the DMA ring yet, and the recycle would wipe it before it ever
    /// sounded (silence every second).
    pub fn service_heartbeat(&mut self, played: u64) {
        if self.next_beep_sample == u64::MAX {
            return;
        }
        // After a long stall, skip beeps that would land in the past.
        while self.next_beep_sample + SCHED_LEAD < played {
            self.next_beep_sample += SAMPLE_RATE as u64;
        }
        let horizon = played + SCHED_LEAD;
        while self.next_beep_sample < horizon {
            self.schedule_beep(self.next_beep_sample);
            self.next_beep_sample += SAMPLE_RATE as u64;
        }
    }

    /// Schedule one note at an absolute stream sample index. Returns the
    /// voice slot index used.
    pub fn schedule(
        &mut self,
        start_sample: u64,
        freq: f32,
        dur_secs: f32,
        amp: f32,
        wave: Wave,
    ) -> usize {
        let end = start_sample + (dur_secs * SAMPLE_RATE as f32) as u64;
        // Pick a free slot, otherwise recycle the one that ends soonest.
        let mut slot = 0;
        let mut best_end = u64::MAX;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.used || v.end_sample <= start_sample {
                slot = i;
                break;
            }
            if v.end_sample < best_end {
                best_end = v.end_sample;
                slot = i;
            }
        }
        self.voices[slot] = Voice {
            used: true,
            start_sample: start_sample,
            end_sample: end,
            freq,
            amp,
            wave,
            mix2: 0.0,
            mix3: 0.0,
            vib_depth: 0.0,
            vib_hz: 0.0,
            attack: 0.005,
            release: f32_max(dur_secs * 0.5, 0.005),
        };
        slot
    }

    fn schedule_full(
        &mut self,
        start_sample: u64,
        freq: f32,
        dur_secs: f32,
        amp: f32,
        wave: Wave,
        mix2: f32,
        mix3: f32,
        vib_depth: f32,
        vib_hz: f32,
        attack: f32,
    ) {
        let slot = self.schedule(start_sample, freq, dur_secs, amp, wave);
        let v = &mut self.voices[slot];
        v.mix2 = mix2;
        v.mix3 = mix3;
        v.vib_depth = vib_depth;
        v.vib_hz = vib_hz;
        v.attack = attack;
    }

    /// Short UI pluck (window opened).
    pub fn preset_click(&mut self, now: u64) {
        let t = now + SCHED_LEAD;
        self.schedule_full(t, 1400.0, 0.06, 0.30, Wave::Sine, 0.4, 0.0, 0.0, 0.0, 0.002);
    }

    /// Soft startup chime: rising major arpeggio.
    pub fn preset_chime(&mut self, now: u64) {
        const STEP: u64 = 1323; // ~27.5 ms between notes
        let notes = [523.25f32, 659.25, 783.99, 1046.5];
        for (i, &f) in notes.iter().enumerate() {
            let t = now + SCHED_LEAD + i as u64 * STEP;
            self.schedule_full(t, f, 0.35, 0.22, Wave::Sine, 0.15, 0.0, 0.0, 0.0, 0.01);
        }
    }

    /// Countdown alarm: three rising notes, the last with vibrato.
    pub fn preset_alarm(&mut self, now: u64) {
        let t0 = now + SCHED_LEAD;
        self.schedule_full(t0, 880.0, 0.16, 0.32, Wave::Sine, 0.2, 0.0, 0.0, 0.0, 0.004);
        self.schedule_full(t0 + 9600, 1108.7, 0.16, 0.32, Wave::Sine, 0.2, 0.0, 0.0, 0.0, 0.004);
        self.schedule_full(t0 + 19200, 1318.5, 0.4, 0.34, Wave::Sine, 0.15, 0.1, 0.03, 6.0, 0.004);
    }

    /// Render `frames` stereo frames starting at absolute sample
    /// `start_frame` into `out` (interleaved L R L R ...).
    pub fn render_stereo(&mut self, out: &mut [i16], start_frame: u64) {
        let sr = SAMPLE_RATE as f32;
        for f in 0..out.len() / 2 {
            let t = (start_frame + f as u64) as u32 as f32 / sr;
            let mut acc = 0.0f32;
            for v in self.voices.iter_mut() {
                if v.used {
                    let s = v.value(t);
                    if v.end_sample as u32 as f32 / sr <= t {
                        v.used = false;
                    }
                    acc += s;
                }
            }
            let s = f32_min(f32_max(acc * self.gain, -1.0), 1.0);
            let v16 = (s * 32000.0) as i16;
            out[2 * f] = v16;
            out[2 * f + 1] = v16;
        }
    }
}

/// Floor via exponent/mantissa bit masking. An integer round-trip
/// (`x as i64 as f32`) is not used on purpose: it lowers to the
/// `__floatdisf` helper, which rust-lld links as a thunk that calls
/// itself on this target (infinite recursion, stack overflow).
/// All our uses have |x| < 2^23, so the mask path below is exact.
fn floor(x: f32) -> f32 {
    let b = x.to_bits();
    let e = ((b >> 23) & 0xFF) as i32;
    if e >= 127 + 23 {
        // Exponent >= 2^23: value is already an integer (also covers inf).
        return x;
    }
    if e < 127 {
        // |x| < 1.
        return if x > 0.0 {
            0.0
        } else if x < 0.0 {
            -1.0
        } else {
            x // +/- 0
        };
    }
    let shift = 127 + 23 - e; // 1..=23 fractional bits to mask out
    let masked = b & !((1u32 << shift) - 1);
    let t = f32::from_bits(masked);
    if x < 0.0 && t > x {
        // Truncation went toward zero; step down to -inf direction.
        t - 1.0
    } else {
        t
    }
}

/// f32::abs/max/min are not in core on this toolchain vintage (they pull
/// in libm symbols the UEFI link does not provide).
fn f32_abs(x: f32) -> f32 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

fn f32_max(a: f32, b: f32) -> f32 {
    if a > b {
        a
    } else {
        b
    }
}

fn f32_min(a: f32, b: f32) -> f32 {
    if a < b {
        a
    } else {
        b
    }
}

/// sin(x) for any finite argument: range-reduced to [0, PI/2], then a
/// 5-term Taylor series (max error ~4e-5 over the reduced interval —
/// inaudible).
fn sin(x: f32) -> f32 {
    // Reduce to [0, TAU) (floor, not the i64 round-trip — see floor()).
    let mut y = x - TAU * floor(x / TAU);
    if y < 0.0 {
        y += TAU;
    }
    // Fold into [0, PI/2] using the sine symmetries.
    let (reduced, neg) = if y <= core::f32::consts::FRAC_PI_2 {
        (y, false)
    } else if y <= core::f32::consts::PI {
        (core::f32::consts::PI - y, false)
    } else if y <= core::f32::consts::PI + core::f32::consts::FRAC_PI_2 {
        (y - core::f32::consts::PI, true)
    } else {
        (TAU - y, true)
    };
    let r2 = reduced * reduced;
    let approx = reduced
        * (1.0
            - r2 / 6.0
                * (1.0
                    - r2 / 20.0
                        * (1.0
                            - r2 / 42.0 * (1.0 - r2 / 72.0))));
    if neg {
        -approx
    } else {
        approx
    }
}
