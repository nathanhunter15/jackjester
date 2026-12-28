use crate::json::Json;
use crate::math::{fbm3, Mat4, Vec3, TAU};
use crate::mesh::Mesh;
use crate::scene::Scene;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TriBehavior {
    None,
    Explode,
    Spin,
    Echo,
    Wave,
    Scatter,
    Reassemble,
    Morph,
    Random,
    Sequential,
    Radial,
    Alternating,
    Noise,
}

impl TriBehavior {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "explode" => Self::Explode,
            "spin" => Self::Spin,
            "echo" | "echo_rotation" => Self::Echo,
            "wave" => Self::Wave,
            "scatter" | "random_scatter" => Self::Scatter,
            "reassemble" => Self::Reassemble,
            "morph" => Self::Morph,
            "random" => Self::Random,
            "sequential" | "seq" => Self::Sequential,
            "radial" => Self::Radial,
            "alternating" | "alt" => Self::Alternating,
            "noise" | "organic" => Self::Noise,
            _ => Self::None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Explode => "explode",
            Self::Spin => "spin",
            Self::Echo => "echo",
            Self::Wave => "wave",
            Self::Scatter => "scatter",
            Self::Reassemble => "reassemble",
            Self::Morph => "morph",
            Self::Random => "random",
            Self::Sequential => "sequential",
            Self::Radial => "radial",
            Self::Alternating => "alternating",
            Self::Noise => "noise",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TriPivot {
    Centroid,
    Vertex,
    Origin,
    Custom(Vec3),
}

impl TriPivot {
    pub fn from_str(s: &str, custom: Vec3) -> Self {
        match s.trim().to_lowercase().as_str() {
            "vertex" | "v0" => Self::Vertex,
            "origin" | "object" => Self::Origin,
            "custom" => Self::Custom(custom),
            _ => Self::Centroid,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Centroid => "centroid",
            Self::Vertex => "vertex",
            Self::Origin => "origin",
            Self::Custom(_) => "custom",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TriOverride {
    pub index: usize,
    pub rot_deg: Vec3,
    pub offset: Vec3,
    pub scale: Vec3,
}

impl TriOverride {
    pub fn from_json(j: &Json) -> Option<Self> {
        let index = j.get("index").or_else(|| j.get("id")).and_then(|v| v.as_u64())? as usize;
        let rot = parse_vec3_json(j.get("rot").or_else(|| j.get("rotation")), Vec3::ZERO);
        let offset = parse_vec3_json(j.get("offset").or_else(|| j.get("position")), Vec3::ZERO);
        let scale = parse_vec3_json(j.get("scale"), Vec3::ONE);
        Some(Self {
            index,
            rot_deg: rot,
            offset,
            scale,
        })
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("index", self.index.into());
        o.insert("rot", Json::arr(vec![self.rot_deg.x.into(), self.rot_deg.y.into(), self.rot_deg.z.into()]));
        o.insert("offset", Json::arr(vec![self.offset.x.into(), self.offset.y.into(), self.offset.z.into()]));
        o.insert("scale", Json::arr(vec![self.scale.x.into(), self.scale.y.into(), self.scale.z.into()]));
        o
    }
}

#[derive(Debug, Clone)]
pub struct TriFxConfig {
    pub target_part: Option<String>,
    pub behavior: TriBehavior,
    pub seed: u64,
    pub pct: f64,             // 0..1 fraction of triangles affected
    pub angle_min: f64,       // degrees
    pub angle_max: f64,       // degrees
    pub speed_min: f64,       // cycles per loop
    pub speed_max: f64,       // cycles per loop
    pub axis: String,         // "x" | "y" | "z" | "xy" | "xz" | "yz" | "xyz"
    pub pivot: TriPivot,
    pub spacing: f64,         // explosion / scatter distance in meters
    pub intensity: f64,       // master blend 0..2 (0 = exact original mesh)
    pub phase: f64,           // global phase offset 0..1
    pub seamless: bool,       // mathematically periodic loop: state(t=0) == state(t=1)
    pub overrides: Vec<TriOverride>,
}

impl Default for TriFxConfig {
    fn default() -> Self {
        Self {
            target_part: None,
            behavior: TriBehavior::None,
            seed: 42,
            pct: 1.0,
            angle_min: 15.0,
            angle_max: 180.0,
            speed_min: 1.0,
            speed_max: 2.0,
            axis: "xyz".to_string(),
            pivot: TriPivot::Centroid,
            spacing: 0.05,
            intensity: 0.0,
            phase: 0.0,
            seamless: true,
            overrides: Vec::new(),
        }
    }
}

impl TriFxConfig {
    pub fn is_active(&self) -> bool {
        (self.behavior != TriBehavior::None && self.intensity.abs() > 1e-6) || !self.overrides.is_empty()
    }

    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(tp) = j.get("target_part").or_else(|| j.get("part")).and_then(|v| v.as_str()) {
            if !tp.is_empty() && tp != "all" {
                c.target_part = Some(tp.to_string());
            }
        }
        if let Some(b) = j
            .get("behavior")
            .or_else(|| j.get("preset"))
            .or_else(|| j.get("mode"))
            .and_then(|v| v.as_str())
        {
            c.behavior = TriBehavior::from_str(b);
        }
        if let Some(s) = j.get("seed").and_then(|v| v.as_u64()) {
            c.seed = s;
        }
        if let Some(p) = j.get("pct").or_else(|| j.get("percentage")).and_then(|v| v.as_f64()) {
            c.pct = if p > 1.0 { (p / 100.0).clamp(0.0, 1.0) } else { p.clamp(0.0, 1.0) };
        }
        if let Some(v) = j.get("angle_min").and_then(|v| v.as_f64()) {
            c.angle_min = v;
        }
        if let Some(v) = j.get("angle_max").or_else(|| j.get("angle")).and_then(|v| v.as_f64()) {
            c.angle_max = v;
        }
        if let Some(v) = j.get("speed_min").and_then(|v| v.as_f64()) {
            c.speed_min = v;
        }
        if let Some(v) = j.get("speed_max").or_else(|| j.get("speed")).and_then(|v| v.as_f64()) {
            c.speed_max = v;
        }
        if let Some(ax) = j.get("axis").and_then(|v| v.as_str()) {
            c.axis = ax.to_lowercase();
        }
        if let Some(pv) = j.get("pivot").and_then(|v| v.as_str()) {
            let custom = parse_vec3_json(j.get("custom_pivot"), Vec3::ZERO);
            c.pivot = TriPivot::from_str(pv, custom);
        }
        if let Some(v) = j.get("spacing").and_then(|v| v.as_f64()) {
            c.spacing = v;
        }
        if let Some(v) = j.get("intensity").and_then(|v| v.as_f64()) {
            c.intensity = v.clamp(0.0, 4.0);
        } else if c.behavior != TriBehavior::None {
            c.intensity = 1.0;
        }
        if let Some(v) = j.get("phase").and_then(|v| v.as_f64()) {
            c.phase = v;
        }
        if let Some(v) = j.get("seamless").and_then(|v| v.as_bool()) {
            c.seamless = v;
        }
        if let Some(arr) = j.get("overrides").and_then(|v| v.as_arr()) {
            for item in arr {
                if let Some(ov) = TriOverride::from_json(item) {
                    c.overrides.push(ov);
                }
            }
        }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert(
            "target_part",
            self.target_part.clone().unwrap_or_else(|| "all".into()).into(),
        );
        o.insert("behavior", self.behavior.as_str().into());
        o.insert("seed", (self.seed as f64).into());
        o.insert("pct", self.pct.into());
        o.insert("angle_min", self.angle_min.into());
        o.insert("angle_max", self.angle_max.into());
        o.insert("speed_min", self.speed_min.into());
        o.insert("speed_max", self.speed_max.into());
        o.insert("axis", self.axis.clone().into());
        o.insert("pivot", self.pivot.as_str().into());
        o.insert("spacing", self.spacing.into());
        o.insert("intensity", self.intensity.into());
        o.insert("phase", self.phase.into());
        o.insert("seamless", self.seamless.into());
        o.insert(
            "overrides",
            Json::arr(self.overrides.iter().map(|ov| ov.to_json()).collect()),
        );
        o
    }
}

fn parse_vec3_json(v: Option<&Json>, default: Vec3) -> Vec3 {
    if let Some(arr) = v.and_then(|j| j.as_arr()) {
        if arr.len() == 3 {
            return Vec3::new(
                arr[0].as_f64().unwrap_or(default.x),
                arr[1].as_f64().unwrap_or(default.y),
                arr[2].as_f64().unwrap_or(default.z),
            );
        }
    }
    default
}

#[inline]
fn hash_u64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn hash_f64(idx: usize, seed: u64, salt: u64) -> f64 {
    let h = hash_u64((idx as u64).wrapping_mul(0x517C_C1B7_2722_0A95) ^ seed ^ salt);
    ((h >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
}

fn axis_mask(axis: &str) -> Vec3 {
    let a = axis.to_lowercase();
    let x = if a.contains('x') || a.is_empty() { 1.0 } else { 0.0 };
    let y = if a.contains('y') || a.is_empty() { 1.0 } else { 0.0 };
    let z = if a.contains('z') || a.is_empty() { 1.0 } else { 0.0 };
    if x + y + z < 0.5 {
        Vec3::ONE
    } else {
        Vec3::new(x, y, z)
    }
}

/// Non-destructively transforms every individual triangle in `mesh` around its own pivot
/// (centroid, vertex, object origin, or custom). Original vertices/topology remain intact
/// on the caller's source mesh; when `intensity == 0` or at seamless endpoints, the exact
/// original mesh is reconstructed without drift.
pub fn apply_tri_fx(mesh: &Mesh, cfg: &TriFxConfig, t: f64) -> Mesh {
    if !cfg.is_active() || mesh.tris.is_empty() {
        return mesh.clone();
    }

    let n_tris = mesh.tris.len();
    let bb = mesh.aabb();
    let obj_center = bb.center();
    let obj_radius = (bb.size().len() * 0.5).max(1e-4);
    let mask = axis_mask(&cfg.axis);

    // Quick lookup map for explicit per-triangle overrides
    let mut ov_map = std::collections::HashMap::with_capacity(cfg.overrides.len());
    for ov in &cfg.overrides {
        ov_map.insert(ov.index, ov);
    }

    let mut out_verts = Vec::with_capacity(n_tris * 3);
    let mut out_tris = Vec::with_capacity(n_tris);

    for (ti, &[ia, ib, ic]) in mesh.tris.iter().enumerate() {
        let v0 = mesh.verts[ia as usize];
        let v1 = mesh.verts[ib as usize];
        let v2 = mesh.verts[ic as usize];

        let centroid = (v0 + v1 + v2) * (1.0 / 3.0);
        let e1 = v1 - v0;
        let e2 = v2 - v0;
        let face_n = e1.cross(e2).normalize();
        let pivot = match cfg.pivot {
            TriPivot::Centroid => centroid,
            TriPivot::Vertex => v0,
            TriPivot::Origin => obj_center,
            TriPivot::Custom(p) => p,
        };

        let mut rot_deg = Vec3::ZERO;
        let mut offset = Vec3::ZERO;
        let mut scale = Vec3::ONE;

        // Deterministic per-triangle random channels
        let sel_r = hash_f64(ti, cfg.seed, 0x1111);
        if cfg.behavior != TriBehavior::None && cfg.intensity.abs() > 1e-6 && sel_r <= cfg.pct {
            let r1 = hash_f64(ti, cfg.seed, 0x2222);
            let r2 = hash_f64(ti, cfg.seed, 0x3333);
            let r3 = hash_f64(ti, cfg.seed, 0x4444);
            let r_dir = if hash_f64(ti, cfg.seed, 0x5555) >= 0.5 { 1.0 } else { -1.0 };
            let rand_ang = cfg.angle_min + r1 * (cfg.angle_max - cfg.angle_min);
            let raw_spd = cfg.speed_min + r2 * (cfg.speed_max - cfg.speed_min);
            let spd = if cfg.seamless {
                raw_spd.round().max(1.0)
            } else {
                raw_spd.max(0.05)
            };

            let rel = centroid - obj_center;
            let rad_norm = (rel.len() / obj_radius).clamp(0.0, 2.0);
            let radial_dir = if rel.len_sq() > 1e-12 { rel.normalize() } else { face_n };
            let seq_frac = ti as f64 / (n_tris.max(1) as f64);
            let phase_t = t + cfg.phase;
            // Smooth seamless bell: 0 at t=0, 1 at t=0.5, 0 at t=1.0
            let bell = if cfg.seamless {
                0.5 - 0.5 * (TAU * phase_t).cos()
            } else {
                t.clamp(0.0, 1.0)
            };

            match cfg.behavior {
                TriBehavior::Explode => {
                    let k = bell * cfg.intensity;
                    offset = (face_n * 0.65 + radial_dir * 0.35).normalize() * (cfg.spacing * (0.5 + r3) * k);
                    rot_deg = Vec3::new(
                        (r1 * 2.0 - 1.0) * rand_ang * k,
                        (r2 * 2.0 - 1.0) * rand_ang * k,
                        (r3 * 2.0 - 1.0) * rand_ang * k,
                    )
                    .mul_elem(mask);
                }
                TriBehavior::Spin => {
                    let deg = if cfg.seamless {
                        r_dir * 360.0 * spd * phase_t * cfg.intensity
                    } else {
                        r_dir * rand_ang * spd * phase_t * cfg.intensity
                    };
                    rot_deg = Vec3::new(
                        deg * (0.4 + 0.6 * r1),
                        deg * (0.4 + 0.6 * r2),
                        deg * (0.4 + 0.6 * r3),
                    )
                    .mul_elem(mask);
                    // Snap seamless multi-axis to exact integer revolutions so t=0 === t=1
                    if cfg.seamless {
                        rot_deg = Vec3::new(
                            r_dir * 360.0 * spd * phase_t * mask.x * cfg.intensity.round().max(1.0),
                            r_dir * 360.0 * spd * phase_t * mask.y * cfg.intensity.round().max(1.0),
                            r_dir * 360.0 * spd * phase_t * mask.z * cfg.intensity.round().max(1.0),
                        );
                    }
                }
                TriBehavior::Echo => {
                    let echo_wave = (TAU * (spd * phase_t - rad_norm * 1.5)).sin();
                    let k = echo_wave * cfg.intensity;
                    rot_deg = Vec3::new(rand_ang * k, rand_ang * 0.5 * k, rand_ang * 0.8 * k).mul_elem(mask);
                    offset = face_n * (cfg.spacing * 0.35 * (0.5 + 0.5 * echo_wave) * cfg.intensity);
                }
                TriBehavior::Wave => {
                    let w = (TAU * (spd * phase_t - (rel.x / obj_radius) * 0.75 - (rel.y / obj_radius) * 0.45)).sin();
                    let k = w * cfg.intensity;
                    rot_deg = Vec3::new(rand_ang * k, rand_ang * 0.7 * k, rand_ang * 0.4 * k).mul_elem(mask);
                    offset = face_n * (cfg.spacing * 0.4 * k);
                }
                TriBehavior::Scatter => {
                    let k = bell * cfg.intensity;
                    let sdir = Vec3::new(r1 * 2.0 - 1.0, r2 * 2.0 - 1.0, r3 * 2.0 - 1.0).normalize();
                    offset = sdir * (cfg.spacing * 1.6 * (0.4 + r1) * k);
                    rot_deg = Vec3::new(
                        (r1 * 2.0 - 1.0) * rand_ang * 1.4 * k,
                        (r2 * 2.0 - 1.0) * rand_ang * 1.4 * k,
                        (r3 * 2.0 - 1.0) * rand_ang * 1.4 * k,
                    )
                    .mul_elem(mask);
                    let sc = (1.0 - 0.35 * k * r2).clamp(0.15, 2.0);
                    scale = Vec3::splat(sc);
                }
                TriBehavior::Reassemble => {
                    // Starts disassembled at t=0, snaps cleanly into exact shape at t=0.5, loops seamlessly
                    let k = (0.5 + 0.5 * (TAU * phase_t).cos()) * cfg.intensity;
                    offset = (radial_dir * 0.7 + face_n * 0.3).normalize() * (cfg.spacing * 1.3 * (0.3 + r3) * k);
                    rot_deg = Vec3::new(
                        (r1 * 2.0 - 1.0) * rand_ang * k,
                        (r2 * 2.0 - 1.0) * rand_ang * k,
                        (r3 * 2.0 - 1.0) * rand_ang * k,
                    )
                    .mul_elem(mask);
                }
                TriBehavior::Morph => {
                    // Smoothly projects triangles onto a concentric sphere shell and back
                    let k = bell * cfg.intensity;
                    let target_c = obj_center + radial_dir * (obj_radius * 1.15);
                    offset = (target_c - centroid) * k;
                    rot_deg = Vec3::new(rand_ang * 0.6 * k, rand_ang * 0.6 * k, rand_ang * k).mul_elem(mask);
                    scale = Vec3::splat((1.0 - 0.2 * k).max(0.2));
                }
                TriBehavior::Random => {
                    let w = (TAU * (spd * phase_t + r3)).sin() * cfg.intensity;
                    rot_deg = Vec3::new(
                        (r1 * 2.0 - 1.0) * rand_ang * w,
                        (r2 * 2.0 - 1.0) * rand_ang * w,
                        r_dir * rand_ang * w,
                    )
                    .mul_elem(mask);
                }
                TriBehavior::Sequential => {
                    let wave = (TAU * (spd * phase_t - seq_frac)).sin();
                    let k = (0.5 + 0.5 * wave).powf(2.0) * cfg.intensity;
                    rot_deg = Vec3::splat(rand_ang * k).mul_elem(mask);
                    offset = face_n * (cfg.spacing * 0.45 * k);
                }
                TriBehavior::Radial => {
                    let wave = (TAU * (spd * phase_t - rad_norm)).sin();
                    let k = wave * cfg.intensity;
                    rot_deg = Vec3::splat(rand_ang * k).mul_elem(mask);
                    offset = radial_dir * (cfg.spacing * 0.45 * (0.5 + 0.5 * wave) * cfg.intensity);
                }
                TriBehavior::Alternating => {
                    let sign = if ti % 2 == 0 { 1.0 } else { -1.0 };
                    let w = (TAU * (spd * phase_t)).sin() * sign * cfg.intensity;
                    rot_deg = Vec3::splat(rand_ang * w).mul_elem(mask);
                    offset = face_n * (cfg.spacing * 0.25 * w.abs());
                }
                TriBehavior::Noise => {
                    let ca = (TAU * phase_t).cos();
                    let sa = (TAU * phase_t).sin();
                    let p = centroid * 5.0 + Vec3::new(ca * 0.6, sa * 0.6, cfg.seed as f64 * 0.13);
                    let nx = fbm3(p, 3);
                    let ny = fbm3(p + Vec3::new(11.3, 4.7, 2.1), 3);
                    let nz = fbm3(p + Vec3::new(-7.1, 13.9, 5.4), 3);
                    rot_deg = Vec3::new(nx * rand_ang, ny * rand_ang, nz * rand_ang)
                        .mul_elem(mask)
                        * cfg.intensity;
                    offset = face_n * (nx * cfg.spacing * 0.6 * cfg.intensity);
                }
                TriBehavior::None => {}
            }
        }

        // Apply surgical per-triangle override if present
        if let Some(ov) = ov_map.get(&ti) {
            rot_deg += ov.rot_deg;
            offset += ov.offset;
            scale = scale.mul_elem(ov.scale);
        }

        let needs_xform =
            rot_deg.len_sq() > 1e-12 || offset.len_sq() > 1e-14 || (scale - Vec3::ONE).len_sq() > 1e-12;
        let base_idx = out_verts.len() as u32;
        if needs_xform {
            let m = Mat4::rot_z(rot_deg.z) * Mat4::rot_y(rot_deg.y) * Mat4::rot_x(rot_deg.x);
            for v in [v0, v1, v2] {
                let local = (v - pivot).mul_elem(scale);
                let rotated = m.transform_dir(local);
                out_verts.push(pivot + rotated + offset);
            }
        } else {
            out_verts.push(v0);
            out_verts.push(v1);
            out_verts.push(v2);
        }
        out_tris.push([base_idx, base_idx + 1, base_idx + 2]);
    }

    Mesh {
        verts: out_verts,
        tris: out_tris,
        is_sheet: mesh.is_sheet,
    }
}

/// Apply a TriFxConfig non-destructively to the target part (or all non-sheet parts) of a scene.
pub fn apply_tri_fx_to_scene(scene: &mut Scene, cfg: &TriFxConfig, t: f64) {
    if !cfg.is_active() {
        return;
    }
    for part in &mut scene.parts {
        if part.mesh.is_sheet {
            continue;
        }
        if let Some(ref target) = cfg.target_part {
            if &part.name != target {
                continue;
            }
        }
        part.mesh = apply_tri_fx(&part.mesh, cfg, t);
    }
}

/// Inspect individual triangles across the scene (for Antigravity AI inspection and surgical ID targeting).
pub fn inspect_triangles_json(scene: &Scene, part_filter: Option<&str>, limit: usize) -> Json {
    let mut parts_arr = Vec::new();
    let mut total_tris = 0usize;
    let lim = limit.clamp(1, 500);

    for part in &scene.parts {
        if let Some(pf) = part_filter {
            if !pf.is_empty() && pf != "all" && part.name != pf {
                continue;
            }
        }
        let n = part.mesh.tris.len();
        total_tris += n;
        let mut sample_tris = Vec::with_capacity(n.min(lim));
        for (ti, &[ia, ib, ic]) in part.mesh.tris.iter().take(lim).enumerate() {
            let v0 = part.mesh.verts[ia as usize];
            let v1 = part.mesh.verts[ib as usize];
            let v2 = part.mesh.verts[ic as usize];
            let c = (v0 + v1 + v2) * (1.0 / 3.0);
            let cr = (v1 - v0).cross(v2 - v0);
            let area_mm2 = cr.len() * 0.5 * 1_000_000.0;
            let nrm = cr.normalize();
            let mut tj = Json::obj();
            tj.insert("id", ti.into());
            tj.insert("centroid", Json::arr(vec![c.x.into(), c.y.into(), c.z.into()]));
            tj.insert("normal", Json::arr(vec![nrm.x.into(), nrm.y.into(), nrm.z.into()]));
            tj.insert("area_mm2", area_mm2.into());
            sample_tris.push(tj);
        }
        let mut pj = Json::obj();
        pj.insert("name", part.name.clone().into());
        pj.insert("triangle_count", n.into());
        pj.insert("is_sheet", part.mesh.is_sheet.into());
        pj.insert("triangles_sampled", sample_tris.len().into());
        pj.insert("triangles", Json::arr(sample_tris));
        parts_arr.push(pj);
    }

    let mut out = Json::obj();
    out.insert("ok", true.into());
    out.insert("total_triangles", total_tris.into());
    out.insert("parts", Json::arr(parts_arr));
    out
}
