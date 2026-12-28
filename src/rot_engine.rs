use crate::gears::mesh_centroid;
use crate::json::Json;
use crate::math::{Mat4, Vec3, TAU};
use crate::mesh::Mesh;
use crate::scene::Scene;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FormulaType {
    SineHarmonic,
    CosineWave,
    ContinuousSpin,
    HarmonicBlend,
    RadialRipple,
    NeighborCoupled,
}

impl FormulaType {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "cosine" | "cosine_wave" | "cos" => Self::CosineWave,
            "continuous" | "continuous_spin" | "spin" => Self::ContinuousSpin,
            "harmonic" | "harmonic_blend" | "blend" => Self::HarmonicBlend,
            "radial" | "radial_ripple" | "ripple" => Self::RadialRipple,
            "neighbor" | "neighbor_coupled" | "coupled" => Self::NeighborCoupled,
            _ => Self::SineHarmonic,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SineHarmonic => "sine_harmonic",
            Self::CosineWave => "cosine_wave",
            Self::ContinuousSpin => "continuous_spin",
            Self::HarmonicBlend => "harmonic_blend",
            Self::RadialRipple => "radial_ripple",
            Self::NeighborCoupled => "neighbor_coupled",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::SineHarmonic => "Sine",
            Self::CosineWave => "Cosine",
            Self::ContinuousSpin => "Spin",
            Self::HarmonicBlend => "Blend",
            Self::RadialRipple => "Ripple",
            Self::NeighborCoupled => "Coupled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnchorPattern {
    SeededHarmonic,
    Grouped,
    Sequential,
    Radial,
    Alternating,
}

impl AnchorPattern {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "grouped" | "group" => Self::Grouped,
            "sequential" | "seq" => Self::Sequential,
            "radial" => Self::Radial,
            "alternating" | "alt" => Self::Alternating,
            _ => Self::SeededHarmonic,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SeededHarmonic => "seeded_harmonic",
            Self::Grouped => "grouped",
            Self::Sequential => "sequential",
            Self::Radial => "radial",
            Self::Alternating => "alternating",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EasingCurve {
    Smoothstep,
    SineEase,
    Linear,
    EaseInOut,
}

impl EasingCurve {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "sine" | "sine_ease" => Self::SineEase,
            "linear" => Self::Linear,
            "ease_in_out" | "easeinout" | "cubic" => Self::EaseInOut,
            _ => Self::Smoothstep,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Smoothstep => "smoothstep",
            Self::SineEase => "sine_ease",
            Self::Linear => "linear",
            Self::EaseInOut => "ease_in_out",
        }
    }

    pub fn apply(&self, u: f64) -> f64 {
        let p = u.clamp(0.0, 1.0);
        match self {
            // Periodic smooth easing with zero boundary velocity/jerk difference (u - sin(2πu)/2π)
            Self::Smoothstep => p - (TAU * p).sin() / TAU,
            Self::SineEase => p - 0.45 * (TAU * p).sin() / TAU,
            Self::Linear => p,
            Self::EaseInOut => p * p * (3.0 - 2.0 * p),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnchorScope {
    Auto,
    Parts,
    Triangles,
}

impl AnchorScope {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "parts" | "part" | "parts12" => Self::Parts,
            "triangles" | "triangle" | "tris" => Self::Triangles,
            _ => Self::Auto,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Parts => "parts",
            Self::Triangles => "triangles",
        }
    }
}

