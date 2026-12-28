use std::path::{Path, PathBuf};

use crate::json::Json;
use crate::math::{Mat4, Rng, Vec3, TAU};
use crate::scene::Scene;
use crate::trifx::TriFxConfig;

// ==================== PROCEDURAL ROTATION VARIATION GENERATOR ====================

#[derive(Debug, Clone)]
pub struct RotationGenParams {
    pub count: usize,
    pub seed: u64,
    pub min_angle: f64,
    pub max_angle: f64,
    pub min_speed: f64,
    pub max_speed: f64,
    pub intensity: f64,       // 0..1 randomization strength
    pub axes: String,         // "x"|"y"|"z"|"xy"|"xz"|"yz"|"xyz"
    pub combined_axes: bool,  // true = rotate all active axes together; false = emphasize primary axis per variation
    pub duration_sec: f64,
    pub fps: usize,
    pub seamless: bool,
    pub continuous: bool,
    pub easing: String,       // "linear" | "ease_in_out" | "sine" | "bounce"
}

impl Default for RotationGenParams {
    fn default() -> Self {
        Self {
            count: 6,
            seed: 42,
            min_angle: 0.0,
            max_angle: 360.0,
            min_speed: 1.0,
            max_speed: 3.0,
            intensity: 1.0,
            axes: "xyz".to_string(),
            combined_axes: true,
            duration_sec: 3.0,
            fps: 24,
            seamless: true,
            continuous: true,
            easing: "linear".to_string(),
        }
    }
}

impl RotationGenParams {
    pub fn from_json(j: &Json) -> Self {
        let mut p = Self::default();
        if let Some(v) = j.get("count").and_then(|v| v.as_u64()) {
            p.count = (v as usize).clamp(1, 64);
        }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) {
            p.seed = v;
        }
        if let Some(v) = j.get("min_angle").and_then(|v| v.as_f64()) {
            p.min_angle = v;
        }
        if let Some(v) = j.get("max_angle").and_then(|v| v.as_f64()) {
            p.max_angle = v;
        }
        if let Some(v) = j.get("min_speed").and_then(|v| v.as_f64()) {
            p.min_speed = v.max(0.05);
        }
        if let Some(v) = j.get("max_speed").and_then(|v| v.as_f64()) {
            p.max_speed = v.max(p.min_speed);
        }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) {
            p.intensity = v.clamp(0.0, 2.0);
        }
        if let Some(s) = j.get("axes").or_else(|| j.get("axis")).and_then(|v| v.as_str()) {
            p.axes = s.to_lowercase();
        }
        if let Some(b) = j.get("combined_axes").and_then(|v| v.as_bool()) {
            p.combined_axes = b;
        }
        if let Some(v) = j.get("duration").or_else(|| j.get("duration_sec")).and_then(|v| v.as_f64()) {
            p.duration_sec = v.clamp(0.2, 120.0);
        }
        if let Some(v) = j.get("fps").and_then(|v| v.as_u64()) {
            p.fps = (v as usize).clamp(1, 120);
        }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) {
            p.seamless = b;
        }
        if let Some(b) = j.get("continuous").and_then(|v| v.as_bool()) {
            p.continuous = b;
        }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) {
            p.easing = s.to_lowercase();
        }
        p
    }
}

#[derive(Debug, Clone)]
pub struct RotationVariation {
    pub id: usize,
    pub name: String,
    pub x_deg: f64,
    pub y_deg: f64,
    pub z_deg: f64,
    pub speed: f64,
    pub direction: f64,     // +1.0 or -1.0
    pub start_angle: f64,   // degrees
    pub phase_offset: f64,  // 0..1
    pub amplitude: f64,     // multiplier 0..2
    pub duration_sec: f64,
    pub fps: usize,
    pub easing: String,
    pub seamless: bool,
    pub continuous: bool,
}

