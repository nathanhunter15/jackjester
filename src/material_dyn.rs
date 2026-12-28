use crate::gears::mesh_centroid;
use crate::json::Json;
use crate::math::{Vec3, PI, TAU};
use crate::scene::Scene;

/// Deterministic SplitMix64 PRNG for reproducible seeded material generation.
struct MatRng(u64);
impl MatRng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f01(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.f01() * (hi - lo)
    }
    fn choose<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[(self.next_u64() as usize) % items.len()]
    }
}

pub fn hex_to_vec3(hex: &str) -> Vec3 {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return Vec3::new(0.5, 0.9, 1.0);
    }
    let parse_byte = |i: usize| -> f64 {
        u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(128) as f64 / 255.0
    };
    Vec3::new(parse_byte(0), parse_byte(2), parse_byte(4))
}

#[derive(Debug, Clone)]
pub struct UvMappingConfig {
    pub projection: String, // triplanar | planar | polar | cylindrical | spherical | radial | fractal_uv | multi_layer
    pub uv_space: String,   // part_local | scene_rest | world_live
    pub tile_mode: String,  // repeat | mirror | clamp
    pub scale: [f64; 2],
    pub offset: [f64; 2],
    pub scroll: [f64; 2],
    pub rotation_deg: f64,
    pub rot_speed: f64,
    pub distortion_amp: f64,
    pub distortion_freq: f64,
    pub distortion_speed: f64,
    pub scale_anim_amp: f64,
    pub per_instance_uv_offset: f64,
    pub inherit_shared_uv: bool,
    pub symmetry: f64,
    pub recursion_depth: usize,
    pub line_thickness: f64,
}

impl Default for UvMappingConfig {
    fn default() -> Self {
        Self {
            projection: "triplanar".into(),
            uv_space: "part_local".into(),
            tile_mode: "repeat".into(),
            scale: [3.0, 3.0],
            offset: [0.0, 0.0],
            scroll: [0.0, 0.0],
            rotation_deg: 0.0,
            rot_speed: 0.0,
            distortion_amp: 0.08,
            distortion_freq: 3.0,
            distortion_speed: 1.0,
            scale_anim_amp: 0.0,
            per_instance_uv_offset: 0.0,
            inherit_shared_uv: true,
            symmetry: 6.0,
            recursion_depth: 3,
            line_thickness: 0.07,
        }
    }
}

