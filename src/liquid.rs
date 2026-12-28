use crate::gears::mesh_centroid;
use crate::json::Json;
use crate::material_dyn::hex_to_vec3;
use crate::math::{Vec3, PI, TAU};
use crate::scene::Scene;

/// Generative Liquid Simulation & Geometry Morphing configuration.
#[derive(Debug, Clone)]
pub struct LiquidConfig {
    pub enabled: bool,
    /// artistic | physical | mercury | crystal_water | plasma_fluid
    pub mode: String,
    pub influence: f64,
    pub viscosity: f64,
    pub density: f64,
    pub pressure: f64,
    pub gravity: f64,
    pub surface_tension: f64,
    pub turbulence: f64,
    pub swirl: f64,
    pub splash_amp: f64,
    pub drip_amp: f64,
    pub speed: f64,
    pub seamless: bool,
    /// none | sphere | torus | flower_of_life | fibonacci_spiral | platonic | cellular | fractal | droplets
    pub morph_target: String,
    pub morph_blend: f64,
    pub morph_animate: bool,
    pub morph_speed: f64,
    pub refraction_ior: f64,
    pub dispersion: f64,
    pub caustics: f64,
    pub fresnel_boost: f64,
    pub color1: String,
    pub color2: String,
    pub opacity: f64,
}

impl Default for LiquidConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "mercury".into(),
            influence: 0.65,
            viscosity: 0.35,
            density: 1.0,
            pressure: 0.25,
            gravity: 0.20,
            surface_tension: 0.45,
            turbulence: 0.45,
            swirl: 0.60,
            splash_amp: 0.22,
            drip_amp: 0.28,
            speed: 1.0,
            seamless: true,
            morph_target: "none".into(),
            morph_blend: 0.55,
            morph_animate: true,
            morph_speed: 1.0,
            refraction_ior: 1.42,
            dispersion: 0.35,
            caustics: 0.65,
            fresnel_boost: 1.25,
            color1: "#9b4dff".into(),
            color2: "#ff2247".into(),
            opacity: 0.92,
        }
    }
}