/// Precision Anchor-Based Rotation Controller & Formula-Based Procedural Parameters.
#[derive(Debug, Clone)]
pub struct PrecisionRotationConfig {
    pub enabled: bool,
    pub name: String,
    // Speed & timing
    pub speed_unit: String, // "rpm" | "deg_per_sec"
    pub rpm: f64,           // 1 RPM = 6 deg/sec
    pub deg_per_sec: f64,
    pub duration_sec: f64,
    pub loop_duration_sec: f64,
    pub fps: f64,
    // Axes & direction
    pub en_x: bool,
    pub en_y: bool,
    pub en_z: bool,
    pub x_deg: f64,
    pub y_deg: f64,
    pub z_deg: f64,
    pub direction: f64, // +1.0 CW, -1.0 CCW
    pub start_angle_deg: f64,
    pub intensity: f64,
    // Anchor & formula parameters
    pub scope: AnchorScope,
    pub pivot_offset: Vec3,
    pub formula: FormulaType,
    pub pattern: AnchorPattern,
    pub easing: EasingCurve,
    pub frequency: f64,
    pub phase_offset: f64,
    pub phase_variation: f64,
    pub tri_speed_spread: f64,
    pub neighbor_coupling: f64,
    pub selection_pct: f64,
    pub seed: u64,
    pub seamless: bool,
}

impl Default for PrecisionRotationConfig {
    fn default() -> Self {
        let rpm = 15.0; // 15 RPM = 90 deg/s => 360 deg in 4.0s = 120 frames @ 30fps
        Self {
            enabled: false,
            name: "Precision Anchor".into(),
            speed_unit: "rpm".into(),
            rpm,
            deg_per_sec: rpm * 6.0,
            duration_sec: 4.0,
            loop_duration_sec: 4.0,
            fps: 30.0,
            en_x: false,
            en_y: false,
            en_z: true,
            x_deg: 0.0,
            y_deg: 0.0,
            z_deg: 360.0,
            direction: 1.0,
            start_angle_deg: 0.0,
            intensity: 1.0,
            scope: AnchorScope::Auto,
            pivot_offset: Vec3::ZERO,
            formula: FormulaType::SineHarmonic,
            pattern: AnchorPattern::SeededHarmonic,
            easing: EasingCurve::Smoothstep,
            frequency: 1.0,
            phase_offset: 0.0,
            phase_variation: 0.5,
            tri_speed_spread: 0.35,
            neighbor_coupling: 0.5,
            selection_pct: 1.0,
            seed: 42,
            seamless: true,
        }
    }
}

impl PrecisionRotationConfig {
    pub fn is_active(&self) -> bool {
        self.enabled
            && self.intensity.abs() > 1e-6
            && (self.en_x || self.en_y || self.en_z)
            && (self.x_deg.abs() > 1e-6 || self.y_deg.abs() > 1e-6 || self.z_deg.abs() > 1e-6)
    }