impl UvMappingConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(s) = j.get("projection").and_then(|v| v.as_str()) {
            c.projection = s.to_lowercase();
        }
        if let Some(s) = j.get("uv_space").and_then(|v| v.as_str()) {
            c.uv_space = s.to_lowercase();
        }
        if let Some(s) = j.get("tile_mode").and_then(|v| v.as_str()) {
            c.tile_mode = s.to_lowercase();
        }
        let read_pair = |key: &str, def: [f64; 2]| -> [f64; 2] {
            if let Some(arr) = j.get(key).and_then(|v| v.as_arr()) {
                if arr.len() >= 2 {
                    return [
                        arr[0].as_f64().unwrap_or(def[0]),
                        arr[1].as_f64().unwrap_or(def[1]),
                    ];
                }
            }
            def
        };
        c.scale = read_pair("scale", c.scale);
        c.scale[0] = c.scale[0].clamp(0.1, 40.0);
        c.scale[1] = c.scale[1].clamp(0.1, 40.0);
        c.offset = read_pair("offset", c.offset);
        c.scroll = read_pair("scroll", c.scroll);
        if let Some(v) = j.get("rotation_deg").and_then(|v| v.as_f64()) { c.rotation_deg = v; }
        if let Some(v) = j.get("rot_speed").and_then(|v| v.as_f64()) { c.rot_speed = v; }
        if let Some(v) = j.get("distortion_amp").and_then(|v| v.as_f64()) { c.distortion_amp = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("distortion_freq").and_then(|v| v.as_f64()) { c.distortion_freq = v.clamp(0.25, 20.0); }
        if let Some(v) = j.get("distortion_speed").and_then(|v| v.as_f64()) { c.distortion_speed = v; }
        if let Some(v) = j.get("scale_anim_amp").and_then(|v| v.as_f64()) { c.scale_anim_amp = v.clamp(0.0, 1.5); }
        if let Some(v) = j.get("per_instance_uv_offset").and_then(|v| v.as_f64()) { c.per_instance_uv_offset = v.clamp(0.0, 2.0); }
        if let Some(b) = j.get("inherit_shared_uv").and_then(|v| v.as_bool()) { c.inherit_shared_uv = b; }
        if let Some(v) = j.get("symmetry").and_then(|v| v.as_f64()) { c.symmetry = v.clamp(3.0, 24.0); }
        if let Some(v) = j.get("recursion_depth").and_then(|v| v.as_u64()) { c.recursion_depth = (v as usize).clamp(1, 6); }
        if let Some(v) = j.get("line_thickness").and_then(|v| v.as_f64()) { c.line_thickness = v.clamp(0.015, 0.25); }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("projection", self.projection.clone().into());
        o.insert("uv_space", self.uv_space.clone().into());
        o.insert("tile_mode", self.tile_mode.clone().into());
        o.insert("scale", Json::arr(vec![self.scale[0].into(), self.scale[1].into()]));
        o.insert("offset", Json::arr(vec![self.offset[0].into(), self.offset[1].into()]));
        o.insert("scroll", Json::arr(vec![self.scroll[0].into(), self.scroll[1].into()]));
        o.insert("rotation_deg", self.rotation_deg.into());
        o.insert("rot_speed", self.rot_speed.into());
        o.insert("distortion_amp", self.distortion_amp.into());
        o.insert("distortion_freq", self.distortion_freq.into());
        o.insert("distortion_speed", self.distortion_speed.into());
        o.insert("scale_anim_amp", self.scale_anim_amp.into());
        o.insert("per_instance_uv_offset", self.per_instance_uv_offset.into());
        o.insert("inherit_shared_uv", self.inherit_shared_uv.into());
        o.insert("symmetry", self.symmetry.into());
        o.insert("recursion_depth", self.recursion_depth.into());
        o.insert("line_thickness", self.line_thickness.into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct MaterialLayer {
    pub name: String,
    pub enabled: bool,
    pub pattern: String,    // plasma_flow | voronoi_cells | contour_lines | circuit_grid | liquid_marble | hex_lattice | brushed_aniso | chromatic_wave
    pub blend_mode: String, // normal | add | multiply | screen | overlay
    pub opacity: f64,
    pub color1: String,
    pub color2: String,
    pub scale: f64,
    pub speed: f64,
    pub phase: f64,
    pub uv_scroll: [f64; 2],
    pub uv_rot_deg: f64,
    pub roughness_mod: f64,
    pub metallic_mod: f64,
    pub emission_boost: f64,
    pub displacement_amp: f64,
}

impl Default for MaterialLayer {
    fn default() -> Self {
        Self {
            name: "Layer".into(),
            enabled: true,
            pattern: "plasma_flow".into(),
            blend_mode: "normal".into(),
            opacity: 1.0,
            color1: "#00f5d4".into(),
            color2: "#3a86ff".into(),
            scale: 1.5,
            speed: 1.0,
            phase: 0.0,
            uv_scroll: [0.0, 0.0],
            uv_rot_deg: 0.0,
            roughness_mod: 0.0,
            metallic_mod: 0.0,
            emission_boost: 0.65,
            displacement_amp: 0.0,
        }
    }
}

impl MaterialLayer {
    pub fn from_json(j: &Json) -> Self {
        let mut l = Self::default();
        if let Some(s) = j.get("name").and_then(|v| v.as_str()) { l.name = s.to_string(); }
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { l.enabled = b; }
        if let Some(s) = j.get("pattern").and_then(|v| v.as_str()) { l.pattern = s.to_lowercase(); }
        if let Some(s) = j.get("blend_mode").and_then(|v| v.as_str()) { l.blend_mode = s.to_lowercase(); }
        if let Some(v) = j.get("opacity").and_then(|v| v.as_f64()) { l.opacity = v.clamp(0.0, 1.0); }
        if let Some(s) = j.get("color1").and_then(|v| v.as_str()) { l.color1 = s.to_string(); }
        if let Some(s) = j.get("color2").and_then(|v| v.as_str()) { l.color2 = s.to_string(); }
        if let Some(v) = j.get("scale").and_then(|v| v.as_f64()) { l.scale = v.clamp(0.1, 24.0); }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { l.speed = v; }
        if let Some(v) = j.get("phase").and_then(|v| v.as_f64()) { l.phase = v; }
        if let Some(arr) = j.get("uv_scroll").and_then(|v| v.as_arr()) {
            if arr.len() >= 2 {
                l.uv_scroll = [
                    arr[0].as_f64().unwrap_or(0.0),
                    arr[1].as_f64().unwrap_or(0.0),
                ];
            }
        }
        if let Some(v) = j.get("uv_rot_deg").and_then(|v| v.as_f64()) { l.uv_rot_deg = v; }
        if let Some(v) = j.get("roughness_mod").and_then(|v| v.as_f64()) { l.roughness_mod = v.clamp(-1.0, 1.0); }
        if let Some(v) = j.get("metallic_mod").and_then(|v| v.as_f64()) { l.metallic_mod = v.clamp(-1.0, 1.0); }
        if let Some(v) = j.get("emission_boost").and_then(|v| v.as_f64()) { l.emission_boost = v.clamp(0.0, 4.0); }
        if let Some(v) = j.get("displacement_amp").and_then(|v| v.as_f64()) { l.displacement_amp = v.clamp(-1.0, 1.0); }
        l
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("name", self.name.clone().into());
        o.insert("enabled", self.enabled.into());
        o.insert("pattern", self.pattern.clone().into());
        o.insert("blend_mode", self.blend_mode.clone().into());
        o.insert("opacity", self.opacity.into());
        o.insert("color1", self.color1.clone().into());
        o.insert("color2", self.color2.clone().into());
        o.insert("scale", self.scale.into());
        o.insert("speed", self.speed.into());
        o.insert("phase", self.phase.into());
        o.insert("uv_scroll", Json::arr(vec![self.uv_scroll[0].into(), self.uv_scroll[1].into()]));
        o.insert("uv_rot_deg", self.uv_rot_deg.into());
        o.insert("roughness_mod", self.roughness_mod.into());
        o.insert("metallic_mod", self.metallic_mod.into());
        o.insert("emission_boost", self.emission_boost.into());
        o.insert("displacement_amp", self.displacement_amp.into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct MaterialKeyframe {
    pub t: f64,
    pub uv_scale: f64,
    pub uv_rot_deg: f64,
    pub distortion_amp: f64,
    pub displacement_amp: f64,
    pub emission: f64,
    pub metallic: f64,
    pub roughness: f64,
    pub easing: String, // linear | smoothstep | ease_in_out
}

impl Default for MaterialKeyframe {
    fn default() -> Self {
        Self {
            t: 0.0,
            uv_scale: 1.0,
            uv_rot_deg: 0.0,
            distortion_amp: 1.0,
            displacement_amp: 1.0,
            emission: 1.0,
            metallic: 0.6,
            roughness: 0.25,
            easing: "smoothstep".into(),
        }
    }
}

impl MaterialKeyframe {
    pub fn from_json(j: &Json) -> Self {
        let mut k = Self::default();
        if let Some(v) = j.get("t").and_then(|v| v.as_f64()) { k.t = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("uv_scale").and_then(|v| v.as_f64()) { k.uv_scale = v.clamp(0.1, 8.0); }
        if let Some(v) = j.get("uv_rot_deg").and_then(|v| v.as_f64()) { k.uv_rot_deg = v; }
        if let Some(v) = j.get("distortion_amp").and_then(|v| v.as_f64()) { k.distortion_amp = v.clamp(0.0, 4.0); }
        if let Some(v) = j.get("displacement_amp").and_then(|v| v.as_f64()) { k.displacement_amp = v.clamp(0.0, 4.0); }
        if let Some(v) = j.get("emission").and_then(|v| v.as_f64()) { k.emission = v.clamp(0.0, 4.0); }
        if let Some(v) = j.get("metallic").and_then(|v| v.as_f64()) { k.metallic = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("roughness").and_then(|v| v.as_f64()) { k.roughness = v.clamp(0.02, 1.0); }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { k.easing = s.to_lowercase(); }
        k
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("t", self.t.into());
        o.insert("uv_scale", self.uv_scale.into());
        o.insert("uv_rot_deg", self.uv_rot_deg.into());
        o.insert("distortion_amp", self.distortion_amp.into());
        o.insert("displacement_amp", self.displacement_amp.into());
        o.insert("emission", self.emission.into());
        o.insert("metallic", self.metallic.into());
        o.insert("roughness", self.roughness.into());
        o.insert("easing", self.easing.clone().into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct DynamicMaterialConfig {
    pub enabled: bool,
    pub preset_name: String,
    pub target_part: String, // "all" or part name
    pub seamless: bool,
    pub speed: f64,
    pub base_metallic: f64,
    pub base_roughness: f64,
    pub base_clearcoat: f64,
    pub base_emission: f64,
    pub displacement_strength: f64,
    pub uv: UvMappingConfig,
    pub layers: Vec<MaterialLayer>,
    pub keyframes: Vec<MaterialKeyframe>,
}

impl Default for DynamicMaterialConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset_name: "Custom".into(),
            target_part: "all".into(),
            seamless: true,
            speed: 1.0,
            base_metallic: 0.65,
            base_roughness: 0.22,
            base_clearcoat: 0.45,
            base_emission: 0.9,
            displacement_strength: 0.0,
            uv: UvMappingConfig::default(),
            layers: vec![MaterialLayer::default()],
            keyframes: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedKeyframes {
    pub uv_scale: f64,
    pub uv_rot_deg: f64,
    pub distortion_amp: f64,
    pub displacement_amp: f64,
    pub emission: f64,
    pub metallic: f64,
    pub roughness: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct EvaluatedSurface {
    pub albedo: Vec3,
    pub metallic: f64,
    pub roughness: f64,
    pub emission: Vec3,
    pub clearcoat: f64,
    pub height: f64,
}

impl DynamicMaterialConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("preset_name").and_then(|v| v.as_str()) { c.preset_name = s.to_string(); }
        if let Some(s) = j.get("target_part").and_then(|v| v.as_str()) { c.target_part = s.to_string(); }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { c.speed = v.clamp(0.05, 8.0); }
        if let Some(v) = j.get("base_metallic").and_then(|v| v.as_f64()) { c.base_metallic = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("base_roughness").and_then(|v| v.as_f64()) { c.base_roughness = v.clamp(0.02, 1.0); }
        if let Some(v) = j.get("base_clearcoat").and_then(|v| v.as_f64()) { c.base_clearcoat = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("base_emission").and_then(|v| v.as_f64()) { c.base_emission = v.clamp(0.0, 4.0); }
        if let Some(v) = j.get("displacement_strength").and_then(|v| v.as_f64()) { c.displacement_strength = v.clamp(0.0, 0.08); }
        if let Some(uv) = j.get("uv") {
            c.uv = UvMappingConfig::from_json(uv);
        }
        if let Some(arr) = j.get("layers").and_then(|v| v.as_arr()) {
            c.layers = arr.iter().take(4).map(MaterialLayer::from_json).collect();
        }
        if let Some(arr) = j.get("keyframes").and_then(|v| v.as_arr()) {
            c.keyframes = arr.iter().map(MaterialKeyframe::from_json).collect();
            c.keyframes.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        }
        c.enforce_seamless();
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("enabled", self.enabled.into());
        o.insert("preset_name", self.preset_name.clone().into());
        o.insert("target_part", self.target_part.clone().into());
        o.insert("seamless", self.seamless.into());
        o.insert("speed", self.speed.into());
        o.insert("base_metallic", self.base_metallic.into());
        o.insert("base_roughness", self.base_roughness.into());
        o.insert("base_clearcoat", self.base_clearcoat.into());
        o.insert("base_emission", self.base_emission.into());
        o.insert("displacement_strength", self.displacement_strength.into());
        o.insert("uv", self.uv.to_json());
        o.insert("layers", Json::arr(self.layers.iter().map(|l| l.to_json()).collect()));
        o.insert("keyframes", Json::arr(self.keyframes.iter().map(|k| k.to_json()).collect()));
        o
    }

    /// Snap all periodic frequencies, UV scroll rates, and UV rotation speeds to exact integers
    /// so `evaluate_surface(t = 0.0) == evaluate_surface(t = 1.0)` mathematically.
    pub fn enforce_seamless(&mut self) {
        if !self.seamless {
            return;
        }
        self.speed = self.speed.round().max(1.0);
        if self.uv.tile_mode == "clamp" {
            self.uv.scroll = [0.0, 0.0];
        } else {
            let step_uv = if self.uv.tile_mode == "mirror" { 2.0 } else { 1.0 };
            self.uv.scroll[0] = (self.uv.scroll[0] / step_uv).round() * step_uv;
            self.uv.scroll[1] = (self.uv.scroll[1] / step_uv).round() * step_uv;
        }
        self.uv.rot_speed = self.uv.rot_speed.round();
        self.uv.distortion_speed = self.uv.distortion_speed.round().max(1.0);
        for l in &mut self.layers {
            l.speed = l.speed.round().max(1.0);
            if matches!(l.pattern.as_str(), "voronoi_cells" | "hex_lattice" | "chromatic_wave") {
                l.uv_scroll[0] = 0.0;
                l.uv_scroll[1] = 0.0;
            } else {
                l.uv_scroll[0] = l.uv_scroll[0].round();
                l.uv_scroll[1] = l.uv_scroll[1].round();
            }
        }
        if self.layers.len() > 4 {
            self.layers.truncate(4);
        }
    }

    /// Cyclically interpolate timeline keyframes so t=0.0 and t=1.0 wrap smoothly with zero seam.
    pub fn evaluate_keyframes(&self, t: f64) -> EvaluatedKeyframes {
        let base = EvaluatedKeyframes {
            uv_scale: 1.0,
            uv_rot_deg: self.uv.rotation_deg,
            distortion_amp: self.uv.distortion_amp,
            displacement_amp: self.displacement_strength,
            emission: self.base_emission,
            metallic: self.base_metallic,
            roughness: self.base_roughness,
        };
        if self.keyframes.is_empty() {
            return base;
        }
        let u = if self.seamless { t.rem_euclid(1.0) } else { t.clamp(0.0, 1.0) };
        if self.keyframes.len() == 1 {
            let k = &self.keyframes[0];
            return EvaluatedKeyframes {
                uv_scale: k.uv_scale,
                uv_rot_deg: k.uv_rot_deg,
                distortion_amp: k.distortion_amp,
                displacement_amp: k.displacement_amp,
                emission: k.emission,
                metallic: k.metallic,
                roughness: k.roughness,
            };
        }
        let mut sorted = self.keyframes.clone();
        sorted.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        let n = sorted.len();

        let (a, b, raw_f) = if u <= sorted[0].t {
            if self.seamless {
                let prev = &sorted[n - 1];
                let next = &sorted[0];
                let span = ((1.0 - prev.t) + next.t).max(1e-6);
                let dist = (1.0 - prev.t) + u;
                (prev, next, (dist / span).clamp(0.0, 1.0))
            } else {
                (&sorted[0], &sorted[0], 0.0)
            }
        } else if u >= sorted[n - 1].t {
            if self.seamless {
                let prev = &sorted[n - 1];
                let next = &sorted[0];
                let span = ((1.0 - prev.t) + next.t).max(1e-6);
                let dist = u - prev.t;
                (prev, next, (dist / span).clamp(0.0, 1.0))
            } else {
                (&sorted[n - 1], &sorted[n - 1], 0.0)
            }
        } else {
            let mut idx = 0usize;
            for i in 0..(n - 1) {
                if u >= sorted[i].t && u <= sorted[i + 1].t {
                    idx = i;
                    break;
                }
            }
            let prev = &sorted[idx];
            let next = &sorted[idx + 1];
            let span = (next.t - prev.t).max(1e-6);
            (prev, next, ((u - prev.t) / span).clamp(0.0, 1.0))
        };

        let f = match a.easing.as_str() {
            "linear" => raw_f,
            "ease_in_out" => raw_f * raw_f * (3.0 - 2.0 * raw_f),
            _ => 0.5 - 0.5 * (PI * raw_f).cos(),
        };
        let lerp = |x: f64, y: f64| x + (y - x) * f;
        EvaluatedKeyframes {
            uv_scale: lerp(a.uv_scale, b.uv_scale),
            uv_rot_deg: lerp(a.uv_rot_deg, b.uv_rot_deg),
            distortion_amp: lerp(a.distortion_amp, b.distortion_amp),
            displacement_amp: lerp(a.displacement_amp, b.displacement_amp),
            emission: lerp(a.emission, b.emission),
            metallic: lerp(a.metallic, b.metallic),
            roughness: lerp(a.roughness, b.roughness),
        }
    }

    pub fn compute_uv(
        &self,
        rest_pos: Vec3,
        rest_nrm: Vec3,
        world_pos: Vec3,
        world_nrm: Vec3,
        part_center: Vec3,
        part_radius: f64,
        t: f64,
        kf: &EvaluatedKeyframes,
    ) -> [f64; 2] {
        let (p, n) = match self.uv.uv_space.as_str() {
            "scene_rest" => (rest_pos, rest_nrm),
            "world_live" => (world_pos, world_nrm),
            _ => (rest_pos - part_center, rest_nrm),
        };
        let rad = part_radius.max(0.05);
        let base_uv = match self.uv.projection.as_str() {
            "planar" => [p.x / rad * 0.5 + 0.5, p.y / rad * 0.5 + 0.5],
            "polar" => {
                let ang = (p.y.atan2(p.x) / TAU).rem_euclid(1.0);
                let r = p.x.hypot(p.y) / rad;
                [ang, r]
            }
            "radial" => {
                let r = (p.x.hypot(p.y) / rad).clamp(0.0, 2.0);
                let ang = (p.y.atan2(p.x) / TAU).rem_euclid(1.0);
                [r * (ang * TAU).cos() * 0.5 + 0.5, r * (ang * TAU).sin() * 0.5 + 0.5]
            }
            "fractal_uv" => {
                // Kaleidoscopic recursive UV fold preserving seamless continuity
                let mut fx = p.x / rad;
                let mut fy = p.y / rad;
                let iters = self.uv.recursion_depth.clamp(1, 5);
                for _ in 0..iters {
                    fx = fx.abs() - 0.5;
                    fy = fy.abs() - 0.5;
                    let r2 = (fx * fx + fy * fy).max(0.18);
                    fx /= r2;
                    fy /= r2;
                    let tmp = fx * 0.866 - fy * 0.5;
                    fy = fx * 0.5 + fy * 0.866;
                    fx = tmp;
                }
                [fx * 0.25 + 0.5, fy * 0.25 + 0.5]
            }
            "cylindrical" => {
                let ang = (p.y.atan2(p.x) / TAU).rem_euclid(1.0);
                [ang, p.z / rad * 0.5 + 0.5]
            }
            "spherical" => {
                let len = p.len().max(1e-5);
                let ang = (p.y.atan2(p.x) / TAU).rem_euclid(1.0);
                let phi = (p.z / len).clamp(-1.0, 1.0).acos() / PI;
                [ang, phi]
            }
            _ => {
                // triplanar dominant blend
                let ax = n.x.abs();
                let ay = n.y.abs();
                let az = n.z.abs();
                if az >= ax && az >= ay {
                    [p.x / rad * 0.5 + 0.5, p.y / rad * 0.5 + 0.5]
                } else if ax >= ay {
                    [p.y / rad * 0.5 + 0.5, p.z / rad * 0.5 + 0.5]
                } else {
                    [p.x / rad * 0.5 + 0.5, p.z / rad * 0.5 + 0.5]
                }
            }
        };

        let m_spd = if self.seamless { self.speed.round().max(1.0) } else { self.speed };
        let t_cyc = t * m_spd;
        let breath = 1.0 + self.uv.scale_anim_amp * (TAU * t_cyc).sin();
        let sc_x = self.uv.scale[0] * kf.uv_scale * breath;
        let sc_y = self.uv.scale[1] * kf.uv_scale * breath;

        let rot_spd = if self.seamless { self.uv.rot_speed.round() } else { self.uv.rot_speed };
        let rot_rad = kf.uv_rot_deg.to_radians() + TAU * rot_spd * t;
        let (cr, sr) = (rot_rad.cos(), rot_rad.sin());

        let cx = base_uv[0] - 0.5;
        let cy = base_uv[1] - 0.5;
        let mut u = (cx * cr - cy * sr) * sc_x + 0.5 + self.uv.offset[0];
        let mut v = (cx * sr + cy * cr) * sc_y + 0.5 + self.uv.offset[1];

        let sx = if self.seamless { self.uv.scroll[0].round() } else { self.uv.scroll[0] };
        let sy = if self.seamless { self.uv.scroll[1].round() } else { self.uv.scroll[1] };
        u += sx * t_cyc;
        v += sy * t_cyc;
        u = apply_tile(u, &self.uv.tile_mode);
        v = apply_tile(v, &self.uv.tile_mode);

        if kf.distortion_amp > 1e-5 {
            let ds = if self.seamless { self.uv.distortion_speed.round().max(1.0) } else { self.uv.distortion_speed };
            let df = self.uv.distortion_freq;
            let ph = TAU * ds * t_cyc;
            let du = (v * df * PI + ph).sin() * (u * df * 0.65 * PI - ph).cos();
            let dv = (u * df * PI - ph).cos() * (v * df * 0.65 * PI + ph).sin();
            u += du * kf.distortion_amp * 0.18;
            v += dv * kf.distortion_amp * 0.18;
        }

        [apply_tile(u, &self.uv.tile_mode), apply_tile(v, &self.uv.tile_mode)]
    }

    pub fn evaluate_surface(
        &self,
        rest_pos: Vec3,
        rest_nrm: Vec3,
        world_pos: Vec3,
        world_nrm: Vec3,
        part_center: Vec3,
        part_radius: f64,
        base_albedo: Vec3,
        t: f64,
    ) -> EvaluatedSurface {
        let kf = self.evaluate_keyframes(t);
        if !self.enabled {
            return EvaluatedSurface {
                albedo: base_albedo,
                metallic: self.base_metallic,
                roughness: self.base_roughness,
                emission: Vec3::ZERO,
                clearcoat: self.base_clearcoat,
                height: 0.0,
            };
        }

        let uv = self.compute_uv(rest_pos, rest_nrm, world_pos, world_nrm, part_center, part_radius, t, &kf);
        let m_spd = if self.seamless { self.speed.round().max(1.0) } else { self.speed };

        let mut albedo = base_albedo;
        let mut metallic = kf.metallic;
        let mut roughness = kf.roughness;
        let mut emission = Vec3::ZERO;
        let mut height = 0.0;

        for layer in self.layers.iter().take(4) {
            if !layer.enabled || layer.opacity <= 1e-4 {
                continue;
            }
            let l_spd = if self.seamless { layer.speed.round().max(1.0) } else { layer.speed };
            let lock_scroll = self.seamless && matches!(layer.pattern.as_str(), "voronoi_cells" | "hex_lattice" | "chromatic_wave");
            let lsx = if lock_scroll { 0.0 } else if self.seamless { layer.uv_scroll[0].round() } else { layer.uv_scroll[0] };
            let lsy = if lock_scroll { 0.0 } else if self.seamless { layer.uv_scroll[1].round() } else { layer.uv_scroll[1] };

            let lr = layer.uv_rot_deg.to_radians();
            let (cl, sl) = (lr.cos(), lr.sin());
            let lx = uv[0] - 0.5;
            let ly = uv[1] - 0.5;
            let luv = [
                (lx * cl - ly * sl) * layer.scale + 0.5 + lsx * t * m_spd,
                (lx * sl + ly * cl) * layer.scale + 0.5 + lsy * t * m_spd,
            ];

            let (val, edge) = eval_sacred_pattern(
                &layer.pattern,
                luv,
                t * m_spd * l_spd,
                layer.phase,
                self.uv.symmetry,
                self.uv.recursion_depth,
                self.uv.line_thickness,
            );
            let c1 = hex_to_vec3(&layer.color1);
            let c2 = hex_to_vec3(&layer.color2);
            let lcol = c1.lerp(c2, val);

            albedo = blend_color(albedo, lcol, &layer.blend_mode, layer.opacity);
            metallic = (metallic + layer.metallic_mod * val * layer.opacity).clamp(0.0, 1.0);
            roughness = (roughness + layer.roughness_mod * (1.0 - val) * layer.opacity).clamp(0.02, 1.0);
            emission += lcol * (edge * layer.emission_boost * kf.emission * layer.opacity);
            height += (val - 0.5) * layer.displacement_amp * layer.opacity;
        }

        EvaluatedSurface {
            albedo: albedo.clamp(0.0, 1.0),
            metallic,
            roughness,
            emission,
            clearcoat: self.base_clearcoat,
            height,
        }
    }
}

#[inline]
fn apply_tile(x: f64, mode: &str) -> f64 {
    match mode {
        "clamp" => x.clamp(0.0, 1.0),
        "mirror" => {
            let m = x.rem_euclid(2.0);
            if m > 1.0 { 2.0 - m } else { m }
        }
        _ => x.rem_euclid(1.0),
    }
}

#[inline]
fn blend_color(dst: Vec3, src: Vec3, mode: &str, op: f64) -> Vec3 {
    let b = match mode {
        "add" => (dst + src).clamp(0.0, 1.0),
        "multiply" => dst.mul_elem(src),
        "screen" => Vec3::ONE - (Vec3::ONE - dst).mul_elem(Vec3::ONE - src),
        "overlay" => {
            let ch = |d: f64, s: f64| {
                if d < 0.5 { 2.0 * d * s } else { 1.0 - 2.0 * (1.0 - d) * (1.0 - s) }
            };
            Vec3::new(ch(dst.x, src.x), ch(dst.y, src.y), ch(dst.z, src.z))
        }
        _ => src,
    };
    dst.lerp(b, op.clamp(0.0, 1.0))
}

#[inline]
fn h22(x: f64, y: f64) -> [f64; 2] {
    let fx = (x * 127.1 + y * 311.7).sin() * 43758.5453123;
    let fy = (x * 269.5 + y * 183.3).sin() * 43758.5453123;
    [fx.rem_euclid(1.0), fy.rem_euclid(1.0)]
}

#[inline]
fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let denom = (vx * vx + vy * vy).max(1e-8);
    let h = ((wx * vx + wy * vy) / denom).clamp(0.0, 1.0);
    (wx - vx * h).hypot(wy - vy * h)
}

#[inline]
fn line_glow(d: f64, thick: f64) -> f64 {
    let t = thick.clamp(0.012, 0.25);
    (1.0 - (d / t).clamp(0.0, 1.0)).powf(2.0)
}

/// Unified procedural & Sacred Geometry pattern evaluator (all 13 mathematical/sacred patterns
/// plus the 8 core dynamic material patterns). Strictly 1-periodic in `t_cyc` for seamless looping.
pub fn eval_sacred_pattern(
    pattern: &str,
    uv: [f64; 2],
    t_cyc: f64,
    phase: f64,
    symmetry: f64,
    recursion: usize,
    thickness: f64,
) -> (f64, f64) {
    let cx = (uv[0] - 0.5) * 2.0;
    let cy = (uv[1] - 0.5) * 2.0;
    let r = cx.hypot(cy);
    let ang = cy.atan2(cx);
    let ph = TAU * (t_cyc + phase);
    let sym = symmetry.round().clamp(3.0, 24.0);
    let rec = recursion.clamp(1, 6);
    let th = thickness.clamp(0.015, 0.22);

    match pattern {
        "flower_of_life" => {
            // Overlapping 6-fold hexagonal seed-of-life circles
            let scale = 2.0;
            let px = cx * scale;
            let py = cy * scale;
            let mut d = (px.hypot(py) - 0.65).abs();
            for ring in 1..=2 {
                let rad = 0.65 * ring as f64;
                let n = 6 * ring;
                for k in 0..n {
                    let a = (k as f64 / n as f64) * TAU + 0.15 * ph.sin();
                    let ox = a.cos() * rad;
                    let oy = a.sin() * rad;
                    d = d.min(((px - ox).hypot(py - oy) - 0.65).abs());
                }
            }
            let edge = line_glow(d, th * 1.15);
            let pulse = 0.5 + 0.5 * (TAU * (r * 1.5 - t_cyc + phase)).sin();
            (((1.0 - d * 1.4).clamp(0.0, 1.0) * (0.55 + 0.45 * pulse)), edge)
        }
        "metatrons_cube" => {
            // 13 Fruit-of-Life vertices + outer/inner hexagram & cube edges
            let mut nodes = Vec::with_capacity(13);
            nodes.push((0.0f64, 0.0f64));
            let rot = 0.18 * ph.sin();
            for ring in 1..=2 {
                let rad = 0.38 * ring as f64;
                for k in 0..6 {
                    let a = (k as f64 / 6.0) * TAU + rot;
                    nodes.push((a.cos() * rad, a.sin() * rad));
                }
            }
            let mut d_circ = 9.0f64;
            for &(nx, ny) in &nodes {
                d_circ = d_circ.min(((cx - nx).hypot(cy - ny) - 0.17).abs());
            }
            let mut d_line = 9.0f64;
            // Connect outer ring & star tetrahedron chords
            for i in 0..6 {
                let (ax, ay) = nodes[1 + i];
                let (bx, by) = nodes[1 + (i + 1) % 6];
                let (cx2, cy2) = nodes[7 + i];
                let (dx, dy) = nodes[7 + (i + 1) % 6];
                let (ex, ey) = nodes[7 + (i + 2) % 6];
                let (fx, fy) = nodes[7 + (i + 3) % 6];
                d_line = d_line
                    .min(seg_dist(cx, cy, ax, ay, bx, by))
                    .min(seg_dist(cx, cy, cx2, cy2, dx, dy))
                    .min(seg_dist(cx, cy, cx2, cy2, ex, ey))
                    .min(seg_dist(cx, cy, cx2, cy2, fx, fy));
            }
            let e_c = line_glow(d_circ, th * 0.75);
            let e_l = line_glow(d_line, th * 0.6);
            let edge = e_c.max(e_l);
            let val = (0.35 + 0.65 * (0.5 + 0.5 * (ph - r * 5.0).cos()) * (0.4 + 0.6 * edge)).clamp(0.0, 1.0);
            (val, edge)
        }
        "sri_yantra" => {
            // Interlocking upward & downward triangles + bindu + lotus petals
            let mut d = (r - 0.05).abs();
            d = d.min((r - 0.88).abs()).min((r - 0.78).abs());
            let breath = 0.04 * ph.sin();
            for k in 0..4 {
                let s = 0.24 + 0.16 * k as f64 + breath;
                // Upward triangle SDF
                let p_up = [cx, cy - 0.04 * k as f64];
                let tri_up = (p_up[0].abs() * 0.866 + p_up[1] * 0.5).max(-p_up[1]) - s * 0.55;
                // Downward triangle SDF
                let p_dn = [cx, -cy - 0.04 * k as f64];
                let tri_dn = (p_dn[0].abs() * 0.866 + p_dn[1] * 0.5).max(-p_dn[1]) - s * 0.55;
                d = d.min(tri_up.abs()).min(tri_dn.abs());
            }
            let lotus = ((r - (0.82 + 0.05 * (ang * sym + ph).cos())).abs()).min(d);
            let edge = line_glow(lotus, th * 0.8);
            let val = (0.25 + 0.75 * edge + 0.2 * (0.5 + 0.5 * (TAU * (r * 3.0 - t_cyc)).sin())).clamp(0.0, 1.0);
            (val, edge)
        }
        "vesica_piscis" => {
            let sep = 0.38 + 0.06 * ph.sin();
            let rad = 0.62;
            let d1 = (cx - sep).hypot(cy) - rad;
            let d2 = (cx + sep).hypot(cy) - rad;
            let almond = d1.max(d2);
            let d = d1.abs().min(d2.abs()).min(almond.abs());
            let wave = 0.5 + 0.5 * (TAU * (almond * 4.0 - t_cyc + phase)).sin();
            let edge = line_glow(d, th).max(if almond < 0.0 { wave.powf(4.0) * 0.6 } else { 0.0 });
            let val = (if almond < 0.0 { 0.65 + 0.35 * wave } else { 0.2 + 0.35 * wave }).clamp(0.0, 1.0);
            (val, edge.clamp(0.0, 1.0))
        }
        "fibonacci_spiral" => {
            // Golden-ratio logarithmic spiral arms (phi = 1.6180339887)
            let b = 0.3063489; // ln(phi) / (pi/2)
            let lr = (r.max(0.02)).ln() / b;
            let arms = (sym * 0.5).round().max(2.0);
            let spiral = ((lr - ang * arms / TAU) * 1.5 - t_cyc * 2.0 + phase).rem_euclid(1.0);
            let d = (spiral - 0.5).abs();
            let edge = line_glow(d, th * 1.8);
            // Golden-angle phyllotaxis dots
            let phyllo = 0.5 + 0.5 * (ang * 13.0 - lr * 8.0 + ph).cos();
            let val = (0.25 + 0.5 * phyllo + 0.25 * edge).clamp(0.0, 1.0);
            (val, edge)
        }
        "golden_ratio" => {
            // Recursive phi = 1.618 subdivision rectangles + quarter arcs
            let phi: f64 = 1.61803398875;
            let mut px = cx * 0.9;
            let mut py = cy * 0.9;
            let mut d = 9.0f64;
            for k in 0..rec {
                let s = phi.powi(-(k as i32));
                let bx = (px.abs() - s * 0.5).abs();
                let by = (py.abs() - s * 0.5 / phi).abs();
                d = d.min(bx.min(by));
                let arc = ((px - s * 0.15).hypot(py - s * 0.15) - s * 0.5).abs();
                d = d.min(arc);
                // Rotate 90 deg and shift
                let nx = -py * phi;
                let ny = px * phi;
                px = nx.rem_euclid(2.0) - 1.0;
                py = ny.rem_euclid(2.0) - 1.0;
            }
            let edge = line_glow(d, th * 0.9);
            let pulse = 0.5 + 0.5 * (TAU * (r * phi - t_cyc + phase)).sin();
            ((0.3 + 0.7 * pulse * (0.4 + 0.6 * edge)).clamp(0.0, 1.0), edge)
        }
        "platonic_solids" => {
            // Dual-polygon projected icosahedron / dodecahedron wireframe facets
            let n = sym.min(12.0);
            let sec = TAU / n;
            let a1 = (ang + 0.2 * ph.sin()).rem_euclid(sec) - sec * 0.5;
            let a2 = (ang - 0.2 * ph.sin() + sec * 0.5).rem_euclid(sec) - sec * 0.5;
            let poly1 = (r * a1.cos() - 0.68).abs();
            let poly2 = (r * a2.cos() - 0.42).abs();
            let spokes = (r * a1.sin()).abs().min((r * a2.sin()).abs());
            let d = poly1.min(poly2).min(spokes);
            let edge = line_glow(d, th * 0.75);
            let facet = 0.5 + 0.5 * (a1 * n + ph).cos();
            ((0.25 + 0.55 * facet + 0.2 * edge).clamp(0.0, 1.0), edge)
        }
        "torus_geometry" => {
            // Parametric toroidal meridian & latitude woven grid (1-periodic in t_cyc)
            let u_tor = (ang / TAU + t_cyc).rem_euclid(1.0);
            let v_tor = (r * 1.4 - t_cyc + 0.15 * (ang * 3.0 + ph).sin()).rem_euclid(1.0);
            let gx = (u_tor * sym).rem_euclid(1.0);
            let gy = (v_tor * (sym * 0.5).round().max(3.0)).rem_euclid(1.0);
            let d = (gx - 0.5).abs().min((gy - 0.5).abs());
            let edge = line_glow(d, th * 1.6);
            let shade = 0.5 + 0.5 * (TAU * (u_tor * 2.0 + v_tor)).sin();
            ((0.2 + 0.6 * shade + 0.2 * edge).clamp(0.0, 1.0), edge)
        }
        "mandala_radial" => {
            // N-fold dihedral kaleidoscope mandala with layered harmonic petals (1-periodic in t_cyc)
            let sec = TAU / sym;
            let fa = ((ang + sec * t_cyc).rem_euclid(sec) - sec * 0.5).abs();
            let petal1 = (r - (0.35 + 0.18 * (fa * sym * 2.0).cos())).abs();
            let petal2 = (r - (0.68 + 0.14 * (fa * sym * 3.0 + ph).sin())).abs();
            let rings = ((r * 5.0 - t_cyc * 2.0).rem_euclid(1.0) - 0.5).abs() * 0.2;
            let d = petal1.min(petal2).min(rings);
            let edge = line_glow(d, th * 0.85);
            let val = (0.25 + 0.5 * (0.5 + 0.5 * (fa * sym * 2.0 + r * 6.0 - ph).cos()) + 0.25 * edge).clamp(0.0, 1.0);
            (val, edge)
        }
        "penrose_tiling" => {
            // 5-fold quasicrystal de Bruijn multigrid / Amman-bar Penrose interference
            let mut sum = 0.0f64;
            let mut min_bar = 9.0f64;
            for k in 0..5 {
                let a = (k as f64 / 5.0) * PI;
                let proj = (cx * a.cos() + cy * a.sin()) * 3.2 + 0.25 * (ph + k as f64 * 1.2566).sin();
                sum += (proj * TAU).cos();
                let bar = (proj.rem_euclid(1.0) - 0.5).abs();
                min_bar = min_bar.min(bar);
            }
            let val = (sum / 10.0 + 0.5).clamp(0.0, 1.0);
            let edge = line_glow(min_bar, th * 1.4);
            (val, edge)
        }
        "recursive_tessellation" => {
            // Multi-depth Sierpinski / subdivided triangular fractal lattice
            let mut px = (cx * 0.5 + 0.5).rem_euclid(1.0);
            let mut py = (cy * 0.5 + 0.5).rem_euclid(1.0);
            let mut d = 9.0f64;
            for _ in 0..rec {
                px = (px * 2.0).rem_euclid(1.0);
                py = (py * 2.0).rem_euclid(1.0);
                let diag = (px + py - 1.0).abs() * 0.7071;
                let border = px.min(1.0 - px).min(py).min(1.0 - py);
                d = d.min(diag.min(border));
            }
            let edge = line_glow(d, th * 1.3);
            let wave = 0.5 + 0.5 * (TAU * (px + py - t_cyc + phase)).sin();
            ((0.25 + 0.55 * wave + 0.2 * edge).clamp(0.0, 1.0), edge)
        }
        "fractal_geometry" => {
            // Seamless orbiting Julia-set orbit-trap SDF
            let mut zx = cx * 1.15;
            let mut zy = cy * 1.15;
            let cr = -0.72 + 0.14 * ph.cos();
            let ci = 0.26 + 0.14 * ph.sin();
            let mut trap = 9.0f64;
            let max_it = (rec * 3).clamp(4, 14);
            let mut it_val = 0.0f64;
            for i in 0..max_it {
                let nx = zx * zx - zy * zy + cr;
                let ny = 2.0 * zx * zy + ci;
                zx = nx;
                zy = ny;
                let m = zx.hypot(zy);
                trap = trap.min((m - 0.5).abs());
                if m > 4.0 {
                    it_val = i as f64 / max_it as f64;
                    break;
                }
                it_val = 1.0;
            }
            let edge = line_glow(trap, th * 1.6);
            (it_val.clamp(0.0, 1.0), edge)
        }
        "lsystem_branch" => {
            // Recursive symmetric branching / botanical L-system fold
            let mut px = cx;
            let mut py = cy + 0.65;
            let mut scale = 1.0f64;
            let mut d = 9.0f64;
            let sway = 0.14 * ph.sin();
            for _ in 0..rec {
                d = d.min(seg_dist(px, py, 0.0, 0.0, 0.0, 0.45) / scale);
                py -= 0.45;
                px = px.abs();
                let a = 0.52 + sway;
                let (ca, sa) = (a.cos(), a.sin());
                let nx = px * ca - py * sa;
                let ny = px * sa + py * ca;
                px = nx * 1.45;
                py = ny * 1.45;
                scale *= 1.45;
            }
            let edge = line_glow(d, th * 0.9);
            let val = (0.2 + 0.65 * edge + 0.15 * (0.5 + 0.5 * (TAU * (r * 2.0 - t_cyc)).sin())).clamp(0.0, 1.0);
            (val, edge)
        }
        _ => eval_pattern(pattern, uv, t_cyc, phase),
    }
}

/// Evaluate one of 8 strictly 1-periodic procedural texture patterns -> `(value 0..1, glow_edge 0..1)`.
pub fn eval_pattern(pattern: &str, uv: [f64; 2], t_cyc: f64, phase: f64) -> (f64, f64) {
    let u = uv[0];
    let v = uv[1];
    let ph = TAU * (t_cyc + phase);
    match pattern {
        "voronoi_cells" => {
            let ix = u.floor();
            let iy = v.floor();
            let fx = u - ix;
            let fy = v - iy;
            let mut d1 = 9.0f64;
            let mut d2 = 9.0f64;
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let g = h22((ix + ox as f64).rem_euclid(8.0), (iy + oy as f64).rem_euclid(8.0));
                    let px = ox as f64 + 0.5 + 0.36 * (ph + g[0] * TAU).sin() - fx;
                    let py = oy as f64 + 0.5 + 0.36 * (ph + g[1] * TAU).cos() - fy;
                    let d = (px * px + py * py).sqrt();
                    if d < d1 {
                        d2 = d1;
                        d1 = d;
                    } else if d < d2 {
                        d2 = d;
                    }
                }
            }
            let val = (1.0 - d1).clamp(0.0, 1.0);
            let edge = (1.0 - ((d2 - d1) * 7.5).clamp(0.0, 1.0)).powf(2.0);
            (val, edge)
        }
        "contour_lines" => {
            let f = (u * TAU).sin() * (v * TAU).cos()
                + 0.45 * ((u + v) * PI * 2.0 + ph).sin();
            let wave = (f * 2.2 - t_cyc * 2.0).rem_euclid(1.0);
            let line = (1.0 - ((wave - 0.5).abs() * 6.0).clamp(0.0, 1.0)).powf(2.2);
            ((f * 0.3 + 0.5).clamp(0.0, 1.0), line)
        }
        "circuit_grid" => {
            let gx = (u * 4.0).rem_euclid(1.0);
            let gy = (v * 4.0).rem_euclid(1.0);
            let line = if gx < 0.08 || gx > 0.92 || gy < 0.08 || gy > 0.92 { 1.0 } else { 0.0 };
            let cx = (u * 4.0).floor().rem_euclid(4.0);
            let cy = (v * 4.0).floor().rem_euclid(4.0);
            let node = h22(cx, cy)[0];
            let pulse = (0.5 + 0.5 * (TAU * (t_cyc + node) - (gx - 0.5).abs() * 2.0).sin()).powf(3.0);
            let val = (0.2 + 0.8 * pulse).clamp(0.0, 1.0);
            (val, (line * (0.45 + 0.85 * pulse)).clamp(0.0, 1.0))
        }
        "liquid_marble" => {
            let w1 = (v * TAU + (u * TAU + ph).sin() * 1.4).sin();
            let w2 = (u * TAU * 2.0 + (v * TAU - ph).cos() * 1.1).cos();
            let vraw = (0.5 + 0.5 * (u * TAU + w1 + w2 * 0.6 + ph).sin()).clamp(0.0, 1.0);
            let vein = vraw.powf(4.0);
            (vraw, vein)
        }
        "hex_lattice" => {
            let sx = u * 4.0;
            let sy = v * 4.0 * 1.1547;
            let ax = sx.rem_euclid(1.0) - 0.5;
            let ay = sy.rem_euclid(1.0) - 0.5;
            let bx = (sx + 0.5).rem_euclid(1.0) - 0.5;
            let by = (sy + 0.5).rem_euclid(1.0) - 0.5;
            let da = ax.abs().max(ax.abs() * 0.5 + ay.abs() * 0.866);
            let db = bx.abs().max(bx.abs() * 0.5 + by.abs() * 0.866);
            let d = da.min(db);
            let edge = ((d - 0.34) * 14.0).clamp(0.0, 1.0);
            let pulse = 0.5 + 0.5 * (TAU * (t_cyc - (u + v))).sin();
            ((1.0 - d * 1.6).clamp(0.0, 1.0), edge * (0.4 + 0.8 * pulse))
        }
        "brushed_aniso" => {
            let streaks = 0.5 + 0.5 * (v * 38.0 * PI + (u * TAU + ph).sin() * 0.9).sin();
            let sheen = (0.5 + 0.5 * (u * TAU - ph).cos()).powf(2.0);
            ((0.35 + 0.65 * streaks * (0.65 + 0.35 * sheen)).clamp(0.0, 1.0), sheen * 0.45)
        }
        "chromatic_wave" => {
            let r = (u - 0.5).hypot(v - 0.5);
            let w = 0.5 + 0.5 * (TAU * (r * 3.0 - t_cyc + phase)).sin();
            let ridge = w.powf(3.0);
            (w, ridge)
        }
        _ => {
            // plasma_flow
            let s1 = (u * TAU + ph).sin();
            let s2 = (v * TAU - ph).cos();
            let s3 = ((u + v) * TAU + (ph * 2.0).sin() * 0.8).sin();
            let val = ((s1 + s2 + s3) / 6.0 + 0.5).clamp(0.0, 1.0);
            let glow = val.powf(2.2);
            (val, glow)
        }
    }
}

/// Apply real-time dynamic material vertex displacement along rest-space normals,
/// keeping rest UVs locked across animation & procedural FX transforms.
pub fn apply_dynamic_material_displacement(scene: &mut Scene, cfg: &DynamicMaterialConfig, t: f64) {
    if !cfg.enabled {
        return;
    }
    let kf = cfg.evaluate_keyframes(t);
    if kf.displacement_amp.abs() < 1e-6 {
        return;
    }
    let m_spd = if cfg.seamless { cfg.speed.round().max(1.0) } else { cfg.speed };
    for (pi, part) in scene.parts.iter_mut().enumerate() {
        if part.mesh.is_sheet {
            continue;
        }
        if cfg.target_part != "all" && cfg.target_part != part.name {
            continue;
        }
        let rest_mesh = scene.rest_poses.get(pi);
        let center = rest_mesh.map(mesh_centroid).unwrap_or_else(|| mesh_centroid(&part.mesh));
        let bb = rest_mesh.map(|m| m.aabb()).unwrap_or_else(|| part.mesh.aabb());
        let rad = (bb.size().len() * 0.5).max(0.05);

        let v_nrms = part.mesh.compute_smooth_normals(part.smooth_angle);
        let same_count = rest_mesh.map(|rm| rm.verts.len() == part.mesh.verts.len()).unwrap_or(false);

        for (vi, v) in part.mesh.verts.iter_mut().enumerate() {
            let rp = if same_count { rest_mesh.unwrap().verts[vi] } else { *v };
            let rn = if !v_nrms.is_empty() && vi < part.mesh.tris.len() {
                v_nrms[vi][0]
            } else {
                (*v - center).normalize()
            };
            let uv = cfg.compute_uv(rp, rn, *v, rn, center, rad, t, &kf);
            let mut h = 0.0;
            for layer in cfg.layers.iter().take(4) {
                if !layer.enabled || layer.opacity <= 1e-4 { continue; }
                let l_spd = if cfg.seamless { layer.speed.round().max(1.0) } else { layer.speed };
                let lsx = if cfg.seamless { layer.uv_scroll[0].round() } else { layer.uv_scroll[0] };
                let lsy = if cfg.seamless { layer.uv_scroll[1].round() } else { layer.uv_scroll[1] };
                let luv = [
                    (uv[0] - 0.5) * layer.scale + 0.5 + lsx * t * m_spd,
                    (uv[1] - 0.5) * layer.scale + 0.5 + lsy * t * m_spd,
                ];
                let (val, _) = eval_pattern(&layer.pattern, luv, t * m_spd * l_spd, layer.phase);
                h += (val - 0.5) * (layer.displacement_amp + 0.35) * layer.opacity;
            }
            *v += rn * (h * kf.displacement_amp);
        }
    }
}

/// 6 curated Dynamic 3D Material presets with seamless animated textures & UV mapping.
pub fn build_material_preset(name: &str) -> DynamicMaterialConfig {
    let key = name.trim().to_lowercase().replace(' ', "_");
    let mut cfg = DynamicMaterialConfig::default();
    cfg.enabled = true;
    cfg.seamless = true;

    match key.as_str() {
        "liquid_chrome" | "chrome" | "liquid" => {
            cfg.preset_name = "Liquid Chrome".into();
            cfg.base_metallic = 0.96;
            cfg.base_roughness = 0.08;
            cfg.base_clearcoat = 0.9;
            cfg.base_emission = 0.55;
            cfg.displacement_strength = 0.008;
            cfg.uv = UvMappingConfig {
                projection: "triplanar".into(), uv_space: "part_local".into(), tile_mode: "mirror".into(),
                scale: [2.5, 2.5], offset: [0.0, 0.0], scroll: [1.0, 0.0], rotation_deg: 15.0, rot_speed: 0.0,
                distortion_amp: 0.42, distortion_freq: 3.0, distortion_speed: 1.0, scale_anim_amp: 0.08,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "Mercury Flow".into(), enabled: true, pattern: "liquid_marble".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#cfd8e3".into(), color2: "#3b8eea".into(), scale: 1.8, speed: 1.0, phase: 0.0,
                    uv_scroll: [1.0, 0.0], uv_rot_deg: 0.0, roughness_mod: 0.14, metallic_mod: 0.05, emission_boost: 0.45, displacement_amp: 0.6,
                },
                MaterialLayer {
                    name: "Aniso Sheen".into(), enabled: true, pattern: "brushed_aniso".into(), blend_mode: "screen".into(),
                    opacity: 0.55, color1: "#ffffff".into(), color2: "#72efdd".into(), scale: 2.2, speed: 1.0, phase: 0.25,
                    uv_scroll: [0.0, 1.0], uv_rot_deg: 35.0, roughness_mod: -0.1, metallic_mod: 0.0, emission_boost: 0.35, displacement_amp: 0.2,
                },
            ];
        }
        "neon_circuit" | "circuit" => {
            cfg.preset_name = "Neon Circuit".into();
            cfg.base_metallic = 0.85;
            cfg.base_roughness = 0.18;
            cfg.base_clearcoat = 0.7;
            cfg.base_emission = 1.45;
            cfg.uv = UvMappingConfig {
                projection: "planar".into(), uv_space: "part_local".into(), tile_mode: "repeat".into(),
                scale: [3.0, 3.0], offset: [0.0, 0.0], scroll: [1.0, 0.0], rotation_deg: 0.0, rot_speed: 0.0,
                distortion_amp: 0.03, distortion_freq: 2.0, distortion_speed: 1.0, scale_anim_amp: 0.0,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "PCB Traces".into(), enabled: true, pattern: "circuit_grid".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#0c1424".into(), color2: "#00f5d4".into(), scale: 1.6, speed: 1.0, phase: 0.0,
                    uv_scroll: [1.0, 0.0], uv_rot_deg: 0.0, roughness_mod: 0.2, metallic_mod: 0.15, emission_boost: 1.35, displacement_amp: 0.15,
                },
                MaterialLayer {
                    name: "Pulse Contours".into(), enabled: true, pattern: "contour_lines".into(), blend_mode: "add".into(),
                    opacity: 0.65, color1: "#9b5de5".into(), color2: "#ff00a8".into(), scale: 1.2, speed: 2.0, phase: 0.0,
                    uv_scroll: [0.0, 1.0], uv_rot_deg: 45.0, roughness_mod: 0.0, metallic_mod: 0.0, emission_boost: 1.1, displacement_amp: 0.0,
                },
            ];
        }
        "cyber_voronoi" | "voronoi" => {
            cfg.preset_name = "Cyber Voronoi".into();
            cfg.base_metallic = 0.72;
            cfg.base_roughness = 0.24;
            cfg.base_clearcoat = 0.6;
            cfg.base_emission = 1.35;
            cfg.displacement_strength = 0.012;
            cfg.uv = UvMappingConfig {
                projection: "triplanar".into(), uv_space: "part_local".into(), tile_mode: "repeat".into(),
                scale: [3.2, 3.2], offset: [0.0, 0.0], scroll: [0.0, 0.0], rotation_deg: 0.0, rot_speed: 1.0,
                distortion_amp: 0.12, distortion_freq: 3.0, distortion_speed: 1.0, scale_anim_amp: 0.05,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "Voronoi Energy".into(), enabled: true, pattern: "voronoi_cells".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#14102b".into(), color2: "#39ff14".into(), scale: 1.4, speed: 1.0, phase: 0.0,
                    uv_scroll: [0.0, 0.0], uv_rot_deg: 0.0, roughness_mod: 0.25, metallic_mod: 0.2, emission_boost: 1.45, displacement_amp: 0.75,
                },
                MaterialLayer {
                    name: "Rim Wave".into(), enabled: true, pattern: "chromatic_wave".into(), blend_mode: "screen".into(),
                    opacity: 0.45, color1: "#00e5ff".into(), color2: "#ff007f".into(), scale: 1.1, speed: 1.0, phase: 0.3,
                    uv_scroll: [0.0, 0.0], uv_rot_deg: 0.0, roughness_mod: -0.1, metallic_mod: 0.0, emission_boost: 0.9, displacement_amp: 0.0,
                },
            ];
        }
        "solar_plasma" | "plasma" | "solar" => {
            cfg.preset_name = "Solar Plasma".into();
            cfg.base_metallic = 0.45;
            cfg.base_roughness = 0.32;
            cfg.base_clearcoat = 0.35;
            cfg.base_emission = 1.65;
            cfg.displacement_strength = 0.008;
            cfg.uv = UvMappingConfig {
                projection: "polar".into(), uv_space: "part_local".into(), tile_mode: "repeat".into(),
                scale: [2.0, 2.0], offset: [0.0, 0.0], scroll: [1.0, 0.0], rotation_deg: 0.0, rot_speed: 0.0,
                distortion_amp: 0.35, distortion_freq: 4.0, distortion_speed: 1.0, scale_anim_amp: 0.06,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "Plasma Core".into(), enabled: true, pattern: "plasma_flow".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#ff3b00".into(), color2: "#ffbe0b".into(), scale: 2.0, speed: 1.0, phase: 0.0,
                    uv_scroll: [1.0, 0.0], uv_rot_deg: 0.0, roughness_mod: -0.15, metallic_mod: 0.1, emission_boost: 1.4, displacement_amp: 0.5,
                },
                MaterialLayer {
                    name: "Magma Veins".into(), enabled: true, pattern: "contour_lines".into(), blend_mode: "add".into(),
                    opacity: 0.55, color1: "#ff006e".into(), color2: "#ffe66d".into(), scale: 1.5, speed: 2.0, phase: 0.5,
                    uv_scroll: [0.0, 1.0], uv_rot_deg: 20.0, roughness_mod: 0.0, metallic_mod: 0.0, emission_boost: 0.9, displacement_amp: 0.0,
                },
            ];
        }
        "hex_hologram" | "hex" | "hologram" => {
            cfg.preset_name = "Hex Hologram".into();
            cfg.base_metallic = 0.80;
            cfg.base_roughness = 0.15;
            cfg.base_clearcoat = 0.85;
            cfg.base_emission = 1.55;
            cfg.uv = UvMappingConfig {
                projection: "triplanar".into(), uv_space: "part_local".into(), tile_mode: "repeat".into(),
                scale: [3.0, 3.0], offset: [0.0, 0.0], scroll: [0.0, 1.0], rotation_deg: 30.0, rot_speed: 0.0,
                distortion_amp: 0.06, distortion_freq: 3.0, distortion_speed: 1.0, scale_anim_amp: 0.0,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "Hex Lattice".into(), enabled: true, pattern: "hex_lattice".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#0c1a30".into(), color2: "#4cc9f0".into(), scale: 1.8, speed: 1.0, phase: 0.0,
                    uv_scroll: [0.0, 1.0], uv_rot_deg: 0.0, roughness_mod: 0.15, metallic_mod: 0.2, emission_boost: 1.4, displacement_amp: 0.15,
                },
                MaterialLayer {
                    name: "Holo Spectrum".into(), enabled: true, pattern: "chromatic_wave".into(), blend_mode: "screen".into(),
                    opacity: 0.65, color1: "#7209b7".into(), color2: "#00f5d4".into(), scale: 1.4, speed: 2.0, phase: 0.2,
                    uv_scroll: [1.0, 0.0], uv_rot_deg: 0.0, roughness_mod: -0.05, metallic_mod: 0.0, emission_boost: 0.9, displacement_amp: 0.0,
                },
            ];
        }
        _ => {
            // Kinetic Marble
            cfg.preset_name = "Kinetic Marble".into();
            cfg.base_metallic = 0.25;
            cfg.base_roughness = 0.12;
            cfg.base_clearcoat = 0.95;
            cfg.base_emission = 0.6;
            cfg.uv = UvMappingConfig {
                projection: "triplanar".into(), uv_space: "part_local".into(), tile_mode: "mirror".into(),
                scale: [2.2, 2.2], offset: [0.0, 0.0], scroll: [0.0, 0.0], rotation_deg: 18.0, rot_speed: 1.0,
                distortion_amp: 0.28, distortion_freq: 2.5, distortion_speed: 1.0, scale_anim_amp: 0.04,
                ..Default::default()
            };
            cfg.layers = vec![
                MaterialLayer {
                    name: "Marble Veins".into(), enabled: true, pattern: "liquid_marble".into(), blend_mode: "normal".into(),
                    opacity: 1.0, color1: "#f1f5f9".into(), color2: "#1e293b".into(), scale: 1.6, speed: 1.0, phase: 0.0,
                    uv_scroll: [0.0, 0.0], uv_rot_deg: 0.0, roughness_mod: 0.25, metallic_mod: 0.0, emission_boost: 0.15, displacement_amp: 0.2,
                },
                MaterialLayer {
                    name: "Gold Kintsugi".into(), enabled: true, pattern: "contour_lines".into(), blend_mode: "add".into(),
                    opacity: 0.72, color1: "#d4af37".into(), color2: "#ffe082".into(), scale: 1.3, speed: 1.0, phase: 0.35,
                    uv_scroll: [1.0, 0.0], uv_rot_deg: 25.0, roughness_mod: -0.25, metallic_mod: 0.9, emission_boost: 0.75, displacement_amp: 0.1,
                },
            ];
        }
    }
    cfg.enforce_seamless();
    cfg
}

pub fn randomise_material(seed: u64) -> DynamicMaterialConfig {
    let mut rng = MatRng::new(seed);
    let presets = [
        "liquid_chrome",
        "neon_circuit",
        "cyber_voronoi",
        "solar_plasma",
        "hex_hologram",
        "kinetic_marble",
    ];
    let mut cfg = build_material_preset(rng.choose(&presets));
    let patterns = [
        "plasma_flow",
        "voronoi_cells",
        "contour_lines",
        "circuit_grid",
        "liquid_marble",
        "hex_lattice",
        "brushed_aniso",
        "chromatic_wave",
    ];
    let projs = ["triplanar", "planar", "polar", "cylindrical", "spherical"];
    let tiles = ["repeat", "mirror"];
    let blends = ["add", "screen", "overlay", "multiply"];
    let palettes: &[(&str, &str)] = &[
        ("#00f5d4", "#9b5de5"),
        ("#ff007f", "#00e5ff"),
        ("#39ff14", "#00b4d8"),
        ("#ffbe0b", "#fb5607"),
        ("#f72585", "#4361ee"),
        ("#e0fbfc", "#3ec6e0"),
        ("#ffd166", "#118ab2"),
    ];

    cfg.uv.projection = (*rng.choose(&projs)).into();
    cfg.uv.tile_mode = (*rng.choose(&tiles)).into();
    cfg.uv.scale = [
        (rng.range(1.5, 4.5) * 10.0).round() / 10.0,
        (rng.range(1.5, 4.5) * 10.0).round() / 10.0,
    ];
    cfg.uv.scroll = [*rng.choose(&[-1.0, 0.0, 1.0]), *rng.choose(&[-1.0, 0.0, 1.0])];
    cfg.uv.rot_speed = *rng.choose(&[-1.0, 0.0, 0.0, 1.0]);
    cfg.uv.distortion_amp = (rng.range(0.05, 0.45) * 100.0).round() / 100.0;
    cfg.uv.distortion_speed = *rng.choose(&[1.0, 1.0, 2.0]);
    cfg.displacement_strength = if rng.f01() < 0.45 {
        (rng.range(0.004, 0.015) * 1000.0).round() / 1000.0
    } else {
        0.0
    };

    let (c1, c2) = *rng.choose(palettes);
    if !cfg.layers.is_empty() {
        cfg.layers[0].pattern = (*rng.choose(&patterns)).into();
        cfg.layers[0].color1 = c1.into();
        cfg.layers[0].color2 = c2.into();
        cfg.layers[0].scale = (rng.range(1.0, 2.6) * 10.0).round() / 10.0;
        cfg.layers[0].speed = *rng.choose(&[1.0, 2.0]);
    }
    if cfg.layers.len() > 1 {
        let (c3, c4) = *rng.choose(palettes);
        cfg.layers[1].pattern = (*rng.choose(&patterns)).into();
        cfg.layers[1].blend_mode = (*rng.choose(&blends)).into();
        cfg.layers[1].color1 = c3.into();
        cfg.layers[1].color2 = c4.into();
        cfg.layers[1].opacity = (rng.range(0.35, 0.85) * 20.0).round() / 20.0;
        cfg.layers[1].speed = *rng.choose(&[1.0, 2.0]);
    }
    cfg.preset_name = format!("{} #{}", cfg.preset_name, seed % 1000);
    cfg.enforce_seamless();
    cfg
}

pub fn parse_material_prompt(prompt: &str) -> DynamicMaterialConfig {
    let low = prompt.to_lowercase();
    let base = if low.contains("circuit") || low.contains("pcb") || low.contains("tech") {
        "neon_circuit"
    } else if low.contains("voronoi") || low.contains("cell") {
        "cyber_voronoi"
    } else if low.contains("plasma") || low.contains("solar") || low.contains("fire") || low.contains("lava") {
        "solar_plasma"
    } else if low.contains("hex") || low.contains("honeycomb") || low.contains("hologram") {
        "hex_hologram"
    } else if low.contains("marble") || low.contains("stone") || low.contains("gold") {
        "kinetic_marble"
    } else {
        "liquid_chrome"
    };
    let mut cfg = build_material_preset(base);
    if low.contains("polar") { cfg.uv.projection = "polar".into(); }
    else if low.contains("planar") { cfg.uv.projection = "planar".into(); }
    else if low.contains("cylindrical") { cfg.uv.projection = "cylindrical".into(); }
    else if low.contains("spherical") { cfg.uv.projection = "spherical".into(); }
    else if low.contains("triplanar") { cfg.uv.projection = "triplanar".into(); }

    if low.contains("mirror") { cfg.uv.tile_mode = "mirror".into(); }
    else if low.contains("clamp") { cfg.uv.tile_mode = "clamp".into(); }

    if low.contains("scroll") { cfg.uv.scroll = [1.0, 0.0]; }
    if low.contains("rotate") || low.contains("spin") { cfg.uv.rot_speed = 1.0; }
    if low.contains("distort") || low.contains("warp") { cfg.uv.distortion_amp = 0.45; }
    if low.contains("displace") || low.contains("bump") { cfg.displacement_strength = 0.012; }
    cfg.enforce_seamless();
    cfg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Mat4;
    use crate::mesh::Mesh;
    use crate::scene::{Material, Part};

    #[test]
    fn dynamic_material_seamless_uv_layers_and_keyframes() {
        let presets = [
            "liquid_chrome",
            "neon_circuit",
            "cyber_voronoi",
            "solar_plasma",
            "hex_hologram",
            "kinetic_marble",
        ];
        let p = Vec3::new(0.18, 0.12, 0.04);
        let n = Vec3::new(0.2, 0.1, 0.97).normalize();
        let c = Vec3::new(0.1, 0.05, 0.0);
        let base_col = Vec3::new(0.5, 0.6, 0.7);

        let check_seamless = |label: &str, cfg: &DynamicMaterialConfig| {
            let s0 = cfg.evaluate_surface(p, n, p, n, c, 0.35, base_col, 0.0);
            let s1 = cfg.evaluate_surface(p, n, p, n, c, 0.35, base_col, 1.0);
            let err = (s1.albedo - s0.albedo).len()
                + (s1.emission - s0.emission).len()
                + (s1.metallic - s0.metallic).abs()
                + (s1.roughness - s0.roughness).abs()
                + (s1.height - s0.height).abs();
            assert!(err < 1e-6, "{} non-seamless error: {:.8}", label, err);
        };

        for name in presets {
            let mut cfg = build_material_preset(name);
            cfg.keyframes = vec![
                MaterialKeyframe { t: 0.0, uv_scale: 1.0, uv_rot_deg: 0.0, distortion_amp: 0.1, displacement_amp: 0.005, emission: 1.0, metallic: 0.8, roughness: 0.2, easing: "smoothstep".into() },
                MaterialKeyframe { t: 0.5, uv_scale: 1.8, uv_rot_deg: 90.0, distortion_amp: 0.4, displacement_amp: 0.015, emission: 1.8, metallic: 0.4, roughness: 0.4, easing: "ease_in_out".into() },
            ];
            check_seamless(&format!("preset_{}", name), &cfg);
        }
        for seed in 0..50u64 {
            let cfg = randomise_material(seed);
            check_seamless(&format!("seed_{}", seed), &cfg);
        }

        // Verify all 5 UV projections and all 8 patterns are strictly seamless
        let projs = ["triplanar", "planar", "polar", "cylindrical", "spherical"];
        let patterns = [
            "plasma_flow", "voronoi_cells", "contour_lines", "circuit_grid",
            "liquid_marble", "hex_lattice", "brushed_aniso", "chromatic_wave",
        ];
        for proj in projs {
            for pat in patterns {
                let mut cfg = build_material_preset("neon_circuit");
                cfg.uv.projection = proj.into();
                cfg.layers[0].pattern = pat.into();
                cfg.enforce_seamless();
                check_seamless(&format!("{}_{}", proj, pat), &cfg);
            }
        }

        // Verify rest-space UVs stay locked across rigid-body rotation of geometry
        let mut sc = Scene::default();
        sc.parts.push(Part {
            name: "RotPart".into(),
            group: None,
            mesh: Mesh::make_box(0.2, 0.2, 0.05),
            material: Material::default(),
            smooth_angle: 30.0,
        });
        sc.capture_rest_pose();
        let cfg = build_material_preset("cyber_voronoi");
        let (rp0, rn0, pc0, pr0) = sc.rest_point_at(0, 0, (0.25, 0.25)).unwrap();
        let s_before = cfg.evaluate_surface(rp0, rn0, rp0, rn0, pc0, pr0, base_col, 0.25);

        sc.parts[0].mesh.transform(Mat4::rot_z(47.0));
        let (rp1, rn1, pc1, pr1) = sc.rest_point_at(0, 0, (0.25, 0.25)).unwrap();
        let s_after = cfg.evaluate_surface(rp1, rn1, rp1, rn1, pc1, pr1, base_col, 0.25);
        assert!((s_before.albedo - s_after.albedo).len() < 1e-9, "Rest UV drifted after rigid rotation!");
    }

    #[test]
    fn sacred_geometry_all_13_patterns_are_finite_and_seamless() {
        let sacred = [
            "flower_of_life",
            "metatrons_cube",
            "sri_yantra",
            "vesica_piscis",
            "fibonacci_spiral",
            "golden_ratio",
            "platonic_solids",
            "torus_geometry",
            "mandala_radial",
            "penrose_tiling",
            "recursive_tessellation",
            "fractal_geometry",
            "lsystem_branch",
        ];
        for pat in sacred {
            let (v0, e0) = eval_sacred_pattern(pat, [0.37, 0.61], 0.0, 0.0, 6.0, 3, 0.07);
            let (v1, e1) = eval_sacred_pattern(pat, [0.37, 0.61], 1.0, 0.0, 6.0, 3, 0.07);
            assert!(v0.is_finite() && e0.is_finite(), "non-finite in {}", pat);
            assert!((0.0..=1.0).contains(&v0) && (0.0..=1.0).contains(&e0), "out-of-range in {}", pat);
            assert!(
                (v0 - v1).abs() < 1e-6 && (e0 - e1).abs() < 1e-6,
                "sacred pattern '{}' not seamless: t0=({},{}) t1=({},{})",
                pat, v0, e0, v1, e1
            );
        }
    }
}