impl LiquidConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("mode").and_then(|v| v.as_str()) { c.mode = s.to_lowercase(); }
        if let Some(v) = j.get("influence").and_then(|v| v.as_f64()) { c.influence = v.clamp(0.0, 1.5); }
        if let Some(v) = j.get("viscosity").and_then(|v| v.as_f64()) { c.viscosity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("density").and_then(|v| v.as_f64()) { c.density = v.clamp(0.2, 3.0); }
        if let Some(v) = j.get("pressure").and_then(|v| v.as_f64()) { c.pressure = v.clamp(-0.6, 1.5); }
        if let Some(v) = j.get("gravity").and_then(|v| v.as_f64()) { c.gravity = v.clamp(-1.0, 1.5); }
        if let Some(v) = j.get("surface_tension").and_then(|v| v.as_f64()) { c.surface_tension = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("turbulence").and_then(|v| v.as_f64()) { c.turbulence = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("swirl").and_then(|v| v.as_f64()) { c.swirl = v.clamp(-3.0, 3.0); }
        if let Some(v) = j.get("splash_amp").and_then(|v| v.as_f64()) { c.splash_amp = v.clamp(0.0, 1.5); }
        if let Some(v) = j.get("drip_amp").and_then(|v| v.as_f64()) { c.drip_amp = v.clamp(0.0, 1.5); }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { c.speed = v.clamp(0.25, 6.0); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }
        if let Some(s) = j.get("morph_target").and_then(|v| v.as_str()) { c.morph_target = s.to_lowercase(); }
        if let Some(v) = j.get("morph_blend").and_then(|v| v.as_f64()) { c.morph_blend = v.clamp(0.0, 1.0); }
        if let Some(b) = j.get("morph_animate").and_then(|v| v.as_bool()) { c.morph_animate = b; }
        if let Some(v) = j.get("morph_speed").and_then(|v| v.as_f64()) { c.morph_speed = v.clamp(0.25, 4.0); }
        if let Some(v) = j.get("refraction_ior").and_then(|v| v.as_f64()) { c.refraction_ior = v.clamp(1.0, 2.4); }
        if let Some(v) = j.get("dispersion").and_then(|v| v.as_f64()) { c.dispersion = v.clamp(0.0, 1.5); }
        if let Some(v) = j.get("caustics").and_then(|v| v.as_f64()) { c.caustics = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("fresnel_boost").and_then(|v| v.as_f64()) { c.fresnel_boost = v.clamp(0.0, 3.0); }
        if let Some(s) = j.get("color1").and_then(|v| v.as_str()) { c.color1 = s.to_string(); }
        if let Some(s) = j.get("color2").and_then(|v| v.as_str()) { c.color2 = s.to_string(); }
        if let Some(v) = j.get("opacity").and_then(|v| v.as_f64()) { c.opacity = v.clamp(0.15, 1.0); }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("mode", self.mode.clone().into());
        o.insert("influence", self.influence.into());
        o.insert("viscosity", self.viscosity.into());
        o.insert("density", self.density.into());
        o.insert("pressure", self.pressure.into());
        o.insert("gravity", self.gravity.into());
        o.insert("surface_tension", self.surface_tension.into());
        o.insert("turbulence", self.turbulence.into());
        o.insert("swirl", self.swirl.into());
        o.insert("splash_amp", self.splash_amp.into());
        o.insert("drip_amp", self.drip_amp.into());
        o.insert("speed", self.speed.into());
        o.insert("seamless", self.seamless.into());
        o.insert("morph_target", self.morph_target.clone().into());
        o.insert("morph_blend", self.morph_blend.into());
        o.insert("morph_animate", self.morph_animate.into());
        o.insert("morph_speed", self.morph_speed.into());
        o.insert("refraction_ior", self.refraction_ior.into());
        o.insert("dispersion", self.dispersion.into());
        o.insert("caustics", self.caustics.into());
        o.insert("fresnel_boost", self.fresnel_boost.into());
        o.insert("color1", self.color1.clone().into());
        o.insert("color2", self.color2.clone().into());
        o.insert("opacity", self.opacity.into());
        o
    }
}

fn eval_morph_target(rel: Vec3, rad: f64, target: &str, ph: f64) -> Vec3 {
    let len = rel.len().max(1e-5);
    let dir = rel / len;
    let theta = rel.y.atan2(rel.x);
    let phi = (rel.z / len).clamp(-1.0, 1.0).acos();
    match target {
        "sphere" => dir * (rad * 0.85),
        "torus" => {
            let maj = rad * 0.72;
            let min = rad * 0.24;
            let ring = Vec3::new(theta.cos() * maj, theta.sin() * maj, 0.0);
            let to_p = rel - ring;
            let tl = to_p.len().max(1e-5);
            ring + (to_p / tl) * min
        }
        "flower_of_life" => {
            let petal = 1.0 + 0.28 * (6.0 * theta + ph).cos();
            let r = rad * 0.78 * petal;
            Vec3::new(theta.cos() * r, theta.sin() * r, rel.z * 0.35 + 0.03 * rad * (3.0 * theta - ph).sin())
        }
        "fibonacci_spiral" => {
            let twist = theta + (len / rad) * 3.14159 + 0.3 * ph.sin();
            let r = rad * (0.25 + 0.75 * (len / rad).clamp(0.0, 1.0).sqrt());
            Vec3::new(twist.cos() * r, twist.sin() * r, (phi / PI - 0.5) * rad * 0.7)
        }
        "platonic" => {
            let l1 = (rel.x.abs() + rel.y.abs() + rel.z.abs()).max(1e-5);
            rel * (rad * 0.92 / l1)
        }
        "cellular" => {
            let h = 1.0 + 0.34 * (5.0 * theta + ph).sin() * (4.0 * phi - ph).sin();
            dir * (rad * 0.76 * h)
        }
        "fractal" => {
            let fx = (rel.x / rad * 2.0).sin() * rad * 0.55;
            let fy = (rel.y / rad * 2.0).sin() * rad * 0.55;
            let fz = (rel.z / rad * 2.0 + ph).cos() * rad * 0.45;
            Vec3::new(fx, fy, fz) + dir * (rad * 0.35)
        }
        "droplets" => {
            let idx = ((theta.rem_euclid(TAU) / TAU) * 6.0).floor() as usize % 6;
            let a = (idx as f64 / 6.0) * TAU + 0.25 * ph.sin();
            let c = Vec3::new(a.cos() * rad * 0.68, a.sin() * rad * 0.68, 0.14 * rad * (ph + idx as f64).sin());
            let d = rel - c;
            let dl = d.len().max(1e-5);
            c + (d / dl) * (rad * 0.24)
        }
        _ => rel,
    }
}

/// Apply real-time / offline Generative Liquid Simulation & Geometry Morphing to a `Scene`.
/// Strictly 1-periodic in `t ∈ [0, 1]` when `cfg.seamless == true`.
pub fn apply_liquid_and_morph_to_scene(scene: &mut Scene, cfg: &LiquidConfig, t: f64) {
    if !cfg.enabled {
        return;
    }
    let has_morph = cfg.morph_target != "none" && cfg.morph_blend > 1e-4;
    if cfg.influence <= 1e-4 && !has_morph {
        return;
    }

    let mut sum = Vec3::ZERO;
    let mut count = 0usize;
    let mut min_p = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
    let mut max_p = Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in &scene.parts {
        if p.mesh.is_sheet { continue; }
        sum += mesh_centroid(&p.mesh);
        count += 1;
        let bb = p.mesh.aabb();
        min_p = min_p.min(bb.min);
        max_p = max_p.max(bb.max);
    }
    if count == 0 {
        return;
    }
    let center = sum / (count as f64);
    let rad = ((max_p - min_p).len() * 0.5).max(0.05);

    let spd = if cfg.seamless { cfg.speed.round().max(1.0) } else { cfg.speed };
    let ph = TAU * spd * t;
    let m_spd = if cfg.seamless { cfg.morph_speed.round().max(1.0) } else { cfg.morph_speed };
    let morph_k = if has_morph {
        if cfg.morph_animate {
            cfg.morph_blend * (0.5 - 0.5 * (TAU * m_spd * t).cos())
        } else {
            cfg.morph_blend
        }
    } else {
        0.0
    };

    let visc_damp = (1.15 - 0.72 * cfg.viscosity).clamp(0.25, 1.1);
    let inf = cfg.influence * visc_damp;
    let c1 = hex_to_vec3(&cfg.color1);
    let c2 = hex_to_vec3(&cfg.color2);

    for (pi, part) in scene.parts.iter_mut().enumerate() {
        if part.mesh.is_sheet { continue; }
        let part_ph = (pi as f64) * 0.42;

        for v in &mut part.mesh.verts {
            let mut rel = *v - center;
            if morph_k > 1e-4 {
                let target_rel = eval_morph_target(rel, rad, &cfg.morph_target, ph);
                rel = rel.lerp(target_rel, morph_k);
            }
            if inf > 1e-4 {
                let len = rel.len().max(1e-5);
                let dir = rel / len;
                let r_norm = (len / rad).min(2.0);
                let theta = rel.y.atan2(rel.x);

                if cfg.surface_tension > 1e-4 {
                    let rounded = dir * (rad * 0.78);
                    rel = rel.lerp(rounded, cfg.surface_tension * 0.35 * inf);
                }
                if cfg.swirl.abs() > 1e-4 {
                    let sw_ang = cfg.swirl * inf * 0.55 * (1.0 - 0.35 * r_norm) * (ph + part_ph).sin();
                    let (cs, sn) = (sw_ang.cos(), sw_ang.sin());
                    let nx = rel.x * cs - rel.y * sn;
                    let ny = rel.x * sn + rel.y * cs;
                    rel.x = nx;
                    rel.y = ny;
                }
                let f = 3.2 * cfg.density;
                let wx = (rel.y / rad * f * PI + ph + part_ph).sin() * (rel.z / rad * f * PI - ph).cos();
                let wy = (rel.z / rad * f * PI + ph).sin() * (rel.x / rad * f * PI - ph + part_ph).cos();
                let wz = (rel.x / rad * f * PI - ph).cos() * (rel.y / rad * f * PI + ph).sin();
                rel += Vec3::new(wx, wy, wz) * (rad * 0.14 * cfg.turbulence * inf);

                let p_wave = cfg.pressure * (0.6 + 0.4 * (ph + r_norm * 3.0).sin()) * inf * 0.14;
                rel += dir * (rad * p_wave);

                let bottom_mask = ((-dir.z).max(0.0)).powf(2.0);
                let drip_lobe = (0.5 + 0.5 * (theta * 5.0 + ph).cos()).powf(3.0);
                let sag = cfg.gravity * 0.10 * rad * inf * (0.35 + 0.65 * bottom_mask);
                let drip = cfg.drip_amp * 0.24 * rad * inf * bottom_mask * drip_lobe * (0.5 - 0.5 * (ph * 2.0 + theta).cos());
                rel.z -= sag + drip;

                if cfg.splash_amp > 1e-4 {
                    let crown = (0.5 + 0.5 * (theta * 7.0 - ph).sin()).powf(4.0);
                    let pulse = 0.5 - 0.5 * (ph * 2.0).cos();
                    rel += Vec3::new(dir.x, dir.y, dir.z + 0.45) * (rad * 0.18 * cfg.splash_amp * inf * crown * pulse);
                }
            }
            *v = center + rel;
        }

        match cfg.mode.as_str() {
            "mercury" => {
                part.material.metallic = 0.96;
                part.material.roughness = 0.06;
                part.material.clearcoat = 1.0;
                part.material.albedo = part.material.albedo.lerp(c1.lerp(c2, 0.35), 0.45);
            }
            "crystal_water" => {
                part.material.metallic = 0.08;
                part.material.roughness = 0.04;
                part.material.transmission = (0.78 * cfg.opacity).clamp(0.2, 0.92);
                part.material.ior = cfg.refraction_ior;
                part.material.clearcoat = 1.0;
                part.material.albedo = c1.lerp(Vec3::ONE, 0.45);
            }
            "plasma_fluid" => {
                part.material.metallic = 0.45;
                part.material.roughness = 0.12;
                part.material.emission = c1.lerp(c2, 0.5) * (0.75 + 0.65 * cfg.caustics);
                part.material.clearcoat = 0.9;
            }
            _ => {
                part.material.roughness = (part.material.roughness * 0.45).clamp(0.05, 0.35);
                part.material.clearcoat = 0.92;
                part.material.ior = cfg.refraction_ior;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{Material, Part};

    #[test]
    fn liquid_simulation_and_all_morph_targets_loop_seamlessly() {
        let mut base = Scene::default();
        base.parts.push(Part {
            name: "LiquidTest".into(),
            group: None,
            mesh: Mesh::make_sphere(0.22, 20),
            material: Material::default(),
            smooth_angle: 60.0,
        });
        let targets = [
            "none", "sphere", "torus", "flower_of_life", "fibonacci_spiral",
            "platonic", "cellular", "fractal", "droplets",
        ];
        for tgt in targets {
            let cfg = LiquidConfig {
                enabled: true,
                mode: "mercury".into(),
                influence: 0.8,
                morph_target: tgt.into(),
                morph_blend: 0.75,
                morph_animate: true,
                seamless: true,
                ..Default::default()
            };
            let mut s0 = base.clone();
            let mut s1 = base.clone();
            apply_liquid_and_morph_to_scene(&mut s0, &cfg, 0.0);
            apply_liquid_and_morph_to_scene(&mut s1, &cfg, 1.0);
            let mut max_err = 0.0f64;
            for (v0, v1) in s0.parts[0].mesh.verts.iter().zip(s1.parts[0].mesh.verts.iter()) {
                max_err = max_err.max((*v1 - *v0).len());
            }
            assert!(max_err < 1e-6, "liquid morph '{}' not seamless: err={:.8}", tgt, max_err);
        }
    }
}
