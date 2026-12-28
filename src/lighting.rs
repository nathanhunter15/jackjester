use crate::json::Json;
use crate::material_dyn::{eval_sacred_pattern, hex_to_vec3};
use crate::math::{Vec3, TAU};

/// Procedural Dynamic Lighting & Shadow Animation system:
/// - Animated Light Projection (gobo / sacred geometry pattern projector)
/// - Volumetric Lighting Beams & Atmospheric Scattering
/// - Animated Shadows (moving/rotating/morphing shadow masks)
/// - Fresnel & Geometric Edge Contour Lighting
/// - Synchronised Light Pulse linked to Per-Object Delays
#[derive(Debug, Clone)]
pub struct DynamicLightingConfig {
    pub enabled: bool,
    pub preset_name: String,
    pub seamless: bool,
    // Animated Light Projection (Sacred Geometry / Procedural Gobo)
    pub proj_enabled: bool,
    pub proj_pattern: String,
    pub proj_intensity: f64,
    pub proj_scale: f64,
    pub proj_speed: f64,
    pub proj_symmetry: f64,
    pub proj_recursion: usize,
    pub proj_color: String,
    pub proj_orbit_deg: f64,
    // Volumetric Lighting
    pub volumetric_enabled: bool,
    pub volumetric_intensity: f64,
    pub volumetric_beams: usize,
    pub volumetric_density: f64,
    pub volumetric_color: String,
    // Animated Shadows
    pub shadow_enabled: bool,
    pub shadow_intensity: f64,
    pub shadow_pattern: String,
    pub shadow_scale: f64,
    pub shadow_speed: f64,
    pub shadow_softness: f64,
    // Fresnel & Edge Lighting
    pub fresnel_enabled: bool,
    pub fresnel_power: f64,
    pub fresnel_intensity: f64,
    pub fresnel_color: String,
    pub edge_glow: f64,
    // Light Pulse & Delay Sync
    pub pulse_enabled: bool,
    pub pulse_amp: f64,
    pub pulse_freq: f64,
    pub sync_with_delay: bool,
    pub follow_object_motion: bool,
}

impl Default for DynamicLightingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset_name: "Custom".into(),
            seamless: true,
            proj_enabled: true,
            proj_pattern: "flower_of_life".into(),
            proj_intensity: 1.35,
            proj_scale: 2.4,
            proj_speed: 1.0,
            proj_symmetry: 6.0,
            proj_recursion: 3,
            proj_color: "#9b4dff".into(),
            proj_orbit_deg: 360.0,
            volumetric_enabled: true,
            volumetric_intensity: 0.55,
            volumetric_beams: 6,
            volumetric_density: 0.45,
            volumetric_color: "#ff2247".into(),
            shadow_enabled: true,
            shadow_intensity: 0.55,
            shadow_pattern: "sri_yantra".into(),
            shadow_scale: 1.8,
            shadow_speed: 1.0,
            shadow_softness: 0.35,
            fresnel_enabled: true,
            fresnel_power: 2.6,
            fresnel_intensity: 1.25,
            fresnel_color: "#ff2247".into(),
            edge_glow: 0.75,
            pulse_enabled: true,
            pulse_amp: 0.45,
            pulse_freq: 2.0,
            sync_with_delay: true,
            follow_object_motion: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedLighting {
    pub projected_rgb: Vec3,
    pub volumetric_rgb: Vec3,
    pub shadow_factor: f64, // 0..1 multiplier (1 = lit, lower = in animated shadow)
    pub fresnel_rgb: Vec3,
    pub pulse_mult: f64,
}