impl Default for RotationVariation {
    fn default() -> Self {
        Self {
            id: 1,
            name: "Var 01".to_string(),
            x_deg: 0.0,
            y_deg: 0.0,
            z_deg: 360.0,
            speed: 1.0,
            direction: 1.0,
            start_angle: 0.0,
            phase_offset: 0.0,
            amplitude: 1.0,
            duration_sec: 3.0,
            fps: 24,
            easing: "linear".to_string(),
            seamless: true,
            continuous: true,
        }
    }
}

impl RotationVariation {
    pub fn from_json(j: &Json) -> Self {
        let mut v = Self::default();
        if let Some(n) = j.get("id").and_then(|x| x.as_u64()) {
            v.id = n as usize;
        }
        if let Some(s) = j.get("name").and_then(|x| x.as_str()) {
            v.name = s.to_string();
        }
        if let Some(x) = j.get("x").or_else(|| j.get("x_deg")).and_then(|x| x.as_f64()) {
            v.x_deg = x;
        }
        if let Some(y) = j.get("y").or_else(|| j.get("y_deg")).and_then(|x| x.as_f64()) {
            v.y_deg = y;
        }
        if let Some(z) = j.get("z").or_else(|| j.get("z_deg")).and_then(|x| x.as_f64()) {
            v.z_deg = z;
        }
        if let Some(s) = j.get("speed").and_then(|x| x.as_f64()) {
            v.speed = s;
        }
        if let Some(d) = j.get("direction").and_then(|x| x.as_f64()) {
            v.direction = if d < 0.0 { -1.0 } else { 1.0 };
        }
        if let Some(s) = j.get("start_angle").and_then(|x| x.as_f64()) {
            v.start_angle = s;
        }
        if let Some(p) = j.get("phase_offset").or_else(|| j.get("phase")).and_then(|x| x.as_f64()) {
            v.phase_offset = p;
        }
        if let Some(a) = j.get("amplitude").and_then(|x| x.as_f64()) {
            v.amplitude = a;
        }
        if let Some(d) = j.get("duration_sec").or_else(|| j.get("duration")).and_then(|x| x.as_f64()) {
            v.duration_sec = d.max(0.1);
        }
        if let Some(f) = j.get("fps").and_then(|x| x.as_u64()) {
            v.fps = (f as usize).clamp(1, 120);
        }
        if let Some(e) = j.get("easing").and_then(|x| x.as_str()) {
            v.easing = e.to_lowercase();
        }
        if let Some(b) = j.get("seamless").and_then(|x| x.as_bool()) {
            v.seamless = b;
        }
        if let Some(b) = j.get("continuous").and_then(|x| x.as_bool()) {
            v.continuous = b;
        }
        v
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.into());
        o.insert("name", self.name.clone().into());
        o.insert("x_deg", self.x_deg.into());
        o.insert("y_deg", self.y_deg.into());
        o.insert("z_deg", self.z_deg.into());
        o.insert("speed", self.speed.into());
        o.insert("direction", self.direction.into());
        o.insert("start_angle", self.start_angle.into());
        o.insert("phase_offset", self.phase_offset.into());
        o.insert("amplitude", self.amplitude.into());
        o.insert("duration_sec", self.duration_sec.into());
        o.insert("fps", self.fps.into());
        o.insert("easing", self.easing.clone().into());
        o.insert("seamless", self.seamless.into());
        o.insert("continuous", self.continuous.into());
        o
    }

    /// Evaluate exact (rx, ry, rz) degrees at normalized loop time `t` in [0, 1].
    /// When `seamless == true`, `eval_degrees(0.0) == eval_degrees(1.0) (mod 360)`.
    pub fn eval_degrees(&self, t: f64) -> Vec3 {
        let u = (t + self.phase_offset).rem_euclid(1.0);
        let eased = match self.easing.as_str() {
            "ease_in_out" => u * u * (3.0 - 2.0 * u),
            "sine" => 0.5 - 0.5 * (TAU * u).cos(),
            "bounce" => (TAU * u).sin().abs(),
            _ => u,
        };
        if self.seamless {
            if self.continuous {
                // Quantize total per-loop rotation to integer multiples of 360° where non-zero
                let snap = |deg: f64| -> f64 {
                    if deg.abs() < 1e-3 {
                        0.0
                    } else {
                        let revs = ((deg * self.speed * self.amplitude) / 360.0).round();
                        let revs = if revs.abs() < 1.0 { deg.signum() } else { revs };
                        revs * 360.0
                    }
                };
                let dir = self.direction;
                let s = self.start_angle;
                let rx = if self.x_deg.abs() > 1e-3 { s + dir * snap(self.x_deg) * eased } else { 0.0 };
                let ry = if self.y_deg.abs() > 1e-3 { s + dir * snap(self.y_deg) * eased } else { 0.0 };
                let rz = if self.z_deg.abs() > 1e-3 { s + dir * snap(self.z_deg) * eased } else { 0.0 };
                Vec3::new(rx, ry, rz)
            } else {
                // Periodic oscillation returning identically to start_angle at t=0 and t=1
                let k = self.speed.round().max(1.0);
                let wave = (TAU * (k * t + self.phase_offset)).sin() * self.direction * self.amplitude;
                Vec3::new(
                    self.start_angle + self.x_deg * wave,
                    self.start_angle + self.y_deg * wave,
                    self.start_angle + self.z_deg * wave,
                )
            }
        } else {
            let factor = self.direction * self.speed * self.amplitude * eased;
            Vec3::new(
                self.start_angle + self.x_deg * factor,
                self.start_angle + self.y_deg * factor,
                self.start_angle + self.z_deg * factor,
            )
        }
    }
}

