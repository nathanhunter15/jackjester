use crate::json::Json;
use crate::math::{Vec3, PI, TAU};

/// Per-Object Animation Delay System — shared across triangles, 3D parts, cloner instances,
/// Echo layers, materials/UVs, dynamic lighting, and particles.
#[derive(Debug, Clone)]
pub struct DelaySystemConfig {
    pub enabled: bool,
    /// off | sequential | group12 | left_to_right | top_to_bottom | center_outward | radial | spiral | custom_dir | random_seeded
    pub mode: String,
    /// Normalized delay window across the loop (0.0 .. 0.85)
    pub duration: f64,
    /// Step interval multiplier between consecutive indices
    pub interval: f64,
    /// Speed multiplier (snapped to integer when seamless)
    pub speed: f64,
    /// Global phase offset (0.0 .. 1.0)
    pub offset: f64,
    /// Deterministic seed for `random_seeded` mode
    pub seed: u64,
    /// Random spread amplitude (0.0 .. 1.0)
    pub range: f64,
    /// Custom directional propagation vector
    pub custom_dir: [f64; 3],
    /// linear | smoothstep | ease_in_out | elastic | bounce
    pub easing: String,
    /// Individual object/slot delay overrides: (slot_index, normalized_delay_0_to_1)
    pub per_object_overrides: Vec<(usize, f64)>,
    // Effect synchronisation targets
    pub sync_rotation: bool,
    pub sync_fx: bool,
    pub sync_uv: bool,
    pub sync_lighting: bool,
    pub sync_particles: bool,
}

impl Default for DelaySystemConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "sequential".into(),
            duration: 0.35,
            interval: 1.0,
            speed: 1.0,
            offset: 0.0,
            seed: 42,
            range: 0.8,
            custom_dir: [1.0, 0.5, 0.0],
            easing: "smoothstep".into(),
            per_object_overrides: Vec::new(),
            sync_rotation: true,
            sync_fx: true,
            sync_uv: true,
            sync_lighting: true,
            sync_particles: true,
        }
    }
}

impl DelaySystemConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("mode").and_then(|v| v.as_str()) { c.mode = s.to_lowercase(); }
        if let Some(v) = j.get("duration").and_then(|v| v.as_f64()) { c.duration = v.clamp(0.0, 0.95); }
        if let Some(v) = j.get("interval").and_then(|v| v.as_f64()) { c.interval = v.clamp(0.05, 4.0); }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { c.speed = v.clamp(0.1, 8.0); }
        if let Some(v) = j.get("offset").and_then(|v| v.as_f64()) { c.offset = v; }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { c.seed = v; }
        if let Some(v) = j.get("range").and_then(|v| v.as_f64()) { c.range = v.clamp(0.0, 1.0); }
        if let Some(arr) = j.get("custom_dir").and_then(|v| v.as_arr()) {
            if arr.len() >= 3 {
                c.custom_dir = [
                    arr[0].as_f64().unwrap_or(1.0),
                    arr[1].as_f64().unwrap_or(0.0),
                    arr[2].as_f64().unwrap_or(0.0),
                ];
            }
        }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { c.easing = s.to_lowercase(); }
        if let Some(arr) = j.get("per_object_overrides").and_then(|v| v.as_arr()) {
            c.per_object_overrides.clear();
            for item in arr {
                if let Some(idx) = item.get("index").and_then(|v| v.as_u64()) {
                    let d = item.get("delay").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0);
                    c.per_object_overrides.push((idx as usize, d));
                }
            }
        }
        if let Some(b) = j.get("sync_rotation").and_then(|v| v.as_bool()) { c.sync_rotation = b; }
        if let Some(b) = j.get("sync_fx").and_then(|v| v.as_bool()) { c.sync_fx = b; }
        if let Some(b) = j.get("sync_uv").and_then(|v| v.as_bool()) { c.sync_uv = b; }
        if let Some(b) = j.get("sync_lighting").and_then(|v| v.as_bool()) { c.sync_lighting = b; }
        if let Some(b) = j.get("sync_particles").and_then(|v| v.as_bool()) { c.sync_particles = b; }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("mode", self.mode.clone().into());
        o.insert("duration", self.duration.into());
        o.insert("interval", self.interval.into());
        o.insert("speed", self.speed.into());
        o.insert("offset", self.offset.into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("range", self.range.into());
        o.insert(
            "custom_dir",
            Json::arr(vec![
                self.custom_dir[0].into(),
                self.custom_dir[1].into(),
                self.custom_dir[2].into(),
            ]),
        );
        o.insert("easing", self.easing.clone().into());
        o.insert(
            "per_object_overrides",
            Json::arr(
                self.per_object_overrides
                    .iter()
                    .map(|(i, d)| {
                        let mut ov = Json::obj();
                        ov.insert("index", (*i).into());
                        ov.insert("delay", (*d).into());
                        ov
                    })
                    .collect(),
            ),
        );
        o.insert("sync_rotation", self.sync_rotation.into());
        o.insert("sync_fx", self.sync_fx.into());
        o.insert("sync_uv", self.sync_uv.into());
        o.insert("sync_lighting", self.sync_lighting.into());
        o.insert("sync_particles", self.sync_particles.into());
        o
    }
}