impl DynamicLightingConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("preset_name").and_then(|v| v.as_str()) { c.preset_name = s.to_string(); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }

        if let Some(b) = j.get("proj_enabled").and_then(|v| v.as_bool()) { c.proj_enabled = b; }
        if let Some(s) = j.get("proj_pattern").and_then(|v| v.as_str()) { c.proj_pattern = s.to_lowercase(); }
        if let Some(v) = j.get("proj_intensity").and_then(|v| v.as_f64()) { c.proj_intensity = v.clamp(0.0, 5.0); }
        if let Some(v) = j.get("proj_scale").and_then(|v| v.as_f64()) { c.proj_scale = v.clamp(0.25, 16.0); }
        if let Some(v) = j.get("proj_speed").and_then(|v| v.as_f64()) { c.proj_speed = v; }
        if let Some(v) = j.get("proj_symmetry").and_then(|v| v.as_f64()) { c.proj_symmetry = v.clamp(3.0, 24.0); }
        if let Some(v) = j.get("proj_recursion").and_then(|v| v.as_u64()) { c.proj_recursion = (v as usize).clamp(1, 6); }
        if let Some(s) = j.get("proj_color").and_then(|v| v.as_str()) { c.proj_color = s.to_string(); }
        if let Some(v) = j.get("proj_orbit_deg").and_then(|v| v.as_f64()) { c.proj_orbit_deg = v; }

        if let Some(b) = j.get("volumetric_enabled").and_then(|v| v.as_bool()) { c.volumetric_enabled = b; }
        if let Some(v) = j.get("volumetric_intensity").and_then(|v| v.as_f64()) { c.volumetric_intensity = v.clamp(0.0, 3.0); }
        if let Some(v) = j.get("volumetric_beams").and_then(|v| v.as_u64()) { c.volumetric_beams = (v as usize).clamp(1, 24); }
        if let Some(v) = j.get("volumetric_density").and_then(|v| v.as_f64()) { c.volumetric_density = v.clamp(0.05, 2.0); }
        if let Some(s) = j.get("volumetric_color").and_then(|v| v.as_str()) { c.volumetric_color = s.to_string(); }

        if let Some(b) = j.get("shadow_enabled").and_then(|v| v.as_bool()) { c.shadow_enabled = b; }
        if let Some(v) = j.get("shadow_intensity").and_then(|v| v.as_f64()) { c.shadow_intensity = v.clamp(0.0, 0.95); }
        if let Some(s) = j.get("shadow_pattern").and_then(|v| v.as_str()) { c.shadow_pattern = s.to_lowercase(); }
        if let Some(v) = j.get("shadow_scale").and_then(|v| v.as_f64()) { c.shadow_scale = v.clamp(0.25, 16.0); }
        if let Some(v) = j.get("shadow_speed").and_then(|v| v.as_f64()) { c.shadow_speed = v; }
        if let Some(v) = j.get("shadow_softness").and_then(|v| v.as_f64()) { c.shadow_softness = v.clamp(0.02, 1.0); }

        if let Some(b) = j.get("fresnel_enabled").and_then(|v| v.as_bool()) { c.fresnel_enabled = b; }
        if let Some(v) = j.get("fresnel_power").and_then(|v| v.as_f64()) { c.fresnel_power = v.clamp(0.5, 8.0); }
        if let Some(v) = j.get("fresnel_intensity").and_then(|v| v.as_f64()) { c.fresnel_intensity = v.clamp(0.0, 4.0); }
        if let Some(s) = j.get("fresnel_color").and_then(|v| v.as_str()) { c.fresnel_color = s.to_string(); }
        if let Some(v) = j.get("edge_glow").and_then(|v| v.as_f64()) { c.edge_glow = v.clamp(0.0, 3.0); }

        if let Some(b) = j.get("pulse_enabled").and_then(|v| v.as_bool()) { c.pulse_enabled = b; }
        if let Some(v) = j.get("pulse_amp").and_then(|v| v.as_f64()) { c.pulse_amp = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("pulse_freq").and_then(|v| v.as_f64()) { c.pulse_freq = v.clamp(0.5, 12.0); }
        if let Some(b) = j.get("sync_with_delay").and_then(|v| v.as_bool()) { c.sync_with_delay = b; }
        if let Some(b) = j.get("follow_object_motion").and_then(|v| v.as_bool()) { c.follow_object_motion = b; }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("preset_name", self.preset_name.clone().into());
        o.insert("seamless", self.seamless.into());
        o.insert("proj_enabled", self.proj_enabled.into());
        o.insert("proj_pattern", self.proj_pattern.clone().into());
        o.insert("proj_intensity", self.proj_intensity.into());
        o.insert("proj_scale", self.proj_scale.into());
        o.insert("proj_speed", self.proj_speed.into());
        o.insert("proj_symmetry", self.proj_symmetry.into());
        o.insert("proj_recursion", self.proj_recursion.into());
        o.insert("proj_color", self.proj_color.clone().into());
        o.insert("proj_orbit_deg", self.proj_orbit_deg.into());
        o.insert("volumetric_enabled", self.volumetric_enabled.into());
        o.insert("volumetric_intensity", self.volumetric_intensity.into());
        o.insert("volumetric_beams", self.volumetric_beams.into());
        o.insert("volumetric_density", self.volumetric_density.into());
        o.insert("volumetric_color", self.volumetric_color.clone().into());
        o.insert("shadow_enabled", self.shadow_enabled.into());
        o.insert("shadow_intensity", self.shadow_intensity.into());
        o.insert("shadow_pattern", self.shadow_pattern.clone().into());
        o.insert("shadow_scale", self.shadow_scale.into());
        o.insert("shadow_speed", self.shadow_speed.into());
        o.insert("shadow_softness", self.shadow_softness.into());
        o.insert("fresnel_enabled", self.fresnel_enabled.into());
        o.insert("fresnel_power", self.fresnel_power.into());
        o.insert("fresnel_intensity", self.fresnel_intensity.into());
        o.insert("fresnel_color", self.fresnel_color.clone().into());
        o.insert("edge_glow", self.edge_glow.into());
        o.insert("pulse_enabled", self.pulse_enabled.into());
        o.insert("pulse_amp", self.pulse_amp.into());
        o.insert("pulse_freq", self.pulse_freq.into());
        o.insert("sync_with_delay", self.sync_with_delay.into());
        o.insert("follow_object_motion", self.follow_object_motion.into());
        o
    }
}