    /// Automatically calculate total render frame count from animation duration and FPS.
    pub fn total_frames(&self) -> usize {
        (self.duration_sec.max(0.05) * self.fps.max(1.0)).round().max(1.0) as usize
    }

    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("name").and_then(|v| v.as_str()) { c.name = s.to_string(); }
        if let Some(s) = j.get("speed_unit").and_then(|v| v.as_str()) { c.speed_unit = s.to_lowercase(); }
        let mut got_rpm = false;
        if let Some(v) = j.get("rpm").and_then(|v| v.as_f64()) {
            c.rpm = v.clamp(0.0, 600.0);
            c.deg_per_sec = c.rpm * 6.0;
            got_rpm = true;
        }
        if let Some(v) = j.get("deg_per_sec").and_then(|v| v.as_f64()) {
            if !got_rpm || c.speed_unit == "deg_per_sec" {
                c.deg_per_sec = v.clamp(0.0, 3600.0);
                c.rpm = c.deg_per_sec / 6.0;
            }
        }
        if let Some(v) = j.get("duration_sec").or_else(|| j.get("duration")).and_then(|v| v.as_f64()) {
            c.duration_sec = v.clamp(0.1, 300.0);
        }
        if let Some(v) = j.get("loop_duration_sec").and_then(|v| v.as_f64()) {
            c.loop_duration_sec = v.clamp(0.1, 300.0);
        } else {
            c.loop_duration_sec = c.duration_sec;
        }
        if let Some(v) = j.get("fps").and_then(|v| v.as_f64()) {
            c.fps = v.clamp(1.0, 240.0);
        }
        if let Some(b) = j.get("en_x").or_else(|| j.get("enX")).and_then(|v| v.as_bool()) { c.en_x = b; }
        if let Some(b) = j.get("en_y").or_else(|| j.get("enY")).and_then(|v| v.as_bool()) { c.en_y = b; }
        if let Some(b) = j.get("en_z").or_else(|| j.get("enZ")).and_then(|v| v.as_bool()) { c.en_z = b; }
        if let Some(v) = j.get("x_deg").or_else(|| j.get("x")).and_then(|v| v.as_f64()) { c.x_deg = v; }
        if let Some(v) = j.get("y_deg").or_else(|| j.get("y")).and_then(|v| v.as_f64()) { c.y_deg = v; }
        if let Some(v) = j.get("z_deg").or_else(|| j.get("z")).and_then(|v| v.as_f64()) { c.z_deg = v; }
        if let Some(v) = j.get("direction").or_else(|| j.get("dir")).and_then(|v| v.as_f64()) {
            c.direction = if v < 0.0 { -1.0 } else { 1.0 };
        }
        if let Some(v) = j.get("start_angle_deg").or_else(|| j.get("start_angle")).and_then(|v| v.as_f64()) {
            c.start_angle_deg = v;
        }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) { c.intensity = v.clamp(0.0, 3.0); }
        if let Some(s) = j.get("scope").and_then(|v| v.as_str()) { c.scope = AnchorScope::from_str(s); }
        if let Some(arr) = j.get("pivot_offset").and_then(|v| v.as_arr()) {
            if arr.len() == 3 {
                c.pivot_offset = Vec3::new(
                    arr[0].as_f64().unwrap_or(0.0),
                    arr[1].as_f64().unwrap_or(0.0),
                    arr[2].as_f64().unwrap_or(0.0),
                );
            }
        }
        if let Some(s) = j.get("formula").and_then(|v| v.as_str()) { c.formula = FormulaType::from_str(s); }
        if let Some(s) = j.get("pattern").and_then(|v| v.as_str()) { c.pattern = AnchorPattern::from_str(s); }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { c.easing = EasingCurve::from_str(s); }
        if let Some(v) = j.get("frequency").and_then(|v| v.as_f64()) { c.frequency = v.clamp(0.1, 16.0); }
        if let Some(v) = j.get("phase_offset").and_then(|v| v.as_f64()) { c.phase_offset = v; }
        if let Some(v) = j.get("phase_variation").and_then(|v| v.as_f64()) { c.phase_variation = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("tri_speed_spread").and_then(|v| v.as_f64()) { c.tri_speed_spread = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("neighbor_coupling").and_then(|v| v.as_f64()) { c.neighbor_coupling = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("selection_pct").and_then(|v| v.as_f64()) { c.selection_pct = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { c.seed = v; }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("name", self.name.clone().into());
        o.insert("speed_unit", self.speed_unit.clone().into());
        o.insert("rpm", ((self.rpm * 100.0).round() / 100.0).into());
        o.insert("deg_per_sec", ((self.deg_per_sec * 100.0).round() / 100.0).into());
        o.insert("duration_sec", self.duration_sec.into());
        o.insert("loop_duration_sec", self.loop_duration_sec.into());
        o.insert("fps", self.fps.into());
        o.insert("total_frames", self.total_frames().into());
        o.insert("en_x", self.en_x.into());
        o.insert("en_y", self.en_y.into());
        o.insert("en_z", self.en_z.into());
        o.insert("x_deg", self.x_deg.into());
        o.insert("y_deg", self.y_deg.into());
        o.insert("z_deg", self.z_deg.into());
        o.insert("direction", self.direction.into());
        o.insert("start_angle_deg", self.start_angle_deg.into());
        o.insert("intensity", self.intensity.into());
        o.insert("scope", self.scope.as_str().into());
        o.insert("pivot_offset", Json::arr(vec![self.pivot_offset.x.into(), self.pivot_offset.y.into(), self.pivot_offset.z.into()]));
        o.insert("formula", self.formula.as_str().into());
        o.insert("formula_label", self.formula.label().into());
        o.insert("pattern", self.pattern.as_str().into());
        o.insert("easing", self.easing.as_str().into());
        o.insert("frequency", self.frequency.into());
        o.insert("phase_offset", self.phase_offset.into());
        o.insert("phase_variation", self.phase_variation.into());
        o.insert("tri_speed_spread", self.tri_speed_spread.into());
        o.insert("neighbor_coupling", self.neighbor_coupling.into());
        o.insert("selection_pct", self.selection_pct.into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("seamless", self.seamless.into());
        o
    }

    /// Deterministic closed-form per-anchor Euler rotation (degrees) evaluated strictly
    /// relative to the original rest anchor at normalized loop time `t` in [0, 1].
    /// Guarantees mathematical seamlessness (`R(t=0) == R(t=1)`) when `self.seamless == true`.
    pub fn evaluate_anchor_deg(
        &self,
        idx: usize,
        total: usize,
        anchor: Vec3,
        scene_center: Vec3,
        scene_radius: f64,
        t: f64,
    ) -> Vec3 {
        if !self.enabled || self.intensity.abs() < 1e-6 {
            return Vec3::ZERO;
        }
        // Deterministic seeded selection percentage
        if self.selection_pct < 0.999 && hash_u(idx, self.seed.wrapping_add(17)) > self.selection_pct {
            return Vec3::ZERO;
        }

        let n = total.max(1) as f64;
        let rel = anchor - scene_center;
        let r_norm = (rel.len() / scene_radius.max(0.05)).clamp(0.0, 2.0);
        let polar = (rel.y.atan2(rel.x) / TAU).rem_euclid(1.0);

        let h_phase = hash_u(idx, self.seed.wrapping_add(1));
        let h_spd = hash_u(idx, self.seed.wrapping_add(2));
        let h_amp = hash_u(idx, self.seed.wrapping_add(3));

        // Neighbor-coordinated phase offset derived strictly from pattern + anchor geometry
        let pattern_phase = match self.pattern {
            AnchorPattern::Grouped => 0.0,
            AnchorPattern::Sequential => (idx as f64) / n,
            AnchorPattern::Radial => r_norm * 0.65,
            AnchorPattern::Alternating => if idx % 2 == 0 { 0.0 } else { 0.5 },
            AnchorPattern::SeededHarmonic => 0.5 * h_phase + 0.35 * polar + 0.15 * (idx as f64 / n),
        };
        let phase = self.phase_offset + pattern_phase * self.phase_variation;

        let dir_sign = if self.pattern == AnchorPattern::Alternating && idx % 2 == 1 {
            -self.direction
        } else {
            self.direction
        };

        // Per-triangle integer harmonic multiplier when seamless=true (exact loop closure!)
        let base_freq = if self.seamless {
            self.frequency.round().max(1.0)
        } else {
            self.frequency.max(0.1)
        };
        let freq_i = if self.seamless {
            let spread = (h_spd * self.tri_speed_spread * 2.0).round();
            (base_freq + spread).max(1.0)
        } else {
            (base_freq * (1.0 + (h_spd * 2.0 - 1.0) * 0.5 * self.tri_speed_spread)).max(0.1)
        };

        let amp_w = 1.0 + (h_amp * 2.0 - 1.0) * 0.25 * self.phase_variation;
        let loop_ratio = if self.seamless {
            1.0
        } else {
            (self.duration_sec / self.loop_duration_sec.max(0.1)).max(0.01)
        };
        let u = (t * loop_ratio).rem_euclid(1.0);
        let ue = self.easing.apply(u);

        let theta = TAU * (freq_i * ue + phase);
        let theta0 = TAU * phase;

        let scalar = match self.formula {
            FormulaType::SineHarmonic => (theta.sin() - theta0.sin()) * amp_w,
            FormulaType::CosineWave => (theta.cos() - theta0.cos()) * amp_w,
            FormulaType::ContinuousSpin => {
                // Use smooth periodic velocity easing so t=0 and t=1 match exact integer revolutions
                let full_u = self.easing.apply(u);
                if self.seamless {
                    // Caller's axis degrees are snapped to exact integer multiples of 360° below
                    full_u * freq_i
                } else {
                    (t * self.duration_sec / self.loop_duration_sec.max(0.1)) * freq_i
                }
            }
            FormulaType::HarmonicBlend => {
                let w = 0.65 * theta.sin() + 0.35 * (2.0 * theta).sin();
                let w0 = 0.65 * theta0.sin() + 0.35 * (2.0 * theta0).sin();
                (w - w0) * amp_w
            }
            FormulaType::RadialRipple => {
                let rip = TAU * (freq_i * ue - r_norm + phase);
                let rip0 = TAU * (-r_norm + phase);
                (rip.sin() - rip0.sin()) * amp_w
            }
            FormulaType::NeighborCoupled => {
                let prev_ph = (((idx.wrapping_sub(1)) % total.max(1)) as f64 / n) * self.phase_variation;
                let w_self = theta.sin() - theta0.sin();
                let th_prev = TAU * (freq_i * ue + self.phase_offset + prev_ph);
                let th_prev0 = TAU * (self.phase_offset + prev_ph);
                let w_prev = -(th_prev.sin() - th_prev0.sin());
                let c = self.neighbor_coupling.clamp(0.0, 1.0);
                ((1.0 - c) * w_self + c * w_prev) * amp_w
            }
        };

        let axis_val = |en: bool, deg: f64| -> f64 {
            if !en || deg.abs() < 1e-6 {
                return 0.0;
            }
            let eff_deg = if self.formula == FormulaType::ContinuousSpin && self.seamless {
                let revs = (deg * self.intensity / 360.0).round();
                let k = if revs.abs() < 1.0 { deg.signum() } else { revs };
                k * 360.0
            } else {
                deg * self.intensity
            };
            self.start_angle_deg + dir_sign * eff_deg * scalar
        };

        Vec3::new(
            axis_val(self.en_x, self.x_deg),
            axis_val(self.en_y, self.y_deg),
            axis_val(self.en_z, self.z_deg),
        )
    }
}

#[derive(Debug, Clone)]
pub struct FormulaVariationGenParams {
    pub count: usize,
    pub seed: u64,
    pub angle_min: f64,
    pub angle_max: f64,
    pub speed_min_rpm: f64,
    pub speed_max_rpm: f64,
    pub phase_variation: f64,
    pub intensity: f64,
    pub selection_pct: f64,
    pub duration_sec: f64,
    pub loop_duration_sec: f64,
    pub fps: f64,
    pub scope: AnchorScope,
    pub seamless: bool,
}

impl Default for FormulaVariationGenParams {
    fn default() -> Self {
        Self {
            count: 6,
            seed: 42,
            angle_min: 45.0,
            angle_max: 360.0,
            speed_min_rpm: 5.0,
            speed_max_rpm: 30.0,
            phase_variation: 0.55,
            intensity: 1.0,
            selection_pct: 1.0,
            duration_sec: 4.0,
            loop_duration_sec: 4.0,
            fps: 30.0,
            scope: AnchorScope::Auto,
            seamless: true,
        }
    }
}

impl FormulaVariationGenParams {
    pub fn from_json(j: &Json) -> Self {
        let mut p = Self::default();
        if let Some(v) = j.get("count").and_then(|v| v.as_u64()) { p.count = (v as usize).clamp(1, 24); }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { p.seed = v; }
        if let Some(v) = j.get("angle_min").and_then(|v| v.as_f64()) { p.angle_min = v; }
        if let Some(v) = j.get("angle_max").and_then(|v| v.as_f64()) { p.angle_max = v.max(p.angle_min); }
        if let Some(v) = j.get("speed_min_rpm").and_then(|v| v.as_f64()) { p.speed_min_rpm = v.clamp(0.5, 300.0); }
        if let Some(v) = j.get("speed_max_rpm").and_then(|v| v.as_f64()) { p.speed_max_rpm = v.clamp(p.speed_min_rpm, 600.0); }
        if let Some(v) = j.get("phase_variation").and_then(|v| v.as_f64()) { p.phase_variation = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) { p.intensity = v.clamp(0.05, 3.0); }
        if let Some(v) = j.get("selection_pct").and_then(|v| v.as_f64()) { p.selection_pct = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("duration_sec").and_then(|v| v.as_f64()) { p.duration_sec = v.clamp(0.2, 120.0); }
        if let Some(v) = j.get("loop_duration_sec").and_then(|v| v.as_f64()) { p.loop_duration_sec = v.clamp(0.2, 120.0); } else { p.loop_duration_sec = p.duration_sec; }
        if let Some(v) = j.get("fps").and_then(|v| v.as_f64()) { p.fps = v.clamp(1.0, 240.0); }
        if let Some(s) = j.get("scope").and_then(|v| v.as_str()) { p.scope = AnchorScope::from_str(s); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { p.seamless = b; }
        p
    }
}

#[inline]
fn hash_u(n: usize, seed: u64) -> f64 {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

/// Deterministically generate unique, mathematically controlled rotational variations.
pub fn generate_formula_variations(params: &FormulaVariationGenParams) -> Vec<PrecisionRotationConfig> {
    let formulas = [
        FormulaType::SineHarmonic,
        FormulaType::RadialRipple,
        FormulaType::ContinuousSpin,
        FormulaType::HarmonicBlend,
        FormulaType::NeighborCoupled,
        FormulaType::CosineWave,
    ];
    let patterns = [
        AnchorPattern::SeededHarmonic,
        AnchorPattern::Radial,
        AnchorPattern::Sequential,
        AnchorPattern::Alternating,
        AnchorPattern::Grouped,
    ];
    let easings = [
        EasingCurve::Smoothstep,
        EasingCurve::SineEase,
        EasingCurve::EaseInOut,
        EasingCurve::Linear,
    ];

    let mut out = Vec::with_capacity(params.count);
    for i in 0..params.count {
        let vseed = params.seed.wrapping_add((i as u64).wrapping_mul(7919) + 1);
        let h0 = hash_u(i, vseed);
        let h1 = hash_u(i + 11, vseed);
        let h2 = hash_u(i + 23, vseed);
        let h3 = hash_u(i + 37, vseed);
        let h4 = hash_u(i + 53, vseed);

        let formula = formulas[(i + (h0 * formulas.len() as f64) as usize) % formulas.len()];
        let pattern = patterns[(i + (h1 * patterns.len() as f64) as usize) % patterns.len()];
        let easing = easings[(i + (h2 * easings.len() as f64) as usize) % easings.len()];

        let rpm = ((params.speed_min_rpm + h3 * (params.speed_max_rpm - params.speed_min_rpm)) * 2.0).round() / 2.0;
        let deg_per_sec = rpm * 6.0;
        let z_raw = params.angle_min + h0 * (params.angle_max - params.angle_min);
        let z_deg = if formula == FormulaType::ContinuousSpin && params.seamless {
            ((z_raw / 360.0).round().max(1.0)) * 360.0
        } else {
            (z_raw / 15.0).round().max(1.0) * 15.0
        };

        let en_x = h1 > 0.42;
        let en_y = h2 > 0.55;
        let x_deg = if en_x {
            if formula == FormulaType::ContinuousSpin && params.seamless {
                360.0
            } else {
                ((params.angle_min * 0.4 + h1 * (params.angle_max * 0.35)) / 15.0).round() * 15.0
            }
        } else {
            0.0
        };
        let y_deg = if en_y {
            if formula == FormulaType::ContinuousSpin && params.seamless {
                360.0
            } else {
                ((params.angle_min * 0.4 + h2 * (params.angle_max * 0.35)) / 15.0).round() * 15.0
            }
        } else {
            0.0
        };
        let direction = if h4 >= 0.5 { 1.0 } else { -1.0 };
        let frequency = if params.seamless {
            let f = (1.0 + (rpm / 15.0).round()).clamp(1.0, 4.0);
            f
        } else {
            (rpm / 15.0).clamp(0.25, 6.0)
        };

        out.push(PrecisionRotationConfig {
            enabled: true,
            name: format!("{} #{:02}", formula.label(), i + 1),
            speed_unit: "rpm".into(),
            rpm,
            deg_per_sec,
            duration_sec: params.duration_sec,
            loop_duration_sec: params.loop_duration_sec,
            fps: params.fps,
            en_x,
            en_y,
            en_z: true,
            x_deg,
            y_deg,
            z_deg,
            direction,
            start_angle_deg: 0.0,
            intensity: params.intensity,
            scope: params.scope,
            pivot_offset: Vec3::ZERO,
            formula,
            pattern,
            easing,
            frequency,
            phase_offset: (h3 * 12.0).round() / 12.0,
            phase_variation: params.phase_variation,
            tri_speed_spread: (h4 * 0.8 * 20.0).round() / 20.0,
            neighbor_coupling: (0.25 + h2 * 0.65 * 20.0).round() / 20.0,
            selection_pct: params.selection_pct,
            seed: vseed,
            seamless: params.seamless,
        });
    }
    out
}

/// Apply precision anchor-based rotation non-destructively from each part or triangle's
/// original geometric centroid (never accumulating errors across frames).
pub fn apply_precision_rotation(scene: &mut Scene, cfg: &PrecisionRotationConfig, t: f64) {
    if !cfg.is_active() {
        return;
    }

    let mut sum = Vec3::ZERO;
    let mut non_sheet_count = 0usize;
    let mut min_p = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max_p = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &scene.parts {
        if p.mesh.is_sheet { continue; }
        sum += mesh_centroid(&p.mesh);
        non_sheet_count += 1;
        let bb = p.mesh.aabb();
        min_p = min_p.min(bb.min);
        max_p = max_p.max(bb.max);
    }
    if non_sheet_count == 0 {
        return;
    }
    let scene_center = sum / (non_sheet_count as f64);
    let scene_radius = ((max_p - min_p).len() * 0.5).max(0.05);

    let use_parts = match cfg.scope {
        AnchorScope::Parts => true,
        AnchorScope::Triangles => false,
        AnchorScope::Auto => non_sheet_count >= 2,
    };

    if use_parts {
        let mut idx = 0usize;
        for part in &mut scene.parts {
            if part.mesh.is_sheet { continue; }
            let centroid = mesh_centroid(&part.mesh);
            let rot_deg = cfg.evaluate_anchor_deg(idx, non_sheet_count, centroid, scene_center, scene_radius, t);
            idx += 1;
            if rot_deg.len_sq() > 1e-12 {
                let anchor = centroid + cfg.pivot_offset;
                let rot_m = Mat4::rot_z(rot_deg.z) * Mat4::rot_y(rot_deg.y) * Mat4::rot_x(rot_deg.x);
                let m = Mat4::translate(anchor.x, anchor.y, anchor.z)
                    * rot_m
                    * Mat4::translate(-anchor.x, -anchor.y, -anchor.z);
                part.mesh.transform(m);
            }
        }
    } else {
        for part in &mut scene.parts {
            if part.mesh.is_sheet { continue; }
            let n_tris = part.mesh.tris.len();
            let mut out_verts = Vec::with_capacity(n_tris * 3);
            let mut out_tris = Vec::with_capacity(n_tris);
            for (ti, &[ia, ib, ic]) in part.mesh.tris.iter().enumerate() {
                let v0 = part.mesh.verts[ia as usize];
                let v1 = part.mesh.verts[ib as usize];
                let v2 = part.mesh.verts[ic as usize];
                let centroid = (v0 + v1 + v2) * (1.0 / 3.0);
                let rot_deg = cfg.evaluate_anchor_deg(ti, n_tris, centroid, scene_center, scene_radius, t);
                let base = out_verts.len() as u32;
                if rot_deg.len_sq() > 1e-12 {
                    let anchor = centroid + cfg.pivot_offset;
                    let rm = Mat4::rot_z(rot_deg.z) * Mat4::rot_y(rot_deg.y) * Mat4::rot_x(rot_deg.x);
                    for v in [v0, v1, v2] {
                        out_verts.push(anchor + rm.transform_dir(v - anchor));
                    }
                } else {
                    out_verts.push(v0);
                    out_verts.push(v1);
                    out_verts.push(v2);
                }
                out_tris.push([base, base + 1, base + 2]);
            }
            part.mesh = Mesh { verts: out_verts, tris: out_tris, is_sheet: false };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precision_rotation_all_formulas_seamless_and_reproducible() {
        let mut cfg = PrecisionRotationConfig::default();
        cfg.enabled = true;
        cfg.rpm = 15.0;
        cfg.deg_per_sec = 90.0;
        cfg.duration_sec = 4.0;
        cfg.fps = 30.0;
        assert_eq!(cfg.total_frames(), 120);
        assert!((cfg.deg_per_sec - cfg.rpm * 6.0).abs() < 1e-9);

        let formulas = [
            FormulaType::SineHarmonic,
            FormulaType::CosineWave,
            FormulaType::ContinuousSpin,
            FormulaType::HarmonicBlend,
            FormulaType::RadialRipple,
            FormulaType::NeighborCoupled,
        ];
        let patterns = [
            AnchorPattern::SeededHarmonic,
            AnchorPattern::Grouped,
            AnchorPattern::Sequential,
            AnchorPattern::Radial,
            AnchorPattern::Alternating,
        ];
        let easings = [
            EasingCurve::Smoothstep,
            EasingCurve::SineEase,
            EasingCurve::Linear,
            EasingCurve::EaseInOut,
        ];

        for &f in &formulas {
            for &p in &patterns {
                for &e in &easings {
                    cfg.formula = f;
                    cfg.pattern = p;
                    cfg.easing = e;
                    let r0 = cfg.evaluate_anchor_deg(3, 12, Vec3::new(0.2, 0.1, 0.0), Vec3::ZERO, 0.35, 0.0);
                    let r1 = cfg.evaluate_anchor_deg(3, 12, Vec3::new(0.2, 0.1, 0.0), Vec3::ZERO, 0.35, 1.0);
                    let dz = ((r1.z - r0.z).to_radians().sin()).abs();
                    assert!(dz < 1e-9, "non-seamless mismatch for {:?}/{:?}/{:?}: r0={} r1={}", f, p, e, r0.z, r1.z);
                }
            }
        }

        let gp = FormulaVariationGenParams::default();
        let v1 = generate_formula_variations(&gp);
        let v2 = generate_formula_variations(&gp);
        assert_eq!(v1.len(), 6);
        assert_eq!(v1[0].name, v2[0].name);
        assert_eq!(v1[0].z_deg, v2[0].z_deg);
        assert_eq!(v1[0].rpm, v2[0].rpm);
    }
}
