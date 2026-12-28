use crate::gears::mesh_centroid;
use crate::json::Json;
use crate::math::{Mat4, Vec3, TAU};
use crate::mesh::Mesh;
use crate::scene::{Part, Scene};

/// Deterministic SplitMix64 PRNG for reproducible seeded randomisation.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
        }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn f01(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.f01()
    }

    pub fn choose<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let idx = (self.next_u64() as usize) % items.len();
        &items[idx]
    }
}

#[derive(Debug, Clone)]
pub struct WobbleFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub frequency: f64,
    pub phase: f64,
}

impl Default for WobbleFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.45, speed: 1.0, frequency: 2.0, phase: 0.0 }
    }
}

#[derive(Debug, Clone)]
pub struct EchoKeyframe {
    pub t: f64,
    pub rot_x: f64,
    pub rot_y: f64,
    pub rot_z: f64,
    pub count: usize,
    pub pos_offset: Vec3,
    pub scale_step: f64,
    pub temporal_delay: f64,
    pub opacity_decay: f64,
    pub intensity: f64,
    pub easing: String,
}

impl Default for EchoKeyframe {
    fn default() -> Self {
        Self {
            t: 0.0,
            rot_x: 0.0,
            rot_y: 0.0,
            rot_z: 12.0,
            count: 6,
            pos_offset: Vec3::new(0.0, 0.0, -0.025),
            scale_step: 0.90,
            temporal_delay: 0.03,
            opacity_decay: 0.78,
            intensity: 1.0,
            easing: "smoothstep".into(),
        }
    }
}

impl EchoKeyframe {
    pub fn from_json(j: &Json) -> Self {
        let mut k = Self::default();
        if let Some(v) = j.get("t").and_then(|v| v.as_f64()) { k.t = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("rot_x").and_then(|v| v.as_f64()) { k.rot_x = v; }
        if let Some(v) = j.get("rot_y").and_then(|v| v.as_f64()) { k.rot_y = v; }
        if let Some(v) = j.get("rot_z").and_then(|v| v.as_f64()) { k.rot_z = v; }
        if let Some(v) = j.get("count").and_then(|v| v.as_u64()) { k.count = (v as usize).clamp(1, 20); }
        if let Some(arr) = j.get("pos_offset").and_then(|v| v.as_arr()) {
            if arr.len() >= 3 {
                k.pos_offset = Vec3::new(
                    arr[0].as_f64().unwrap_or(0.0),
                    arr[1].as_f64().unwrap_or(0.0),
                    arr[2].as_f64().unwrap_or(-0.025),
                );
            }
        }
        if let Some(v) = j.get("scale_step").and_then(|v| v.as_f64()) { k.scale_step = v.clamp(0.5, 1.35); }
        if let Some(v) = j.get("temporal_delay").and_then(|v| v.as_f64()) { k.temporal_delay = v.clamp(0.0, 0.25); }
        if let Some(v) = j.get("opacity_decay").and_then(|v| v.as_f64()) { k.opacity_decay = v.clamp(0.2, 1.0); }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) { k.intensity = v.clamp(0.0, 2.5); }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { k.easing = s.to_lowercase(); }
        k
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("t", self.t.into());
        o.insert("rot_x", self.rot_x.into());
        o.insert("rot_y", self.rot_y.into());
        o.insert("rot_z", self.rot_z.into());
        o.insert("count", self.count.into());
        o.insert("pos_offset", Json::arr(vec![self.pos_offset.x.into(), self.pos_offset.y.into(), self.pos_offset.z.into()]));
        o.insert("scale_step", self.scale_step.into());
        o.insert("temporal_delay", self.temporal_delay.into());
        o.insert("opacity_decay", self.opacity_decay.into());
        o.insert("intensity", self.intensity.into());
        o.insert("easing", self.easing.clone().into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct EchoFx {
    pub enabled: bool,
    pub count: usize,
    pub rot_step_deg: Vec3,
    pub scale_step: f64,
    pub z_spacing: f64,
    pub radial_spacing: f64,
    pub opacity_decay: f64,
    // Upgraded Timeline-Driven Echo Controls
    pub direction_mode: String, // linear | radial | spiral | circular | custom
    pub pos_offset: Vec3,
    pub rot_speed: f64,
    pub rot_direction: f64, // +1.0 or -1.0
    pub phase_offset: f64,
    pub temporal_delay: f64,
    pub color_shift: f64,
    pub cloner_interact: bool,
    pub keyframes: Vec<EchoKeyframe>,
}

impl Default for EchoFx {
    fn default() -> Self {
        Self {
            enabled: false,
            count: 6,
            rot_step_deg: Vec3::new(0.0, 0.0, 12.0),
            scale_step: 0.90,
            z_spacing: -0.025,
            radial_spacing: 0.0,
            opacity_decay: 0.78,
            direction_mode: "linear".into(),
            pos_offset: Vec3::new(0.0, 0.0, -0.025),
            rot_speed: 1.0,
            rot_direction: 1.0,
            phase_offset: 0.0,
            temporal_delay: 0.03,
            color_shift: 0.15,
            cloner_interact: true,
            keyframes: Vec::new(),
        }
    }
}

impl EchoFx {
    /// Evaluate keyframed + animated Echo parameters at loop time `t` (seamless when `seamless == true`).
    pub fn eval_at(&self, t: f64, seamless: bool) -> (usize, Vec3, Vec3, f64, f64, f64) {
        if self.keyframes.is_empty() {
            let pos = Vec3::new(self.pos_offset.x, self.pos_offset.y, if self.pos_offset.z.abs() > 1e-6 { self.pos_offset.z } else { self.z_spacing });
            return (self.count, self.rot_step_deg, pos, self.scale_step, self.opacity_decay, self.temporal_delay);
        }
        let u = if seamless { t.rem_euclid(1.0) } else { t.clamp(0.0, 1.0) };
        let mut sorted = self.keyframes.clone();
        sorted.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();
        if n == 1 {
            let k = &sorted[0];
            return (k.count, Vec3::new(k.rot_x, k.rot_y, k.rot_z), k.pos_offset, k.scale_step, k.opacity_decay, k.temporal_delay);
        }
        let (a, b, raw_f) = if u <= sorted[0].t {
            if seamless {
                let prev = &sorted[n - 1];
                let next = &sorted[0];
                let span = ((1.0 - prev.t) + next.t).max(1e-6);
                (prev, next, (((1.0 - prev.t) + u) / span).clamp(0.0, 1.0))
            } else {
                (&sorted[0], &sorted[0], 0.0)
            }
        } else if u >= sorted[n - 1].t {
            if seamless {
                let prev = &sorted[n - 1];
                let next = &sorted[0];
                let span = ((1.0 - prev.t) + next.t).max(1e-6);
                (prev, next, ((u - prev.t) / span).clamp(0.0, 1.0))
            } else {
                (&sorted[n - 1], &sorted[n - 1], 0.0)
            }
        } else {
            let mut idx = 0;
            for i in 0..(n - 1) {
                if u >= sorted[i].t && u <= sorted[i + 1].t {
                    idx = i;
                    break;
                }
            }
            let prev = &sorted[idx];
            let next = &sorted[idx + 1];
            (prev, next, ((u - prev.t) / (next.t - prev.t).max(1e-6)).clamp(0.0, 1.0))
        };
        let f = crate::delay::apply_delay_easing(raw_f, &a.easing);
        let lerp = |x: f64, y: f64| x + (y - x) * f;
        let cnt = lerp(a.count as f64, b.count as f64).round().clamp(1.0, 20.0) as usize;
        let rot = Vec3::new(lerp(a.rot_x, b.rot_x), lerp(a.rot_y, b.rot_y), lerp(a.rot_z, b.rot_z));
        let pos = a.pos_offset.lerp(b.pos_offset, f);
        (cnt, rot, pos, lerp(a.scale_step, b.scale_step), lerp(a.opacity_decay, b.opacity_decay), lerp(a.temporal_delay, b.temporal_delay))
    }
}

#[derive(Debug, Clone)]
pub struct ClonerFx {
    pub enabled: bool,
    pub mode: String, // radial | linear | circular | grid
    pub count: usize,
    pub radius: f64,
    pub spacing: f64,
    pub rot_offset_deg: f64,
    pub scale: f64,
}

impl Default for ClonerFx {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "radial".into(),
            count: 4,
            radius: 0.18,
            spacing: 0.16,
            rot_offset_deg: 30.0,
            scale: 0.72,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TwistFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub axis: String, // x | y | z
    pub angle_deg: f64,
}

impl Default for TwistFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.65, speed: 1.0, axis: "z".into(), angle_deg: 90.0 }
    }
}

#[derive(Debug, Clone)]
pub struct WaveFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub mode: String, // radial | linear | spiral
    pub wavelength: f64,
    pub amplitude: f64,
}

impl Default for WaveFx {
    fn default() -> Self {
        Self {
            enabled: false,
            intensity: 0.65,
            speed: 1.0,
            mode: "radial".into(),
            wavelength: 4.0,
            amplitude: 0.045,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DisplacementFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub scale: f64,
    pub amplitude: f64,
}

impl Default for DisplacementFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.55, speed: 1.0, scale: 6.0, amplitude: 0.025 }
    }
}

#[derive(Debug, Clone)]
pub struct ExplodeFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub spacing: f64,
    pub spin_deg: f64,
}

impl Default for ExplodeFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.65, speed: 1.0, spacing: 0.09, spin_deg: 90.0 }
    }
}

#[derive(Debug, Clone)]
pub struct PulseFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub scale_amp: f64,
    pub rot_amp: f64,
    pub glow_amp: f64,
}

impl Default for PulseFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.70, speed: 2.0, scale_amp: 0.14, rot_amp: 15.0, glow_amp: 0.8 }
    }
}

#[derive(Debug, Clone)]
pub struct ParticleFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub mode: String, // orbit | burst | drift
    pub count: usize,
    pub spread: f64,
    pub size: f64,
}

