use crate::math::{fbm3, Vec3};
use crate::mesh::Mesh;

#[derive(Debug, Clone)]
pub enum Texture {
    None,
    Checker { color2: Vec3, scale: f64 },
    Wood { color2: Vec3, scale: f64 },
    Marble { color2: Vec3, scale: f64 },
    Noise { color2: Vec3, scale: f64 },
    Brushed { color2: Vec3, scale: f64 },
    /// Animated periodic contour/energy light pathways constrained to the part's surface
    EnergyLines {
        line_color: Vec3,
        density: f64,
        thickness: f64,
        phase: f64, // periodic in [0, 1) -> multiplied by TAU
        glow: f64,
        mode: u8,   // 0 = radial rings + angular pulse, 1 = travelling wave along contour
    },
}

#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub albedo: Vec3,
    pub metallic: f64,
    pub roughness: f64,
    pub transmission: f64,
    pub ior: f64,
    pub absorption: Vec3,
    pub clearcoat: f64,
    pub clearcoat_roughness: f64,
    pub emission: Vec3,
    pub subsurface: f64,
    pub bump_strength: f64,
    pub bump_scale: f64,
    pub shadow_catcher: bool,
    pub texture: Texture,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
            albedo: Vec3::new(0.75, 0.75, 0.75),
            metallic: 0.0,
            roughness: 0.45,
            transmission: 0.0,
            ior: 1.5,
            absorption: Vec3::ZERO,
            clearcoat: 0.0,
            clearcoat_roughness: 0.05,
            emission: Vec3::ZERO,
            subsurface: 0.0,
            bump_strength: 0.0,
            bump_scale: 12.0,
            shadow_catcher: false,
            texture: Texture::None,
        }
    }
}

impl Material {
    pub fn preset(name: &str) -> Option<Self> {
        let mut m = Self::default();
        m.name = name.to_string();
        match name.to_lowercase().as_str() {
            "matte" | "clay" | "plaster" => {
                m.albedo = Vec3::new(0.82, 0.80, 0.76);
                m.roughness = 0.85;
            }
            "plastic" => {
                m.albedo = Vec3::new(0.85, 0.20, 0.18);
                m.roughness = 0.25;
                m.clearcoat = 0.3;
            }
            "ceramic" | "porcelain" => {
                m.albedo = Vec3::new(0.92, 0.90, 0.86);
                m.roughness = 0.18;
                m.clearcoat = 0.85;
                m.clearcoat_roughness = 0.04;
            }
            "gold" => {
                m.albedo = Vec3::new(1.0, 0.78, 0.34);
                m.metallic = 1.0;
                m.roughness = 0.12;
            }
            "brushed_gold" => {
                m.albedo = Vec3::new(0.98, 0.76, 0.33);
                m.metallic = 1.0;
                m.roughness = 0.28;
            }
            "silver" | "chrome" => {
                m.albedo = Vec3::new(0.95, 0.95, 0.96);
                m.metallic = 1.0;
                m.roughness = 0.05;
            }
            "steel" | "aluminum" | "metal" => {
                m.albedo = Vec3::new(0.80, 0.82, 0.85);
                m.metallic = 1.0;
                m.roughness = 0.24;
            }
            "copper" => {
                m.albedo = Vec3::new(0.95, 0.56, 0.40);
                m.metallic = 1.0;
                m.roughness = 0.16;
            }
            "brass" => {
                m.albedo = Vec3::new(0.88, 0.73, 0.35);
                m.metallic = 1.0;
                m.roughness = 0.22;
            }
            "glass" => {
                m.albedo = Vec3::new(0.98, 0.99, 0.99);
                m.roughness = 0.015;
                m.transmission = 1.0;
                m.ior = 1.52;
                m.absorption = Vec3::new(0.15, 0.05, 0.08);
            }
            "frosted_glass" => {
                m.albedo = Vec3::new(0.96, 0.98, 0.99);
                m.roughness = 0.22;
                m.transmission = 0.95;
                m.ior = 1.5;
            }
            "crystal" | "diamond" => {
                m.albedo = Vec3::ONE;
                m.roughness = 0.005;
                m.transmission = 1.0;
                m.ior = 2.1;
            }
            "water" => {
                m.albedo = Vec3::new(0.95, 0.99, 1.0);
                m.roughness = 0.01;
                m.transmission = 1.0;
                m.ior = 1.333;
                m.absorption = Vec3::new(0.35, 0.08, 0.04);
            }
            "emerald_glass" => {
                m.albedo = Vec3::new(0.96, 1.0, 0.97);
                m.roughness = 0.02;
                m.transmission = 1.0;
                m.ior = 1.55;
                m.absorption = Vec3::new(3.5, 0.35, 2.2);
            }
            "amber_glass" => {
                m.albedo = Vec3::new(1.0, 0.97, 0.92);
                m.roughness = 0.02;
                m.transmission = 1.0;
                m.ior = 1.54;
                m.absorption = Vec3::new(0.3, 1.8, 5.0);
            }
            "wood" | "walnut" => {
                m.albedo = Vec3::new(0.36, 0.20, 0.10);
                m.roughness = 0.42;
                m.clearcoat = 0.25;
                m.clearcoat_roughness = 0.15;
                m.texture = Texture::Wood {
                    color2: Vec3::new(0.18, 0.09, 0.04),
                    scale: 8.0,
                };
            }
            "marble" => {
                m.albedo = Vec3::new(0.92, 0.91, 0.89);
                m.roughness = 0.16;
                m.clearcoat = 0.5;
                m.clearcoat_roughness = 0.06;
                m.texture = Texture::Marble {
                    color2: Vec3::new(0.35, 0.37, 0.40),
                    scale: 5.0,
                };
            }
            "wax" | "jade" => {
                m.albedo = if name.eq_ignore_ascii_case("jade") {
                    Vec3::new(0.24, 0.62, 0.40)
                } else {
                    Vec3::new(0.92, 0.85, 0.72)
                };
                m.roughness = 0.30;
                m.subsurface = 0.75;
            }
            "rubber" => {
                m.albedo = Vec3::new(0.08, 0.08, 0.09);
                m.roughness = 0.78;
            }
            "concrete" | "stone" => {
                m.albedo = Vec3::new(0.45, 0.44, 0.42);
                m.roughness = 0.88;
                m.bump_strength = 0.08;
                m.bump_scale = 24.0;
                m.texture = Texture::Noise {
                    color2: Vec3::new(0.34, 0.33, 0.31),
                    scale: 12.0,
                };
            }
            _ => return None,
        }
        Some(m)
    }