pub fn generate_variations(params: &RotationGenParams) -> Vec<RotationVariation> {
    let mut rng = Rng::new(params.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_5A5A);
    let ax_x = params.axes.contains('x') || params.axes.is_empty();
    let ax_y = params.axes.contains('y') || params.axes.is_empty();
    let ax_z = params.axes.contains('z') || params.axes.is_empty();
    let span_ang = params.max_angle - params.min_angle;
    let span_spd = params.max_speed - params.min_speed;

    let mut out = Vec::with_capacity(params.count);
    for i in 0..params.count {
        let mut pick_ang = |enabled: bool| -> f64 {
            if !enabled {
                return 0.0;
            }
            let raw = params.min_angle + rng.f64() * span_ang * params.intensity;
            // Snap gently to clean 5-degree increments for readable tables
            (raw / 5.0).round() * 5.0
        };

        let (x_deg, y_deg, mut z_deg) = if params.combined_axes {
            (pick_ang(ax_x), pick_ang(ax_y), pick_ang(ax_z))
        } else {
            // Independent axis focus per variation
            let enabled: Vec<usize> = [ax_x, ax_y, ax_z]
                .iter()
                .enumerate()
                .filter(|(_, &b)| b)
                .map(|(idx, _)| idx)
                .collect();
            let chosen = if enabled.is_empty() { 2 } else { enabled[i % enabled.len()] };
            (
                if chosen == 0 { pick_ang(true) } else { 0.0 },
                if chosen == 1 { pick_ang(true) } else { 0.0 },
                if chosen == 2 { pick_ang(true) } else { 0.0 },
            )
        };
        if x_deg.abs() + y_deg.abs() + z_deg.abs() < 1.0 {
            z_deg = 180.0;
        }

        let raw_spd = params.min_speed + rng.f64() * span_spd;
        let speed = if params.seamless {
            raw_spd.round().max(1.0)
        } else {
            (raw_spd * 20.0).round() / 20.0
        };
        let direction = if rng.f64() >= 0.5 { 1.0 } else { -1.0 };
        let start_angle = ((rng.f64() * 360.0 * params.intensity) / 15.0).round() * 15.0;
        let phase_offset = ((rng.f64() * params.intensity) * 100.0).round() / 100.0;
        let amplitude = ((0.65 + rng.f64() * 0.7 * params.intensity) * 100.0).round() / 100.0;

        out.push(RotationVariation {
            id: i + 1,
            name: format!("Var {:02}", i + 1),
            x_deg,
            y_deg,
            z_deg,
            speed,
            direction,
            start_angle,
            phase_offset,
            amplitude,
            duration_sec: params.duration_sec,
            fps: params.fps,
            easing: params.easing.clone(),
            seamless: params.seamless,
            continuous: params.continuous,
        });
    }
    out
}