#[inline]
fn hash_delay_u(idx: usize, seed: u64) -> f64 {
    let mut x = (idx as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ seed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

/// Apply an easing curve to a normalized phase `u ∈ [0, 1]` while preserving `ease(0) = 0` and `ease(1) = 1`.
pub fn apply_delay_easing(u: f64, easing: &str) -> f64 {
    let x = u.clamp(0.0, 1.0);
    match easing {
        "linear" => x,
        "ease_in_out" => {
            if x < 0.5 {
                2.0 * x * x
            } else {
                1.0 - (-2.0 * x + 2.0).powi(2) * 0.5
            }
        }
        "elastic" => {
            // Smooth periodic elastic modulation with exact 0 and 1 endpoints
            let s = x * x * (3.0 - 2.0 * x);
            (s + 0.08 * (TAU * 2.0 * x).sin() * (PI * x).sin()).clamp(0.0, 1.0)
        }
        "bounce" => {
            // Smooth cosine bounce with exact 0 and 1 endpoints
            let s = x * x * (3.0 - 2.0 * x);
            (s + 0.12 * ((PI * 3.0 * x).sin().abs()) * (PI * x).sin() * (1.0 - x)).clamp(0.0, 1.0)
        }
        _ => x * x * (3.0 - 2.0 * x), // smoothstep
    }
}

/// Compute normalized per-object delay factor `d ∈ [0, 1]` for any object, triangle, or cloner instance.
pub fn compute_normalized_delay(
    cfg: &DelaySystemConfig,
    obj_idx: usize,
    total_objs: usize,
    pos: Vec3,
    scene_center: Vec3,
    scene_radius: f64,
) -> f64 {
    if !cfg.enabled || cfg.mode == "off" {
        return 0.0;
    }
    // Check explicit per-object override first
    if let Some(&(_, ov)) = cfg.per_object_overrides.iter().find(|&&(i, _)| i == obj_idx) {
        return ov.clamp(0.0, 1.0);
    }

    let n = total_objs.max(1) as f64;
    let rel = pos - scene_center;
    let rad = scene_radius.max(0.05);

    let raw = match cfg.mode.as_str() {
        "sequential" => (obj_idx as f64) / n,
        "group12" => {
            let slot = obj_idx % 12;
            let ring = if slot < 6 { 0.0 } else { 0.5 };
            ring + ((slot % 6) as f64 / 6.0) * 0.5
        }
        "left_to_right" => ((rel.x / rad) * 0.5 + 0.5).clamp(0.0, 1.0),
        "top_to_bottom" => (0.5 - (rel.y / rad) * 0.5).clamp(0.0, 1.0),
        "center_outward" => (rel.len() / rad).clamp(0.0, 1.0),
        "radial" => (rel.y.atan2(rel.x) / TAU).rem_euclid(1.0),
        "spiral" => {
            let ang = (rel.y.atan2(rel.x) / TAU).rem_euclid(1.0);
            let r = (rel.x.hypot(rel.y) / rad).clamp(0.0, 1.0);
            (ang * 0.65 + r * 0.35).rem_euclid(1.0)
        }
        "custom_dir" => {
            let d = Vec3::new(cfg.custom_dir[0], cfg.custom_dir[1], cfg.custom_dir[2]);
            let dlen = d.len().max(1e-6);
            let dn = d / dlen;
            ((rel.dot(dn) / rad) * 0.5 + 0.5).clamp(0.0, 1.0)
        }
        "random_seeded" => hash_delay_u(obj_idx, cfg.seed) * cfg.range,
        _ => (obj_idx as f64) / n,
    };

    (raw * cfg.interval).rem_euclid(1.0)
}

/// Evaluate the local delayed phase `t_obj ∈ [0, 1]` for an object/triangle/cloner instance.
/// Guaranteed mathematically seamless when `seamless == true`: `f(t=0.0) == f(t=1.0)`.
pub fn evaluate_object_delay_t(
    cfg: &DelaySystemConfig,
    obj_idx: usize,
    total_objs: usize,
    pos: Vec3,
    scene_center: Vec3,
    scene_radius: f64,
    t: f64,
    seamless: bool,
) -> f64 {
    if !cfg.enabled || cfg.mode == "off" {
        return t;
    }
    let d = compute_normalized_delay(cfg, obj_idx, total_objs, pos, scene_center, scene_radius);
    let spd = if seamless {
        cfg.speed.round().max(1.0)
    } else {
        cfg.speed.max(0.05)
    };
    let shifted = (t * spd - d * cfg.duration + cfg.offset).rem_euclid(1.0);
    apply_delay_easing(shifted, &cfg.easing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_object_delay_modes_are_seamless_and_deterministic() {
        let modes = [
            "sequential",
            "group12",
            "left_to_right",
            "top_to_bottom",
            "center_outward",
            "radial",
            "spiral",
            "custom_dir",
            "random_seeded",
        ];
        let easings = ["linear", "smoothstep", "ease_in_out", "elastic", "bounce"];
        let center = Vec3::ZERO;
        for mode in modes {
            for easing in easings {
                let cfg = DelaySystemConfig {
                    enabled: true,
                    mode: mode.into(),
                    duration: 0.4,
                    interval: 1.0,
                    speed: 1.7,
                    offset: 0.13,
                    seed: 1337,
                    range: 0.9,
                    custom_dir: [0.6, 0.8, 0.0],
                    easing: easing.into(),
                    ..Default::default()
                };
                for idx in 0..12 {
                    let ang = (idx as f64 / 12.0) * TAU;
                    let pos = Vec3::new(ang.cos() * 0.12, ang.sin() * 0.12, 0.02);
                    let t0 = evaluate_object_delay_t(&cfg, idx, 12, pos, center, 0.2, 0.0, true);
                    let t1 = evaluate_object_delay_t(&cfg, idx, 12, pos, center, 0.2, 1.0, true);
                    assert!(
                        (t0 - t1).abs() < 1e-6,
                        "delay seam mismatch mode={} easing={} idx={}: t0={} t1={}",
                        mode, easing, idx, t0, t1
                    );
                }
            }
        }
    }
}