    pub fn eval_albedo(&self, p: Vec3) -> Vec3 {
        match self.texture {
            Texture::None => self.albedo,
            Texture::Checker { color2, scale } => {
                let s = scale.max(1e-4);
                let ix = (p.x * s).floor() as i64;
                let iy = (p.y * s).floor() as i64;
                let iz = ((p.z + 1e-4) * s).floor() as i64;
                if (ix + iy + iz).rem_euclid(2) == 0 {
                    self.albedo
                } else {
                    color2
                }
            }
            Texture::Wood { color2, scale } => {
                let q = Vec3::new(p.x * scale, p.y * scale, p.z * scale * 0.25);
                let grain = (q.x.hypot(q.y) * 4.5 + fbm3(q * 1.5, 4) * 5.0).sin() * 0.5 + 0.5;
                self.albedo.lerp(color2, grain * grain)
            }
            Texture::Marble { color2, scale } => {
                let q = p * scale;
                let n = fbm3(q, 5);
                let vein = ((q.x + q.y * 0.7 + n * 6.0).sin() * 0.5 + 0.5).powf(4.0);
                self.albedo.lerp(color2, 1.0 - vein)
            }
            Texture::Noise { color2, scale } => {
                let n = fbm3(p * scale, 4);
                self.albedo.lerp(color2, n)
            }
            Texture::Brushed { color2, scale } => {
                // Fine anisotropic brushed anodized metal grain
                let r = p.x.hypot(p.y);
                let ang = p.y.atan2(p.x);
                let q = Vec3::new(r * scale * 2.4, ang * 2.0, p.z * scale * 0.5);
                let g = fbm3(q, 3);
                self.albedo.lerp(color2, g * 0.45)
            }
            Texture::EnergyLines {
                line_color,
                density,
                thickness,
                phase,
                mode,
                ..
            } => {
                let intensity = eval_energy_mask(p, density, thickness, phase, mode);
                self.albedo.lerp(line_color, intensity.clamp(0.0, 1.0))
            }
        }
    }

