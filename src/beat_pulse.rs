use crate::delay::{compute_normalized_delay, DelaySystemConfig};
use crate::gears::mesh_centroid;
use crate::json::Json;
use crate::math::{Mat4, Vec3, TAU};
use crate::scene::Scene;

pub const CURVE_NAMES: &[&str] = &[
    "default",
    "10s_countdown",
    "3_1_up",
    "4_to_the_floor",
    "4_to_the_soft_floor",
    "401_ttf",
    "45_ta_ta_tkt_ta",
    "45_ta_tkt_ta_ta",
    "45_to_the_floor",
    "45_to_the_soft_floor",
    "4ttf_rrrrr",
    "4tttf_rrrrr",
    "adsr",
    "asr",
    "bump",
    "bungee",
    "digital",
    "easyease",
    "jaws",
    "lfo",
    "lfo_b",
    "noise",
    "on_off_8_beat",
    "pow_pow",
    "pow_pow_2",
    "saw",
    "tangga_4_step",
    "tangga_smooth",
    "tu_tata_tu_tata",
    "up_n_down",
    "wop_wop",
];

/// Beat-Reactive Pulse Animation configuration shared across Rotation, Delay, Echo,
/// Wireframe, and X-Ray rendering. Mathematically evaluated from `(instance, t)` so
/// rotations never accumulate drift and predefined sequences loop seamlessly.
#[derive(Debug, Clone)]
pub struct BeatPulseConfig {
    pub enabled: bool,
    /// "sequence" | "audio_mic" | "audio_file" | "manual" | "keyframes"
    pub source: String,
    /// One of `CURVE_NAMES` (Resolume Arena-style envelope curves).
    pub curve: String,
    // ADSR Envelope parameters
    pub attack: f64,
    pub decay: f64,
    pub sustain: f64,
    pub release: f64,
    // Pulse & Rotation controls
    pub pulse_intensity: f64,
    pub rotation_amount: f64,
    pub rot_axes: [bool; 3],
    /// "cascading" | "alternating" | "radial" | "sync_group"
    pub variation: String,
    // Audio Beat Detection controls
    pub beat_sensitivity: f64,
    pub beat_threshold: f64,
    // Echo, Delay & Wireframe/X-Ray response
    pub echo_count: usize,
    pub echo_rot_boost: f64,
    pub echo_scale_pulse: f64,
    pub echo_offset_pulse: f64,
    pub delay_interval: f64,
    pub glow_amount: f64,
    pub opacity_amount: f64,
    /// Beats/cycles per loop (snapped to integer >= 1 when seamless is true).
    pub pulse_speed: f64,
    pub seamless: bool,
    /// Recorded normalized beat trigger positions in [0.0, 1.0).
    pub keyframes: Vec<f64>,
    // BPM & Manual Curve Timing
    pub bpm: f64,
    pub bpm_beats: f64,
    pub use_bpm: bool,
    pub manual_auto_bpm: bool,
    pub duration_sec: f64,
    // Cloner & Layer Target Selection
    /// "all" | "cloner" | "echo" | "stacked_echo" | "trail" | "base" | "custom"
    pub target_mode: String,
    pub react_base: bool,
    pub react_cloner: bool,
    pub react_echo: bool,
    pub react_stacked_echo: bool,
    pub react_trail: bool,
    /// 1-based instance indices that react (empty = all instances react).
    pub cloner_indices: Vec<usize>,
}

impl Default for BeatPulseConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source: "sequence".into(),
            curve: "4_to_the_floor".into(),
            attack: 0.06,
            decay: 0.22,
            sustain: 0.35,
            release: 0.28,
            pulse_intensity: 0.85,
            rotation_amount: 28.0,
            rot_axes: [false, false, true],
            variation: "cascading".into(),
            beat_sensitivity: 1.2,
            beat_threshold: 0.42,
            echo_count: 6,
            echo_rot_boost: 0.65,
            echo_scale_pulse: 0.08,
            echo_offset_pulse: 0.025,
            delay_interval: 0.06,
            glow_amount: 1.1,
            opacity_amount: 0.85,
            pulse_speed: 1.0,
            seamless: true,
            keyframes: Vec::new(),
            bpm: 120.0,
            bpm_beats: 4.0,
            use_bpm: true,
            manual_auto_bpm: true,
            duration_sec: 4.0,
            target_mode: "all".into(),
            react_base: true,
            react_cloner: true,
            react_echo: true,
            react_stacked_echo: true,
            react_trail: true,
            cloner_indices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BeatPulseSample {
    pub env: f64,
    pub rot_deg: Vec3,
    pub scale_mul: f64,
    pub echo_offset_mul: f64,
    pub glow_boost: f64,
    pub opacity_mul: f64,
    pub xray_intensity_mul: f64,
    pub dir_sign: f64,
}