/// Apply a RotationVariation non-destructively to the target part (or all non-sheet parts) around its centroid.
pub fn apply_rotation_variation(scene: &mut Scene, target_part: Option<&str>, var: &RotationVariation, t: f64) {
    let deg = var.eval_degrees(t);
    if deg.len_sq() < 1e-12 {
        return;
    }
    let rot_m = Mat4::rot_z(deg.z) * Mat4::rot_y(deg.y) * Mat4::rot_x(deg.x);
    for part in &mut scene.parts {
        if part.mesh.is_sheet {
            continue;
        }
        if let Some(tp) = target_part {
            if !tp.is_empty() && tp != "all" && part.name != tp {
                continue;
            }
        }
        let c = part.mesh.aabb().center();
        let m = Mat4::translate(c.x, c.y, c.z) * rot_m * Mat4::translate(-c.x, -c.y, -c.z);
        part.mesh.transform(m);
    }
}

// ==================== REUSABLE SHAPE PRESETS ====================

#[derive(Debug, Clone)]
pub struct ShapePreset {
    pub name: String,
    pub description: String,
    pub part_name: String,
    pub script_source: String,
    pub part_snippet: String,
    pub material: String,
    pub render_mode: String,
    pub shader_config: Json,
    pub tri_fx: TriFxConfig,
    pub rotation_variation: Option<RotationVariation>,
    pub default_width: usize,
    pub default_height: usize,
    pub default_spp: usize,
    pub default_transparent: bool,
}

impl ShapePreset {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("name", self.name.clone().into());
        o.insert("description", self.description.clone().into());
        o.insert("part_name", self.part_name.clone().into());
        o.insert("script_source", self.script_source.clone().into());
        o.insert("part_snippet", self.part_snippet.clone().into());
        o.insert("material", self.material.clone().into());
        o.insert("render_mode", self.render_mode.clone().into());
        o.insert("shader_config", self.shader_config.clone());
        o.insert("tri_fx", self.tri_fx.to_json());
        if let Some(ref rv) = self.rotation_variation {
            o.insert("rotation_variation", rv.to_json());
        }
        let mut dr = Json::obj();
        dr.insert("width", self.default_width.into());
        dr.insert("height", self.default_height.into());
        dr.insert("spp", self.default_spp.into());
        dr.insert("transparent", self.default_transparent.into());
        o.insert("default_render", dr);
        o
    }

    pub fn from_json(j: &Json) -> Result<Self, String> {
        let name = j
            .get("name")
            .and_then(|v| v.as_str())
            .ok_or("preset missing 'name'")?
            .to_string();
        let description = j
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let part_name = j
            .get("part_name")
            .and_then(|v| v.as_str())
            .unwrap_or("shape")
            .to_string();
        let script_source = j
            .get("script_source")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let part_snippet = j
            .get("part_snippet")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let material = j
            .get("material")
            .and_then(|v| v.as_str())
            .unwrap_or("chrome")
            .to_string();
        let render_mode = j
            .get("render_mode")
            .and_then(|v| v.as_str())
            .unwrap_or("pathtrace")
            .to_string();
        let shader_config = j
            .get("shader_config")
            .cloned()
            .unwrap_or_else(Json::obj);
        let tri_fx = j
            .get("tri_fx")
            .map(TriFxConfig::from_json)
            .unwrap_or_default();
        let rotation_variation = j.get("rotation_variation").map(RotationVariation::from_json);
        let dr = j.get("default_render");
        let default_width = dr.and_then(|d| d.get("width")).and_then(|v| v.as_u64()).unwrap_or(1920) as usize;
        let default_height = dr.and_then(|d| d.get("height")).and_then(|v| v.as_u64()).unwrap_or(1080) as usize;
        let default_spp = dr.and_then(|d| d.get("spp")).and_then(|v| v.as_u64()).unwrap_or(48) as usize;
        let default_transparent = dr.and_then(|d| d.get("transparent")).and_then(|v| v.as_bool()).unwrap_or(true);

        Ok(Self {
            name,
            description,
            part_name,
            script_source,
            part_snippet,
            material,
            render_mode,
            shader_config,
            tri_fx,
            rotation_variation,
            default_width,
            default_height,
            default_spp,
            default_transparent,
        })
    }
}