    pub fn eval_emission(&self, p: Vec3) -> Vec3 {
        match self.texture {
            Texture::EnergyLines {
                line_color,
                density,
                thickness,
                phase,
                glow,
                mode,
            } => {
                let m = eval_energy_mask(p, density, thickness, phase, mode);
                self.emission + line_color * (m * glow)
            }
            _ => self.emission,
        }
    }
}

/// Strictly periodic (modulo 1.0 in `phase`) animated contour-line / energy-pulse field.
fn eval_energy_mask(p: Vec3, density: f64, thickness: f64, phase: f64, mode: u8) -> f64 {
    let r = p.x.hypot(p.y);
    let ang = p.y.atan2(p.x);
    let ph = phase * std::f64::consts::TAU;
    let th = thickness.clamp(0.02, 0.95);
    match mode {
        1 => {
            // Travelling energy pulse along 6-fold rosette pathways (exact 6-fold periodicity!)
            let wave1 = (6.0 * ang - ph + r * density * 1.4).sin() * 0.5 + 0.5;
            let wave2 = (r * density * std::f64::consts::TAU - ph).sin() * 0.5 + 0.5;
            let pulse = (0.32 + 0.68 * wave1.powf(2.2)) * (0.45 + 0.55 * wave2.powf(1.8));
            pulse.clamp(0.0, 1.0)
        }
        _ => {
            // Crisp flowing concentric contour lines modulated by travelling 6-fold light wave
            let band = (r * density * std::f64::consts::TAU - ph).sin() * 0.5 + 0.5;
            let line = ((band - (1.0 - th)) / th.max(1e-4)).clamp(0.0, 1.0);
            let sharp = line * line * (3.0 - 2.0 * line);
            // Travelling angular pulse (6-fold symmetric, seamless over phase in [0,1))
            let pulse = (3.0 * ang - ph).sin() * 0.5 + 0.5;
            sharp * (0.28 + 0.72 * pulse.powf(1.8))
        }
    }
}

#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,
    pub group: Option<String>,
    pub mesh: Mesh,
    pub material: Material,
    pub smooth_angle: f64,
}

#[derive(Debug, Clone)]
pub enum Light {
    Point {
        name: String,
        pos: Vec3,
        color: Vec3,
        power: f64,
        radius: f64,
    },
    Area {
        name: String,
        pos: Vec3,
        u: Vec3,
        v: Vec3,
        normal: Vec3,
        area: f64,
        color: Vec3,
        power: f64,
    },
    Spot {
        name: String,
        pos: Vec3,
        dir: Vec3,
        color: Vec3,
        power: f64,
        radius: f64,
        cos_inner: f64,
        cos_outer: f64,
    },
    Sun {
        name: String,
        dir: Vec3, // direction TOWARD the sun (unit)
        color: Vec3,
        power: f64,
        cos_angle: f64,
    },
}

#[derive(Debug, Clone)]
pub struct HdriImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Vec3>,
}

impl HdriImage {
    pub fn sample(&self, dir: Vec3) -> Vec3 {
        let d = dir.normalize();
        // Z-up equirectangular mapping
        let u = (d.y.atan2(d.x) / std::f64::consts::TAU + 0.5).rem_euclid(1.0);
        let v = (d.z.clamp(-1.0, 1.0).acos() / std::f64::consts::PI).clamp(0.0, 1.0);
        let x = ((u * self.width as f64) as usize).min(self.width - 1);
        let y = ((v * self.height as f64) as usize).min(self.height - 1);
        self.pixels[y * self.width + x]
    }
}

#[derive(Debug, Clone)]
pub enum Environment {
    Studio {
        intensity: f64,
        warmth: f64,
    },
    Sky {
        sun_dir: Vec3,
        turbidity: f64,
        exposure: f64,
    },
    Gradient {
        zenith: Vec3,
        horizon: Vec3,
        ground: Vec3,
        intensity: f64,
    },
    Solid(Vec3),
    Hdri {
        image: std::sync::Arc<HdriImage>,
        intensity: f64,
        rotation: f64,
    },
}