pub fn build_lighting_preset(name: &str) -> DynamicLightingConfig {
    let mut c = DynamicLightingConfig {
        enabled: true,
        preset_name: name.to_string(),
        ..Default::default()
    };
    match name.trim().to_lowercase().as_str() {
        "sacred_cathedral" => {
            c.proj_pattern = "flower_of_life".into();
            c.proj_color = "#a855f7".into();
            c.proj_intensity = 1.6;
            c.proj_scale = 2.6;
            c.volumetric_color = "#ff2247".into();
            c.volumetric_intensity = 0.7;
            c.volumetric_beams = 8;
            c.shadow_pattern = "metatrons_cube".into();
            c.shadow_intensity = 0.6;
            c.fresnel_color = "#ff3b6b".into();
            c.fresnel_intensity = 1.3;
        }
        "crimson_vortex" => {
            c.proj_pattern = "fibonacci_spiral".into();
            c.proj_color = "#ff2247".into();
            c.proj_intensity = 1.8;
            c.proj_scale = 2.2;
            c.volumetric_color = "#9b4dff".into();
            c.volumetric_intensity = 0.85;
            c.volumetric_beams = 12;
            c.shadow_pattern = "mandala_radial".into();
            c.shadow_intensity = 0.65;
            c.fresnel_color = "#c084fc".into();
            c.fresnel_intensity = 1.6;
            c.pulse_freq = 3.0;
        }
        "volumetric_prism" => {
            c.proj_pattern = "penrose_tiling".into();
            c.proj_color = "#c084fc".into();
            c.proj_intensity = 1.45;
            c.volumetric_color = "#e879f9".into();
            c.volumetric_intensity = 1.05;
            c.volumetric_beams = 6;
            c.shadow_pattern = "sri_yantra".into();
            c.shadow_intensity = 0.5;
            c.fresnel_color = "#ff2247".into();
            c.fresnel_intensity = 1.4;
        }
        "architectural_gobo" => {
            c.proj_pattern = "metatrons_cube".into();
            c.proj_color = "#f8fafc".into();
            c.proj_intensity = 1.9;
            c.proj_scale = 2.0;
            c.volumetric_enabled = false;
            c.shadow_pattern = "recursive_tessellation".into();
            c.shadow_intensity = 0.78;
            c.fresnel_color = "#9b4dff".into();
            c.fresnel_intensity = 1.1;
        }
        "eclipse_fresnel" => {
            c.proj_pattern = "vesica_piscis".into();
            c.proj_color = "#7c3aed".into();
            c.proj_intensity = 1.2;
            c.volumetric_color = "#ff1744".into();
            c.volumetric_intensity = 0.9;
            c.shadow_pattern = "torus_geometry".into();
            c.shadow_intensity = 0.72;
            c.fresnel_power = 2.0;
            c.fresnel_intensity = 2.2;
            c.fresnel_color = "#ff2247".into();
            c.edge_glow = 1.4;
        }
        _ => {}
    }
    c
}