impl Default for BeatPulseSample {
    fn default() -> Self {
        Self {
            env: 0.0,
            rot_deg: Vec3::ZERO,
            scale_mul: 1.0,
            echo_offset_mul: 1.0,
            glow_boost: 0.0,
            opacity_mul: 1.0,
            xray_intensity_mul: 1.0,
            dir_sign: 1.0,
        }
    }
}

impl BeatPulseConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("source").and_then(|v| v.as_str()) { c.source = s.to_lowercase(); }
        if let Some(s) = j.get("curve").and_then(|v| v.as_str()) { c.curve = normalize_curve_name(s); }
        if let Some(v) = j.get("attack").and_then(|v| v.as_f64()) { c.attack = v.clamp(0.005, 0.5); }
        if let Some(v) = j.get("decay").and_then(|v| v.as_f64()) { c.decay = v.clamp(0.02, 0.8); }
        if let Some(v) = j.get("sustain").and_then(|v| v.as_f64()) { c.sustain = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("release").and_then(|v| v.as_f64()) { c.release = v.clamp(0.02, 0.8); }
        if let Some(v) = j.get("pulse_intensity").and_then(|v| v.as_f64()) { c.pulse_intensity = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("rotation_amount").and_then(|v| v.as_f64()) { c.rotation_amount = v.clamp(-360.0, 360.0); }
        if let Some(arr) = j.get("rot_axes").and_then(|v| v.as_arr()) {
            for i in 0..3 {
                if let Some(b) = arr.get(i).and_then(|v| v.as_bool()) {
                    c.rot_axes[i] = b;
                }
            }
        }
        if let Some(s) = j.get("variation").and_then(|v| v.as_str()) { c.variation = s.to_lowercase(); }
        if let Some(v) = j.get("beat_sensitivity").and_then(|v| v.as_f64()) { c.beat_sensitivity = v.clamp(0.1, 3.0); }
        if let Some(v) = j.get("beat_threshold").and_then(|v| v.as_f64()) { c.beat_threshold = v.clamp(0.05, 0.95); }
        if let Some(v) = j.get("echo_count").and_then(|v| v.as_u64()) { c.echo_count = (v as usize).clamp(0, 14); }
        if let Some(v) = j.get("echo_rot_boost").and_then(|v| v.as_f64()) { c.echo_rot_boost = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("echo_scale_pulse").and_then(|v| v.as_f64()) { c.echo_scale_pulse = v.clamp(0.0, 0.4); }
        if let Some(v) = j.get("echo_offset_pulse").and_then(|v| v.as_f64()) { c.echo_offset_pulse = v.clamp(0.0, 0.15); }
        if let Some(v) = j.get("delay_interval").and_then(|v| v.as_f64()) { c.delay_interval = v.clamp(0.0, 0.35); }
        if let Some(v) = j.get("glow_amount").and_then(|v| v.as_f64()) { c.glow_amount = v.clamp(0.0, 2.5); }
        if let Some(v) = j.get("opacity_amount").and_then(|v| v.as_f64()) { c.opacity_amount = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("pulse_speed").and_then(|v| v.as_f64()) { c.pulse_speed = v.clamp(0.25, 16.0); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }
        if let Some(arr) = j.get("keyframes").and_then(|v| v.as_arr()) {
            c.keyframes = arr
                .iter()
                .filter_map(|v| v.as_f64())
                .map(|x| x.rem_euclid(1.0))
                .collect();
            c.keyframes.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        }
        if let Some(v) = j.get("bpm").and_then(|v| v.as_f64()) { c.bpm = v.clamp(20.0, 300.0); }
        if let Some(v) = j.get("bpm_beats").and_then(|v| v.as_f64()) { c.bpm_beats = v.clamp(0.25, 16.0); }
        if let Some(b) = j.get("use_bpm").and_then(|v| v.as_bool()) { c.use_bpm = b; }
        if let Some(b) = j.get("manual_auto_bpm").and_then(|v| v.as_bool()) { c.manual_auto_bpm = b; }
        if let Some(v) = j.get("duration_sec").and_then(|v| v.as_f64()) { c.duration_sec = v.clamp(0.25, 120.0); }
        if let Some(s) = j.get("target_mode").and_then(|v| v.as_str()) { c.target_mode = s.to_lowercase(); }
        if let Some(b) = j.get("react_base").and_then(|v| v.as_bool()) { c.react_base = b; }
        if let Some(b) = j.get("react_cloner").and_then(|v| v.as_bool()) { c.react_cloner = b; }
        if let Some(b) = j.get("react_echo").and_then(|v| v.as_bool()) { c.react_echo = b; }
        if let Some(b) = j.get("react_stacked_echo").and_then(|v| v.as_bool()) { c.react_stacked_echo = b; }
        if let Some(b) = j.get("react_trail").and_then(|v| v.as_bool()) { c.react_trail = b; }
        if let Some(arr) = j.get("cloner_indices").and_then(|v| v.as_arr()) {
            c.cloner_indices = arr
                .iter()
                .filter_map(|v| v.as_u64())
                .map(|x| x as usize)
                .filter(|&x| x >= 1)
                .collect();
            c.cloner_indices.sort_unstable();
            c.cloner_indices.dedup();
        }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("source", self.source.clone().into());
        o.insert("curve", self.curve.clone().into());
        o.insert("attack", self.attack.into());
        o.insert("decay", self.decay.into());
        o.insert("sustain", self.sustain.into());
        o.insert("release", self.release.into());
        o.insert("pulse_intensity", self.pulse_intensity.into());
        o.insert("rotation_amount", self.rotation_amount.into());
        o.insert(
            "rot_axes",
            Json::arr(vec![
                self.rot_axes[0].into(),
                self.rot_axes[1].into(),
                self.rot_axes[2].into(),
            ]),
        );
        o.insert("variation", self.variation.clone().into());
        o.insert("beat_sensitivity", self.beat_sensitivity.into());
        o.insert("beat_threshold", self.beat_threshold.into());
        o.insert("echo_count", self.echo_count.into());
        o.insert("echo_rot_boost", self.echo_rot_boost.into());
        o.insert("echo_scale_pulse", self.echo_scale_pulse.into());
        o.insert("echo_offset_pulse", self.echo_offset_pulse.into());
        o.insert("delay_interval", self.delay_interval.into());
        o.insert("glow_amount", self.glow_amount.into());
        o.insert("opacity_amount", self.opacity_amount.into());
        o.insert("pulse_speed", self.pulse_speed.into());
        o.insert("seamless", self.seamless.into());
        o.insert(
            "keyframes",
            Json::arr(self.keyframes.iter().map(|&k| k.into()).collect()),
        );
        o.insert("bpm", self.bpm.into());
        o.insert("bpm_beats", self.bpm_beats.into());
        o.insert("use_bpm", self.use_bpm.into());
        o.insert("manual_auto_bpm", self.manual_auto_bpm.into());
        o.insert("duration_sec", self.duration_sec.into());
        o.insert("target_mode", self.target_mode.clone().into());
        o.insert("react_base", self.react_base.into());
        o.insert("react_cloner", self.react_cloner.into());
        o.insert("react_echo", self.react_echo.into());
        o.insert("react_stacked_echo", self.react_stacked_echo.into());
        o.insert("react_trail", self.react_trail.into());
        o.insert(
            "cloner_indices",
            Json::arr(self.cloner_indices.iter().map(|&i| i.into()).collect()),
        );
        o
    }

    pub fn effective_cycles(&self) -> f64 {
        let raw = if self.use_bpm {
            ((self.bpm.clamp(20.0, 300.0) / 60.0) * self.duration_sec.clamp(0.25, 120.0)
                / self.bpm_beats.max(0.25))
                * self.pulse_speed.max(0.1)
        } else {
            self.pulse_speed.max(0.1)
        };
        if self.seamless {
            raw.round().max(1.0)
        } else {
            raw.max(0.1)
        }
    }

    pub fn targets_kind(&self, kind: &str) -> bool {
        match self.target_mode.as_str() {
            "cloner" => kind == "cloner",
            "echo" => kind == "echo",
            "stacked_echo" => kind == "stacked_echo",
            "trail" => kind == "trail",
            "base" => kind == "base",
            "custom" => match kind {
                "base" => self.react_base,
                "cloner" => self.react_cloner,
                "echo" => self.react_echo,
                "stacked_echo" => self.react_stacked_echo,
                "trail" => self.react_trail,
                _ => false,
            },
            _ => true,
        }
    }

    pub fn targets_index(&self, idx_1based: usize) -> bool {
        self.cloner_indices.is_empty() || self.cloner_indices.contains(&idx_1based)
    }

    pub fn eval_beat_pulse(
        &self,
        instance_idx: usize,
        _total_instances: usize,
        pos: Vec3,
        center: Vec3,
        max_radius: f64,
        t: f64,
    ) -> BeatPulseSample {
        if !self.enabled {
            return BeatPulseSample::default();
        }
        let spd = self.effective_cycles();
        let (phase_shift, dir_sign) = match self.variation.as_str() {
            "sync_group" => (0.0, 1.0),
            "alternating" => (
                (instance_idx % 2) as f64 * self.delay_interval * 0.5,
                if instance_idx % 2 == 0 { 1.0 } else { -1.0 },
            ),
            "radial" => {
                let d_norm = ((pos - center).len() / max_radius.max(1e-4)).clamp(0.0, 2.0);
                (d_norm * self.delay_interval * 4.0, 1.0)
            }
            _ => (
                (instance_idx as f64) * self.delay_interval,
                if instance_idx % 2 == 0 { 1.0 } else { -1.0 },
            ),
        };
        let u_inst = if self.seamless {
            (t * spd - phase_shift).rem_euclid(1.0)
        } else {
            (t * spd - phase_shift).clamp(0.0, 1.0)
        };

        let use_kf = !self.keyframes.is_empty()
            && matches!(
                self.source.as_str(),
                "keyframes" | "manual" | "audio_mic" | "audio_file"
            );

        let raw_env = if use_kf {
            let mut best = 0.0f64;
            let trig_win = (self.attack + self.decay + self.release).clamp(0.08, 1.0);
            for &kf in &self.keyframes {
                let du = if self.seamless {
                    (u_inst - kf).rem_euclid(1.0)
                } else {
                    u_inst - kf
                };
                if du >= 0.0 && du <= trig_win {
                    let v = eval_adsr(du / trig_win, self.attack, self.decay, self.sustain, self.release);
                    if v > best {
                        best = v;
                    }
                }
            }
            best
        } else {
            let cval = eval_curve(
                &self.curve,
                u_inst,
                self.attack,
                self.decay,
                self.sustain,
                self.release,
                self.seamless,
            );
            if matches!(self.curve.as_str(), "adsr" | "asr") {
                cval
            } else {
                let floor = (self.sustain * 0.25).clamp(0.0, 0.25);
                floor + (1.0 - floor) * cval
            }
        };

        let env = raw_env.clamp(0.0, 1.0);
        let inten = self.pulse_intensity.clamp(0.0, 2.0);
        let amt = dir_sign * self.rotation_amount * inten * env;
        let rot_deg = Vec3::new(
            if self.rot_axes[0] { amt } else { 0.0 },
            if self.rot_axes[1] { amt } else { 0.0 },
            if self.rot_axes[2] { amt } else { 0.0 },
        );
        let scale_mul = (1.0 + self.echo_scale_pulse * inten * env).clamp(0.5, 1.8);
        let echo_offset_mul = (1.0 + self.echo_offset_pulse * inten * env * 4.0).clamp(0.5, 2.5);
        let glow_boost = (self.glow_amount * inten * env).clamp(0.0, 4.0);
        let op_base = (1.0 - self.opacity_amount * 0.62).clamp(0.18, 1.0);
        let opacity_mul = (op_base + (1.0 - op_base) * env).clamp(0.12, 1.0);
        let xray_intensity_mul = (0.55 + 0.95 * inten * env).clamp(0.3, 2.8);

        BeatPulseSample {
            env,
            rot_deg,
            scale_mul,
            echo_offset_mul,
            glow_boost,
            opacity_mul,
            xray_intensity_mul,
            dir_sign,
        }
    }
}

pub fn normalize_curve_name(raw: &str) -> String {
    let k = raw
        .trim()
        .to_lowercase()
        .replace(['-', ' '], "_")
        .replace('^', "_up");
    match k.as_str() {
        "3_1_up" | "3_1" | "31_up" => "3_1_up".into(),
        "4_to_the_floor" | "4ttf" | "four_to_the_floor" => "4_to_the_floor".into(),
        "4_to_the_soft_floor" => "4_to_the_soft_floor".into(),
        "45_to_the_floor" => "45_to_the_floor".into(),
        "45_to_the_soft_floor" => "45_to_the_soft_floor".into(),
        "401_ttf" => "401_ttf".into(),
        "45_ta_ta_tkt_ta" => "45_ta_ta_tkt_ta".into(),
        "45_ta_tkt_ta_ta" => "45_ta_tkt_ta_ta".into(),
        "4ttf_rrrrr" => "4ttf_rrrrr".into(),
        "4tttf_rrrrr" => "4tttf_rrrrr".into(),
        "10s_countdown" => "10s_countdown".into(),
        "adsr" => "adsr".into(),
        "asr" => "asr".into(),
        "bump" => "bump".into(),
        "bungee" => "bungee".into(),
        "digital" | "square" => "digital".into(),
        "easyease" | "easy_ease" => "easyease".into(),
        "jaws" => "jaws".into(),
        "lfo" | "sine" => "lfo".into(),
        "lfo_b" | "cosine" => "lfo_b".into(),
        "noise" => "noise".into(),
        "on_off_8_beat" | "onoff_8_beat" => "on_off_8_beat".into(),
        "pow_pow" => "pow_pow".into(),
        "pow_pow_2" => "pow_pow_2".into(),
        "saw" | "sawtooth" => "saw".into(),
        "tangga_4_step" | "stairs_4" => "tangga_4_step".into(),
        "tangga_smooth" | "stairs_smooth" => "tangga_smooth".into(),
        "tu_tata_tu_tata" => "tu_tata_tu_tata".into(),
        "up_n_down" | "triangle" => "up_n_down".into(),
        "wop_wop" | "wobble" => "wop_wop".into(),
        "default" | "ramp" => "default".into(),
        other => other.into(),
    }
}

#[inline]
fn smoothstep01(x: f64) -> f64 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
fn exp_decay_beat(p: f64, k: f64) -> f64 {
    let u = p.rem_euclid(1.0);
    (-k * u).exp()
}

/// Smooth ADSR envelope over normalized trigger phase `u in [0, 1]`.
pub fn eval_adsr(u: f64, attack: f64, decay: f64, sustain: f64, release: f64) -> f64 {
    let uc = u.clamp(0.0, 1.0);
    let a = attack.clamp(0.005, 0.5);
    let d = decay.clamp(0.02, 0.8);
    let s = sustain.clamp(0.0, 1.0);
    let r = release.clamp(0.02, 0.8);
    let hold_raw = (1.0 - a - d - r).max(0.05);
    let total = a + d + hold_raw + r;
    let ta = a / total;
    let td = (a + d) / total;
    let th = (a + d + hold_raw) / total;

    if uc < ta {
        let p = (uc / ta.max(1e-5)).clamp(0.0, 1.0);
        // Smooth concave fast rise
        1.0 - (1.0 - p).powf(2.4)
    } else if uc < td {
        let p = ((uc - ta) / (td - ta).max(1e-5)).clamp(0.0, 1.0);
        let e = 1.0 - smoothstep01(p);
        s + (1.0 - s) * e
    } else if uc < th {
        s
    } else {
        let p = ((uc - th) / (1.0 - th).max(1e-5)).clamp(0.0, 1.0);
        s * (1.0 - smoothstep01(p)).powf(1.5)
    }
}

fn eval_curve_raw(curve: &str, u: f64, attack: f64, decay: f64, sustain: f64, release: f64) -> f64 {
    let p = u.rem_euclid(1.0);
    match curve {
        "default" => p,
        "10s_countdown" => {
            let cyc = (p * 10.0).fract();
            if cyc < 0.14 {
                smoothstep01(cyc / 0.14)
            } else {
                let d = (cyc - 0.14) / 0.86;
                1.0 - d.powf(2.2)
            }
        }
        "3_1_up" => {
            if p < 0.25 {
                exp_decay_beat(p * 4.0, 3.2)
            } else if p < 0.50 {
                exp_decay_beat((p - 0.25) * 4.0, 3.2)
            } else if p < 0.75 {
                exp_decay_beat((p - 0.50) * 4.0, 3.2)
            } else {
                let q = (p - 0.75) * 4.0;
                (1.0 - smoothstep01((q - 0.12).max(0.0) / 0.88)) * (if q < 0.12 { q / 0.12 } else { 1.0 })
            }
        }
        "4_to_the_floor" => exp_decay_beat(p * 4.0, 3.4),
        "4_to_the_soft_floor" => {
            let cyc = (p * 4.0).fract();
            let dist = (cyc - 0.5).abs() * 2.0; // 1 at edges, 0 at middle
            smoothstep01((dist - 0.22) / 0.78).powf(1.25)
        }
        "401_ttf" => {
            let cyc = (p * 4.0).fract();
            if cyc < 0.12 {
                smoothstep01(cyc / 0.12)
            } else {
                exp_decay_beat((cyc - 0.12) / 0.88, 3.0)
            }
        }
        "45_ta_ta_tkt_ta" => {
            if p < 0.50 {
                exp_decay_beat(p * 4.0, 3.4)
            } else if p < 0.82 {
                exp_decay_beat((p - 0.50) * 12.5, 2.8)
            } else {
                exp_decay_beat((p - 0.82) * 5.5, 3.1)
            }
        }
        "45_ta_tkt_ta_ta" => {
            if p < 0.18 {
                exp_decay_beat(p * 5.5, 3.2)
            } else if p < 0.48 {
                exp_decay_beat((p - 0.18) * 13.3, 2.8)
            } else {
                exp_decay_beat((p - 0.48) * 3.85, 3.2)
            }
        }
        "45_to_the_floor" => {
            let q = (p + 0.08).rem_euclid(1.0);
            let cyc = (q * 4.0).fract();
            if cyc < 0.08 {
                1.0 - cyc * 1.5
            } else {
                exp_decay_beat((cyc - 0.08) / 0.92, 3.3)
            }
        }
        "45_to_the_soft_floor" => {
            let cyc = (p * 4.0).fract();
            let s = 0.5 - 0.5 * (TAU * cyc).cos();
            s.powf(2.4)
        }
        "4ttf_rrrrr" => {
            let b = (p * 4.0).floor();
            let cyc = (p * 4.0).fract();
            if b == 1.0 || b == 3.0 {
                exp_decay_beat(cyc * 2.0, 3.0)
            } else {
                exp_decay_beat(cyc, 3.5)
            }
        }
        "4tttf_rrrrr" => {
            let cyc = (p * 4.0).fract();
            if cyc < 0.30 {
                exp_decay_beat(cyc * 10.0, 2.6)
            } else {
                exp_decay_beat((cyc - 0.30) / 0.70, 3.4)
            }
        }
        "adsr" => eval_adsr(p, attack, decay, sustain, release),
        "asr" => eval_adsr(p, attack, 0.02, 1.0, release),
        "bump" => {
            if p < 0.25 || p > 0.75 {
                0.0
            } else {
                let q = (p - 0.25) / 0.50;
                (0.5 - 0.5 * (TAU * q).cos()).powf(1.5)
            }
        }
        "bungee" => {
            let cyc = (p * 2.0).fract();
            let small = 0.42 * (-(cyc - 0.28).powi(2) / 0.008).exp();
            let big = (-(cyc - 0.72).powi(2) / 0.009).exp();
            (small + big).clamp(0.0, 1.0)
        }
        "digital" => {
            let cyc = (p * 2.0).fract();
            if cyc < 0.5 { 1.0 } else { 0.0 }
        }
        "easyease" => smoothstep01(p),
        "jaws" => {
            let cyc = (p * 2.0).fract();
            if cyc < 0.42 {
                1.0
            } else if cyc < 0.56 {
                1.0 - smoothstep01((cyc - 0.42) / 0.14)
            } else if cyc < 0.88 {
                0.0
            } else {
                smoothstep01((cyc - 0.88) / 0.12)
            }
        }
        "lfo" => 0.5 + 0.5 * (TAU * p * 2.0).cos(),
        "lfo_b" => 0.5 - 0.5 * (TAU * p * 2.0).cos(),
        "noise" => {
            let n = 0.34 * (TAU * (p * 11.0 + 0.13)).sin()
                + 0.26 * (TAU * (p * 19.0 + 0.41)).sin()
                + 0.22 * (TAU * (p * 29.0 + 0.77)).sin()
                + 0.18 * (TAU * (p * 43.0 + 0.29)).sin();
            (0.5 + 0.52 * n).clamp(0.0, 1.0)
        }
        "on_off_8_beat" => {
            if p < 0.58 {
                0.0
            } else if p < 0.66 {
                smoothstep01((p - 0.58) / 0.08)
            } else {
                1.0
            }
        }
        "pow_pow" => {
            let cyc = (p * 4.0).fract();
            1.0 - cyc.powf(2.4)
        }
        "pow_pow_2" => {
            let cyc = ((p + 0.125) * 4.0).fract();
            (1.0 - cyc.powf(2.0)).clamp(0.0, 1.0)
        }
        "saw" => 1.0 - (p * 4.0).fract(),
        "tangga_4_step" => ((p * 4.0).floor() / 3.0).clamp(0.0, 1.0),
        "tangga_smooth" => {
            let s = p * 4.0;
            let idx = s.floor().min(3.0);
            let frac = s - idx;
            let step = smoothstep01((frac / 0.35).clamp(0.0, 1.0));
            ((idx + step) / 4.0).clamp(0.0, 1.0)
        }
        "tu_tata_tu_tata" => {
            let cyc = (p * 2.0).fract();
            if cyc < 0.26 {
                exp_decay_beat(cyc / 0.26, 4.0)
            } else if cyc < 0.52 {
                exp_decay_beat((cyc - 0.26) / 0.26, 3.0)
            } else if cyc < 0.72 {
                exp_decay_beat((cyc - 0.52) / 0.20, 4.5)
            } else {
                exp_decay_beat((cyc - 0.72) / 0.28, 3.2)
            }
        }
        "up_n_down" => {
            if p < 0.5 { p * 2.0 } else { (1.0 - p) * 2.0 }
        }
        "wop_wop" => {
            let cyc = (p * 4.0).fract();
            (1.0 - cyc.powf(2.8)).powf(0.75)
        }
        _ => exp_decay_beat(p * 4.0, 3.4),
    }
}

/// Evaluate any Resolume-style curve with strict `f(0.0) == f(1.0)` when `seamless == true`.
pub fn eval_curve(
    curve: &str,
    u: f64,
    attack: f64,
    decay: f64,
    sustain: f64,
    release: f64,
    seamless: bool,
) -> f64 {
    let p = u.rem_euclid(1.0);
    // Notice at exact u == 1.0, rem_euclid wraps to 0.0; compute raw on [0, 1) cleanly.
    let v = eval_curve_raw(curve, p, attack, decay, sustain, release);
    if !seamless {
        return v.clamp(0.0, 1.0);
    }
    let is_monotonic = matches!(
        curve,
        "default" | "easyease" | "on_off_8_beat" | "tangga_4_step" | "tangga_smooth"
    );
    if is_monotonic {
        let tail = (release * 0.35).clamp(0.06, 0.14);
        if p > 1.0 - tail {
            let w = smoothstep01((p - (1.0 - tail)) / tail);
            let v0 = eval_curve_raw(curve, 0.0, attack, decay, sustain, release);
            return (v * (1.0 - w) + v0 * w).clamp(0.0, 1.0);
        }
    }
    v.clamp(0.0, 1.0)
}

/// Apply anchor-based beat-reactive pulse rotations (zero drift) and subtle emission glow
/// directly to every non-sheet part in the scene.
pub fn apply_beat_pulse_to_scene(
    scene: &mut Scene,
    bp: &BeatPulseConfig,
    delay_sys: Option<&DelaySystemConfig>,
    t: f64,
) {
    if !bp.enabled || !bp.targets_kind("base") {
        return;
    }
    let mut non_sheet_indices = Vec::new();
    let mut center_acc = Vec3::ZERO;
    for (idx, p) in scene.parts.iter().enumerate() {
        if !p.mesh.is_sheet {
            non_sheet_indices.push(idx);
            center_acc += mesh_centroid(&p.mesh);
        }
    }
    if non_sheet_indices.is_empty() {
        return;
    }
    let total = non_sheet_indices.len();
    let scene_center = center_acc / (total as f64);
    let mut max_r = 0.05f64;
    for &idx in &non_sheet_indices {
        let c = mesh_centroid(&scene.parts[idx].mesh);
        let d = (c - scene_center).len();
        if d > max_r {
            max_r = d;
        }
    }
    for (slot_i, &pidx) in non_sheet_indices.iter().enumerate() {
        if !bp.targets_index(slot_i + 1) {
            continue;
        }
        let c = mesh_centroid(&scene.parts[pidx].mesh);
        let delay_shift = match delay_sys {
            Some(ds) if ds.enabled && ds.sync_fx => compute_normalized_delay(ds, slot_i, total, c, scene_center, max_r) * ds.duration,
            _ => 0.0,
        };
        let t_eff = if bp.seamless {
            (t - delay_shift).rem_euclid(1.0)
        } else {
            (t - delay_shift).clamp(0.0, 1.0)
        };
        let s = bp.eval_beat_pulse(slot_i, total, c, scene_center, max_r, t_eff);
        let has_rot = s.rot_deg.len_sq() > 1e-8;
        if has_rot {
            let xf = Mat4::translate(c.x, c.y, c.z)
                * Mat4::rot_xyz(s.rot_deg.x, s.rot_deg.y, s.rot_deg.z)
                * Mat4::translate(-c.x, -c.y, -c.z);
            scene.parts[pidx].mesh.transform(xf);
        }
        if s.glow_boost > 0.02 {
            let part = &mut scene.parts[pidx];
            if part.material.emission.len_sq() > 1e-8 {
                part.material.emission = part.material.emission * (1.0 + s.glow_boost * 0.45);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::eval_script_at;

    #[test]
    fn test_beat_pulse_all_curves_seamless_and_bounded() {
        for &name in CURVE_NAMES {
            let v0 = eval_curve(name, 0.0, 0.06, 0.22, 0.35, 0.28, true);
            let v1 = eval_curve(name, 1.0, 0.06, 0.22, 0.35, 0.28, true);
            assert!(
                v0.is_finite() && (0.0..=1.0).contains(&v0),
                "curve {} v0 out of range: {}",
                name,
                v0
            );
            assert!(
                (v0 - v1).abs() < 1e-4,
                "curve {} not seamless: v0={} v1={}",
                name,
                v0,
                v1
            );
            for step in 0..=32 {
                let u = step as f64 / 32.0;
                let v = eval_curve(name, u, 0.06, 0.22, 0.35, 0.28, true);
                assert!(
                    v.is_finite() && (0.0..=1.0).contains(&v),
                    "curve {} at u={} invalid: {}",
                    name,
                    u,
                    v
                );
            }
        }
    }

    #[test]
    fn test_beat_pulse_keyframes_and_variations() {
        let mut bp = BeatPulseConfig::default();
        bp.enabled = true;
        bp.variation = "alternating".into();
        let s0 = bp.eval_beat_pulse(0, 12, Vec3::ZERO, Vec3::ZERO, 1.0, 0.0);
        let s1 = bp.eval_beat_pulse(1, 12, Vec3::ZERO, Vec3::ZERO, 1.0, 0.0);
        assert_eq!(s0.dir_sign, 1.0);
        assert_eq!(s1.dir_sign, -1.0);

        // Recorded keyframes loop seamlessly
        bp.source = "keyframes".into();
        bp.keyframes = vec![0.05, 0.3, 0.65, 0.92];
        let k0 = bp.eval_beat_pulse(0, 4, Vec3::ZERO, Vec3::ZERO, 1.0, 0.0);
        let k1 = bp.eval_beat_pulse(0, 4, Vec3::ZERO, Vec3::ZERO, 1.0, 1.0);
        assert!((k0.env - k1.env).abs() < 1e-5);
        assert!((k0.rot_deg - k1.rot_deg).len() < 1e-5);

        // Scene application produces identical geometry at t=0 and t=1
        bp.source = "sequence".into();
        bp.curve = "4_to_the_floor".into();
        let script = r#"part a = box(0.2, 0.2, 0.05) | move(0.2, 0, 0.05)
part b = box(0.2, 0.2, 0.05) | move(-0.2, 0, 0.05)"#;
        let mut sc0 = eval_script_at(script, None, 0.0, 0, 0.0).unwrap();
        let mut sc1 = eval_script_at(script, None, 0.0, 0, 0.0).unwrap();
        apply_beat_pulse_to_scene(&mut sc0, &bp, None, 0.0);
        apply_beat_pulse_to_scene(&mut sc1, &bp, None, 1.0);
        let va0 = sc0.parts[0].mesh.verts[0];
        let va1 = sc1.parts[0].mesh.verts[0];
        assert!((va0 - va1).len() < 1e-5, "beat pulse scene mismatch at t=0 vs t=1");
    }

    #[test]
    fn test_beat_pulse_bpm_and_cloner_targeting() {
        let mut bp = BeatPulseConfig::default();
        bp.enabled = true;
        bp.use_bpm = true;
        bp.bpm = 120.0;
        bp.bpm_beats = 4.0;
        bp.duration_sec = 4.0;
        bp.pulse_speed = 1.0;
        assert!((bp.effective_cycles() - 2.0).abs() < 1e-9);
        bp.bpm = 180.0;
        assert!((bp.effective_cycles() - 3.0).abs() < 1e-9);
        bp.bpm_beats = 2.0;
        assert!((bp.effective_cycles() - 6.0).abs() < 1e-9);

        bp.target_mode = "cloner".into();
        assert!(bp.targets_kind("cloner"));
        assert!(!bp.targets_kind("echo"));
        assert!(!bp.targets_kind("base"));

        bp.target_mode = "custom".into();
        bp.react_base = false;
        bp.react_cloner = true;
        bp.react_echo = false;
        assert!(bp.targets_kind("cloner"));
        assert!(!bp.targets_kind("base"));
        assert!(!bp.targets_kind("echo"));

        bp.cloner_indices = vec![1, 3];
        assert!(bp.targets_index(1));
        assert!(!bp.targets_index(2));
        assert!(bp.targets_index(3));

        // Base scene skips untargeted parts
        bp.target_mode = "base".into();
        bp.react_base = true;
        bp.curve = "4_to_the_floor".into();
        bp.rotation_amount = 35.0;
        let script = r#"part a = box(0.2, 0.2, 0.05) | move(0.2, 0, 0.05)
part b = box(0.2, 0.2, 0.05) | move(-0.2, 0, 0.05)"#;
        let orig = eval_script_at(script, None, 0.0, 0, 0.0).unwrap();
        let mut pulsed = orig.clone();
        apply_beat_pulse_to_scene(&mut pulsed, &bp, None, 0.0);
        // part 1 (index 0, 1-based #1) moved; part 2 (index 1, 1-based #2) untouched
        assert!((pulsed.parts[0].mesh.verts[0] - orig.parts[0].mesh.verts[0]).len() > 1e-3);
        assert!((pulsed.parts[1].mesh.verts[0] - orig.parts[1].mesh.verts[0]).len() < 1e-8);
    }
}