impl Default for Environment {
    fn default() -> Self {
        Environment::Studio {
            intensity: 1.0,
            warmth: 0.15,
        }
    }
}

impl Environment {
    pub fn sample(&self, dir: Vec3) -> Vec3 {
        let d = dir.normalize();
        match self {
            Environment::Solid(c) => *c,
            Environment::Gradient {
                zenith,
                horizon,
                ground,
                intensity,
            } => {
                let c = if d.z >= 0.0 {
                    horizon.lerp(*zenith, d.z.powf(0.6))
                } else {
                    horizon.lerp(*ground, (-d.z).powf(0.5))
                };
                c * *intensity
            }
            Environment::Studio { intensity, warmth } => {
                // Procedural studio HDRI with soft cyclorama gradient + 3 crisp studio softboxes
                let base = if d.z >= 0.0 {
                    Vec3::new(0.18, 0.20, 0.24).lerp(Vec3::new(0.08, 0.09, 0.12), d.z.powf(0.7))
                } else {
                    Vec3::new(0.14, 0.14, 0.15).lerp(Vec3::new(0.05, 0.05, 0.06), (-d.z).powf(0.5))
                };

                let mut col = base;

                // Overhead softbox
                if d.z > 0.72 && d.x.abs() < 0.55 && d.y.abs() < 0.45 {
                    let edge = ((d.z - 0.72) / 0.12).min(1.0);
                    col += Vec3::new(3.8, 3.7, 3.5) * edge;
                }
                // Warm key softbox (front-right-high)
                let key_dir = Vec3::new(0.55, -0.45, 0.70).normalize();
                let key_dot = d.dot(key_dir);
                if key_dot > 0.88 {
                    let s = ((key_dot - 0.88) / 0.05).clamp(0.0, 1.0);
                    let w = *warmth;
                    col += Vec3::new(6.5 + 1.8 * w, 5.9 + 0.5 * w, 5.0 - 1.0 * w) * s;
                }
                // Cool fill strip (left-high)
                let fill_dir = Vec3::new(-0.72, -0.25, 0.65).normalize();
                let fill_dot = d.dot(fill_dir);
                if fill_dot > 0.87 {
                    let s = ((fill_dot - 0.87) / 0.06).clamp(0.0, 1.0);
                    col += Vec3::new(2.0, 2.5, 3.4) * s;
                }
                // Rim strip (back-high, stays above horizon in product shots)
                let rim_dir = Vec3::new(-0.18, 0.62, 0.76).normalize();
                let rim_dot = d.dot(rim_dir);
                if rim_dot > 0.91 {
                    let s = ((rim_dot - 0.91) / 0.04).clamp(0.0, 1.0);
                    col += Vec3::new(4.8, 4.5, 4.2) * s;
                }
                col * *intensity
            }
            Environment::Sky {
                sun_dir,
                turbidity,
                exposure,
            } => {
                let sdir = sun_dir.normalize();
                let sun_elev = sdir.z.clamp(-0.2, 1.0);
                let turb = turbidity.clamp(1.0, 10.0);
                if d.z < 0.0 {
                    // Ground bounce
                    let g = Vec3::new(0.16, 0.14, 0.12) * (0.3 + 0.7 * sun_elev.max(0.0));
                    return g * *exposure;
                }
                let zen_t = d.z.clamp(0.0, 1.0).powf(0.45);
                let sunset = (1.0 - sun_elev.max(0.0)).powf(2.5);
                let zenith_col = Vec3::new(0.12, 0.28, 0.68).lerp(Vec3::new(0.10, 0.14, 0.32), sunset);
                let horizon_col = Vec3::new(0.62, 0.76, 0.92)
                    .lerp(Vec3::new(1.05, 0.48, 0.22), sunset)
                    .lerp(Vec3::new(0.75, 0.75, 0.76), ((turb - 2.0) / 8.0).clamp(0.0, 0.6));
                let mut col = horizon_col.lerp(zenith_col, zen_t);

                // Mie forward scattering halo + solar disk
                let cos_theta = d.dot(sdir).max(0.0);
                let mie = cos_theta.powf(12.0) * (0.25 + 0.12 * turb);
                let sun_col = Vec3::new(1.0, 0.92, 0.80).lerp(Vec3::new(1.0, 0.45, 0.15), sunset);
                col += sun_col * mie;
                if cos_theta > 0.9996 {
                    col += sun_col * 35.0;
                } else if cos_theta > 0.995 {
                    let g = ((cos_theta - 0.995) / 0.0046).powf(3.0);
                    col += sun_col * (4.0 * g);
                }
                col * *exposure
            }
            Environment::Hdri {
                image,
                intensity,
                rotation,
            } => {
                let (s, c) = rotation.to_radians().sin_cos();
                let rd = Vec3::new(d.x * c - d.y * s, d.x * s + d.y * c, d.z);
                image.sample(rd) * *intensity
            }
        }
    }