pub fn preset_slug(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "preset".to_string()
    } else {
        s
    }
}

pub fn presets_dir(work_dir: &Path) -> PathBuf {
    work_dir.join("presets")
}

/// Extract a non-destructive procedural snippet for `part_name` from a full Bobby script.
/// Keeps all `param(...)`, `let ...`, and `mat ...` definitions plus the target `part` block
/// so the preset stays 100% procedural and editable!
pub fn extract_part_snippet(script: &str, part_name: &str) -> String {
    let mut out = Vec::new();
    let lines: Vec<&str> = script.lines().collect();
    let mut i = 0;
    let mut found_part = false;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with(&format!("part {} ", part_name))
            || trimmed.starts_with(&format!("part {}=", part_name))
        {
            found_part = true;
            out.push(lines[i].to_string());
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                out.push(lines[i].to_string());
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    if found_part {
        out.join("\n")
    } else {
        script.to_string()
    }
}

pub fn save_preset(work_dir: &Path, preset: &ShapePreset) -> Result<PathBuf, String> {
    let dir = presets_dir(work_dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("failed to create presets dir: {}", e))?;
    let path = dir.join(format!("{}.json", preset_slug(&preset.name)));
    std::fs::write(&path, preset.to_json().to_string_pretty())
        .map_err(|e| format!("failed to write preset: {}", e))?;
    Ok(path)
}

pub fn load_preset(work_dir: &Path, name: &str) -> Result<ShapePreset, String> {
    let dir = presets_dir(work_dir);
    let path = dir.join(format!("{}.json", preset_slug(name)));
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("preset '{}' not found ({}): {}", name, path.display(), e))?;
    let j = Json::parse(&raw)?;
    ShapePreset::from_json(&j)
}

pub fn list_presets(work_dir: &Path) -> Vec<ShapePreset> {
    let dir = presets_dir(work_dir);
    let mut out = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut paths: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
            .collect();
        paths.sort();
        for p in paths {
            if let Ok(raw) = std::fs::read_to_string(&p) {
                if let Ok(j) = Json::parse(&raw) {
                    if let Ok(preset) = ShapePreset::from_json(&j) {
                        out.push(preset);
                    }
                }
            }
        }
    }
    out
}

pub fn delete_preset(work_dir: &Path, name: &str) -> Result<(), String> {
    let path = presets_dir(work_dir).join(format!("{}.json", preset_slug(name)));
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| format!("delete failed: {}", e))?;
    }
    Ok(())
}

pub fn rename_preset(work_dir: &Path, old_name: &str, new_name: &str) -> Result<ShapePreset, String> {
    let mut p = load_preset(work_dir, old_name)?;
    let _ = delete_preset(work_dir, old_name);
    p.name = new_name.to_string();
    save_preset(work_dir, &p)?;
    Ok(p)
}

pub fn duplicate_preset(work_dir: &Path, name: &str, new_name: &str) -> Result<ShapePreset, String> {
    let mut p = load_preset(work_dir, name)?;
    p.name = new_name.to_string();
    save_preset(work_dir, &p)?;
    Ok(p)
}