impl Default for ParticleFx {
    fn default() -> Self {
        Self {
            enabled: false,
            intensity: 0.85,
            speed: 1.0,
            mode: "orbit".into(),
            count: 160,
            spread: 0.18,
            size: 0.008,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MorphFx {
    pub enabled: bool,
    pub intensity: f64,
    pub speed: f64,
    pub target: String, // sphere | vortex | ring | star
}

impl Default for MorphFx {
    fn default() -> Self {
        Self { enabled: false, intensity: 0.55, speed: 1.0, target: "vortex".into() }
    }
}

#[derive(Debug, Clone)]
pub struct TrailFx {
    pub enabled: bool,
    pub count: usize,
    pub time_step: f64,
    pub rot_lag_deg: f64,
    pub scale_decay: f64,
    pub opacity_decay: f64,
}

impl Default for TrailFx {
    fn default() -> Self {
        Self {
            enabled: false,
            count: 5,
            time_step: 0.035,
            rot_lag_deg: 8.0,
            scale_decay: 0.96,
            opacity_decay: 0.72,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ParticleSystemConfig {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub mode: String, // orbit | burst | drift | vortex | fountain | sacred_ring
    pub count: usize,
    pub emission_rate: f64,
    pub lifetime: f64,
    pub velocity: [f64; 3],
    pub size: f64,
    pub size_variation: f64,
    pub rotation_deg: f64,
    pub angular_velocity: f64,
    pub gravity: f64,
    pub attract_force: f64,
    pub repel_force: f64,
    pub turbulence: f64,
    pub trail_length: usize,
    pub color1: String,
    pub color2: String,
    pub opacity: f64,
    pub anim_delay: f64,
    pub seed: u64,
    pub sync_with_delay: bool,
}

impl Default for ParticleSystemConfig {
    fn default() -> Self {
        Self {
            id: "ps_1".into(),
            name: "Particle System 1".into(),
            enabled: true,
            mode: "orbit".into(),
            count: 160,
            emission_rate: 1.0,
            lifetime: 1.0,
            velocity: [0.0, 0.0, 0.06],
            size: 0.008,
            size_variation: 0.45,
            rotation_deg: 0.0,
            angular_velocity: 180.0,
            gravity: 0.0,
            attract_force: 0.15,
            repel_force: 0.0,
            turbulence: 0.25,
            trail_length: 3,
            color1: "#9b4dff".into(),
            color2: "#ff2247".into(),
            opacity: 0.9,
            anim_delay: 0.0,
            seed: 42,
            sync_with_delay: true,
        }
    }
}

impl ParticleSystemConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut p = Self::default();
        if let Some(s) = j.get("id").and_then(|v| v.as_str()) { p.id = s.to_string(); }
        if let Some(s) = j.get("name").and_then(|v| v.as_str()) { p.name = s.to_string(); }
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { p.enabled = b; }
        if let Some(s) = j.get("mode").and_then(|v| v.as_str()) { p.mode = s.to_lowercase(); }
        if let Some(v) = j.get("count").and_then(|v| v.as_u64()) { p.count = (v as usize).clamp(8, 1000); }
        if let Some(v) = j.get("emission_rate").and_then(|v| v.as_f64()) { p.emission_rate = v.clamp(0.1, 8.0); }
        if let Some(v) = j.get("lifetime").and_then(|v| v.as_f64()) { p.lifetime = v.clamp(0.1, 4.0); }
        if let Some(arr) = j.get("velocity").and_then(|v| v.as_arr()) {
            if arr.len() >= 3 {
                p.velocity = [
                    arr[0].as_f64().unwrap_or(0.0),
                    arr[1].as_f64().unwrap_or(0.0),
                    arr[2].as_f64().unwrap_or(0.0),
                ];
            }
        }
        if let Some(v) = j.get("size").and_then(|v| v.as_f64()) { p.size = v.clamp(0.001, 0.08); }
        if let Some(v) = j.get("size_variation").and_then(|v| v.as_f64()) { p.size_variation = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("rotation_deg").and_then(|v| v.as_f64()) { p.rotation_deg = v; }
        if let Some(v) = j.get("angular_velocity").and_then(|v| v.as_f64()) { p.angular_velocity = v; }
        if let Some(v) = j.get("gravity").and_then(|v| v.as_f64()) { p.gravity = v.clamp(-2.0, 2.0); }
        if let Some(v) = j.get("attract_force").and_then(|v| v.as_f64()) { p.attract_force = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("repel_force").and_then(|v| v.as_f64()) { p.repel_force = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("turbulence").and_then(|v| v.as_f64()) { p.turbulence = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("trail_length").and_then(|v| v.as_u64()) { p.trail_length = (v as usize).clamp(0, 8); }
        if let Some(s) = j.get("color1").and_then(|v| v.as_str()) { p.color1 = s.to_string(); }
        if let Some(s) = j.get("color2").and_then(|v| v.as_str()) { p.color2 = s.to_string(); }
        if let Some(v) = j.get("opacity").and_then(|v| v.as_f64()) { p.opacity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("anim_delay").and_then(|v| v.as_f64()) { p.anim_delay = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { p.seed = v; }
        if let Some(b) = j.get("sync_with_delay").and_then(|v| v.as_bool()) { p.sync_with_delay = b; }
        p
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.clone().into());
        o.insert("name", self.name.clone().into());
        o.insert("enabled", self.enabled.into());
        o.insert("mode", self.mode.clone().into());
        o.insert("count", self.count.into());
        o.insert("emission_rate", self.emission_rate.into());
        o.insert("lifetime", self.lifetime.into());
        o.insert("velocity", Json::arr(vec![self.velocity[0].into(), self.velocity[1].into(), self.velocity[2].into()]));
        o.insert("size", self.size.into());
        o.insert("size_variation", self.size_variation.into());
        o.insert("rotation_deg", self.rotation_deg.into());
        o.insert("angular_velocity", self.angular_velocity.into());
        o.insert("gravity", self.gravity.into());
        o.insert("attract_force", self.attract_force.into());
        o.insert("repel_force", self.repel_force.into());
        o.insert("turbulence", self.turbulence.into());
        o.insert("trail_length", self.trail_length.into());
        o.insert("color1", self.color1.clone().into());
        o.insert("color2", self.color2.clone().into());
        o.insert("opacity", self.opacity.into());
        o.insert("anim_delay", self.anim_delay.into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("sync_with_delay", self.sync_with_delay.into());
        o
    }
}

/// Ordered, stackable effect layer (supports multiple Echoes & procedural modifiers in custom order).
#[derive(Debug, Clone)]
pub struct EffectStackItem {
    pub id: String,
    pub kind: String, // echo | rotation | cloner | scale | displacement | uv_distortion | particles | wave | twist | wobble | pulse | morph | explode
    pub name: String,
    pub enabled: bool,
    pub intensity: f64,
    pub blend_mode: String, // normal | add | multiply | screen
    pub start_t: f64,
    pub end_t: f64,
    pub easing: String,
    pub echo: Option<EchoFx>,
}

impl Default for EffectStackItem {
    fn default() -> Self {
        Self {
            id: "eff_1".into(),
            kind: "echo".into(),
            name: "Echo Layer".into(),
            enabled: true,
            intensity: 1.0,
            blend_mode: "normal".into(),
            start_t: 0.0,
            end_t: 1.0,
            easing: "smoothstep".into(),
            echo: None,
        }
    }
}

impl EffectStackItem {
    pub fn from_json(j: &Json) -> Self {
        let mut e = Self::default();
        if let Some(s) = j.get("id").and_then(|v| v.as_str()) { e.id = s.to_string(); }
        if let Some(s) = j.get("kind").and_then(|v| v.as_str()) { e.kind = s.to_lowercase(); }
        if let Some(s) = j.get("name").and_then(|v| v.as_str()) { e.name = s.to_string(); }
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { e.enabled = b; }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) { e.intensity = v.clamp(0.0, 2.5); }
        if let Some(s) = j.get("blend_mode").and_then(|v| v.as_str()) { e.blend_mode = s.to_lowercase(); }
        if let Some(v) = j.get("start_t").and_then(|v| v.as_f64()) { e.start_t = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("end_t").and_then(|v| v.as_f64()) { e.end_t = v.clamp(0.0, 1.0); }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { e.easing = s.to_lowercase(); }
        if let Some(ej) = j.get("echo") {
            let mut ex = EchoFx::default();
            parse_echo_json(&mut ex, ej);
            e.echo = Some(ex);
        }
        e
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.clone().into());
        o.insert("kind", self.kind.clone().into());
        o.insert("name", self.name.clone().into());
        o.insert("enabled", self.enabled.into());
        o.insert("intensity", self.intensity.into());
        o.insert("blend_mode", self.blend_mode.clone().into());
        o.insert("start_t", self.start_t.into());
        o.insert("end_t", self.end_t.into());
        o.insert("easing", self.easing.clone().into());
        if let Some(ref ex) = self.echo {
            o.insert("echo", echo_to_json(ex));
        }
        o
    }
}

fn parse_echo_json(dst: &mut EchoFx, e: &Json) {
    if let Some(b) = e.get("enabled").and_then(|v| v.as_bool()) { dst.enabled = b; }
    if let Some(v) = e.get("count").and_then(|v| v.as_u64()) { dst.count = (v as usize).clamp(1, 20); }
    if let Some(arr) = e.get("rot_step_deg").and_then(|v| v.as_arr()) {
        if arr.len() == 3 {
            dst.rot_step_deg = Vec3::new(
                arr[0].as_f64().unwrap_or(0.0),
                arr[1].as_f64().unwrap_or(0.0),
                arr[2].as_f64().unwrap_or(12.0),
            );
        }
    }
    if let Some(v) = e.get("scale_step").and_then(|v| v.as_f64()) { dst.scale_step = v.clamp(0.5, 1.35); }
    if let Some(v) = e.get("z_spacing").and_then(|v| v.as_f64()) { dst.z_spacing = v.clamp(-0.3, 0.3); }
    if let Some(v) = e.get("radial_spacing").and_then(|v| v.as_f64()) { dst.radial_spacing = v.clamp(-0.2, 0.2); }
    if let Some(v) = e.get("opacity_decay").and_then(|v| v.as_f64()) { dst.opacity_decay = v.clamp(0.2, 1.0); }
    if let Some(s) = e.get("direction_mode").and_then(|v| v.as_str()) { dst.direction_mode = s.to_lowercase(); }
    if let Some(arr) = e.get("pos_offset").and_then(|v| v.as_arr()) {
        if arr.len() >= 3 {
            dst.pos_offset = Vec3::new(
                arr[0].as_f64().unwrap_or(0.0),
                arr[1].as_f64().unwrap_or(0.0),
                arr[2].as_f64().unwrap_or(dst.z_spacing),
            );
        }
    }
    if let Some(v) = e.get("rot_speed").and_then(|v| v.as_f64()) { dst.rot_speed = v; }
    if let Some(v) = e.get("rot_direction").and_then(|v| v.as_f64()) { dst.rot_direction = if v < 0.0 { -1.0 } else { 1.0 }; }
    if let Some(v) = e.get("phase_offset").and_then(|v| v.as_f64()) { dst.phase_offset = v; }
    if let Some(v) = e.get("temporal_delay").and_then(|v| v.as_f64()) { dst.temporal_delay = v.clamp(0.0, 0.25); }
    if let Some(v) = e.get("color_shift").and_then(|v| v.as_f64()) { dst.color_shift = v.clamp(0.0, 1.0); }
    if let Some(b) = e.get("cloner_interact").and_then(|v| v.as_bool()) { dst.cloner_interact = b; }
    if let Some(arr) = e.get("keyframes").and_then(|v| v.as_arr()) {
        dst.keyframes = arr.iter().map(EchoKeyframe::from_json).collect();
    }
}

fn echo_to_json(e: &EchoFx) -> Json {
    let mut ech = Json::obj();
    ech.insert("enabled", e.enabled.into());
    ech.insert("count", e.count.into());
    ech.insert("rot_step_deg", Json::arr(vec![e.rot_step_deg.x.into(), e.rot_step_deg.y.into(), e.rot_step_deg.z.into()]));
    ech.insert("scale_step", e.scale_step.into());
    ech.insert("z_spacing", e.z_spacing.into());
    ech.insert("radial_spacing", e.radial_spacing.into());
    ech.insert("opacity_decay", e.opacity_decay.into());
    ech.insert("direction_mode", e.direction_mode.clone().into());
    ech.insert("pos_offset", Json::arr(vec![e.pos_offset.x.into(), e.pos_offset.y.into(), e.pos_offset.z.into()]));
    ech.insert("rot_speed", e.rot_speed.into());
    ech.insert("rot_direction", e.rot_direction.into());
    ech.insert("phase_offset", e.phase_offset.into());
    ech.insert("temporal_delay", e.temporal_delay.into());
    ech.insert("color_shift", e.color_shift.into());
    ech.insert("cloner_interact", e.cloner_interact.into());
    ech.insert("keyframes", Json::arr(e.keyframes.iter().map(|k| k.to_json()).collect()));
    ech
}

/// Stackable procedural FX configuration for real-time GPU preview and offline video rendering.
#[derive(Debug, Clone)]
pub struct FxStack {
    pub enabled: bool,
    pub seed: u64,
    pub intensity: f64,
    pub speed: f64,
    pub seamless: bool,
    pub preset_name: String,
    pub wobble: WobbleFx,
    pub echo: EchoFx,
    pub cloner: ClonerFx,
    pub twist: TwistFx,
    pub wave: WaveFx,
    pub displacement: DisplacementFx,
    pub explode: ExplodeFx,
    pub pulse: PulseFx,
    pub particle: ParticleFx,
    pub morph: MorphFx,
    pub trail: TrailFx,
    /// Multi-system particles managed via Add Particle / Remove Particle in Animation Settings
    pub particle_systems: Vec<ParticleSystemConfig>,
    /// Ordered stackable effect layers (supports multiple Echoes & reorderable modifiers)
    pub effect_stack: Vec<EffectStackItem>,
}

impl Default for FxStack {
    fn default() -> Self {
        Self {
            enabled: true,
            seed: 42,
            intensity: 1.0,
            speed: 1.0,
            seamless: true,
            preset_name: "Clean".into(),
            wobble: WobbleFx::default(),
            echo: EchoFx::default(),
            cloner: ClonerFx::default(),
            twist: TwistFx::default(),
            wave: WaveFx::default(),
            displacement: DisplacementFx::default(),
            explode: ExplodeFx::default(),
            pulse: PulseFx::default(),
            particle: ParticleFx::default(),
            morph: MorphFx::default(),
            trail: TrailFx::default(),
            particle_systems: Vec::new(),
            effect_stack: Vec::new(),
        }
    }
}

impl FxStack {
    pub fn has_any_active(&self) -> bool {
        self.enabled
            && self.intensity > 1e-4
            && (self.wobble.enabled
                || self.echo.enabled
                || self.cloner.enabled
                || self.twist.enabled
                || self.wave.enabled
                || self.displacement.enabled
                || self.explode.enabled
                || self.pulse.enabled
                || self.particle.enabled
                || self.morph.enabled
                || self.trail.enabled
                || self.particle_systems.iter().any(|p| p.enabled && p.count > 0)
                || self.effect_stack.iter().any(|e| e.enabled && e.intensity > 1e-4))
    }

    pub fn from_json(j: &Json) -> Self {
        let mut s = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { s.enabled = b; }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { s.seed = v; }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) { s.intensity = v.clamp(0.0, 2.5); }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { s.speed = v.clamp(0.1, 8.0); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { s.seamless = b; }
        if let Some(p) = j.get("preset_name").and_then(|v| v.as_str()) { s.preset_name = p.to_string(); }

        if let Some(w) = j.get("wobble") {
            if let Some(b) = w.get("enabled").and_then(|v| v.as_bool()) { s.wobble.enabled = b; }
            if let Some(v) = w.get("intensity").and_then(|v| v.as_f64()) { s.wobble.intensity = v; }
            if let Some(v) = w.get("speed").and_then(|v| v.as_f64()) { s.wobble.speed = v; }
            if let Some(v) = w.get("frequency").and_then(|v| v.as_f64()) { s.wobble.frequency = v; }
            if let Some(v) = w.get("phase").and_then(|v| v.as_f64()) { s.wobble.phase = v; }
        }
        if let Some(e) = j.get("echo") {
            parse_echo_json(&mut s.echo, e);
        }
        if let Some(c) = j.get("cloner") {
            if let Some(b) = c.get("enabled").and_then(|v| v.as_bool()) { s.cloner.enabled = b; }
            if let Some(v) = c.get("mode").and_then(|v| v.as_str()) { s.cloner.mode = v.to_lowercase(); }
            if let Some(v) = c.get("count").and_then(|v| v.as_u64()) { s.cloner.count = (v as usize).clamp(2, 16); }
            if let Some(v) = c.get("radius").and_then(|v| v.as_f64()) { s.cloner.radius = v; }
            if let Some(v) = c.get("spacing").and_then(|v| v.as_f64()) { s.cloner.spacing = v; }
            if let Some(v) = c.get("rot_offset_deg").and_then(|v| v.as_f64()) { s.cloner.rot_offset_deg = v; }
            if let Some(v) = c.get("scale").and_then(|v| v.as_f64()) { s.cloner.scale = v.clamp(0.15, 2.0); }
        }
        if let Some(tw) = j.get("twist") {
            if let Some(b) = tw.get("enabled").and_then(|v| v.as_bool()) { s.twist.enabled = b; }
            if let Some(v) = tw.get("intensity").and_then(|v| v.as_f64()) { s.twist.intensity = v; }
            if let Some(v) = tw.get("speed").and_then(|v| v.as_f64()) { s.twist.speed = v; }
            if let Some(v) = tw.get("axis").and_then(|v| v.as_str()) { s.twist.axis = v.to_lowercase(); }
            if let Some(v) = tw.get("angle_deg").and_then(|v| v.as_f64()) { s.twist.angle_deg = v; }
        }
        if let Some(wv) = j.get("wave") {
            if let Some(b) = wv.get("enabled").and_then(|v| v.as_bool()) { s.wave.enabled = b; }
            if let Some(v) = wv.get("intensity").and_then(|v| v.as_f64()) { s.wave.intensity = v; }
            if let Some(v) = wv.get("speed").and_then(|v| v.as_f64()) { s.wave.speed = v; }
            if let Some(v) = wv.get("mode").and_then(|v| v.as_str()) { s.wave.mode = v.to_lowercase(); }
            if let Some(v) = wv.get("wavelength").and_then(|v| v.as_f64()) { s.wave.wavelength = v; }
            if let Some(v) = wv.get("amplitude").and_then(|v| v.as_f64()) { s.wave.amplitude = v; }
        }
        if let Some(dp) = j.get("displacement") {
            if let Some(b) = dp.get("enabled").and_then(|v| v.as_bool()) { s.displacement.enabled = b; }
            if let Some(v) = dp.get("intensity").and_then(|v| v.as_f64()) { s.displacement.intensity = v; }
            if let Some(v) = dp.get("speed").and_then(|v| v.as_f64()) { s.displacement.speed = v; }
            if let Some(v) = dp.get("scale").and_then(|v| v.as_f64()) { s.displacement.scale = v; }
            if let Some(v) = dp.get("amplitude").and_then(|v| v.as_f64()) { s.displacement.amplitude = v; }
        }
        if let Some(ex) = j.get("explode") {
            if let Some(b) = ex.get("enabled").and_then(|v| v.as_bool()) { s.explode.enabled = b; }
            if let Some(v) = ex.get("intensity").and_then(|v| v.as_f64()) { s.explode.intensity = v; }
            if let Some(v) = ex.get("speed").and_then(|v| v.as_f64()) { s.explode.speed = v; }
            if let Some(v) = ex.get("spacing").and_then(|v| v.as_f64()) { s.explode.spacing = v; }
            if let Some(v) = ex.get("spin_deg").and_then(|v| v.as_f64()) { s.explode.spin_deg = v; }
        }
        if let Some(pl) = j.get("pulse") {
            if let Some(b) = pl.get("enabled").and_then(|v| v.as_bool()) { s.pulse.enabled = b; }
            if let Some(v) = pl.get("intensity").and_then(|v| v.as_f64()) { s.pulse.intensity = v; }
            if let Some(v) = pl.get("speed").and_then(|v| v.as_f64()) { s.pulse.speed = v; }
            if let Some(v) = pl.get("scale_amp").and_then(|v| v.as_f64()) { s.pulse.scale_amp = v; }
            if let Some(v) = pl.get("rot_amp").and_then(|v| v.as_f64()) { s.pulse.rot_amp = v; }
            if let Some(v) = pl.get("glow_amp").and_then(|v| v.as_f64()) { s.pulse.glow_amp = v; }
        }
        if let Some(pt) = j.get("particle") {
            if let Some(b) = pt.get("enabled").and_then(|v| v.as_bool()) { s.particle.enabled = b; }
            if let Some(v) = pt.get("intensity").and_then(|v| v.as_f64()) { s.particle.intensity = v; }
            if let Some(v) = pt.get("speed").and_then(|v| v.as_f64()) { s.particle.speed = v; }
            if let Some(v) = pt.get("mode").and_then(|v| v.as_str()) { s.particle.mode = v.to_lowercase(); }
            if let Some(v) = pt.get("count").and_then(|v| v.as_u64()) { s.particle.count = (v as usize).clamp(12, 600); }
            if let Some(v) = pt.get("spread").and_then(|v| v.as_f64()) { s.particle.spread = v.clamp(0.01, 1.5); }
            if let Some(v) = pt.get("size").and_then(|v| v.as_f64()) { s.particle.size = v.clamp(0.001, 0.06); }
        }
        if let Some(mp) = j.get("morph") {
            if let Some(b) = mp.get("enabled").and_then(|v| v.as_bool()) { s.morph.enabled = b; }
            if let Some(v) = mp.get("intensity").and_then(|v| v.as_f64()) { s.morph.intensity = v; }
            if let Some(v) = mp.get("speed").and_then(|v| v.as_f64()) { s.morph.speed = v; }
            if let Some(v) = mp.get("target").and_then(|v| v.as_str()) { s.morph.target = v.to_lowercase(); }
        }
        if let Some(tr) = j.get("trail") {
            if let Some(b) = tr.get("enabled").and_then(|v| v.as_bool()) { s.trail.enabled = b; }
            if let Some(v) = tr.get("count").and_then(|v| v.as_u64()) { s.trail.count = (v as usize).clamp(1, 12); }
            if let Some(v) = tr.get("time_step").and_then(|v| v.as_f64()) { s.trail.time_step = v.clamp(0.005, 0.2); }
            if let Some(v) = tr.get("rot_lag_deg").and_then(|v| v.as_f64()) { s.trail.rot_lag_deg = v; }
            if let Some(v) = tr.get("scale_decay").and_then(|v| v.as_f64()) { s.trail.scale_decay = v.clamp(0.6, 1.05); }
            if let Some(v) = tr.get("opacity_decay").and_then(|v| v.as_f64()) { s.trail.opacity_decay = v.clamp(0.2, 0.98); }
        }
        if let Some(arr) = j.get("particle_systems").and_then(|v| v.as_arr()) {
            s.particle_systems = arr.iter().take(8).map(ParticleSystemConfig::from_json).collect();
        }
        if let Some(arr) = j.get("effect_stack").and_then(|v| v.as_arr()) {
            s.effect_stack = arr.iter().take(12).map(EffectStackItem::from_json).collect();
        }
        s
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("intensity", self.intensity.into());
        o.insert("speed", self.speed.into());
        o.insert("seamless", self.seamless.into());
        o.insert("preset_name", self.preset_name.clone().into());

        let mut wob = Json::obj();
        wob.insert("enabled", self.wobble.enabled.into());
        wob.insert("intensity", self.wobble.intensity.into());
        wob.insert("speed", self.wobble.speed.into());
        wob.insert("frequency", self.wobble.frequency.into());
        wob.insert("phase", self.wobble.phase.into());
        o.insert("wobble", wob);

        o.insert("echo", echo_to_json(&self.echo));
        o.insert("particle_systems", Json::arr(self.particle_systems.iter().map(|p| p.to_json()).collect()));
        o.insert("effect_stack", Json::arr(self.effect_stack.iter().map(|e| e.to_json()).collect()));

        let mut clo = Json::obj();
        clo.insert("enabled", self.cloner.enabled.into());
        clo.insert("mode", self.cloner.mode.clone().into());
        clo.insert("count", self.cloner.count.into());
        clo.insert("radius", self.cloner.radius.into());
        clo.insert("spacing", self.cloner.spacing.into());
        clo.insert("rot_offset_deg", self.cloner.rot_offset_deg.into());
        clo.insert("scale", self.cloner.scale.into());
        o.insert("cloner", clo);

        let mut tw = Json::obj();
        tw.insert("enabled", self.twist.enabled.into());
        tw.insert("intensity", self.twist.intensity.into());
        tw.insert("speed", self.twist.speed.into());
        tw.insert("axis", self.twist.axis.clone().into());
        tw.insert("angle_deg", self.twist.angle_deg.into());
        o.insert("twist", tw);

        let mut wv = Json::obj();
        wv.insert("enabled", self.wave.enabled.into());
        wv.insert("intensity", self.wave.intensity.into());
        wv.insert("speed", self.wave.speed.into());
        wv.insert("mode", self.wave.mode.clone().into());
        wv.insert("wavelength", self.wave.wavelength.into());
        wv.insert("amplitude", self.wave.amplitude.into());
        o.insert("wave", wv);

        let mut dp = Json::obj();
        dp.insert("enabled", self.displacement.enabled.into());
        dp.insert("intensity", self.displacement.intensity.into());
        dp.insert("speed", self.displacement.speed.into());
        dp.insert("scale", self.displacement.scale.into());
        dp.insert("amplitude", self.displacement.amplitude.into());
        o.insert("displacement", dp);

        let mut ex = Json::obj();
        ex.insert("enabled", self.explode.enabled.into());
        ex.insert("intensity", self.explode.intensity.into());
        ex.insert("speed", self.explode.speed.into());
        ex.insert("spacing", self.explode.spacing.into());
        ex.insert("spin_deg", self.explode.spin_deg.into());
        o.insert("explode", ex);

        let mut pl = Json::obj();
        pl.insert("enabled", self.pulse.enabled.into());
        pl.insert("intensity", self.pulse.intensity.into());
        pl.insert("speed", self.pulse.speed.into());
        pl.insert("scale_amp", self.pulse.scale_amp.into());
        pl.insert("rot_amp", self.pulse.rot_amp.into());
        pl.insert("glow_amp", self.pulse.glow_amp.into());
        o.insert("pulse", pl);

        let mut pt = Json::obj();
        pt.insert("enabled", self.particle.enabled.into());
        pt.insert("intensity", self.particle.intensity.into());
        pt.insert("speed", self.particle.speed.into());
        pt.insert("mode", self.particle.mode.clone().into());
        pt.insert("count", self.particle.count.into());
        pt.insert("spread", self.particle.spread.into());
        pt.insert("size", self.particle.size.into());
        o.insert("particle", pt);

        let mut mp = Json::obj();
        mp.insert("enabled", self.morph.enabled.into());
        mp.insert("intensity", self.morph.intensity.into());
        mp.insert("speed", self.morph.speed.into());
        mp.insert("target", self.morph.target.clone().into());
        o.insert("morph", mp);

        let mut tr = Json::obj();
        tr.insert("enabled", self.trail.enabled.into());
        tr.insert("count", self.trail.count.into());
        tr.insert("time_step", self.trail.time_step.into());
        tr.insert("rot_lag_deg", self.trail.rot_lag_deg.into());
        tr.insert("scale_decay", self.trail.scale_decay.into());
        tr.insert("opacity_decay", self.trail.opacity_decay.into());
        o.insert("trail", tr);

        o
    }
}

/// Complete generative projection-mapping & motion-graphics recipe returned by Randomise Animation or AI prompt.
#[derive(Debug, Clone)]
pub struct FxRecipe {
    pub name: String,
    pub summary: String,
    pub seed: u64,
    pub fx_stack: FxStack,
    pub target: String,        // jacker_iris | triangles | object
    pub pattern: String,       // planetary_counter | alternating_mesh | synchronized | sequential_cascade | coupled_chain
    pub motion: String,        // continuous | oscillate | ratchet
    pub en_x: bool,
    pub en_y: bool,
    pub en_z: bool,
    pub rot_x: f64,
    pub rot_y: f64,
    pub rot_z: f64,
    pub speed: f64,
    pub dir: f64,
    pub duration_sec: f64,
    pub seamless: bool,
    pub render_mode: String,   // shader | wireframe | xray | pathtrace
    pub shader_style: String,  // pbr | hologram | plasma | cyber_grid | iridescent | noise_warp | neon_pulse
    pub color1: String,
    pub color2: String,
    pub wire_color: String,
    pub xray_color: String,
    pub xray_edge_color: String,
    pub glow: f64,
    pub emission: f64,
}

impl FxRecipe {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("ok", true.into());
        o.insert("name", self.name.clone().into());
        o.insert("summary", self.summary.clone().into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("fx_stack", self.fx_stack.to_json());

        let mut tl = Json::obj();
        tl.insert("target", self.target.clone().into());
        tl.insert("pattern", self.pattern.clone().into());
        tl.insert("motion", self.motion.clone().into());
        tl.insert("enX", self.en_x.into());
        tl.insert("enY", self.en_y.into());
        tl.insert("enZ", self.en_z.into());
        tl.insert("x", self.rot_x.into());
        tl.insert("y", self.rot_y.into());
        tl.insert("z", self.rot_z.into());
        tl.insert("speed", self.speed.into());
        tl.insert("dir", self.dir.into());
        tl.insert("duration", self.duration_sec.into());
        tl.insert("loop", self.seamless.into());
        o.insert("timeline", tl);

        o.insert("render_mode", self.render_mode.clone().into());
        let mut st = Json::obj();
        st.insert("shader_style", self.shader_style.clone().into());
        st.insert("color1", self.color1.clone().into());
        st.insert("color2", self.color2.clone().into());
        st.insert("wire_color", self.wire_color.clone().into());
        st.insert("xray_color", self.xray_color.clone().into());
        st.insert("xray_edge_color", self.xray_edge_color.clone().into());
        st.insert("glow", self.glow.into());
        st.insert("emission", self.emission.into());
        o.insert("style", st);
        o
    }
}

/// Enforce mathematically seamless loop parameters (`state(0.0) == state(1.0)`) on an FxRecipe.
pub fn enforce_seamless_recipe(rec: &mut FxRecipe) {
    if !rec.seamless {
        return;
    }
    rec.speed = rec.speed.round().max(1.0);
    rec.fx_stack.seamless = true;
    rec.fx_stack.speed = rec.fx_stack.speed.round().max(1.0);
    rec.fx_stack.wobble.speed = rec.fx_stack.wobble.speed.round().max(1.0);
    rec.fx_stack.twist.speed = rec.fx_stack.twist.speed.round().max(1.0);
    rec.fx_stack.wave.speed = rec.fx_stack.wave.speed.round().max(1.0);
    rec.fx_stack.displacement.speed = rec.fx_stack.displacement.speed.round().max(1.0);
    rec.fx_stack.explode.speed = rec.fx_stack.explode.speed.round().max(1.0);
    rec.fx_stack.pulse.speed = rec.fx_stack.pulse.speed.round().max(1.0);
    rec.fx_stack.particle.speed = rec.fx_stack.particle.speed.round().max(1.0);
    rec.fx_stack.morph.speed = rec.fx_stack.morph.speed.round().max(1.0);

    if rec.target != "jacker_iris" && rec.motion != "oscillate" {
        let is_mult_360 = |en: bool, deg: f64| -> bool {
            if !en || deg.abs() < 1e-6 {
                return true;
            }
            let revs = (deg / 360.0).round();
            revs.abs() >= 1.0 && (deg - revs * 360.0).abs() < 1e-3
        };
        let all_mult_360 = is_mult_360(rec.en_x, rec.rot_x)
            && is_mult_360(rec.en_y, rec.rot_y)
            && is_mult_360(rec.en_z, rec.rot_z);
        if !all_mult_360 {
            if rec.motion == "ratchet" {
                let snap360 = |deg: f64| -> f64 {
                    if deg.abs() < 1e-6 {
                        0.0
                    } else {
                        let revs = (deg / 360.0).round();
                        let k = if revs.abs() < 1.0 { deg.signum() } else { revs };
                        k * 360.0
                    }
                };
                if rec.en_x { rec.rot_x = snap360(rec.rot_x); }
                if rec.en_y { rec.rot_y = snap360(rec.rot_y); }
                if rec.en_z { rec.rot_z = snap360(rec.rot_z); }
            } else {
                // Switch sub-360° continuous angles to strictly periodic oscillation
                rec.motion = "oscillate".into();
            }
        }
    }
}

/// Curated Projection Mapping & Experimental Visual presets (also selectable by name).
pub fn build_projection_preset(name: &str, seed: u64) -> FxRecipe {
    let key = name.trim().to_lowercase();
    let mut fx = FxStack::default();
    fx.seed = seed;
    fx.enabled = true;
    fx.seamless = true;

    let mut rec = match key.as_str() {
        "tunnel_vortex" | "tunnel" | "vortex" => {
            fx.preset_name = "Tunnel Vortex".into();
            fx.echo = EchoFx { enabled: true, count: 10, rot_step_deg: Vec3::new(0.0, 0.0, 14.0), scale_step: 0.87, z_spacing: -0.045, radial_spacing: 0.0, opacity_decay: 0.80, ..Default::default() };
            fx.twist = TwistFx { enabled: true, intensity: 0.55, speed: 1.0, axis: "z".into(), angle_deg: 65.0 };
            fx.pulse = PulseFx { enabled: true, intensity: 0.55, speed: 2.0, scale_amp: 0.08, rot_amp: 8.0, glow_amp: 0.9 };
            FxRecipe {
                name: "Tunnel Vortex".into(),
                summary: "10-layer rotational tunnel echo with helical Z twist, rhythmic pulse, and high-contrast neon hologram shading for projection mapping.".into(),
                seed, fx_stack: fx,
                target: "jacker_iris".into(), pattern: "planetary_counter".into(), motion: "continuous".into(),
                en_x: false, en_y: false, en_z: true, rot_x: 0.0, rot_y: 0.0, rot_z: 42.0,
                speed: 1.0, dir: 1.0, duration_sec: 6.0, seamless: true,
                render_mode: "shader".into(), shader_style: "neon_pulse".into(),
                color1: "#00f5d4".into(), color2: "#9b5de5".into(),
                wire_color: "#00f5d4".into(), xray_color: "#3a86ff".into(), xray_edge_color: "#00f5d4".into(),
                glow: 1.65, emission: 1.35,
            }
        }
        "cyber_contour" | "wireframe" | "contour" => {
            fx.preset_name = "Cyber Contour".into();
            fx.wave = WaveFx { enabled: true, intensity: 0.70, speed: 1.0, mode: "radial".into(), wavelength: 4.5, amplitude: 0.04 };
            fx.echo = EchoFx { enabled: true, count: 5, rot_step_deg: Vec3::new(0.0, 0.0, 9.0), scale_step: 0.92, z_spacing: -0.03, radial_spacing: 0.0, opacity_decay: 0.76, ..Default::default() };
            FxRecipe {
                name: "Cyber Contour".into(),
                summary: "High-contrast laser wireframe contours with travelling radial wave and 5 layered geometric echoes.".into(),
                seed, fx_stack: fx,
                target: "triangles".into(), pattern: "alternating_mesh".into(), motion: "continuous".into(),
                en_x: false, en_y: false, en_z: true, rot_x: 0.0, rot_y: 0.0, rot_z: 360.0,
                speed: 1.0, dir: 1.0, duration_sec: 8.0, seamless: true,
                render_mode: "wireframe".into(), shader_style: "cyber_grid".into(),
                color1: "#3df2d9".into(), color2: "#ff2a85".into(),
                wire_color: "#52fff0".into(), xray_color: "#1a73f2".into(), xray_edge_color: "#52fff0".into(),
                glow: 1.8, emission: 1.4,
            }
        }
        "psychedelic_echo" | "psychedelic" => {
            fx.preset_name = "Psychedelic Echo".into();
            fx.wobble = WobbleFx { enabled: true, intensity: 0.65, speed: 1.0, frequency: 2.0, phase: 0.0 };
            fx.echo = EchoFx { enabled: true, count: 12, rot_step_deg: Vec3::new(3.0, 2.0, 15.0), scale_step: 0.90, z_spacing: -0.032, radial_spacing: 0.008, opacity_decay: 0.82, ..Default::default() };
            fx.wave = WaveFx { enabled: true, intensity: 0.65, speed: 1.0, mode: "radial".into(), wavelength: 3.5, amplitude: 0.045 };
            FxRecipe {
                name: "Psychedelic Echo".into(),
                summary: "Iridescent projection-mapping bloom with 12 layered echo clones, organic wobble, and radial wave propagation.".into(),
                seed, fx_stack: fx,
                target: "triangles".into(), pattern: "sequential_cascade".into(), motion: "oscillate".into(),
                en_x: true, en_y: true, en_z: true, rot_x: 35.0, rot_y: 25.0, rot_z: 180.0,
                speed: 1.0, dir: 1.0, duration_sec: 12.0, seamless: true,
                render_mode: "shader".into(), shader_style: "iridescent".into(),
                color1: "#ff00a8".into(), color2: "#00f0ff".into(),
                wire_color: "#ff4dd2".into(), xray_color: "#7b2cbf".into(), xray_edge_color: "#00f0ff".into(),
                glow: 1.75, emission: 1.4,
            }
        }
        "xray_pulse" | "xray" => {
            fx.preset_name = "X-Ray Pulse".into();
            fx.pulse = PulseFx { enabled: true, intensity: 0.80, speed: 2.0, scale_amp: 0.14, rot_amp: 12.0, glow_amp: 1.1 };
            fx.trail = TrailFx { enabled: true, count: 6, time_step: 0.03, rot_lag_deg: 10.0, scale_decay: 0.95, opacity_decay: 0.75 };
            FxRecipe {
                name: "X-Ray Pulse".into(),
                summary: "Transparent X-ray depth scanlines with rhythmic breathing pulse and 6 fading motion trails.".into(),
                seed, fx_stack: fx,
                target: "jacker_iris".into(), pattern: "planetary_counter".into(), motion: "continuous".into(),
                en_x: false, en_y: false, en_z: true, rot_x: 0.0, rot_y: 0.0, rot_z: 42.0,
                speed: 1.0, dir: 1.0, duration_sec: 5.0, seamless: true,
                render_mode: "xray".into(), shader_style: "hologram".into(),
                color1: "#24b4ff".into(), color2: "#80ffea".into(),
                wire_color: "#80ffea".into(), xray_color: "#1565ff".into(), xray_edge_color: "#72fff3".into(),
                glow: 1.6, emission: 1.3,
            }
        }
        "particle_swarm" | "particle" | "particles" => {
            fx.preset_name = "Particle Swarm".into();
            fx.particle = ParticleFx {
                enabled: true,
                intensity: 0.90,
                speed: 1.0,
                mode: "orbit".into(),
                count: 240,
                spread: 0.22,
                size: 0.009,
            };
            fx.pulse = PulseFx { enabled: true, intensity: 0.50, speed: 2.0, scale_amp: 0.06, rot_amp: 6.0, glow_amp: 0.85 };
            fx.trail = TrailFx { enabled: true, count: 4, time_step: 0.025, rot_lag_deg: 7.0, scale_decay: 0.97, opacity_decay: 0.72 };
            FxRecipe {
                name: "Particle Swarm".into(),
                summary: "Seamless 240-particle orbital swarm with glowing stardust bokeh, rhythmic pulse, and motion trails.".into(),
                seed, fx_stack: fx,
                target: "triangles".into(), pattern: "planetary_counter".into(), motion: "oscillate".into(),
                en_x: false, en_y: false, en_z: true, rot_x: 0.0, rot_y: 0.0, rot_z: 180.0,
                speed: 1.0, dir: 1.0, duration_sec: 6.0, seamless: true,
                render_mode: "shader".into(), shader_style: "neon_pulse".into(),
                color1: "#00f5d4".into(), color2: "#ff2e97".into(),
                wire_color: "#00f5d4".into(), xray_color: "#4361ee".into(), xray_edge_color: "#00f5d4".into(),
                glow: 1.85, emission: 1.45,
            }
        }
        _ => {
            // Kinetic Mandala
            fx.preset_name = "Kinetic Mandala".into();
            fx.cloner = ClonerFx { enabled: true, mode: "radial".into(), count: 4, radius: 0.08, spacing: 0.14, rot_offset_deg: 30.0, scale: 0.72 };
            fx.morph = MorphFx { enabled: true, intensity: 0.45, speed: 1.0, target: "star".into() };
            fx.wobble = WobbleFx { enabled: true, intensity: 0.35, speed: 1.0, frequency: 2.0, phase: 0.0 };
            FxRecipe {
                name: "Kinetic Mandala".into(),
                summary: "Symmetrical 4× radial mandala cloner with gentle star morph and organic wobble.".into(),
                seed, fx_stack: fx,
                target: "jacker_iris".into(), pattern: "planetary_counter".into(), motion: "continuous".into(),
                en_x: false, en_y: false, en_z: true, rot_x: 0.0, rot_y: 0.0, rot_z: 42.0,
                speed: 1.0, dir: 1.0, duration_sec: 6.0, seamless: true,
                render_mode: "shader".into(), shader_style: "plasma".into(),
                color1: "#0deb8c".into(), color2: "#1a8cff".into(),
                wire_color: "#0deb8c".into(), xray_color: "#1a8cff".into(), xray_edge_color: "#0deb8c".into(),
                glow: 1.5, emission: 1.3,
            }
        }
    };
    enforce_seamless_recipe(&mut rec);
    rec
}

/// Curated, reproducible "Randomise Animation" generator designed for projection mapping.
/// Produces visually balanced, musically rhythmic, seamless compositions rather than random chaos.
pub fn randomise_animation(seed: u64, style_hint: Option<&str>) -> FxRecipe {
    let mut rng = Rng::new(seed);

    let archetypes = [
        "tunnel_vortex",
        "cyber_contour",
        "psychedelic_echo",
        "xray_pulse",
        "particle_swarm",
        "kinetic_mandala",
    ];
    let base_key = if let Some(h) = style_hint.filter(|s| !s.trim().is_empty()) {
        h.trim().to_lowercase()
    } else {
        archetypes[(rng.next_u64() as usize) % archetypes.len()].to_string()
    };

    let mut rec = build_projection_preset(&base_key, seed);

    // Curated high-contrast projection-mapping palettes
    let palettes: &[(&str, &str, &str)] = &[
        ("#00f5d4", "#9b5de5", "#00f5d4"), // Cyan / Electric Violet
        ("#ff007f", "#00e5ff", "#ff4da6"), // Laser Magenta / Cyan
        ("#39ff14", "#00b4d8", "#72ff59"), // Acid Emerald / Cobalt
        ("#ffbe0b", "#fb5607", "#ffd166"), // Solar Gold / Vermilion
        ("#f72585", "#4361ee", "#4cc9f0"), // Synthwave Pink / Indigo
        ("#e0fbfc", "#3ec6e0", "#ffffff"), // Crisp Architectural White / Ice
    ];
    let (c1, c2, wc) = *rng.choose(palettes);
    rec.color1 = c1.into();
    rec.color2 = c2.into();
    rec.wire_color = wc.into();
    rec.xray_color = c2.into();
    rec.xray_edge_color = c1.into();

    // Curated rotation parameters (harmonious intervals, never chaotic!)
    let targets = ["jacker_iris", "triangles", "triangles", "object"];
    rec.target = (*rng.choose(&targets)).into();
    let patterns = ["planetary_counter", "alternating_mesh", "sequential_cascade", "coupled_chain", "synchronized"];
    rec.pattern = (*rng.choose(&patterns)).into();
    let motions = ["continuous", "oscillate", "oscillate", "ratchet"];
    rec.motion = (*rng.choose(&motions)).into();

    let dirs = [1.0, -1.0];
    rec.dir = *rng.choose(&dirs);
    // Use exact integer cycle counts per loop; tempo is controlled by duration_sec
    let speeds = [1.0, 1.0, 2.0];
    rec.speed = *rng.choose(&speeds);
    let durs = [4.0, 5.0, 6.0, 8.0, 10.0, 12.0];
    rec.duration_sec = *rng.choose(&durs);
    rec.seamless = true;

    if rec.target == "jacker_iris" {
        rec.en_z = true;
        rec.rot_z = (rng.range(26.0, 46.0) / 2.0).round() * 2.0;
        rec.en_x = rng.f01() < 0.35;
        rec.rot_x = if rec.en_x { (rng.range(10.0, 35.0) / 5.0).round() * 5.0 } else { 0.0 };
        rec.en_y = rng.f01() < 0.25;
        rec.rot_y = if rec.en_y { (rng.range(10.0, 30.0) / 5.0).round() * 5.0 } else { 0.0 };
    } else if rec.motion == "oscillate" {
        let angles = [30.0, 45.0, 60.0, 90.0, 120.0, 180.0, 360.0];
        rec.en_z = true;
        rec.rot_z = *rng.choose(&angles);
        rec.en_x = rng.f01() < 0.55;
        rec.rot_x = if rec.en_x { *rng.choose(&[30.0, 45.0, 60.0, 90.0, 180.0]) } else { 0.0 };
        rec.en_y = rng.f01() < 0.45;
        rec.rot_y = if rec.en_y { *rng.choose(&[30.0, 45.0, 60.0, 90.0, 180.0]) } else { 0.0 };
    } else {
        // continuous / ratchet: exact integer multiples of 360° for mathematically invisible loop seam
        let revs = [360.0, 360.0, 720.0];
        rec.en_z = true;
        rec.rot_z = *rng.choose(&revs);
        rec.en_x = rng.f01() < 0.35;
        rec.rot_x = if rec.en_x { 360.0 } else { 0.0 };
        rec.en_y = rng.f01() < 0.25;
        rec.rot_y = if rec.en_y { 360.0 } else { 0.0 };
    }

    // Fine-tune effect counts, spacing & organic wobble without overcrowding
    let fx = &mut rec.fx_stack;
    fx.seed = seed;
    fx.seamless = true;
    fx.speed = 1.0;
    fx.intensity = (rng.range(0.70, 1.15) * 20.0).round() / 20.0;
    if fx.echo.enabled {
        fx.echo.count = (rng.range(4.0, 12.0).round() as usize).clamp(3, 14);
        fx.echo.rot_step_deg = Vec3::new(
            if rng.f01() < 0.3 { (rng.range(-6.0, 6.0)).round() } else { 0.0 },
            if rng.f01() < 0.3 { (rng.range(-6.0, 6.0)).round() } else { 0.0 },
            (rng.range(6.0, 22.0)).round() * rec.dir,
        );
        fx.echo.scale_step = (rng.range(0.86, 0.95) * 100.0).round() / 100.0;
        fx.echo.z_spacing = -(rng.range(0.015, 0.045) * 1000.0).round() / 1000.0;
    }
    if fx.cloner.enabled {
        let cmodes = ["radial", "circular", "linear", "grid"];
        fx.cloner.mode = (*rng.choose(&cmodes)).into();
        fx.cloner.count = (rng.range(3.0, 6.0).round() as usize).clamp(2, 8);
        fx.cloner.rot_offset_deg = *rng.choose(&[15.0, 30.0, 45.0, 60.0]);
    }
    if fx.wobble.enabled {
        fx.wobble.intensity = (rng.range(0.25, 0.70) * 20.0).round() / 20.0;
        fx.wobble.frequency = *rng.choose(&[1.0, 2.0, 3.0]);
    }
    if fx.wave.enabled {
        fx.wave.mode = (*rng.choose(&["radial", "spiral", "linear"])).into();
        fx.wave.amplitude = (rng.range(0.025, 0.06) * 1000.0).round() / 1000.0;
    }
    if fx.particle.enabled {
        let pmodes = ["orbit", "burst", "drift"];
        fx.particle.mode = (*rng.choose(&pmodes)).into();
        fx.particle.count = ((rng.range(120.0, 360.0) / 10.0).round() as usize * 10).clamp(120, 360);
        fx.particle.spread = (rng.range(0.12, 0.32) * 100.0).round() / 100.0;
        fx.particle.size = (rng.range(0.006, 0.014) * 1000.0).round() / 1000.0;
        fx.particle.speed = *rng.choose(&[1.0, 1.0, 2.0]);
    } else if rng.f01() < 0.30 {
        fx.particle.enabled = true;
        let pmodes = ["orbit", "burst", "drift"];
        fx.particle.mode = (*rng.choose(&pmodes)).into();
        fx.particle.count = ((rng.range(120.0, 260.0) / 10.0).round() as usize * 10).clamp(120, 260);
        fx.particle.spread = (rng.range(0.12, 0.28) * 100.0).round() / 100.0;
        fx.particle.size = (rng.range(0.006, 0.012) * 1000.0).round() / 1000.0;
        fx.particle.speed = *rng.choose(&[1.0, 2.0]);
    }
    if rng.f01() < 0.30 && !fx.displacement.enabled {
        fx.displacement.enabled = true;
        fx.displacement.intensity = (rng.range(0.20, 0.50) * 20.0).round() / 20.0;
    }

    let modes = ["shader", "shader", "wireframe", "xray"];
    rec.render_mode = (*rng.choose(&modes)).into();
    let shaders = ["hologram", "plasma", "cyber_grid", "iridescent", "noise_warp", "neon_pulse"];
    rec.shader_style = (*rng.choose(&shaders)).into();
    rec.glow = (rng.range(1.25, 1.90) * 20.0).round() / 20.0;
    rec.emission = (rng.range(1.15, 1.50) * 20.0).round() / 20.0;

    let mut active_names = Vec::new();
    if fx.wobble.enabled { active_names.push("Wobble"); }
    if fx.echo.enabled { active_names.push("Echo"); }
    if fx.cloner.enabled { active_names.push("Cloner"); }
    if fx.twist.enabled { active_names.push("Twist"); }
    if fx.wave.enabled { active_names.push("Wave"); }
    if fx.displacement.enabled { active_names.push("Displacement"); }
    if fx.explode.enabled { active_names.push("Explode"); }
    if fx.pulse.enabled { active_names.push("Pulse"); }
    if fx.particle.enabled { active_names.push("Particles"); }
    if fx.morph.enabled { active_names.push("Morph"); }
    if fx.trail.enabled { active_names.push("Trail"); }

    rec.name = format!("{} #{}", fx.preset_name, seed % 1000);
    rec.summary = format!(
        "Seed {} · {} ({}) · {}s seamless · FX: [{}] · Mode: {} ({})",
        seed,
        rec.name,
        rec.target,
        rec.duration_sec,
        active_names.join(" + "),
        rec.render_mode.to_uppercase(),
        rec.shader_style
    );
    enforce_seamless_recipe(&mut rec);
    rec
}

/// Parse natural-language generative animation / projection mapping instructions into an FxRecipe.
pub fn parse_fx_prompt(prompt: &str) -> FxRecipe {
    let low = prompt.to_lowercase();
    let mut seed: u64 = 42;
    for b in low.bytes() {
        seed = seed.wrapping_mul(131).wrapping_add(b as u64);
    }

    let extract_num_before = |keys: &[&str]| -> Option<f64> {
        let cleaned = low.replace('-', " ").replace(',', " ").replace('(', " ").replace(')', " ");
        let toks: Vec<&str> = cleaned.split_whitespace().collect();
        for i in 0..toks.len() {
            for k in keys {
                if toks[i].starts_with(k) && i > 0 {
                    if let Ok(v) = toks[i - 1].trim_end_matches(|c: char| !c.is_ascii_digit() && c != '.').parse::<f64>() {
                        return Some(v);
                    }
                }
                if toks[i].ends_with(k) {
                    let num_part = toks[i].trim_end_matches(k);
                    if let Ok(v) = num_part.parse::<f64>() {
                        return Some(v);
                    }
                }
            }
        }
        None
    };

    let base_preset = if low.contains("psychedelic") || low.contains("iridescent") || low.contains("trippy") {
        "psychedelic_echo"
    } else if low.contains("tunnel") || low.contains("vortex") {
        "tunnel_vortex"
    } else if low.contains("wireframe") || low.contains("contour") || low.contains("outline") {
        "cyber_contour"
    } else if low.contains("x-ray") || low.contains("xray") {
        "xray_pulse"
    } else if low.contains("particle") || low.contains("spark") || low.contains("stardust") || low.contains("swarm") || low.contains("dust") || low.contains("bokeh") {
        "particle_swarm"
    } else if low.contains("mandala") || low.contains("cloner") || low.contains("symmetry") {
        "kinetic_mandala"
    } else {
        "psychedelic_echo"
    };

    let mut rec = build_projection_preset(base_preset, seed % 9999);
    let mentions_specific_fx = [
        "wobble", "echo", "cloner", "clone", "twist", "wave", "radial", "displace",
        "explode", "assemble", "pulse", "particle", "spark", "stardust", "swarm", "dust", "bokeh", "morph", "trail",
    ]
    .iter()
    .any(|k| low.contains(k));

    if mentions_specific_fx {
        let fx = &mut rec.fx_stack;
        fx.wobble.enabled = false;
        fx.echo.enabled = false;
        fx.cloner.enabled = false;
        fx.twist.enabled = false;
        fx.wave.enabled = false;
        fx.displacement.enabled = false;
        fx.explode.enabled = false;
        fx.pulse.enabled = false;
        fx.particle.enabled = false;
        fx.morph.enabled = false;
        fx.trail.enabled = false;

        if low.contains("wobble") || low.contains("organic") {
            fx.wobble.enabled = true;
            fx.wobble.intensity = 0.65;
        }
        if low.contains("echo") {
            fx.echo.enabled = true;
            if let Some(n) = extract_num_before(&["echo", "echoes", "clone", "clones"]) {
                fx.echo.count = (n.round() as usize).clamp(2, 20);
            } else {
                fx.echo.count = 8;
            }
            fx.echo.rot_step_deg = Vec3::new(2.0, 1.5, 14.0);
            fx.echo.scale_step = 0.90;
            fx.echo.z_spacing = -0.032;
        }
        if low.contains("cloner") || (low.contains("clone") && !low.contains("echo")) || low.contains("mandala") || low.contains("grid") {
            fx.cloner.enabled = true;
            if low.contains("grid") { fx.cloner.mode = "grid".into(); }
            else if low.contains("linear") { fx.cloner.mode = "linear".into(); }
            else if low.contains("circular") { fx.cloner.mode = "circular".into(); }
            else { fx.cloner.mode = "radial".into(); }
            if let Some(n) = extract_num_before(&["clone", "clones", "cloner", "copies"]) {
                fx.cloner.count = (n.round() as usize).clamp(2, 16);
            }
        }
        if low.contains("twist") || low.contains("vortex") || low.contains("spiral") {
            fx.twist.enabled = true;
            fx.twist.intensity = 0.70;
        }
        if low.contains("wave") || low.contains("radial propagation") || low.contains("propagation") || low.contains("ripple") {
            fx.wave.enabled = true;
            fx.wave.mode = if low.contains("spiral") { "spiral".into() } else if low.contains("linear") { "linear".into() } else { "radial".into() };
            fx.wave.intensity = 0.70;
            if low.contains("slow") { fx.wave.speed = 1.0; }
        }
        if low.contains("displace") || low.contains("distort") {
            fx.displacement.enabled = true;
            fx.displacement.intensity = 0.60;
        }
        if low.contains("explode") || low.contains("assemble") || low.contains("reassemble") {
            fx.explode.enabled = true;
            fx.explode.intensity = 0.75;
        }
        if low.contains("pulse") || low.contains("rhythmic") || low.contains("beat") {
            fx.pulse.enabled = true;
            fx.pulse.intensity = 0.75;
        }
        if low.contains("particle") || low.contains("spark") || low.contains("stardust") || low.contains("swarm") || low.contains("dust") || low.contains("bokeh") {
            fx.particle.enabled = true;
            fx.particle.intensity = 0.90;
            if let Some(n) = extract_num_before(&["particle", "particles", "spark", "sparks", "dust"]) {
                fx.particle.count = (n.round() as usize).clamp(12, 600);
            }
            if low.contains("burst") || low.contains("radial") { fx.particle.mode = "burst".into(); }
            else if low.contains("drift") || low.contains("float") || low.contains("dust") { fx.particle.mode = "drift".into(); }
            else { fx.particle.mode = "orbit".into(); }
        }
        if low.contains("morph") {
            fx.morph.enabled = true;
            fx.morph.intensity = 0.65;
            if low.contains("sphere") { fx.morph.target = "sphere".into(); }
            else if low.contains("ring") { fx.morph.target = "ring".into(); }
            else if low.contains("star") { fx.morph.target = "star".into(); }
            else { fx.morph.target = "vortex".into(); }
        }
        if low.contains("trail") || low.contains("ghost") {
            fx.trail.enabled = true;
            if let Some(n) = extract_num_before(&["trail", "trails"]) {
                fx.trail.count = (n.round() as usize).clamp(2, 12);
            }
        }
    }

    if let Some(sec) = extract_num_before(&["second", "seconds", "sec", "s"]) {
        rec.duration_sec = sec.clamp(1.0, 60.0);
    }
    if low.contains("slow") {
        rec.speed = 1.0;
        if rec.duration_sec < 8.0 { rec.duration_sec = 10.0; }
    } else if low.contains("fast") || low.contains("rapid") {
        rec.speed = 2.0;
    }
    if low.contains("seamless") || low.contains("loop") {
        rec.seamless = true;
        rec.fx_stack.seamless = true;
    }

    if low.contains("jacker") || low.contains("iris") || low.contains("scissor") {
        rec.target = "jacker_iris".into();
        rec.rot_z = 42.0;
    } else if low.contains("individual triangle") || low.contains("triangle rotation") || low.contains("randomized") || low.contains("randomised") {
        rec.target = "triangles".into();
        rec.pattern = if low.contains("radial") || low.contains("sequential") {
            "sequential_cascade".into()
        } else if low.contains("alternat") || low.contains("gear") {
            "alternating_mesh".into()
        } else {
            "planetary_counter".into()
        };
        let mut rng = Rng::new(seed);
        rec.en_x = true;
        rec.en_y = true;
        rec.en_z = true;
        rec.rot_x = *rng.choose(&[30.0, 45.0, 60.0, 90.0]);
        rec.rot_y = *rng.choose(&[30.0, 45.0, 60.0]);
        rec.rot_z = *rng.choose(&[180.0, 360.0]);
    } else if low.contains("whole object") || low.contains("entire object") {
        rec.target = "object".into();
    }

    if low.contains("wireframe") || low.contains("contour") {
        rec.render_mode = "wireframe".into();
    } else if low.contains("x-ray") || low.contains("xray") {
        rec.render_mode = "xray".into();
    } else if low.contains("path trace") || low.contains("photoreal") {
        rec.render_mode = "pathtrace".into();
    } else {
        rec.render_mode = "shader".into();
        if low.contains("psychedelic") { rec.shader_style = "iridescent".into(); }
        else if low.contains("neon") || low.contains("projection") { rec.shader_style = "neon_pulse".into(); }
        else if low.contains("hologram") { rec.shader_style = "hologram".into(); }
        else if low.contains("plasma") { rec.shader_style = "plasma".into(); }
    }
    if low.contains("projection") {
        rec.glow = rec.glow.max(1.7);
        rec.emission = rec.emission.max(1.4);
    }

    let mut active = Vec::new();
    let fx = &rec.fx_stack;
    if fx.wobble.enabled { active.push("Wobble".to_string()); }
    if fx.echo.enabled { active.push(format!("Echo({}×)", fx.echo.count)); }
    if fx.cloner.enabled { active.push(format!("Cloner({} {}×)", fx.cloner.mode, fx.cloner.count)); }
    if fx.twist.enabled { active.push("Twist".to_string()); }
    if fx.wave.enabled { active.push(format!("Wave({})", fx.wave.mode)); }
    if fx.displacement.enabled { active.push("Displacement".to_string()); }
    if fx.explode.enabled { active.push("Explode/Assemble".to_string()); }
    if fx.pulse.enabled { active.push("Pulse".to_string()); }
    if fx.particle.enabled { active.push(format!("Particles({} {}×)", fx.particle.mode, fx.particle.count)); }
    if fx.morph.enabled { active.push(format!("Morph({})", fx.morph.target)); }
    if fx.trail.enabled { active.push(format!("Trail({}×)", fx.trail.count)); }

    rec.name = format!("AI FX: {}", rec.fx_stack.preset_name);
    rec.summary = format!(
        "Configured {} ({}s seamless loop, target={}, mode={}/{}) with stacked FX: {}",
        rec.name,
        rec.duration_sec,
        rec.target,
        rec.render_mode,
        rec.shader_style,
        if active.is_empty() { "None".to_string() } else { active.join(" + ") }
    );
    if rec.seamless {
        enforce_seamless_recipe(&mut rec);
    }
    rec
}

#[inline]
fn hash_u(n: usize, seed: u64) -> f64 {
    let mut x = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ seed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

fn deform_mesh_with_fx(mesh: &Mesh, part_idx: usize, scene_center: Vec3, scene_radius: f64, fx: &FxStack, t: f64) -> Mesh {
    let has_per_tri = fx.explode.enabled;
    let has_vertex_fx = fx.wobble.enabled || fx.twist.enabled || fx.wave.enabled || fx.displacement.enabled || fx.pulse.enabled || fx.morph.enabled;
    if !has_per_tri && !has_vertex_fx {
        return mesh.clone();
    }

    let m_int = fx.intensity;
    let m_spd = fx.speed;
    let freq_snap = |s: f64| if fx.seamless { (s * m_spd).round().max(1.0) } else { s * m_spd };
    let part_center = mesh_centroid(mesh);
    let rad_inv = 1.0 / scene_radius.max(0.05);

    let deform_pt = |mut p: Vec3, nrm_hint: Vec3| -> Vec3 {
        let rel = p - scene_center;
        let r_xy = rel.x.hypot(rel.y);
        let r_norm = (rel.len() * rad_inv).min(2.0);

        if fx.wobble.enabled {
            let k = fx.wobble.intensity * m_int;
            let spd = freq_snap(fx.wobble.speed);
            let f = fx.wobble.frequency;
            let ph = TAU * (spd * t + fx.wobble.phase) + (part_idx as f64) * 0.52;
            let wx = (ph + rel.y * f * 5.0).sin() * 0.018 * k;
            let wy = (ph + rel.x * f * 5.0 + 1.1).cos() * 0.018 * k;
            let wz = (ph + (rel.x - rel.y) * f * 4.0).sin() * 0.022 * k;
            p += Vec3::new(wx, wy, wz);
        }

        if fx.wave.enabled {
            let k = fx.wave.intensity * m_int;
            let spd = freq_snap(fx.wave.speed);
            let wl = fx.wave.wavelength;
            let phase = match fx.wave.mode.as_str() {
                "linear" => (rel.x * rad_inv) * wl,
                "spiral" => r_norm * wl + rel.y.atan2(rel.x) / TAU * 2.0,
                _ => r_norm * wl,
            };
            let w = (TAU * (spd * t - phase * 0.5)).sin();
            p.z += w * fx.wave.amplitude * k;
        }

        if fx.twist.enabled {
            let k = fx.twist.intensity * m_int;
            let spd = freq_snap(fx.twist.speed);
            let swing = (TAU * spd * t).sin();
            let ang = (fx.twist.angle_deg * k * swing).to_radians();
            let rel2 = p - scene_center;
            let a = match fx.twist.axis.as_str() {
                "x" => ang * (rel2.x * rad_inv),
                "y" => ang * (rel2.y * rad_inv),
                _ => ang * (r_xy * rad_inv),
            };
            let (c, s) = (a.cos(), a.sin());
            p = match fx.twist.axis.as_str() {
                "x" => scene_center + Vec3::new(rel2.x, rel2.y * c - rel2.z * s, rel2.y * s + rel2.z * c),
                "y" => scene_center + Vec3::new(rel2.x * c + rel2.z * s, rel2.y, -rel2.x * s + rel2.z * c),
                _ => scene_center + Vec3::new(rel2.x * c - rel2.y * s, rel2.x * s + rel2.y * c, rel2.z),
            };
        }

        if fx.displacement.enabled {
            let k = fx.displacement.intensity * m_int;
            let spd = freq_snap(fx.displacement.speed);
            let sc = fx.displacement.scale;
            let d = (p.x * sc + TAU * spd * t).sin()
                * (p.y * sc - TAU * spd * t).cos()
                * (p.z * sc * 0.5 + 0.7).cos();
            let dir = if nrm_hint.len_sq() > 1e-6 { nrm_hint.normalize() } else { Vec3::new(0.0, 0.0, 1.0) };
            p += dir * (d * fx.displacement.amplitude * k);
        }

        if fx.pulse.enabled {
            let k = fx.pulse.intensity * m_int;
            let spd = freq_snap(fx.pulse.speed);
            let beat = 0.5 - 0.5 * (TAU * spd * t).cos();
            let sc = 1.0 + beat * fx.pulse.scale_amp * k;
            let ang = (beat * fx.pulse.rot_amp * k).to_radians();
            let (c, s) = (ang.cos(), ang.sin());
            let d = (p - part_center) * sc;
            p = part_center + Vec3::new(d.x * c - d.y * s, d.x * s + d.y * c, d.z);
        }

        if fx.morph.enabled {
            let k = (fx.morph.intensity * m_int * (0.5 - 0.5 * (TAU * freq_snap(fx.morph.speed) * t).cos())).clamp(0.0, 1.0);
            let d = p - scene_center;
            let len = d.len().max(1e-5);
            let target_pt = match fx.morph.target.as_str() {
                "sphere" => scene_center + (d / len) * (scene_radius * 0.78),
                "ring" => {
                    let ang = d.y.atan2(d.x);
                    let r_ring = scene_radius * 0.72;
                    scene_center + Vec3::new(ang.cos() * r_ring, ang.sin() * r_ring, d.z * 1.4)
                }
                "star" => {
                    let ang = d.y.atan2(d.x);
                    let r_star = scene_radius * (0.55 + 0.35 * (6.0 * ang).cos());
                    scene_center + Vec3::new(ang.cos() * r_star, ang.sin() * r_star, d.z)
                }
                _ => {
                    let ang = d.y.atan2(d.x) + (1.0 - r_norm.min(1.0)) * 1.25;
                    let r = d.x.hypot(d.y);
                    scene_center + Vec3::new(ang.cos() * r, ang.sin() * r, d.z - (1.0 - r_norm.min(1.0)) * scene_radius * 0.35)
                }
            };
            p = p * (1.0 - k) + target_pt * k;
        }

        p
    };

    if !has_per_tri {
        let mut out = mesh.clone();
        for v in &mut out.verts {
            let nh = (*v - scene_center).normalize();
            *v = deform_pt(*v, nh);
        }
        return out;
    }

    let n_tris = mesh.tris.len();
    let mut out_verts = Vec::with_capacity(n_tris * 3);
    let mut out_tris = Vec::with_capacity(n_tris);

    let ex_spd = freq_snap(fx.explode.speed);
    let ex_bell = (0.5 - 0.5 * (TAU * ex_spd * t).cos()) * fx.explode.intensity * m_int;

    for (ti, &[ia, ib, ic]) in mesh.tris.iter().enumerate() {
        let v0 = mesh.verts[ia as usize];
        let v1 = mesh.verts[ib as usize];
        let v2 = mesh.verts[ic as usize];
        let mut fnrm = (v1 - v0).cross(v2 - v0);
        fnrm = if fnrm.len_sq() > 1e-12 { fnrm.normalize() } else { Vec3::new(0.0, 0.0, 1.0) };

        let d0 = deform_pt(v0, fnrm);
        let d1 = deform_pt(v1, fnrm);
        let d2 = deform_pt(v2, fnrm);
        let c = (d0 + d1 + d2) * (1.0 / 3.0);

        let mut offset = Vec3::ZERO;
        let mut rot = Vec3::ZERO;

        if fx.explode.enabled && ex_bell > 1e-4 {
            let r1 = hash_u(ti + part_idx * 997, fx.seed + 1) * 2.0 - 1.0;
            let r2 = hash_u(ti + part_idx * 997, fx.seed + 2) * 2.0 - 1.0;
            let r3 = hash_u(ti + part_idx * 997, fx.seed + 3) * 2.0 - 1.0;
            let rad_dir = (c - scene_center).normalize();
            let dir = (rad_dir * 0.65 + fnrm * 0.35).normalize();
            offset += dir * (fx.explode.spacing * (0.45 + 0.55 * r1.abs()) * ex_bell);
            rot += Vec3::new(r1, r2, r3) * (fx.explode.spin_deg * ex_bell);
        }

        let base = out_verts.len() as u32;
        if rot.len_sq() > 1e-8 || offset.len_sq() > 1e-12 {
            let rm = Mat4::rot_z(rot.z) * Mat4::rot_y(rot.y) * Mat4::rot_x(rot.x);
            for v in [d0, d1, d2] {
                out_verts.push(c + rm.transform_dir(v - c) + offset);
            }
        } else {
            out_verts.push(d0);
            out_verts.push(d1);
            out_verts.push(d2);
        }
        out_tris.push([base, base + 1, base + 2]);
    }

    Mesh {
        verts: out_verts,
        tris: out_tris,
        is_sheet: mesh.is_sheet,
    }
}

/// Apply the full stackable Procedural FX pipeline (Deformations + Cloner + Echo + Motion Trails + Multi-Particles)
/// non-destructively to a Scene at normalized loop time `t` in [0, 1].
pub fn apply_fx_stack(scene: &mut Scene, fx: &FxStack, t: f64) {
    apply_fx_stack_with_delay_and_pulse(scene, fx, None, None, t);
}

pub fn apply_fx_stack_with_delay(
    scene: &mut Scene,
    fx: &FxStack,
    delay: Option<&crate::delay::DelaySystemConfig>,
    t: f64,
) {
    apply_fx_stack_with_delay_and_pulse(scene, fx, delay, None, t);
}

pub fn apply_fx_stack_with_delay_and_pulse(
    scene: &mut Scene,
    fx: &FxStack,
    delay: Option<&crate::delay::DelaySystemConfig>,
    beat_pulse: Option<&crate::beat_pulse::BeatPulseConfig>,
    t: f64,
) {
    let bp_active = beat_pulse.map(|b| b.enabled).unwrap_or(false);
    if !fx.has_any_active() {
        if let Some(bp) = beat_pulse {
            if bp.enabled {
                crate::beat_pulse::apply_beat_pulse_to_scene(scene, bp, delay, t);
            }
        }
        return;
    }

    let mut sum = Vec3::ZERO;
    let mut count = 0usize;
    let mut min_p = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max_p = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &scene.parts {
        if p.mesh.is_sheet { continue; }
        let c = mesh_centroid(&p.mesh);
        sum += c;
        count += 1;
        let bb = p.mesh.aabb();
        min_p = min_p.min(bb.min);
        max_p = max_p.max(bb.max);
    }
    if count == 0 {
        return;
    }
    let scene_center = sum / (count as f64);
    let scene_radius = ((max_p - min_p).len() * 0.5).max(0.05);

    let pulse_glow_boost = if fx.pulse.enabled {
        let spd = if fx.seamless { (fx.pulse.speed * fx.speed).round().max(1.0) } else { fx.pulse.speed * fx.speed };
        (0.5 - 0.5 * (TAU * spd * t).cos()) * fx.pulse.glow_amp * fx.pulse.intensity * fx.intensity
    } else {
        0.0
    };

    let mut non_sheet_idx = 0usize;
    for part in &mut scene.parts {
        if part.mesh.is_sheet { continue; }
        let part_t = if let Some(d) = delay {
            if d.enabled && d.sync_fx {
                let pc = mesh_centroid(&part.mesh);
                crate::delay::evaluate_object_delay_t(d, non_sheet_idx, count, pc, scene_center, scene_radius, t, fx.seamless)
            } else {
                t
            }
        } else {
            t
        };
        part.mesh = deform_mesh_with_fx(&part.mesh, non_sheet_idx, scene_center, scene_radius, fx, part_t);
        if pulse_glow_boost > 1e-4 {
            part.material.emission = part.material.emission + part.material.albedo * (pulse_glow_boost * 0.45);
        }
        non_sheet_idx += 1;
    }

    let base_parts: Vec<Part> = scene.parts.iter().filter(|p| !p.mesh.is_sheet).cloned().collect();
    // Apply beat pulse to base parts BEFORE cloning/echoing so clones & echoes never double-rotate.
    if let Some(bp) = beat_pulse {
        if bp.enabled {
            crate::beat_pulse::apply_beat_pulse_to_scene(scene, bp, delay, t);
        }
    }
    let mut extras: Vec<Part> = Vec::new();
    let max_extra_parts = 180usize;

    // 2. Cloner (Radial / Circular / Linear / Grid)
    if fx.cloner.enabled && fx.cloner.count >= 2 {
        let n = fx.cloner.count.min(12);
        let sc = fx.cloner.scale;
        for ci in 1..n {
            if extras.len() + base_parts.len() > max_extra_parts { break; }
            let frac = ci as f64 / n as f64;
            let bp_clone = beat_pulse
                .filter(|b| b.enabled && b.targets_kind("cloner") && b.targets_index(ci))
                .map(|b| b.eval_beat_pulse(ci, n, scene_center, scene_center, scene_radius, t));
            let off_mul = bp_clone.map(|s| s.echo_offset_mul).unwrap_or(1.0);
            let sc_eff = (sc * bp_clone.map(|s| s.scale_mul).unwrap_or(1.0)).clamp(0.12, 3.0);
            let (tx, ty, tz, rz_deg) = match fx.cloner.mode.as_str() {
                "linear" => {
                    let off = (ci as f64 - (n as f64 - 1.0) * 0.5) * fx.cloner.spacing * off_mul;
                    (off, 0.0, 0.0, ci as f64 * fx.cloner.rot_offset_deg)
                }
                "grid" => {
                    let cols = (n as f64).sqrt().ceil().max(2.0) as usize;
                    let gx = (ci % cols) as f64 - (cols as f64 - 1.0) * 0.5;
                    let gy = (ci / cols) as f64 - ((n / cols) as f64) * 0.5;
                    (gx * fx.cloner.spacing * off_mul, gy * fx.cloner.spacing * off_mul, 0.0, ci as f64 * fx.cloner.rot_offset_deg)
                }
                "circular" => {
                    let ang = TAU * frac;
                    (ang.cos() * fx.cloner.radius * off_mul, ang.sin() * fx.cloner.radius * off_mul, 0.0, ang.to_degrees() + fx.cloner.rot_offset_deg)
                }
                _ => {
                    let ang = TAU * frac;
                    (ang.cos() * fx.cloner.radius * off_mul, ang.sin() * fx.cloner.radius * off_mul, -(ci as f64) * 0.004, ci as f64 * fx.cloner.rot_offset_deg)
                }
            };
            let bp_r = bp_clone.map(|s| s.rot_deg).unwrap_or(Vec3::ZERO);
            let m = Mat4::translate(scene_center.x + tx, scene_center.y + ty, scene_center.z + tz)
                * Mat4::rot_z(rz_deg + bp_r.z)
                * Mat4::rot_y(bp_r.y)
                * Mat4::rot_x(bp_r.x)
                * Mat4::scale(sc_eff, sc_eff, sc_eff)
                * Mat4::translate(-scene_center.x, -scene_center.y, -scene_center.z);
            for bp in &base_parts {
                let mut cp = bp.clone();
                cp.name = format!("{}_clone{}", bp.name, ci);
                cp.mesh.transform(m);
                if let Some(s) = bp_clone {
                    cp.material.transmission = (1.0 - s.opacity_mul * (1.0 - cp.material.transmission)).clamp(0.0, 0.92);
                    if s.glow_boost > 0.05 {
                        cp.material.emission = cp.material.emission + Vec3::new(0.30, 0.85, 0.72) * (s.glow_boost * 0.35);
                    }
                }
                extras.push(cp);
            }
        }
    }

    // Helper to apply any EchoFx (main echo or stacked extra Echo layer)
    let mut apply_one_echo = |ech: &EchoFx, tag: &str, kind: &str, layer_int: f64| {
        if !ech.enabled || ech.count == 0 || layer_int <= 1e-4 {
            return;
        }
        let (cnt, rot_step, pos_off, scale_step, opacity_decay, temp_delay) = ech.eval_at(t, fx.seamless);
        let bp_cnt = if bp_active && beat_pulse.map(|b| b.targets_kind(kind)).unwrap_or(false) {
            beat_pulse.map(|b| b.echo_count).unwrap_or(0)
        } else {
            0
        };
        let n = cnt.max(bp_cnt).min(14);
        let rspd = if fx.seamless { ech.rot_speed.round() } else { ech.rot_speed };
        for ei in 1..=n {
            if extras.len() + base_parts.len() > max_extra_parts { break; }
            let k = ei as f64;
            let tk = (t - k * temp_delay + ech.phase_offset).rem_euclid(1.0);
            let spin_osc = (TAU * (rspd * tk)).sin() * 0.25 + 1.0;
            let bp_sample = beat_pulse
                .filter(|b| b.enabled && b.targets_kind(kind) && b.targets_index(ei))
                .map(|b| b.eval_beat_pulse(ei, n + 1, scene_center, scene_center, scene_radius, tk));
            let bp_rot_mul = match (bp_sample, beat_pulse) {
                (Some(s), Some(bp_ref)) => 1.0 + bp_ref.echo_rot_boost * s.env * bp_ref.pulse_intensity,
                _ => 1.0,
            };
            let bp_sc_mul = bp_sample.map(|s| s.scale_mul).unwrap_or(1.0);
            let bp_off_mul = bp_sample.map(|s| s.echo_offset_mul).unwrap_or(1.0);
            let bp_op_mul = bp_sample.map(|s| s.opacity_mul).unwrap_or(1.0);
            let sc = (scale_step.powf(k) * bp_sc_mul).clamp(0.12, 3.0);
            let r = rot_step * (k * ech.rot_direction * spin_osc * layer_int * bp_rot_mul);
            let fade = (opacity_decay.powf(k) * bp_op_mul).clamp(0.08, 1.0);
            let (dx, dy, dz) = match ech.direction_mode.as_str() {
                "radial" => {
                    let ang = (k / n as f64) * TAU;
                    let rad = ech.radial_spacing.abs().max(0.03) * k * bp_off_mul;
                    (ang.cos() * rad, ang.sin() * rad, pos_off.z * k * bp_off_mul)
                }
                "spiral" => {
                    let ang = k * 0.75 + TAU * tk;
                    let rad = (ech.radial_spacing.abs().max(0.025)) * k * bp_off_mul;
                    (ang.cos() * rad, ang.sin() * rad, pos_off.z * k * bp_off_mul)
                }
                "circular" => {
                    let ang = (k / (n as f64 + 1.0)) * TAU;
                    let rad = ech.radial_spacing.abs().max(0.08) * bp_off_mul;
                    (ang.cos() * rad, ang.sin() * rad, 0.0)
                }
                _ => (pos_off.x * k * bp_off_mul, pos_off.y * k * bp_off_mul, pos_off.z * k * bp_off_mul),
            };
            let m = Mat4::translate(scene_center.x + dx, scene_center.y + dy, scene_center.z + dz)
                * Mat4::rot_z(r.z)
                * Mat4::rot_y(r.y)
                * Mat4::rot_x(r.x)
                * Mat4::scale(sc, sc, sc)
                * Mat4::translate(-scene_center.x, -scene_center.y, -scene_center.z);
            for bp in &base_parts {
                let mut cp = bp.clone();
                cp.name = format!("{}_{}{}", bp.name, tag, ei);
                cp.mesh.transform(m);
                cp.material.transmission = (1.0 - fade * (1.0 - cp.material.transmission)).clamp(0.0, 0.92);
                cp.material.albedo = cp.material.albedo * (0.45 + 0.55 * fade);
                let g_boost = bp_sample.map(|s| s.glow_boost).unwrap_or(0.0);
                if ech.color_shift > 1e-3 || g_boost > 0.05 {
                    let sh = (k / n as f64) * ech.color_shift + g_boost * 0.25;
                    cp.material.emission = cp.material.emission + Vec3::new(0.61 * sh, 0.15 * sh, 1.0 * sh) * fade * 0.6;
                }
                extras.push(cp);
            }
        }
    };

    // 3. Primary Echo + any additional stacked Echo layers from `effect_stack`
    apply_one_echo(&fx.echo, "echo", "echo", fx.intensity);
    for (si, item) in fx.effect_stack.iter().enumerate() {
        if item.enabled && item.kind == "echo" {
            if let Some(ref ex) = item.echo {
                apply_one_echo(ex, &format!("secho{}_", si), "stacked_echo", item.intensity * fx.intensity);
            }
        }
    }

    // 4. Trail (Time-lagged motion ghost repetitions)
    if fx.trail.enabled && fx.trail.count >= 1 {
        let n = fx.trail.count.min(8);
        for ti in 1..=n {
            if extras.len() + base_parts.len() > max_extra_parts { break; }
            let k = ti as f64;
            let bp_tr = beat_pulse
                .filter(|b| b.enabled && b.targets_kind("trail") && b.targets_index(ti))
                .map(|b| b.eval_beat_pulse(ti, n + 1, scene_center, scene_center, scene_radius, t));
            let sc = (fx.trail.scale_decay.powf(k) * bp_tr.map(|s| s.scale_mul).unwrap_or(1.0)).clamp(0.25, 1.8);
            let fade = (fx.trail.opacity_decay.powf(k) * bp_tr.map(|s| s.opacity_mul).unwrap_or(1.0)).clamp(0.10, 0.95);
            let bp_r = bp_tr.map(|s| s.rot_deg).unwrap_or(Vec3::ZERO);
            let rot_z = -fx.trail.rot_lag_deg * k + bp_r.z;
            let m = Mat4::translate(scene_center.x, scene_center.y, scene_center.z - 0.006 * k)
                * Mat4::rot_z(rot_z)
                * Mat4::rot_y(bp_r.y)
                * Mat4::rot_x(bp_r.x)
                * Mat4::scale(sc, sc, sc)
                * Mat4::translate(-scene_center.x, -scene_center.y, -scene_center.z);
            for bp in &base_parts {
                let mut cp = bp.clone();
                cp.name = format!("{}_trail{}", bp.name, ti);
                cp.mesh.transform(m);
                cp.material.transmission = (1.0 - fade * 0.85).clamp(0.15, 0.94);
                cp.material.emission = cp.material.albedo * (fade * 0.25 + bp_tr.map(|s| s.glow_boost * 0.18).unwrap_or(0.0));
                extras.push(cp);
            }
        }
    }

    scene.parts.extend(extras);

    // 5. Multi-System 3D Seamless Particle Swarms (plus legacy `fx.particle` if no custom systems)
    let mut systems_to_run: Vec<ParticleSystemConfig> = fx.particle_systems.iter().filter(|p| p.enabled && p.count > 0).cloned().collect();
    if systems_to_run.is_empty() && fx.particle.enabled && fx.particle.count > 0 && fx.particle.intensity > 1e-4 {
        systems_to_run.push(ParticleSystemConfig {
            id: "legacy".into(),
            name: "Particles".into(),
            enabled: true,
            mode: fx.particle.mode.clone(),
            count: fx.particle.count,
            size: fx.particle.size,
            velocity: [0.0, 0.0, fx.particle.spread * 0.45],
            turbulence: fx.particle.spread * 1.4,
            seed: fx.seed,
            trail_length: 0,
            ..Default::default()
        });
    }

    for (sys_i, ps) in systems_to_run.iter().enumerate() {
        let n = ps.count.min(220);
        let trails = ps.trail_length.min(5);
        let spd = if fx.seamless {
            (ps.emission_rate * fx.speed).round().max(1.0)
        } else {
            (ps.emission_rate * fx.speed).max(0.05)
        };
        let p_int = fx.intensity * ps.opacity;
        let spread = (scene_radius * 0.55 + ps.turbulence * 0.22).max(0.04);
        let base_sz = ps.size.max(0.001) * (0.65 + 0.55 * p_int).min(2.2);
        let mut p_verts = Vec::with_capacity(n * (trails + 1) * 6);
        let mut p_tris = Vec::with_capacity(n * (trails + 1) * 8);

        let eval_particle_pos = |i: usize, t_eval: f64| -> (Vec3, f64) {
            let h0 = hash_u(i, ps.seed.wrapping_add(101));
            let h1 = hash_u(i, ps.seed.wrapping_add(211));
            let h2 = hash_u(i, ps.seed.wrapping_add(307));
            let h3 = hash_u(i, ps.seed.wrapping_add(409));
            let h4 = hash_u(i, ps.seed.wrapping_add(521));
            let lt = (spd * t_eval - ps.anim_delay * h0).rem_euclid(1.0);
            let vel = Vec3::new(ps.velocity[0], ps.velocity[1], ps.velocity[2]);
            let grav = Vec3::new(0.0, 0.0, -ps.gravity * 0.12 * (lt * (1.0 - lt) * 4.0));
            let turb = Vec3::new(
                (TAU * (lt + h1)).sin() * ps.turbulence * 0.05,
                (TAU * (lt + h2)).cos() * ps.turbulence * 0.05,
                (TAU * (lt * 2.0 + h3)).sin() * ps.turbulence * 0.04,
            );
            let (mut pos, scale_k) = match ps.mode.as_str() {
                "burst" | "fountain" => {
                    let life = (lt + h0).rem_euclid(1.0);
                    let fade = (std::f64::consts::PI * life).sin().max(0.0);
                    let theta = h1 * TAU + life * 0.85 * (if h4 >= 0.5 { 1.0 } else { -1.0 });
                    let z_dir = if ps.mode == "fountain" { 0.4 + 0.6 * h2 } else { h2 * 2.0 - 1.0 };
                    let r_xy = (1.0 - z_dir * z_dir).max(0.0).sqrt();
                    let dist = (scene_radius * 0.25 + spread * 1.3 * (0.45 + 0.75 * h3)) * life;
                    let p = scene_center + Vec3::new(theta.cos() * r_xy * dist, theta.sin() * r_xy * dist, z_dir * spread * 0.85 * life) + vel * life;
                    (p, fade)
                }
                "drift" => {
                    let k1 = if h4 >= 0.5 { 1.0 } else { 2.0 };
                    let ph1 = TAU * (lt * k1 + h0);
                    let ph2 = TAU * (lt + h1);
                    let r_base = scene_radius * (0.45 + 0.55 * h2) + spread * (h3 - 0.35);
                    let ang = h0 * TAU + (ph2.sin() * 0.35);
                    let p = scene_center
                        + Vec3::new(
                            ang.cos() * r_base + ph1.sin() * spread * 0.42,
                            ang.sin() * r_base + ph2.cos() * spread * 0.42,
                            (h3 * 2.0 - 1.0) * spread * 0.9 + (ph1 + ph2).sin() * spread * 0.35,
                        )
                        + vel * (TAU * lt).sin() * 0.35;
                    (p, 0.55 + 0.45 * (TAU * (lt + h2)).sin().abs())
                }
                "sacred_ring" => {
                    let ang = h0 * TAU + TAU * lt;
                    let petal = 1.0 + 0.32 * (ang * 6.0 + TAU * lt).cos();
                    let r = scene_radius * 0.95 * petal;
                    let z = (TAU * (lt + h1)).sin() * spread * 0.35;
                    (scene_center + Vec3::new(ang.cos() * r, ang.sin() * r, z), 0.65 + 0.35 * (TAU * lt + h2).sin().abs())
                }
                _ => {
                    // orbit / vortex
                    let k_orb = if h4 >= 0.65 { 2.0 } else { 1.0 };
                    let dir = if h2 >= 0.5 { 1.0 } else { -1.0 };
                    let ang = h0 * TAU + dir * k_orb * TAU * lt;
                    let breath = (TAU * (lt + h1)).sin();
                    let r = (scene_radius * (0.42 + 0.58 * h1) + spread * (0.5 * h3 + 0.35 * breath))
                        * (1.0 - ps.attract_force * 0.25 + ps.repel_force * 0.35).max(0.2);
                    let z = (h3 * 2.0 - 1.0) * spread * 0.75 + (TAU * (lt + h0)).cos() * spread * 0.32;
                    let p = scene_center + Vec3::new(ang.cos() * r, ang.sin() * r, z) + vel * (TAU * lt).sin() * 0.25;
                    (p, 0.60 + 0.40 * (0.5 + 0.5 * breath))
                }
            };
            pos += grav + turb;
            (pos, scale_k)
        };

        for i in 0..n {
            let h3 = hash_u(i, ps.seed.wrapping_add(409));
            let var_s = 1.0 - ps.size_variation * 0.5 + ps.size_variation * h3;
            for tr in 0..=trails {
                let lag = (tr as f64) * 0.018;
                let (pos, scale_k) = eval_particle_pos(i, (t - lag).rem_euclid(1.0));
                let tr_decay = 0.72f64.powi(tr as i32);
                let sz = (base_sz * var_s * scale_k * tr_decay).max(1e-5);
                let bi = p_verts.len() as u32;
                p_verts.push(pos + Vec3::new(sz, 0.0, 0.0));
                p_verts.push(pos + Vec3::new(-sz, 0.0, 0.0));
                p_verts.push(pos + Vec3::new(0.0, sz, 0.0));
                p_verts.push(pos + Vec3::new(0.0, -sz, 0.0));
                p_verts.push(pos + Vec3::new(0.0, 0.0, sz));
                p_verts.push(pos + Vec3::new(0.0, 0.0, -sz));
                p_tris.push([bi, bi + 2, bi + 4]);
                p_tris.push([bi + 2, bi + 1, bi + 4]);
                p_tris.push([bi + 1, bi + 3, bi + 4]);
                p_tris.push([bi + 3, bi, bi + 4]);
                p_tris.push([bi + 2, bi, bi + 5]);
                p_tris.push([bi + 1, bi + 2, bi + 5]);
                p_tris.push([bi + 3, bi + 1, bi + 5]);
                p_tris.push([bi, bi + 3, bi + 5]);
            }
        }

        let c1 = crate::material_dyn::hex_to_vec3(&ps.color1);
        let c2 = crate::material_dyn::hex_to_vec3(&ps.color2);
        let mut pmat = crate::scene::Material::default();
        pmat.albedo = c1.lerp(c2, 0.35);
        pmat.emission = c1.lerp(c2, 0.5) * (1.8 + 1.2 * p_int);
        pmat.roughness = 0.1;
        scene.parts.push(Part {
            name: format!("__fx_particles_{}", sys_i),
            group: Some("FX".into()),
            mesh: Mesh { verts: p_verts, tris: p_tris, is_sheet: false },
            material: pmat,
            smooth_angle: 0.0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn randomise_is_reproducible_and_prompt_parses_projection_mapping() {
        let r1 = randomise_animation(777, None);
        let r2 = randomise_animation(777, None);
        assert_eq!(r1.name, r2.name);
        assert_eq!(r1.rot_z, r2.rot_z);
        assert!(r1.fx_stack.has_any_active());

        let p = parse_fx_prompt("Create a psychedelic geometric animation with randomized individual triangle rotations, organic wobble, 12 echo clones and a slow radial propagation. Make it a seamless 15-second loop suitable for projection mapping.");
        assert_eq!(p.duration_sec, 15.0);
        assert!(p.seamless);
        assert_eq!(p.target, "triangles");
        assert!(p.fx_stack.wobble.enabled);
        assert!(p.fx_stack.echo.enabled);
        assert_eq!(p.fx_stack.echo.count, 12);
        assert!(p.fx_stack.wave.enabled);
        assert_eq!(p.fx_stack.wave.mode, "radial");
    }

    #[test]
    fn all_randomised_animations_loop_seamlessly() {
        use crate::gears::{apply_gear_system, GearMotionType, GearScope, GearSystemConfig, GearTrainMode, GearUnit};
        use crate::presets::{apply_rotation_variation, RotationVariation};
        use crate::scene::Material;

        let make_scene = || {
            let mut sc = Scene::default();
            sc.title = "SeamlessTest".into();
            for i in 0..12 {
                let ang = (i as f64) * TAU / 12.0;
                let mut m = Mesh::make_box(0.05, 0.04, 0.02);
                m.transform(Mat4::translate(ang.cos() * 0.2, ang.sin() * 0.2, 0.0));
                sc.parts.push(Part {
                    name: format!("Plate_{}", i),
                    mesh: m,
                    material: Material::default(),
                    group: None,
                    smooth_angle: 30.0,
                });
            }
            sc
        };

        let eval_recipe = |rec: &FxRecipe, t: f64| -> Scene {
            let mut sc = make_scene();
            if rec.target == "object" {
                let rv = RotationVariation {
                    id: 0,
                    name: rec.name.clone(),
                    x_deg: if rec.en_x { rec.rot_x } else { 0.0 },
                    y_deg: if rec.en_y { rec.rot_y } else { 0.0 },
                    z_deg: if rec.en_z { rec.rot_z } else { 0.0 },
                    speed: rec.speed,
                    direction: rec.dir,
                    start_angle: 0.0,
                    phase_offset: 0.0,
                    amplitude: 1.0,
                    duration_sec: rec.duration_sec,
                    fps: 30,
                    easing: "linear".into(),
                    seamless: rec.seamless,
                    continuous: rec.motion != "oscillate",
                };
                apply_rotation_variation(&mut sc, None, &rv, t);
            } else {
                let mode = if rec.target == "jacker_iris" {
                    GearTrainMode::JackerIris
                } else {
                    GearTrainMode::from_str(&rec.pattern)
                };
                let max_deg = (if rec.en_x { rec.rot_x.abs() } else { 0.0 })
                    .max(if rec.en_y { rec.rot_y.abs() } else { 0.0 })
                    .max(if rec.en_z { rec.rot_z.abs() } else { 0.0 })
                    .max(1.0);
                let mut units = Vec::with_capacity(12);
                for i in 0..12 {
                    let u = if rec.target == "jacker_iris" {
                        GearUnit {
                            id: i,
                            enabled: true,
                            rot_x: if rec.en_x { rec.rot_x / 21.0 } else { 0.0 },
                            rot_y: if rec.en_y { rec.rot_y / 21.0 } else { 0.0 },
                            rot_z: if rec.en_z { 1.0 } else { 0.0 },
                            speed: 1.0,
                            direction: if i < 6 { -1.0 } else { 1.0 },
                            pivot_offset: Vec3::ZERO,
                            start_angle: 0.0,
                            phase: 0.0,
                            range_deg: if rec.en_z { rec.rot_z.abs() } else { 42.0 },
                            gear_ratio: 1.0,
                            ..GearUnit::default_slot(i)
                        }
                    } else {
                        GearUnit {
                            id: i,
                            enabled: true,
                            rot_x: if rec.en_x { rec.rot_x / max_deg } else { 0.0 },
                            rot_y: if rec.en_y { rec.rot_y / max_deg } else { 0.0 },
                            rot_z: if rec.en_z { rec.rot_z / max_deg } else { 0.0 },
                            speed: 1.0,
                            direction: if i % 2 == 0 { 1.0 } else { -1.0 },
                            pivot_offset: Vec3::ZERO,
                            start_angle: 0.0,
                            phase: i as f64 / 12.0,
                            range_deg: max_deg,
                            gear_ratio: 1.0,
                            ..GearUnit::default_slot(i)
                        }
                    };
                    units.push(u);
                }
                let gs = GearSystemConfig {
                    mode,
                    scope: if rec.target == "jacker_iris" { GearScope::Parts12 } else { GearScope::Auto },
                    motion_type: GearMotionType::from_str(&rec.motion),
                    master_speed: rec.speed,
                    master_direction: rec.dir,
                    phase_step: 0.083,
                    coupling: 1.0,
                    range_deg: if rec.target == "jacker_iris" && rec.en_z { rec.rot_z.abs() } else { max_deg },
                    seamless: rec.seamless,
                    group_together: true,
                    units: units.try_into().unwrap(),
                    ..GearSystemConfig::default()
                };
                apply_gear_system(&mut sc, &gs, t);
            }
            apply_fx_stack(&mut sc, &rec.fx_stack, t);
            sc
        };

        let assert_seamless = |label: &str, rec: &FxRecipe| {
            assert!(rec.seamless, "{} must be seamless", label);
            assert!((rec.speed - rec.speed.round()).abs() < 1e-9, "{} speed {} must be integer", label, rec.speed);
            assert!((rec.fx_stack.speed - rec.fx_stack.speed.round()).abs() < 1e-9, "{} fx speed {} must be integer", label, rec.fx_stack.speed);
            let s0 = eval_recipe(rec, 0.0);
            let s1 = eval_recipe(rec, 1.0);
            assert_eq!(s0.parts.len(), s1.parts.len(), "{} part count mismatch", label);
            let mut max_err = 0.0f64;
            for (p0, p1) in s0.parts.iter().zip(s1.parts.iter()) {
                assert_eq!(p0.mesh.verts.len(), p1.mesh.verts.len(), "{} vert count mismatch in {}", label, p0.name);
                for (v0, v1) in p0.mesh.verts.iter().zip(p1.mesh.verts.iter()) {
                    max_err = max_err.max((*v1 - *v0).len());
                }
            }
            assert!(
                max_err < 1e-6,
                "{} NOT seamless! max_err={:.8} target={} motion={} pattern={} speed={} xyz=({},{},{})",
                label, max_err, rec.target, rec.motion, rec.pattern, rec.speed, rec.rot_x, rec.rot_y, rec.rot_z
            );
        };

        for seed in 0..100u64 {
            let rec = randomise_animation(seed, None);
            assert_seamless(&format!("seed_{}", seed), &rec);
        }
        for preset in ["tunnel_vortex", "cyber_contour", "psychedelic_echo", "xray_pulse", "particle_swarm", "kinetic_mandala"] {
            let rec = build_projection_preset(preset, 42);
            assert_seamless(&format!("preset_{}", preset), &rec);
        }
        let prompted = parse_fx_prompt("Create a psychedelic geometric animation with randomized individual triangle rotations, organic wobble, 12 echo clones and a slow radial propagation. Make it a seamless 15-second loop suitable for projection mapping.");
        assert_seamless("prompt_psychedelic", &prompted);
    }

    #[test]
    fn echo_keyframes_stack_and_multi_particles_loop_seamlessly() {
        let mut base = Scene::default();
        base.parts.push(Part {
            name: "TriA".into(),
            group: None,
            mesh: Mesh::make_box(0.12, 0.12, 0.04),
            material: crate::scene::Material::default(),
            smooth_angle: 30.0,
        });
        let mut fx = FxStack::default();
        fx.echo.enabled = true;
        fx.echo.direction_mode = "spiral".into();
        fx.echo.temporal_delay = 0.04;
        fx.echo.keyframes = vec![
            EchoKeyframe { t: 0.0, rot_z: 10.0, count: 4, ..Default::default() },
            EchoKeyframe { t: 0.5, rot_z: 35.0, count: 6, ..Default::default() },
        ];
        let mut echo2 = EchoFx::default();
        echo2.enabled = true;
        echo2.count = 3;
        echo2.direction_mode = "radial".into();
        fx.effect_stack.push(EffectStackItem {
            id: "stack_echo_2".into(),
            kind: "echo".into(),
            name: "Radial Echo #2".into(),
            enabled: true,
            intensity: 0.8,
            echo: Some(echo2),
            ..Default::default()
        });
        fx.particle_systems.push(ParticleSystemConfig {
            id: "ps_a".into(),
            mode: "orbit".into(),
            count: 24,
            trail_length: 2,
            ..Default::default()
        });
        fx.particle_systems.push(ParticleSystemConfig {
            id: "ps_b".into(),
            mode: "sacred_ring".into(),
            count: 24,
            trail_length: 2,
            seed: 99,
            ..Default::default()
        });
        let delay = crate::delay::DelaySystemConfig { enabled: true, mode: "spiral".into(), ..Default::default() };

        let mut s0 = base.clone();
        let mut s1 = base.clone();
        apply_fx_stack_with_delay(&mut s0, &fx, Some(&delay), 0.0);
        apply_fx_stack_with_delay(&mut s1, &fx, Some(&delay), 1.0);
        assert_eq!(s0.parts.len(), s1.parts.len());
        let mut max_err = 0.0f64;
        for (p0, p1) in s0.parts.iter().zip(s1.parts.iter()) {
            assert_eq!(p0.mesh.verts.len(), p1.mesh.verts.len());
            for (v0, v1) in p0.mesh.verts.iter().zip(p1.mesh.verts.iter()) {
                max_err = max_err.max((*v1 - *v0).len());
            }
        }
        assert!(max_err < 1e-6, "upgraded Echo/Stack/Multi-Particles not seamless: err={:.8}", max_err);
    }
}