    pub fn is_dark(&self) -> bool {
        match self {
            Environment::Solid(c) => c.max_component() < 1e-4,
            Environment::Studio { intensity, .. } => *intensity < 1e-4,
            Environment::Sky { exposure, .. } => *exposure < 1e-4,
            Environment::Gradient {
                zenith,
                horizon,
                ground,
                intensity,
            } => {
                *intensity < 1e-4
                    || (zenith.max_component() + horizon.max_component() + ground.max_component())
                        < 1e-4
            }
            Environment::Hdri { intensity, .. } => *intensity < 1e-4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Projection {
    Perspective,
    Orthographic,
}

#[derive(Debug, Clone)]
pub struct Camera {
    pub name: String,
    pub pos: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov: f64,         // vertical FOV in degrees (perspective)
    pub ortho_scale: f64, // visible vertical world height in meters (orthographic)
    pub projection: Projection,
    pub aperture: f64,    // lens radius in meters (0 = pinhole)
    pub focus: Option<f64>,
    pub crop: [f64; 4],   // normalized [x0, y0, x1, y1] in [0, 1]
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            name: "main".to_string(),
            pos: Vec3::new(0.8, -1.2, 0.65),
            target: Vec3::new(0.0, 0.0, 0.15),
            up: Vec3::Z,
            fov: 40.0,
            ortho_scale: 0.65,
            projection: Projection::Perspective,
            aperture: 0.0,
            focus: None,
            crop: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

impl Camera {
    pub fn focal_length_mm(&self) -> f64 {
        let half_rad = (self.fov.clamp(5.0, 150.0) * 0.5).to_radians();
        12.0 / half_rad.tan().max(1e-4)
    }

    pub fn set_focal_length_mm(&mut self, fl_mm: f64) {
        let fov_rad = 2.0 * (12.0 / fl_mm.clamp(8.0, 300.0)).atan();
        self.fov = fov_rad.to_degrees().clamp(5.0, 150.0);
    }

    pub fn focus_distance(&self) -> f64 {
        self.focus.unwrap_or_else(|| (self.target - self.pos).len().max(0.01))
    }

    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let forward = (self.target - self.pos).normalize();
        let mut up_hint = self.up.normalize();
        if forward.dot(up_hint).abs() > 0.999 {
            up_hint = Vec3::Y;
        }
        let right = forward.cross(up_hint).normalize();
        let up = right.cross(forward).normalize();
        (right, up, forward)
    }
}

#[derive(Debug, Clone)]
pub struct ParamDef {
    pub name: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub unit: String,
}

#[derive(Debug, Clone)]
pub struct RenderSettings {
    pub width: usize,
    pub height: usize,
    pub spp: usize,
    pub max_bounces: usize,
    pub denoise: bool,
    pub exposure: f64,
    pub transparent: bool,
    pub premultiplied: bool,
    pub frames: usize,
    pub fps: usize,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            spp: 48,
            max_bounces: 8,
            denoise: true,
            exposure: 1.0,
            transparent: false,
            premultiplied: false,
            frames: 1,
            fps: 24,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Scene {
    pub title: String,
    pub parts: Vec<Part>,
    pub lights: Vec<Light>,
    pub env: Environment,
    pub cameras: Vec<Camera>,
    pub settings: RenderSettings,
    pub params: Vec<ParamDef>,
    pub cad_features: Vec<crate::cad::CadFeature>,
    pub rest_poses: Vec<Mesh>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            title: "Untitled Scene".to_string(),
            parts: Vec::new(),
            lights: Vec::new(),
            env: Environment::default(),
            cameras: Vec::new(),
            settings: RenderSettings::default(),
            params: Vec::new(),
            cad_features: Vec::new(),
            rest_poses: Vec::new(),
        }
    }
}

impl Scene {
    /// Snapshot each part's un-deformed mesh so procedural UVs stay locked across
    /// rotation, gear-train, precision-anchor, and FX deformations.
    pub fn capture_rest_pose(&mut self) {
        if self.rest_poses.is_empty() {
            self.rest_poses = self.parts.iter().map(|p| p.mesh.clone()).collect();
        }
    }

    /// Interpolate rest-space position, normal, centroid, and radius for `(part_idx, tri_idx, bary)`.
    pub fn rest_point_at(&self, part_idx: usize, tri_idx: usize, bary: (f64, f64)) -> Option<(Vec3, Vec3, Vec3, f64)> {
        let rm = self.rest_poses.get(part_idx)?;
        let tri = rm.tris.get(tri_idx)?;
        let v0 = rm.verts.get(tri[0] as usize)?;
        let v1 = rm.verts.get(tri[1] as usize)?;
        let v2 = rm.verts.get(tri[2] as usize)?;
        let (u, v) = bary;
        let w = 1.0 - u - v;
        let pos = *v0 * w + *v1 * u + *v2 * v;
        let mut nrm = (*v1 - *v0).cross(*v2 - *v0);
        nrm = if nrm.len_sq() > 1e-12 { nrm.normalize() } else { Vec3::new(0.0, 0.0, 1.0) };
        let bb = rm.aabb();
        let center = bb.center();
        let radius = (bb.size().len() * 0.5).max(0.05);
        Some((pos, nrm, center, radius))
    }
    pub fn active_camera(&self, name: Option<&str>) -> Camera {
        if let Some(n) = name {
            if let Some(c) = self.cameras.iter().find(|c| c.name == n) {
                return c.clone();
            }
        }
        if let Some(c) = self.cameras.first() {
            return c.clone();
        }
        // Auto-frame camera around the scene AABB if user didn't declare one
        let mut bounds = crate::math::Aabb::EMPTY;
        for p in &self.parts {
            if !p.mesh.is_sheet {
                bounds.expand_aabb(&p.mesh.aabb());
            }
        }
        if bounds.is_empty() {
            for p in &self.parts {
                bounds.expand_aabb(&p.mesh.aabb());
            }
        }
        if bounds.is_empty() {
            return Camera::default();
        }
        let c = bounds.center();
        let r = bounds.size().len().max(0.2) * 0.5;
        let dist = r * 2.8;
        Camera {
            name: "auto".to_string(),
            pos: c + Vec3::new(dist * 0.65, -dist * 0.85, dist * 0.45),
            target: c,
            up: Vec3::Z,
            fov: 38.0,
            ortho_scale: (r * 2.4).max(0.2),
            projection: Projection::Perspective,
            aperture: 0.0,
            focus: None,
            crop: [0.0, 0.0, 1.0, 1.0],
        }
    }
}

pub fn parse_hex_color(s: &str) -> Result<Vec3, String> {
    let hex = s.trim().trim_start_matches('#');
    let (r, g, b) = match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            let g = u8::from_str_radix(&hex[2..4], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            let b = u8::from_str_radix(&hex[4..6], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0)
        }
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            let g = u8::from_str_radix(&hex[1..2], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            let b = u8::from_str_radix(&hex[2..3], 16).map_err(|_| format!("invalid hex color '{}'", s))?;
            (r as f64 / 15.0, g as f64 / 15.0, b as f64 / 15.0)
        }
        _ => return Err(format!("invalid hex color '{}' (expected #RRGGBB)", s)),
    };
    // Convert sRGB hex to linear RGB for physically accurate rendering
    Ok(Vec3::new(r.powf(2.2), g.powf(2.2), b.powf(2.2)))
}