/// Evaluate animated sacred-geometry light projection, volumetric shafts, animated shadows,
/// Fresnel/edge lighting, and synchronized pulse at any 3D surface point.
pub fn evaluate_dynamic_lighting(
    cfg: &DynamicLightingConfig,
    world_pos: Vec3,
    rest_pos: Vec3,
    normal: Vec3,
    view_dir: Vec3,
    obj_delay_t: f64,
    t: f64,
) -> EvaluatedLighting {
    if !cfg.enabled {
        return EvaluatedLighting {
            projected_rgb: Vec3::ZERO,
            volumetric_rgb: Vec3::ZERO,
            shadow_factor: 1.0,
            fresnel_rgb: Vec3::ZERO,
            pulse_mult: 1.0,
        };
    }

    let te = if cfg.sync_with_delay { obj_delay_t } else { t };
    let snap = |v: f64| if cfg.seamless { v.round().max(1.0) } else { v };
    let pos = if cfg.follow_object_motion { rest_pos } else { world_pos };

    // Synchronised Light Pulse (periodic -> exact t=0 == t=1)
    let pulse_mult = if cfg.pulse_enabled {
        let pf = snap(cfg.pulse_freq);
        1.0 + cfg.pulse_amp * (0.5 - 0.5 * (TAU * pf * te).cos())
    } else {
        1.0
    };

    // 1. Animated Light Projection (Sacred Geometry / Pattern Gobo)
    let mut projected_rgb = Vec3::ZERO;
    if cfg.proj_enabled && cfg.proj_intensity > 1e-4 {
        let ps = snap(cfg.proj_speed);
        let orb_turns = if cfg.seamless {
            (cfg.proj_orbit_deg / 360.0).round()
        } else {
            cfg.proj_orbit_deg / 360.0
        };
        let ang = TAU * orb_turns * te;
        let (ca, sa) = (ang.cos(), ang.sin());
        let px = pos.x * ca - pos.y * sa;
        let py = pos.x * sa + pos.y * ca;
        let puv = [px * cfg.proj_scale + 0.5, py * cfg.proj_scale + 0.5];
        let (val, edge) = eval_sacred_pattern(
            &cfg.proj_pattern,
            puv,
            te * ps,
            0.0,
            cfg.proj_symmetry,
            cfg.proj_recursion,
            0.08,
        );
        let ldir = Vec3::new(ca * 0.45, sa * 0.45, 0.85).normalize();
        let facing = normal.dot(ldir).max(0.15);
        let pcol = hex_to_vec3(&cfg.proj_color);
        projected_rgb = pcol * ((val * 0.45 + edge * 1.15) * cfg.proj_intensity * facing * pulse_mult);
    }

    // 2. Animated Shadows (Moving/Rotating/Morphing Shadow Mask)
    let mut shadow_factor = 1.0;
    if cfg.shadow_enabled && cfg.shadow_intensity > 1e-4 {
        let ss = snap(cfg.shadow_speed);
        let ang = -TAU * ss * te;
        let (ca, sa) = (ang.cos(), ang.sin());
        let sx = pos.x * ca - pos.y * sa;
        let sy = pos.x * sa + pos.y * ca;
        let suv = [sx * cfg.shadow_scale + 0.5, sy * cfg.shadow_scale + 0.5];
        let (sval, sedge) = eval_sacred_pattern(
            &cfg.shadow_pattern,
            suv,
            te * ss,
            0.25,
            cfg.proj_symmetry,
            cfg.proj_recursion.min(4),
            0.06 + cfg.shadow_softness * 0.12,
        );
        let mask = (sval * 0.55 + sedge * 0.75).clamp(0.0, 1.0);
        shadow_factor = (1.0 - cfg.shadow_intensity * (1.0 - mask)).clamp(0.08, 1.0);
    }

    // 3. Volumetric Light Beams & Atmospheric Scattering
    let mut volumetric_rgb = Vec3::ZERO;
    if cfg.volumetric_enabled && cfg.volumetric_intensity > 1e-4 {
        let beams = cfg.volumetric_beams.max(1) as f64;
        let phi = pos.y.atan2(pos.x);
        let shaft = (0.5 + 0.5 * (phi * beams + TAU * te).cos()).powf(3.0 / cfg.volumetric_density.max(0.15));
        let falloff = (1.0 / (1.0 + pos.x.hypot(pos.y) * 2.5)).clamp(0.15, 1.0);
        let vcol = hex_to_vec3(&cfg.volumetric_color);
        volumetric_rgb = vcol * (shaft * falloff * cfg.volumetric_intensity * pulse_mult);
    }

    // 4. Fresnel & Edge Contour Lighting
    let mut fresnel_rgb = Vec3::ZERO;
    if cfg.fresnel_enabled && cfg.fresnel_intensity > 1e-4 {
        let ndv = normal.dot(view_dir).abs().clamp(0.01, 1.0);
        let fres = (1.0 - ndv).powf(cfg.fresnel_power);
        let contour = (0.5 + 0.5 * (TAU * (pos.z * 8.0 - te * 2.0)).sin()).powi(2) * cfg.edge_glow * 0.35;
        let fcol = hex_to_vec3(&cfg.fresnel_color);
        fresnel_rgb = fcol * ((fres * cfg.fresnel_intensity + fres * contour) * pulse_mult);
    }

    EvaluatedLighting {
        projected_rgb,
        volumetric_rgb,
        shadow_factor,
        fresnel_rgb,
        pulse_mult,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_lighting_projection_and_shadows_are_seamless() {
        for preset in [
            "sacred_cathedral",
            "crimson_vortex",
            "volumetric_prism",
            "architectural_gobo",
            "eclipse_fresnel",
        ] {
            let cfg = build_lighting_preset(preset);
            let p = Vec3::new(0.12, -0.08, 0.04);
            let n = Vec3::new(0.2, -0.3, 0.93).normalize();
            let v = Vec3::new(0.0, 0.0, 1.0);
            let l0 = evaluate_dynamic_lighting(&cfg, p, p, n, v, 0.0, 0.0);
            let l1 = evaluate_dynamic_lighting(&cfg, p, p, n, v, 1.0, 1.0);
            assert!((l0.projected_rgb - l1.projected_rgb).len() < 1e-5, "proj seam in {}", preset);
            assert!((l0.volumetric_rgb - l1.volumetric_rgb).len() < 1e-5, "vol seam in {}", preset);
            assert!((l0.shadow_factor - l1.shadow_factor).abs() < 1e-5, "shadow seam in {}", preset);
            assert!((l0.fresnel_rgb - l1.fresnel_rgb).len() < 1e-5, "fresnel seam in {}", preset);
        }
    }
}
