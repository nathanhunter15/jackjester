use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use crate::bvh::Bvh;
use crate::image::Image;
use crate::json::Json;
use crate::math::{fbm3, orthonormal_basis, Ray, Rng, Vec3, PI, TAU};
use crate::scene::{parse_hex_color, Camera, Light, Material, Projection, Scene};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderMode {
    Shader,
    Wireframe,
    XRay,
    PathTrace,
}

impl RenderMode {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "shader" | "shaded" => Self::Shader,
            "wire" | "wireframe" => Self::Wireframe,
            "xray" | "x-ray" | "x_ray" => Self::XRay,
            _ => Self::PathTrace,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Shader => "shader",
            Self::Wireframe => "wireframe",
            Self::XRay => "xray",
            Self::PathTrace => "pathtrace",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct XrayEnvelopeSample {
    pub opacity: f64,
    pub xray_intensity: f64,
    pub edge_glow: f64,
    pub depth_visibility: f64,
}

#[derive(Debug, Clone)]
pub struct XrayEnvelopeConfig {
    pub enabled: bool,
    pub preset: String, // "soft_fade"|"sequential_scan"|"cascading_xray"|"continuous_pulse"|"custom"
    pub duration: f64,
    pub delay_interval: f64,
    pub fade_in: f64,
    pub hold: f64,
    pub fade_out: f64,
    pub easing: String, // "smoothstep"|"sine"|"cubic"|"linear"
    pub xray_intensity: f64,
    pub edge_glow: f64,
    pub depth_visibility: f64,
    pub opacity_min: f64,
    pub opacity_max: f64,
    pub sync_rotation: bool,
    pub seamless: bool,
}

impl Default for XrayEnvelopeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: "cascading_xray".into(),
            duration: 0.60,
            delay_interval: 0.08,
            fade_in: 0.25,
            hold: 0.30,
            fade_out: 0.45,
            easing: "smoothstep".into(),
            xray_intensity: 1.0,
            edge_glow: 1.2,
            depth_visibility: 0.75,
            opacity_min: 0.06,
            opacity_max: 0.95,
            sync_rotation: true,
            seamless: true,
        }
    }
}

impl XrayEnvelopeConfig {
    pub fn from_preset(name: &str) -> Self {
        let mut c = Self::default();
        c.enabled = true;
        match name.trim().to_lowercase().as_str() {
            "soft_fade" => {
                c.preset = "soft_fade".into();
                c.duration = 0.85;
                c.delay_interval = 0.06;
                c.fade_in = 0.38;
                c.hold = 0.24;
                c.fade_out = 0.38;
                c.easing = "sine".into();
                c.xray_intensity = 0.9;
                c.edge_glow = 0.9;
                c.depth_visibility = 0.65;
                c.opacity_min = 0.05;
                c.opacity_max = 0.88;
            }
            "sequential_scan" => {
                c.preset = "sequential_scan".into();
                c.duration = 0.36;
                c.delay_interval = 0.11;
                c.fade_in = 0.22;
                c.hold = 0.28;
                c.fade_out = 0.50;
                c.easing = "cubic".into();
                c.xray_intensity = 1.25;
                c.edge_glow = 1.55;
                c.depth_visibility = 0.90;
                c.opacity_min = 0.04;
                c.opacity_max = 0.98;
            }
            "continuous_pulse" => {
                c.preset = "continuous_pulse".into();
                c.duration = 0.95;
                c.delay_interval = 0.04;
                c.fade_in = 0.45;
                c.hold = 0.10;
                c.fade_out = 0.45;
                c.easing = "sine".into();
                c.xray_intensity = 1.1;
                c.edge_glow = 1.4;
                c.depth_visibility = 0.80;
                c.opacity_min = 0.22;
                c.opacity_max = 0.95;
            }
            _ => {
                c.preset = "cascading_xray".into();
            }
        }
        c
    }

    pub fn from_json(j: &Json) -> Self {
        let mut c = if let Some(p) = j.get("preset").and_then(|v| v.as_str()) {
            if matches!(p, "soft_fade" | "sequential_scan" | "cascading_xray" | "continuous_pulse") {
                Self::from_preset(p)
            } else {
                Self::default()
            }
        } else {
            Self::default()
        };
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { c.enabled = b; }
        if let Some(s) = j.get("preset").and_then(|v| v.as_str()) { c.preset = s.to_lowercase(); }
        if let Some(v) = j.get("duration").and_then(|v| v.as_f64()) { c.duration = v.clamp(0.12, 1.0); }
        if let Some(v) = j.get("delay_interval").and_then(|v| v.as_f64()) { c.delay_interval = v.clamp(0.0, 0.35); }
        if let Some(v) = j.get("fade_in").and_then(|v| v.as_f64()) { c.fade_in = v.clamp(0.02, 0.9); }
        if let Some(v) = j.get("hold").and_then(|v| v.as_f64()) { c.hold = v.clamp(0.0, 0.9); }
        if let Some(v) = j.get("fade_out").and_then(|v| v.as_f64()) { c.fade_out = v.clamp(0.02, 0.9); }
        if let Some(s) = j.get("easing").and_then(|v| v.as_str()) { c.easing = s.to_lowercase(); }
        if let Some(v) = j.get("xray_intensity").and_then(|v| v.as_f64()) { c.xray_intensity = v.clamp(0.0, 2.0); }
        if let Some(v) = j.get("edge_glow").and_then(|v| v.as_f64()) { c.edge_glow = v.clamp(0.0, 2.5); }
        if let Some(v) = j.get("depth_visibility").and_then(|v| v.as_f64()) { c.depth_visibility = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("opacity_min").and_then(|v| v.as_f64()) { c.opacity_min = v.clamp(0.0, 0.9); }
        if let Some(v) = j.get("opacity_max").and_then(|v| v.as_f64()) { c.opacity_max = v.clamp(0.05, 1.0); }
        if let Some(b) = j.get("sync_rotation").and_then(|v| v.as_bool()) { c.sync_rotation = b; }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) { c.seamless = b; }
        c
    }

    pub fn eval(&self, instance_idx: usize, t: f64) -> XrayEnvelopeSample {
        if !self.enabled {
            return XrayEnvelopeSample {
                opacity: 1.0,
                xray_intensity: self.xray_intensity,
                edge_glow: self.edge_glow,
                depth_visibility: self.depth_visibility,
            };
        }
        let u = if self.seamless {
            (t - (instance_idx as f64) * self.delay_interval).rem_euclid(1.0)
        } else {
            (t - (instance_idx as f64) * self.delay_interval).clamp(0.0, 1.0)
        };
        let dur = self.duration.clamp(0.12, 1.0);
        let env = if u > dur {
            0.0
        } else {
            let local = u / dur;
            let sum = (self.fade_in + self.hold + self.fade_out).max(0.05);
            let fi = self.fade_in / sum;
            let hd = self.hold / sum;
            let raw = if local < fi {
                (local / fi.max(1e-4)).clamp(0.0, 1.0)
            } else if local < fi + hd {
                1.0
            } else {
                let fo = (1.0 - fi - hd).max(1e-4);
                (1.0 - (local - fi - hd) / fo).clamp(0.0, 1.0)
            };
            match self.easing.as_str() {
                "sine" => 0.5 - 0.5 * (PI * raw).cos(),
                "cubic" => {
                    if raw < 0.5 { 4.0 * raw * raw * raw } else { 1.0 - (-2.0 * raw + 2.0).powi(3) * 0.5 }
                }
                "linear" => raw,
                _ => raw * raw * (3.0 - 2.0 * raw),
            }
        };
        let rot_mod = if self.sync_rotation {
            0.84 + 0.16 * (0.5 + 0.5 * (TAU * u).sin())
        } else {
            1.0
        };
        let opacity = (self.opacity_min + (self.opacity_max - self.opacity_min) * env).clamp(0.0, 1.0);
        XrayEnvelopeSample {
            opacity,
            xray_intensity: self.xray_intensity * (0.25 + 0.75 * env) * rot_mod,
            edge_glow: self.edge_glow * (0.15 + 0.85 * env) * rot_mod,
            depth_visibility: self.depth_visibility * (0.35 + 0.65 * env),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderStyleConfig {
    // Shader mode params
    pub shader_style: String, // "hologram" | "plasma" | "cyber_grid" | "iridescent" | "noise_warp" | "neon_pulse"
    pub color1: Vec3,
    pub color2: Vec3,
    pub glow: f64,
    pub opacity: f64,
    pub emission: f64,
    pub noise_scale: f64,
    pub distortion: f64,
    pub anim_speed: f64,
    // Wireframe mode params
    pub wire_color: Vec3,
    pub wire_thickness: f64, // 0.01..0.25 barycentric edge band
    pub wire_opacity: f64,
    pub wire_density: f64,   // 1..8 internal contour subdivisions
    pub show_vertices: bool,
    pub wire_fill_opacity: f64,
    pub wire_overlay_mode: String, // "wire_only" | "solid_overlay"
    pub wire_see_through: bool,
    // X-Ray mode params
    pub xray_color: Vec3,
    pub xray_edge_color: Vec3,
    pub xray_opacity: f64,
    pub xray_edge_power: f64,
    pub xray_scan_density: f64,
    pub xray_wire_overlay: bool,
    pub xray_solid_mix: f64,
    pub xray_envelope: XrayEnvelopeConfig,
    pub beat_pulse: Option<crate::beat_pulse::BeatPulseConfig>,
}

impl Default for RenderStyleConfig {
    fn default() -> Self {
        Self {
            shader_style: "hologram".to_string(),
            color1: Vec3::new(0.05, 0.92, 0.55),
            color2: Vec3::new(0.10, 0.55, 1.0),
            glow: 1.2,
            opacity: 0.95,
            emission: 1.1,
            noise_scale: 6.0,
            distortion: 0.35,
            anim_speed: 1.0,
            wire_color: Vec3::new(0.24, 0.95, 0.85),
            wire_thickness: 0.055,
            wire_opacity: 0.95,
            wire_density: 1.0,
            show_vertices: true,
            wire_fill_opacity: 0.0,
            wire_overlay_mode: "wire_only".to_string(),
            wire_see_through: true,
            xray_color: Vec3::new(0.10, 0.45, 0.95),
            xray_edge_color: Vec3::new(0.35, 1.0, 0.90),
            xray_opacity: 0.55,
            xray_edge_power: 2.2,
            xray_scan_density: 18.0,
            xray_wire_overlay: true,
            xray_solid_mix: 0.15,
            xray_envelope: XrayEnvelopeConfig::default(),
            beat_pulse: None,
        }
    }
}

impl RenderStyleConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut s = Self::default();
        if let Some(st) = j.get("shader_style").or_else(|| j.get("style")).and_then(|v| v.as_str()) {
            s.shader_style = st.to_lowercase();
        }
        let parse_col = |key: &str, def: Vec3| -> Vec3 {
            j.get(key)
                .and_then(|v| v.as_str())
                .and_then(|h| parse_hex_color(h).ok())
                .unwrap_or(def)
        };
        s.color1 = parse_col("color1", s.color1);
        s.color2 = parse_col("color2", s.color2);
        s.wire_color = parse_col("wire_color", s.wire_color);
        s.xray_color = parse_col("xray_color", s.xray_color);
        s.xray_edge_color = parse_col("xray_edge_color", s.xray_edge_color);

        if let Some(v) = j.get("glow").and_then(|x| x.as_f64()) { s.glow = v.clamp(0.0, 5.0); }
        if let Some(v) = j.get("opacity").and_then(|x| x.as_f64()) { s.opacity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("emission").and_then(|x| x.as_f64()) { s.emission = v.clamp(0.0, 5.0); }
        if let Some(v) = j.get("noise_scale").and_then(|x| x.as_f64()) { s.noise_scale = v.clamp(0.5, 40.0); }
        if let Some(v) = j.get("distortion").and_then(|x| x.as_f64()) { s.distortion = v.clamp(0.0, 3.0); }
        if let Some(v) = j.get("anim_speed").or_else(|| j.get("speed")).and_then(|x| x.as_f64()) { s.anim_speed = v; }
        if let Some(v) = j.get("wire_thickness").or_else(|| j.get("line_width")).and_then(|x| x.as_f64()) { s.wire_thickness = v.clamp(0.008, 0.35); }
        if let Some(v) = j.get("wire_opacity").and_then(|x| x.as_f64()) { s.wire_opacity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("wire_density").and_then(|x| x.as_f64()) { s.wire_density = v.clamp(1.0, 10.0); }
        if let Some(b) = j.get("show_vertices").and_then(|x| x.as_bool()) { s.show_vertices = b; }
        if let Some(v) = j.get("wire_fill_opacity").and_then(|x| x.as_f64()) { s.wire_fill_opacity = v.clamp(0.0, 1.0); }
        if let Some(m) = j.get("wire_overlay_mode").and_then(|x| x.as_str()) { s.wire_overlay_mode = m.to_lowercase(); }
        if let Some(b) = j.get("wire_see_through").and_then(|x| x.as_bool()) { s.wire_see_through = b; }
        if let Some(v) = j.get("xray_opacity").and_then(|x| x.as_f64()) { s.xray_opacity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("xray_edge_power").and_then(|x| x.as_f64()) { s.xray_edge_power = v.clamp(0.5, 6.0); }
        if let Some(v) = j.get("xray_scan_density").and_then(|x| x.as_f64()) { s.xray_scan_density = v.clamp(0.0, 60.0); }
        if let Some(b) = j.get("xray_wire_overlay").and_then(|x| x.as_bool()) { s.xray_wire_overlay = b; }
        if let Some(v) = j.get("xray_solid_mix").and_then(|x| x.as_f64()) { s.xray_solid_mix = v.clamp(0.0, 1.0); }
        if let Some(ej) = j.get("xray_envelope") { s.xray_envelope = XrayEnvelopeConfig::from_json(ej); }
        if let Some(bpj) = j.get("beat_pulse") {
            if !matches!(bpj, Json::Null) {
                s.beat_pulse = Some(crate::beat_pulse::BeatPulseConfig::from_json(bpj));
            }
        }
        s
    }
}

#[derive(Debug, Clone)]
pub struct RenderOptions {
    pub width: usize,
    pub height: usize,
    pub spp: usize,
    pub max_bounces: usize,
    pub denoise: bool,
    pub exposure: f64,
    pub transparent: bool,
    pub premultiplied: bool,
    pub camera_override: Option<Camera>,
    pub camera_name: Option<String>,
    pub render_mode: RenderMode,
    pub style: RenderStyleConfig,
    pub anim_t: f64,
    pub dynamic_material: Option<crate::material_dyn::DynamicMaterialConfig>,
    pub delay_system: Option<crate::delay::DelaySystemConfig>,
    pub dynamic_lighting: Option<crate::lighting::DynamicLightingConfig>,
    pub tiled: bool,
    pub tile_size: usize,
}

impl RenderOptions {
    pub fn from_scene(scene: &Scene) -> Self {
        Self {
            width: scene.settings.width,
            height: scene.settings.height,
            spp: scene.settings.spp,
            max_bounces: scene.settings.max_bounces,
            denoise: scene.settings.denoise,
            exposure: scene.settings.exposure,
            transparent: scene.settings.transparent,
            premultiplied: scene.settings.premultiplied,
            camera_override: None,
            camera_name: None,
            render_mode: RenderMode::PathTrace,
            style: RenderStyleConfig::default(),
            anim_t: 0.0,
            dynamic_material: None,
            delay_system: None,
            dynamic_lighting: None,
            tiled: false,
            tile_size: 256,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RenderStats {
    pub width: usize,
    pub height: usize,
    pub spp: usize,
    pub elapsed_ms: f64,
    pub triangles: usize,
    pub denoised: bool,
}

pub fn render_scene(scene: &Scene, opts: &RenderOptions) -> (Image, RenderStats) {
    let (img, _hdr, stats) = render_scene_hdr(scene, opts);
    (img, stats)
}

pub fn render_scene_hdr(scene: &Scene, opts: &RenderOptions) -> (Image, Vec<Vec3>, RenderStats) {
    if opts.render_mode != RenderMode::PathTrace {
        return render_styled_scene(scene, opts);
    }
    let t0 = Instant::now();
    let bvh = Bvh::build(scene);
    let cam = opts
        .camera_override
        .clone()
        .unwrap_or_else(|| scene.active_camera(opts.camera_name.as_deref()));

    let w = opts.width.max(1);
    let h = opts.height.max(1);
    let spp = opts.spp.max(1);
    let max_bounces = opts.max_bounces.max(1);

    let (cam_right, cam_up, cam_fwd) = cam.basis();
    let aspect = w as f64 / h as f64;
    let half_h = (cam.fov.to_radians() * 0.5).tan();
    let half_w = half_h * aspect;
    let ortho_half_h = cam.ortho_scale.max(0.01) * 0.5;
    let ortho_half_w = ortho_half_h * aspect;
    let is_ortho = cam.projection == Projection::Orthographic;
    let crop = cam.crop;
    let focus_dist = cam.focus_distance();
    let aperture = cam.aperture;

    let n_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    // Tile-based work queue across all CPU cores
    let tile_size = 32usize;
    let tiles_x = (w + tile_size - 1) / tile_size;
    let tiles_y = (h + tile_size - 1) / tile_size;
    let total_tiles = tiles_x * tiles_y;
    let next_tile = AtomicUsize::new(0);

    // Shared flat output buffers (written disjointly per tile)
    let mut color_buf = vec![Vec3::ZERO; w * h];
    let mut albedo_buf = vec![Vec3::ZERO; w * h];
    let mut normal_buf = vec![Vec3::ZERO; w * h];
    let mut alpha_buf = vec![0.0f64; w * h];

    let color_ptr = color_buf.as_mut_ptr() as usize;
    let albedo_ptr = albedo_buf.as_mut_ptr() as usize;
    let normal_ptr = normal_buf.as_mut_ptr() as usize;
    let alpha_ptr = alpha_buf.as_mut_ptr() as usize;

    let inv_spp = 1.0 / spp as f64;
    let transparent = opts.transparent;
    let premultiplied = opts.premultiplied;

    std::thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                let c_ptr = color_ptr as *mut Vec3;
                let a_ptr = albedo_ptr as *mut Vec3;
                let n_ptr = normal_ptr as *mut Vec3;
                let al_ptr = alpha_ptr as *mut f64;

                loop {
                    let tid = next_tile.fetch_add(1, Ordering::Relaxed);
                    if tid >= total_tiles {
                        break;
                    }
                    let tx = (tid % tiles_x) * tile_size;
                    let ty = (tid / tiles_x) * tile_size;
                    let x_end = (tx + tile_size).min(w);
                    let y_end = (ty + tile_size).min(h);

                    for py in ty..y_end {
                        for px in tx..x_end {
                            let idx = py * w + px;
                            let mut rng = Rng::new(
                                ((px as u64).wrapping_mul(73856093))
                                    ^ ((py as u64).wrapping_mul(19349663))
                                    ^ 0x9E37_79B9_7F4A_7C15,
                            );
                            let mut acc_col = Vec3::ZERO;
                            let mut acc_alb = Vec3::ZERO;
                            let mut acc_nrm = Vec3::ZERO;
                            let mut acc_alpha = 0.0f64;

                            // Stratified 2D jitter when spp >= 4
                            let strata = (spp as f64).sqrt().floor() as usize;
                            let strata_sq = strata * strata;

                            for sample_i in 0..spp {
                                let (jx, jy) = if strata >= 2 && sample_i < strata_sq {
                                    let sx = sample_i % strata;
                                    let sy = sample_i / strata;
                                    (
                                        (sx as f64 + rng.f64()) / strata as f64,
                                        (sy as f64 + rng.f64()) / strata as f64,
                                    )
                                } else {
                                    (rng.f64(), rng.f64())
                                };

                                let nx = crop[0] + ((px as f64 + jx) / w as f64) * (crop[2] - crop[0]);
                                let ny = crop[1] + ((py as f64 + jy) / h as f64) * (crop[3] - crop[1]);
                                let u = nx * 2.0 - 1.0;
                                let v = 1.0 - ny * 2.0;

                                let ray = if is_ortho {
                                    let orig = cam.pos
                                        + cam_right * (u * ortho_half_w)
                                        + cam_up * (v * ortho_half_h);
                                    Ray::new(orig, cam_fwd)
                                } else {
                                    let dir_pinhole =
                                        (cam_fwd + cam_right * (u * half_w) + cam_up * (v * half_h))
                                            .normalize();
                                    if aperture > 1e-6 {
                                        let focal_pt = cam.pos + dir_pinhole * (focus_dist / dir_pinhole.dot(cam_fwd));
                                        let (dx, dy) = rng.disk();
                                        let orig = cam.pos
                                            + cam_right * (dx * aperture)
                                            + cam_up * (dy * aperture);
                                        Ray::new(orig, (focal_pt - orig).normalize())
                                    } else {
                                        Ray::new(cam.pos, dir_pinhole)
                                    }
                                };

                                let (rad, alb, nrm, sample_alpha) = trace_path(
                                    scene, &bvh, ray, max_bounces, transparent, opts.dynamic_material.as_ref(), opts.anim_t, &mut rng,
                                );
                                acc_alpha += sample_alpha;
                                if rad.is_finite() {
                                    let lum = rad.luminance();
                                    let clamped = if lum > 7.5 { rad * (7.5 / lum) } else { rad };
                                    if transparent {
                                        // Accumulate coverage-weighted radiance so unmatted straight alpha has zero background fringe
                                        acc_col += clamped * sample_alpha;
                                    } else {
                                        acc_col += clamped;
                                    }
                                }
                                acc_alb += alb;
                                acc_nrm += nrm;
                            }

                            // Safety: every pixel index (px, py) is visited by exactly one tile/thread
                            unsafe {
                                let mean_alpha = (acc_alpha * inv_spp).clamp(0.0, 1.0);
                                let out_col = if transparent {
                                    if acc_alpha > 1e-5 {
                                        // Unpremultiply for clean straight-alpha denoising & zero edge halos
                                        acc_col / acc_alpha
                                    } else {
                                        Vec3::ZERO
                                    }
                                } else {
                                    acc_col * inv_spp
                                };
                                *c_ptr.add(idx) = out_col;
                                *a_ptr.add(idx) = acc_alb * inv_spp;
                                *n_ptr.add(idx) = acc_nrm * inv_spp;
                                *al_ptr.add(idx) = mean_alpha;
                            }
                        }
                    }
                }
            });
        }
    });

    // Edge-preserving À-Trous wavelet denoiser guided by albedo + normal AOVs
    let final_hdr = if opts.denoise && spp < 512 {
        denoise_atrous(&color_buf, &albedo_buf, &normal_buf, w, h)
    } else {
        color_buf
    };

    // Exposure + ACES filmic tone mapping + sRGB conversion (straight or premultiplied alpha!)
    let mut img = if transparent { Image::new_rgba(w, h) } else { Image::new(w, h) };
    let exp = opts.exposure.max(0.01);
    for i in 0..(w * h) {
        let mut c = aces_tonemap(final_hdr[i] * exp);
        let a_f = alpha_buf[i].clamp(0.0, 1.0);
        if transparent && premultiplied {
            // Premultiply in linear space before sRGB transfer (or sRGB premult for compositors)
            let r = (linear_to_srgb_f(c.x) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            let g = (linear_to_srgb_f(c.y) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            let b = (linear_to_srgb_f(c.z) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            img.data[i * 3] = r;
            img.data[i * 3 + 1] = g;
            img.data[i * 3 + 2] = b;
        } else {
            if transparent && a_f < 1e-4 {
                c = Vec3::ZERO;
            }
            img.data[i * 3] = linear_to_srgb(c.x);
            img.data[i * 3 + 1] = linear_to_srgb(c.y);
            img.data[i * 3 + 2] = linear_to_srgb(c.z);
        }
        if let Some(ref mut a) = img.alpha {
            a[i] = (a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }

    let stats = RenderStats {
        width: w,
        height: h,
        spp,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        triangles: scene.parts.iter().map(|p| p.mesh.tris.len()).sum(),
        denoised: opts.denoise && spp < 512,
    };
    (img, final_hdr, stats)
}

fn trace_path(
    scene: &Scene,
    bvh: &Bvh,
    mut ray: Ray,
    max_bounces: usize,
    transparent_bg: bool,
    dyn_mat: Option<&crate::material_dyn::DynamicMaterialConfig>,
    anim_t: f64,
    rng: &mut Rng,
) -> (Vec3, Vec3, Vec3, f64) {
    let mut radiance = Vec3::ZERO;
    let mut throughput = Vec3::ONE;
    let mut first_albedo = Vec3::ZERO;
    let mut first_normal = Vec3::ZERO;
    let mut sample_alpha = 0.0f64;
    let mut straight_through_glass = true;
    let mut specular_bounce = true;

    for bounce in 0..max_bounces {
        let hit_opt = bvh.intersect(&ray, 1e-4, 1e9);

        // On specular/glass reflections, also check hits against Area light panels for crisp studio highlights
        if bounce > 0 && specular_bounce {
            let max_t = hit_opt.map(|h| h.t).unwrap_or(1e9);
            if let Some(lcol) = intersect_area_lights(scene, &ray, max_t) {
                radiance += throughput.mul_elem(lcol);
                break;
            }
        }

        let Some(hit) = hit_opt else {
            let env = scene.env.sample(ray.dir);
            if bounce == 0 {
                first_albedo = if transparent_bg { Vec3::ZERO } else { env.clamp(0.0, 1.0) };
                first_normal = -ray.dir;
                sample_alpha = 0.0;
                if !transparent_bg {
                    radiance += throughput.mul_elem(env);
                }
            } else if transparent_bg && straight_through_glass {
                // Ray passed straight through glass into the transparent background:
                // keep material tint/absorption in alpha while letting clear glass stay semi-transparent!
                let bg_pass = throughput.luminance().clamp(0.0, 0.92);
                sample_alpha = (1.0 - bg_pass * 0.72).clamp(0.18, 1.0);
                // Subtle environment tint for specular readability without opaque background fill
                radiance += throughput.mul_elem(env) * 0.35;
            } else {
                radiance += throughput.mul_elem(env);
            }
            break;
        };

        let part = &scene.parts[hit.part_idx as usize];
        let mat = &part.material;

        // Shadow-Catcher material: invisible where lit, soft transparent shadow where occluded!
        if bounce == 0 && mat.shadow_catcher && transparent_bg {
            let occ = eval_shadow_catcher_occlusion(scene, bvh, hit.pos, hit.geo_normal, rng);
            first_albedo = Vec3::ZERO;
            first_normal = hit.normal;
            return (Vec3::ZERO, first_albedo, first_normal, (occ * 0.78).clamp(0.0, 0.85));
        }

        if bounce == 0 {
            sample_alpha = 1.0;
        }
        if mat.transmission <= 0.05 {
            straight_through_glass = false;
            sample_alpha = 1.0;
        }

        let mut mat_override = None;
        let (albedo, emission) = if let Some(dm) = dyn_mat.filter(|d| d.enabled && (d.target_part == "all" || d.target_part == part.name)) {
            let fallback_bb = part.mesh.aabb();
            let (rp, rn, pc, pr) = scene
                .rest_point_at(hit.part_idx as usize, hit.tri_idx as usize, hit.bary)
                .unwrap_or((hit.pos, hit.normal, fallback_bb.center(), (fallback_bb.size().len() * 0.5).max(0.05)));
            let surf = dm.evaluate_surface(rp, rn, hit.pos, hit.normal, pc, pr, mat.eval_albedo(hit.pos), anim_t);
            let mut m = mat.clone();
            m.albedo = surf.albedo;
            m.metallic = surf.metallic;
            m.roughness = surf.roughness;
            m.clearcoat = surf.clearcoat;
            mat_override = Some(m);
            (surf.albedo, mat.eval_emission(hit.pos) + surf.emission)
        } else {
            (mat.eval_albedo(hit.pos), mat.eval_emission(hit.pos))
        };
        let mat = mat_override.as_ref().unwrap_or(mat);

        // Apply Beer-Lambert absorption when traveling inside a transmissive volume
        if !hit.front_face && mat.transmission > 0.01 && mat.absorption.max_component() > 0.0 {
            let atten = Vec3::new(
                (-mat.absorption.x * hit.t).exp(),
                (-mat.absorption.y * hit.t).exp(),
                (-mat.absorption.z * hit.t).exp(),
            );
            throughput = throughput.mul_elem(atten);
        }

        // Optional procedural bump mapping
        let n = if mat.bump_strength > 1e-4 {
            perturb_normal(hit.normal, hit.pos, mat.bump_scale, mat.bump_strength)
        } else {
            hit.normal
        };

        if bounce == 0 {
            first_albedo = if mat.transmission > 0.5 {
                Vec3::ONE
            } else {
                albedo
            };
            first_normal = n;
        }

        // Emissive surface (including animated inner energy contour lines!)
        if emission.max_component() > 1e-4 {
            radiance += throughput.mul_elem(emission);
            if mat.albedo.max_component() < 0.05 {
                break;
            }
        }

        let wo = -ray.dir;
        let n_dot_v = n.dot(wo).max(1e-4);

        // 1. Glass / dielectric transmission lobe
        if mat.transmission > 0.01 && rng.f64() < mat.transmission {
            let rough = mat.roughness.clamp(0.005, 1.0);
            let h_vec = if rough > 0.02 {
                sample_ggx_half(n, rough * rough, rng)
            } else {
                n
            };
            let eta = if hit.front_face { 1.0 / mat.ior } else { mat.ior };
            let cos_i = wo.dot(h_vec).abs().clamp(0.0, 1.0);
            let f0 = ((1.0 - mat.ior) / (1.0 + mat.ior)).powi(2);
            let fresnel = f0 + (1.0 - f0) * (1.0 - cos_i).powi(5);

            if rng.f64() < fresnel {
                let refl = ray.dir.reflect(h_vec).normalize();
                ray = Ray::new(hit.pos + hit.geo_normal * 2e-4, refl);
                straight_through_glass = false;
                sample_alpha = 1.0;
            } else if let Some(refr) = ray.dir.refract(h_vec, eta) {
                throughput = throughput.mul_elem(albedo);
                ray = Ray::new(hit.pos - hit.geo_normal * 2e-4, refr.normalize());
            } else {
                // Total internal reflection
                let refl = ray.dir.reflect(h_vec).normalize();
                ray = Ray::new(hit.pos + hit.geo_normal * 2e-4, refl);
            }
            specular_bounce = rough < 0.12;
            continue;
        }

        // 2. Direct Lighting (Next Event Estimation) for opaque/glossy surfaces
        if !scene.lights.is_empty() {
            let direct = eval_direct_lights(scene, bvh, hit.pos, hit.geo_normal, n, wo, mat, albedo, rng);
            radiance += throughput.mul_elem(direct);
        }

        // 3. Clearcoat lobe
        if mat.clearcoat > 0.01 {
            let cc_f = 0.04 + 0.96 * (1.0 - n_dot_v).powi(5);
            let cc_prob = (mat.clearcoat * cc_f * 1.4).clamp(0.05, 0.55);
            if rng.f64() < cc_prob {
                let alpha = (mat.clearcoat_roughness * mat.clearcoat_roughness).max(0.002);
                let h = sample_ggx_half(n, alpha, rng);
                let wi = (-wo).reflect(h).normalize();
                if wi.dot(hit.geo_normal) > 0.0 {
                    let n_dot_l = n.dot(wi).max(1e-4);
                    let n_dot_h = n.dot(h).max(1e-4);
                    let v_dot_h = wo.dot(h).max(1e-4);
                    let g = g_smith_ggx(n_dot_v, n_dot_l, alpha);
                    let weight = (mat.clearcoat * cc_f * g * v_dot_h) / (n_dot_v * n_dot_h * cc_prob);
                    throughput = throughput * weight.min(4.0);
                    ray = Ray::new(hit.pos + hit.geo_normal * 2e-4, wi);
                    specular_bounce = mat.clearcoat_roughness < 0.15;
                    continue;
                }
            } else {
                throughput = throughput * (1.0 / (1.0 - cc_prob));
            }
        }

        // 4. Metallic + Dielectric Specular vs Diffuse / Subsurface lobe
        let f0_dielectric = ((mat.ior - 1.0) / (mat.ior + 1.0)).powi(2);
        let f0 = Vec3::splat(f0_dielectric).lerp(albedo, mat.metallic);
        let fresnel = fresnel_schlick_vec(n_dot_v, f0);
        let spec_prob = fresnel.max_component().clamp(0.04, 0.96).max(mat.metallic);

        let rough = mat.roughness.clamp(0.015, 1.0);
        let alpha = rough * rough;

        if rng.f64() < spec_prob {
            let h = sample_ggx_half(n, alpha, rng);
            let wi = (-wo).reflect(h).normalize();
            if wi.dot(hit.geo_normal) <= 0.0 {
                break;
            }
            let n_dot_l = n.dot(wi).max(1e-4);
            let n_dot_h = n.dot(h).max(1e-4);
            let v_dot_h = wo.dot(h).max(1e-4);
            let f = fresnel_schlick_vec(v_dot_h, f0);
            let g = g_smith_ggx(n_dot_v, n_dot_l, alpha);
            let w = (g * v_dot_h) / (n_dot_v * n_dot_h * spec_prob).max(1e-6);
            throughput = throughput.mul_elem(f * w.min(6.0));
            ray = Ray::new(hit.pos + hit.geo_normal * 2e-4, wi);
            specular_bounce = rough < 0.18;
        } else if mat.subsurface > 0.01 && rng.f64() < mat.subsurface * 0.45 {
            // Simple translucent diffuse forward-scatter for wax/jade
            let wi = rng.cosine_hemisphere(-n);
            let scale = (1.0 - mat.metallic) / ((1.0 - spec_prob).max(0.05) * (mat.subsurface * 0.45));
            throughput = throughput.mul_elem(albedo * (scale * 0.5).min(2.5));
            ray = Ray::new(hit.pos - hit.geo_normal * 3e-4, wi);
            specular_bounce = false;
        } else {
            let wi = rng.cosine_hemisphere(n);
            let kd = (Vec3::ONE - fresnel) * (1.0 - mat.metallic);
            throughput = throughput.mul_elem(albedo.mul_elem(kd) / (1.0 - spec_prob).max(0.05));
            ray = Ray::new(hit.pos + hit.geo_normal * 2e-4, wi);
            specular_bounce = false;
        }

        // Russian roulette after bounce 3
        if bounce >= 3 {
            let p = throughput.max_component().clamp(0.05, 0.95);
            if rng.f64() > p {
                break;
            }
            throughput = throughput / p;
        }
    }

    (radiance, first_albedo, first_normal, sample_alpha)
}

/// Evaluate soft shadow occlusion factor in [0, 1] for a Shadow-Catcher floor in RGBA mode.
fn eval_shadow_catcher_occlusion(
    scene: &Scene,
    bvh: &Bvh,
    pos: Vec3,
    geo_n: Vec3,
    rng: &mut Rng,
) -> f64 {
    let origin = pos + geo_n * 2e-4;
    if scene.lights.is_empty() {
        // Fallback ambient occlusion hemisphere ray
        let dir = rng.cosine_hemisphere(geo_n);
        let vis = bvh.shadow_transmittance(&Ray::new(origin, dir), 1e-4, 1.5, scene);
        return (1.0 - vis.luminance()).clamp(0.0, 1.0);
    }
    let mut weight_sum = 0.0;
    let mut occ_sum = 0.0;
    for light in &scene.lights {
        let (wi, dist, w) = match light {
            Light::Point { pos: lp, power, radius, .. } => {
                let sp = if *radius > 1e-5 {
                    let z = 2.0 * rng.f64() - 1.0;
                    let phi = TAU * rng.f64();
                    let r_xy = (1.0 - z * z).max(0.0).sqrt();
                    *lp + Vec3::new(r_xy * phi.cos(), r_xy * phi.sin(), z) * *radius
                } else { *lp };
                let d = sp - origin;
                let l = d.len();
                (d / l.max(1e-6), l, *power / (l * l + 0.1))
            }
            Light::Area { pos: lp, u, v, power, .. } => {
                let sp = *lp + *u * (rng.f64() - 0.5) + *v * (rng.f64() - 0.5);
                let d = sp - origin;
                let l = d.len();
                (d / l.max(1e-6), l, *power / (l * l + 0.1))
            }
            Light::Spot { pos: lp, dir: ldir, power, cos_outer, .. } => {
                let d = *lp - origin;
                let l = d.len();
                let wi = d / l.max(1e-6);
                if (-wi).dot(*ldir) <= *cos_outer { continue; }
                (wi, l, *power / (l * l + 0.1))
            }
            Light::Sun { dir, power, cos_angle, .. } => {
                (sample_cone(*dir, *cos_angle, rng), 1e7, *power * 4.0)
            }
        };
        if wi.dot(geo_n) <= 0.0 {
            continue;
        }
        let vis = bvh.shadow_transmittance(&Ray::new(origin, wi), 1e-4, dist - 2e-4, scene);
        let occ = (1.0 - vis.luminance()).clamp(0.0, 1.0);
        occ_sum += occ * w;
        weight_sum += w;
    }
    // Blend with subtle local contact AO so close hover shadows stay grounded
    let ao_dir = rng.cosine_hemisphere(geo_n);
    let ao_vis = bvh.shadow_transmittance(&Ray::new(origin, ao_dir), 1e-4, 0.35, scene);
    let ao = (1.0 - ao_vis.luminance()).clamp(0.0, 1.0);
    let direct_occ = if weight_sum > 1e-6 { occ_sum / weight_sum } else { 0.0 };
    (direct_occ * 0.72 + ao * 0.38).clamp(0.0, 1.0)
}

fn eval_direct_lights(
    scene: &Scene,
    bvh: &Bvh,
    pos: Vec3,
    geo_n: Vec3,
    n: Vec3,
    wo: Vec3,
    mat: &Material,
    albedo: Vec3,
    rng: &mut Rng,
) -> Vec3 {
    let mut sum = Vec3::ZERO;
    let origin = pos + geo_n * 2e-4;

    for light in &scene.lights {
        match light {
            Light::Point {
                name: _,
                pos: lpos,
                color,
                power,
                radius,
            } => {
                // Sample point on light sphere for soft shadows
                let sample_pos = if *radius > 1e-5 {
                    let z = 2.0 * rng.f64() - 1.0;
                    let phi = TAU * rng.f64();
                    let r_xy = (1.0 - z * z).max(0.0).sqrt();
                    *lpos + Vec3::new(r_xy * phi.cos(), r_xy * phi.sin(), z) * *radius
                } else {
                    *lpos
                };
                let to_l = sample_pos - origin;
                let dist_sq = to_l.len_sq();
                if dist_sq < 1e-8 {
                    continue;
                }
                let dist = dist_sq.sqrt();
                let wi = to_l / dist;
                let n_dot_l = n.dot(wi);
                if n_dot_l <= 0.0 || geo_n.dot(wi) <= 0.0 {
                    continue;
                }
                let sray = Ray::new(origin, wi);
                let vis = bvh.shadow_transmittance(&sray, 1e-4, dist - 2e-4, scene);
                if vis.max_component() < 1e-4 {
                    continue;
                }
                let bsdf = eval_brdf(n, wo, wi, mat, albedo);
                let li = (*color * (*power / (4.0 * PI * dist_sq))).mul_elem(vis);
                sum += bsdf.mul_elem(li) * n_dot_l;
            }
            Light::Area {
                name: _,
                pos: lpos,
                u,
                v,
                normal: lnorm,
                area: _,
                color,
                power,
            } => {
                let su = rng.f64() - 0.5;
                let sv = rng.f64() - 0.5;
                let sample_pos = *lpos + *u * su + *v * sv;
                let to_l = sample_pos - origin;
                let dist_sq = to_l.len_sq();
                if dist_sq < 1e-8 {
                    continue;
                }
                let dist = dist_sq.sqrt();
                let wi = to_l / dist;
                let n_dot_l = n.dot(wi);
                if n_dot_l <= 0.0 || geo_n.dot(wi) <= 0.0 {
                    continue;
                }
                let light_cos = (-wi).dot(*lnorm);
                if light_cos <= 0.0 {
                    continue;
                }
                let sray = Ray::new(origin, wi);
                let vis = bvh.shadow_transmittance(&sray, 1e-4, dist - 2e-4, scene);
                if vis.max_component() < 1e-4 {
                    continue;
                }
                let bsdf = eval_brdf(n, wo, wi, mat, albedo);
                // Area light radiance L = power / (pi * area); solid angle pdf = dist^2 / (area * light_cos)
                // => L * area * light_cos / dist^2 = (power / pi) * light_cos / dist^2
                let geom = (*power / PI) * light_cos / dist_sq;
                let li = (*color * geom).mul_elem(vis);
                sum += bsdf.mul_elem(li) * n_dot_l;
            }
            Light::Spot {
                name: _,
                pos: lpos,
                dir: ldir,
                color,
                power,
                radius,
                cos_inner,
                cos_outer,
            } => {
                let sample_pos = if *radius > 1e-5 {
                    let z = 2.0 * rng.f64() - 1.0;
                    let phi = TAU * rng.f64();
                    let r_xy = (1.0 - z * z).max(0.0).sqrt();
                    *lpos + Vec3::new(r_xy * phi.cos(), r_xy * phi.sin(), z) * *radius
                } else {
                    *lpos
                };
                let to_l = sample_pos - origin;
                let dist_sq = to_l.len_sq();
                if dist_sq < 1e-8 {
                    continue;
                }
                let dist = dist_sq.sqrt();
                let wi = to_l / dist;
                let n_dot_l = n.dot(wi);
                if n_dot_l <= 0.0 || geo_n.dot(wi) <= 0.0 {
                    continue;
                }
                let cos_theta = (-wi).dot(*ldir);
                if cos_theta <= *cos_outer {
                    continue;
                }
                let falloff = if cos_theta >= *cos_inner {
                    1.0
                } else {
                    let x = ((cos_theta - *cos_outer) / (*cos_inner - *cos_outer).max(1e-5)).clamp(0.0, 1.0);
                    x * x * (3.0 - 2.0 * x)
                };
                let sray = Ray::new(origin, wi);
                let vis = bvh.shadow_transmittance(&sray, 1e-4, dist - 2e-4, scene);
                if vis.max_component() < 1e-4 {
                    continue;
                }
                let bsdf = eval_brdf(n, wo, wi, mat, albedo);
                let li = (*color * (falloff * *power / (4.0 * PI * dist_sq))).mul_elem(vis);
                sum += bsdf.mul_elem(li) * n_dot_l;
            }
            Light::Sun {
                name: _,
                dir,
                color,
                power,
                cos_angle,
            } => {
                let wi = sample_cone(*dir, *cos_angle, rng);
                let n_dot_l = n.dot(wi);
                if n_dot_l <= 0.0 || geo_n.dot(wi) <= 0.0 {
                    continue;
                }
                let sray = Ray::new(origin, wi);
                let vis = bvh.shadow_transmittance(&sray, 1e-4, 1e8, scene);
                if vis.max_component() < 1e-4 {
                    continue;
                }
                let bsdf = eval_brdf(n, wo, wi, mat, albedo);
                let li = (*color * *power).mul_elem(vis);
                sum += bsdf.mul_elem(li) * n_dot_l;
            }
        }
    }
    sum
}

fn intersect_area_lights(scene: &Scene, ray: &Ray, max_t: f64) -> Option<Vec3> {
    let mut best_t = max_t;
    let mut best_col = None;
    for light in &scene.lights {
        if let Light::Area {
            name: _,
            pos,
            u,
            v,
            normal,
            area,
            color,
            power,
        } = light
        {
            let denom = ray.dir.dot(*normal);
            if denom >= -1e-6 {
                continue; // backfacing light
            }
            let t = (*pos - ray.orig).dot(*normal) / denom;
            if t <= 1e-4 || t >= best_t {
                continue;
            }
            let p = ray.at(t) - *pos;
            let u_len2 = u.len_sq();
            let v_len2 = v.len_sq();
            let pu = p.dot(*u) / u_len2;
            let pv = p.dot(*v) / v_len2;
            if pu.abs() <= 0.5 && pv.abs() <= 0.5 {
                best_t = t;
                best_col = Some(*color * (*power / (PI * *area)));
            }
        }
    }
    best_col
}

fn eval_brdf(n: Vec3, wo: Vec3, wi: Vec3, mat: &Material, albedo: Vec3) -> Vec3 {
    let n_dot_v = n.dot(wo).max(1e-4);
    let n_dot_l = n.dot(wi).max(1e-4);
    let h = (wo + wi).normalize();
    let n_dot_h = n.dot(h).max(1e-4);
    let v_dot_h = wo.dot(h).max(1e-4);

    let rough = mat.roughness.clamp(0.02, 1.0);
    let alpha = rough * rough;
    let f0_d = ((mat.ior - 1.0) / (mat.ior + 1.0)).powi(2);
    let f0 = Vec3::splat(f0_d).lerp(albedo, mat.metallic);
    let f = fresnel_schlick_vec(v_dot_h, f0);
    let d = d_ggx(n_dot_h, alpha);
    let g = g_smith_ggx(n_dot_v, n_dot_l, alpha);
    let spec = f * ((d * g) / (4.0 * n_dot_v * n_dot_l).max(1e-6));

    let kd = (Vec3::ONE - f) * (1.0 - mat.metallic);
    let diff = albedo.mul_elem(kd) * (1.0 / PI);

    let mut out = diff + spec;
    if mat.clearcoat > 0.01 {
        let cca = (mat.clearcoat_roughness * mat.clearcoat_roughness).max(0.002);
        let ccf = 0.04 + 0.96 * (1.0 - v_dot_h).powi(5);
        let ccd = d_ggx(n_dot_h, cca);
        let ccg = g_smith_ggx(n_dot_v, n_dot_l, cca);
        let cc = mat.clearcoat * ccf * ccd * ccg / (4.0 * n_dot_v * n_dot_l).max(1e-6);
        out += Vec3::splat(cc);
    }
    out
}

#[inline]
fn fresnel_schlick_vec(cos_theta: f64, f0: Vec3) -> Vec3 {
    let m = (1.0 - cos_theta.clamp(0.0, 1.0)).powi(5);
    f0 + (Vec3::ONE - f0) * m
}

#[inline]
fn d_ggx(n_dot_h: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    a2 / (PI * denom * denom).max(1e-8)
}

#[inline]
fn g1_ggx(n_dot_x: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    (2.0 * n_dot_x) / (n_dot_x + (a2 + (1.0 - a2) * n_dot_x * n_dot_x).sqrt()).max(1e-8)
}

#[inline]
fn g_smith_ggx(n_dot_v: f64, n_dot_l: f64, alpha: f64) -> f64 {
    g1_ggx(n_dot_v, alpha) * g1_ggx(n_dot_l, alpha)
}

#[inline]
fn sample_ggx_half(n: Vec3, alpha: f64, rng: &mut Rng) -> Vec3 {
    let r1 = rng.f64();
    let r2 = rng.f64();
    let a2 = alpha * alpha;
    let phi = TAU * r1;
    let cos_t = ((1.0 - r2) / (1.0 + (a2 - 1.0) * r2)).max(0.0).sqrt();
    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
    let (t, b) = orthonormal_basis(n);
    (t * (sin_t * phi.cos()) + b * (sin_t * phi.sin()) + n * cos_t).normalize()
}

#[inline]
fn sample_cone(dir: Vec3, cos_max: f64, rng: &mut Rng) -> Vec3 {
    let cos_t = (1.0 - rng.f64()) + rng.f64() * cos_max;
    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
    let phi = TAU * rng.f64();
    let (t, b) = orthonormal_basis(dir);
    (t * (sin_t * phi.cos()) + b * (sin_t * phi.sin()) + dir * cos_t).normalize()
}

fn perturb_normal(n: Vec3, p: Vec3, scale: f64, strength: f64) -> Vec3 {
    let eps = 0.002;
    let q = p * scale;
    let dx = fbm3(q + Vec3::new(eps, 0.0, 0.0), 3) - fbm3(q - Vec3::new(eps, 0.0, 0.0), 3);
    let dy = fbm3(q + Vec3::new(0.0, eps, 0.0), 3) - fbm3(q - Vec3::new(0.0, eps, 0.0), 3);
    let dz = fbm3(q + Vec3::new(0.0, 0.0, eps), 3) - fbm3(q - Vec3::new(0.0, 0.0, eps), 3);
    let grad = Vec3::new(dx, dy, dz) / (2.0 * eps);
    let tangent_grad = grad - n * grad.dot(n);
    (n - tangent_grad * (strength * 0.12)).normalize()
}

/// 4-pass edge-preserving À-Trous wavelet denoiser guided by albedo and normal buffers.
fn denoise_atrous(
    color: &[Vec3],
    albedo: &[Vec3],
    normal: &[Vec3],
    w: usize,
    h: usize,
) -> Vec<Vec3> {
    const KERNEL: [f64; 5] = [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];
    let mut cur = color.to_vec();
    let mut next = vec![Vec3::ZERO; w * h];
    let n_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);

    for pass in 0..4 {
        let step = 1isize << pass;
        let sigma_c = 0.45 * (0.55_f64).powi(pass);
        let sigma_n = 0.25;
        let sigma_a = 0.22;

        let cur_ref = &cur;
        let next_ptr = next.as_mut_ptr() as usize;
        let rows_per_thread = (h + n_threads - 1) / n_threads;

        std::thread::scope(|s| {
            for t in 0..n_threads {
                let y0 = t * rows_per_thread;
                let y1 = (y0 + rows_per_thread).min(h);
                if y0 >= y1 {
                    continue;
                }
                s.spawn(move || {
                    let dst = next_ptr as *mut Vec3;
                    for y in y0..y1 {
                        for x in 0..w {
                            let idx = y * w + x;
                            let c0 = cur_ref[idx];
                            let n0 = normal[idx];
                            let a0 = albedo[idx];
                            let mut sum = Vec3::ZERO;
                            let mut w_sum = 0.0;

                            for ky in -2..=2isize {
                                let ny = (y as isize + ky * step).clamp(0, h as isize - 1) as usize;
                                let wy = KERNEL[(ky + 2) as usize];
                                for kx in -2..=2isize {
                                    let nx = (x as isize + kx * step).clamp(0, w as isize - 1) as usize;
                                    let nidx = ny * w + nx;
                                    let c1 = cur_ref[nidx];
                                    let n1 = normal[nidx];
                                    let a1 = albedo[nidx];

                                    let dc = (c0 - c1).len_sq();
                                    let wc = (-dc / (sigma_c * sigma_c + 1e-6)).exp();
                                    let dn = (n0 - n1).len_sq();
                                    let wn = (-dn / (sigma_n * sigma_n)).exp();
                                    let da = (a0 - a1).len_sq();
                                    let wa = (-da / (sigma_a * sigma_a)).exp();

                                    let weight = wy * KERNEL[(kx + 2) as usize] * wc * wn * wa;
                                    sum += c1 * weight;
                                    w_sum += weight;
                                }
                            }
                            unsafe {
                                *dst.add(idx) = if w_sum > 1e-8 { sum / w_sum } else { c0 };
                            }
                        }
                    }
                });
            }
        });
        std::mem::swap(&mut cur, &mut next);
    }
    cur
}

/// Narkowicz ACES Filmic tone mapping curve.
#[inline]
fn aces_tonemap(x: Vec3) -> Vec3 {
    let f = |v: f64| -> f64 {
        let v = v.max(0.0);
        ((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)).clamp(0.0, 1.0)
    };
    Vec3::new(f(x.x), f(x.y), f(x.z))
}

#[inline]
fn linear_to_srgb_f(v: f64) -> f64 {
    let c = v.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn linear_to_srgb(v: f64) -> u8 {
    (linear_to_srgb_f(v) * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

// ==================== STYLED RENDER MODES (SHADER, WIREFRAME, X-RAY) ====================

fn make_camera_ray(
    px: usize,
    py: usize,
    jx: f64,
    jy: f64,
    w: usize,
    h: usize,
    cam: &Camera,
    cam_right: Vec3,
    cam_up: Vec3,
    cam_fwd: Vec3,
    half_w: f64,
    half_h: f64,
    ortho_half_w: f64,
    ortho_half_h: f64,
    rng: &mut Rng,
) -> Ray {
    let crop = cam.crop;
    let nx = crop[0] + ((px as f64 + jx) / w as f64) * (crop[2] - crop[0]);
    let ny = crop[1] + ((py as f64 + jy) / h as f64) * (crop[3] - crop[1]);
    let u = nx * 2.0 - 1.0;
    let v = 1.0 - ny * 2.0;

    if cam.projection == Projection::Orthographic {
        let orig = cam.pos + cam_right * (u * ortho_half_w) + cam_up * (v * ortho_half_h);
        Ray::new(orig, cam_fwd)
    } else {
        let dir_pinhole = (cam_fwd + cam_right * (u * half_w) + cam_up * (v * half_h)).normalize();
        if cam.aperture > 1e-6 {
            let focus_dist = cam.focus_distance();
            let focal_pt = cam.pos + dir_pinhole * (focus_dist / dir_pinhole.dot(cam_fwd));
            let (dx, dy) = rng.disk();
            let orig = cam.pos + cam_right * (dx * cam.aperture) + cam_up * (dy * cam.aperture);
            Ray::new(orig, (focal_pt - orig).normalize())
        } else {
            Ray::new(cam.pos, dir_pinhole)
        }
    }
}

fn classify_part_target(part_name: &str, part_idx: usize) -> (&'static str, usize) {
    if let Some(pos) = part_name.rfind("_clone") {
        if let Ok(n) = part_name[pos + 6..].parse::<usize>() {
            return ("cloner", n);
        }
    }
    if let Some(pos) = part_name.rfind("_secho") {
        let rest = &part_name[pos + 6..];
        if let Some(us) = rest.find('_') {
            if let Ok(n) = rest[us + 1..].parse::<usize>() {
                return ("stacked_echo", n);
            }
        }
    }
    if let Some(pos) = part_name.rfind("_echo") {
        if let Ok(n) = part_name[pos + 5..].parse::<usize>() {
            return ("echo", n);
        }
    }
    if let Some(pos) = part_name.rfind("_trail") {
        if let Ok(n) = part_name[pos + 6..].parse::<usize>() {
            return ("trail", n);
        }
    }
    ("base", part_idx + 1)
}

fn eval_beat_pulse_for_part(
    bp_opt: Option<&crate::beat_pulse::BeatPulseConfig>,
    part_name: &str,
    part_idx: usize,
    total_parts: usize,
    pos: Vec3,
    t: f64,
) -> Option<crate::beat_pulse::BeatPulseSample> {
    let bp = bp_opt?;
    if !bp.enabled {
        return None;
    }
    let (kind, idx1) = classify_part_target(part_name, part_idx);
    if !bp.targets_kind(kind) || !bp.targets_index(idx1) {
        return None;
    }
    Some(bp.eval_beat_pulse(idx1.saturating_sub(1), total_parts, pos, Vec3::ZERO, 0.25, t))
}

fn eval_styled_ray(
    scene: &Scene,
    bvh: &Bvh,
    ray: Ray,
    opts: &RenderOptions,
) -> (Vec3, f64) {
    let st = &opts.style;
    let t = opts.anim_t * st.anim_speed;
    let transparent = opts.transparent;
    let bg_col = if transparent { Vec3::ZERO } else { Vec3::new(0.014, 0.016, 0.024) };

    match opts.render_mode {
        RenderMode::Shader => {
            let Some(hit) = bvh.intersect(&ray, 1e-5, 1e9) else {
                return (bg_col, 0.0);
            };
            let part = &scene.parts[hit.part_idx as usize];
            if part.material.shadow_catcher {
                return (bg_col, 0.0);
            }
            let n = hit.normal;
            let v = (-ray.dir).normalize();
            let ndv = n.dot(v).abs().clamp(0.0, 1.0);
            let fresnel = (1.0 - ndv).powf(2.6);
            let l1 = Vec3::new(0.55, -0.45, 0.80).normalize();
            let l2 = Vec3::new(-0.65, 0.55, 0.50).normalize();
            let ndl = (n.dot(l1).max(0.0) * 0.75 + n.dot(l2).max(0.0) * 0.35 + 0.18).min(1.3);
            let h1 = (l1 + v).normalize();
            let spec = n.dot(h1).max(0.0).powf(48.0) * 0.85;

            let eval_light_contrib = |base_c: Vec3, rp: Vec3| -> Vec3 {
                if let Some(ref dl) = opts.dynamic_lighting {
                    if dl.enabled {
                        let obj_t = if let Some(ref dsys) = opts.delay_system {
                            if dsys.enabled && dsys.sync_lighting {
                                crate::delay::evaluate_object_delay_t(
                                    dsys,
                                    hit.part_idx as usize,
                                    scene.parts.len().max(1),
                                    hit.pos,
                                    Vec3::ZERO,
                                    0.25,
                                    opts.anim_t,
                                    dl.seamless,
                                )
                            } else {
                                opts.anim_t
                            }
                        } else {
                            opts.anim_t
                        };
                        let ev = crate::lighting::evaluate_dynamic_lighting(dl, hit.pos, rp, n, v, obj_t, opts.anim_t);
                        return base_c * ev.shadow_factor * ev.pulse_mult
                            + ev.projected_rgb
                            + ev.volumetric_rgb
                            + ev.fresnel_rgb;
                    }
                }
                base_c
            };

            if let Some(dm) = opts.dynamic_material.as_ref().filter(|d| d.enabled && (d.target_part == "all" || d.target_part == part.name)) {
                let fallback_bb = part.mesh.aabb();
                let (rp, rn, pc, pr) = scene
                    .rest_point_at(hit.part_idx as usize, hit.tri_idx as usize, hit.bary)
                    .unwrap_or((hit.pos, hit.normal, fallback_bb.center(), (fallback_bb.size().len() * 0.5).max(0.05)));
                let mat_t = if let Some(ref dsys) = opts.delay_system {
                    if dsys.enabled && dsys.sync_uv {
                        crate::delay::evaluate_object_delay_t(dsys, hit.part_idx as usize, scene.parts.len().max(1), pc, Vec3::ZERO, pr, opts.anim_t, dm.seamless)
                    } else {
                        opts.anim_t
                    }
                } else {
                    opts.anim_t
                };
                let surf = dm.evaluate_surface(rp, rn, hit.pos, hit.normal, pc, pr, part.material.albedo, mat_t);
                let shin = 180.0 * (1.0 - surf.roughness) + 6.0 * surf.roughness;
                let s_lobe = n.dot(h1).max(0.0).powf(shin) * (0.25 + 1.25 * (1.0 - surf.roughness));
                let env = Vec3::new(0.11, 0.12, 0.16).lerp(Vec3::new(0.48, 0.52, 0.62), n.z * 0.5 + 0.5);
                let diff = surf.albedo * (1.0 - surf.metallic) * (0.28 + 0.72 * ndl);
                let spec_col = Vec3::ONE.lerp(surf.albedo, surf.metallic);
                let cc = fresnel * surf.clearcoat * 0.65;
                let col = diff + spec_col * (s_lobe + fresnel * (0.2 + 0.75 * surf.metallic)) + env * (0.12 + 0.48 * surf.metallic) + Vec3::ONE * cc + surf.emission;
                return (eval_light_contrib(col, rp), st.opacity.clamp(0.05, 1.0));
            }

            let p = hit.pos * st.noise_scale;
            let warp = fbm3(p + Vec3::new((TAU * t).cos() * st.distortion, (TAU * t).sin() * st.distortion, 0.0), 3);

            let base_col = match st.shader_style.as_str() {
                "plasma" => {
                    let s1 = (p.x * 1.4 + TAU * t).sin();
                    let s2 = (p.y * 1.6 - TAU * t).cos();
                    let s3 = ((p.x + p.y + p.z) * 1.1 + warp * 3.0).sin();
                    let mix_k = ((s1 + s2 + s3) / 6.0 + 0.5).clamp(0.0, 1.0);
                    st.color1.lerp(st.color2, mix_k) * (0.45 + 0.8 * ndl)
                }
                "cyber_grid" => {
                    let gx = ((hit.pos.x * st.noise_scale * 4.0).fract()).abs();
                    let gy = ((hit.pos.y * st.noise_scale * 4.0).fract()).abs();
                    let gz = ((hit.pos.z * st.noise_scale * 4.0).fract()).abs();
                    let line = (gx < 0.08 || gx > 0.92 || gy < 0.08 || gy > 0.92 || gz < 0.08 || gz > 0.92) as u8 as f64;
                    let pulse = 0.5 + 0.5 * (TAU * (t - hit.pos.len() * 2.5)).sin();
                    let fill = part.material.albedo * (0.25 + 0.55 * ndl);
                    fill + st.color1.lerp(st.color2, pulse) * (line * 1.4 + fresnel * 0.8)
                }
                "iridescent" => {
                    let ang = ndv * 5.2 + warp * 1.4 + TAU * t;
                    let irid = Vec3::new(
                        0.5 + 0.5 * ang.sin(),
                        0.5 + 0.5 * (ang + 2.094).sin(),
                        0.5 + 0.5 * (ang + 4.188).sin(),
                    );
                    let mix_col = irid.lerp(st.color1.lerp(st.color2, fresnel), 0.35);
                    mix_col * (0.35 + 0.75 * ndl) + Vec3::ONE * spec
                }
                "noise_warp" => {
                    let nval = (warp * 0.5 + 0.5).clamp(0.0, 1.0);
                    let bands = ((nval * 8.0 + t * 2.0).fract() - 0.5).abs();
                    let ridge = (1.0 - (bands * 6.0).min(1.0)).powf(2.0);
                    st.color1.lerp(st.color2, nval) * (0.3 + 0.7 * ndl) + st.color2 * (ridge * st.glow)
                }
                "neon_pulse" => {
                    let pulse = (0.5 + 0.5 * (TAU * (t * 2.0 - hit.pos.z * 6.0 - hit.pos.len() * 3.0)).sin()).powf(3.0);
                    part.material.albedo * 0.25 * ndl + st.color1.lerp(st.color2, pulse) * (fresnel * 1.4 + pulse * 1.6)
                }
                _ => {
                    // "hologram": translucent Fresnel rim + animated scanlines + glowing core
                    let scan = 0.55 + 0.45 * (TAU * (hit.pos.z * st.noise_scale * 3.0 - t * 2.0)).sin();
                    let grad = (n.z * 0.5 + 0.5 + warp * 0.25).clamp(0.0, 1.0);
                    st.color1.lerp(st.color2, grad) * (0.28 + 0.55 * ndl + fresnel * 1.6) * scan
                }
            };

            let col = base_col * st.emission + st.color1 * (fresnel * st.glow * 0.65) + Vec3::ONE * (spec * 0.5);
            let alpha = (st.opacity * (0.45 + 0.55 * fresnel.max(0.35))).clamp(0.0, 1.0);
            (col, alpha)
        }
        RenderMode::Wireframe => {
            let wire_only = st.wire_overlay_mode != "solid_overlay";
            if wire_only && st.wire_see_through {
                let hits = bvh.intersect_all(&ray, 1e-5, 1e9, 8);
                if hits.is_empty() {
                    return (bg_col, 0.0);
                }
                let mut acc_col = Vec3::ZERO;
                let mut acc_alpha = 0.0f64;
                for (layer_i, hit) in hits.iter().enumerate() {
                    let part = &scene.parts[hit.part_idx as usize];
                    if part.material.shadow_catcher {
                        continue;
                    }
                    let (u, v) = hit.bary;
                    let w_b = (1.0 - u - v).max(0.0);
                    let d_edge = u.min(v).min(w_b);
                    let mut sub_edge = 1.0f64;
                    if st.wire_density > 1.05 {
                        let d = st.wire_density;
                        let fu = (u * d).fract();
                        let fv = (v * d).fract();
                        let fw = (w_b * d).fract();
                        sub_edge = fu.min(1.0 - fu).min(fv.min(1.0 - fv)).min(fw.min(1.0 - fw)) / d;
                    }
                    let min_d = d_edge.min(sub_edge);
                    let edge_mask = (1.0 - (min_d / st.wire_thickness.max(0.004)).clamp(0.0, 1.0)).powf(1.5);
                    let vtx_dist = (1.0 - u).min(1.0 - v).min(1.0 - w_b);
                    let vtx_mask = if st.show_vertices {
                        (1.0 - (vtx_dist / (st.wire_thickness * 1.9).max(0.015)).clamp(0.0, 1.0)).powf(2.0)
                    } else {
                        0.0
                    };
                    let bp_s = eval_beat_pulse_for_part(st.beat_pulse.as_ref(), &part.name, hit.part_idx as usize, scene.parts.len(), hit.pos, t);
                    let bp_glow = bp_s.map(|s| 1.0 + s.glow_boost * 0.85).unwrap_or(1.0);
                    let bp_op = bp_s.map(|s| s.opacity_mul).unwrap_or(1.0);
                    let fill_a = st.wire_fill_opacity.clamp(0.0, 0.9);
                    let line_strength = edge_mask.max(vtx_mask);
                    let depth_dim = (0.72f64).powi(layer_i as i32);
                    let layer_a = (fill_a + line_strength * st.wire_opacity * bp_op * depth_dim).clamp(0.0, 1.0);
                    if layer_a < 1e-3 {
                        continue;
                    }
                    let pulse = 0.65 + 0.55 * (TAU * (t * 2.0 - hit.pos.len() * 3.2 - hit.tri_idx as f64 * 0.002)).sin();
                    let l1 = Vec3::new(0.5, -0.5, 0.8).normalize();
                    let fill_shade = part.material.albedo * (0.18 + 0.45 * hit.normal.dot(l1).max(0.0));
                    let wire_col = st.wire_color.lerp(st.color2, 0.25 * (1.0 - pulse).max(0.0)) * (pulse * st.glow.max(0.6) * bp_glow * depth_dim);
                    let vtx_col = Vec3::ONE * (1.5 * st.glow.max(0.7) * bp_glow * depth_dim);
                    let layer_col = fill_shade * fill_a + wire_col * edge_mask + vtx_col * vtx_mask;
                    let rem = 1.0 - acc_alpha;
                    acc_col += layer_col * (layer_a * rem);
                    acc_alpha += layer_a * rem;
                    if acc_alpha > 0.98 {
                        break;
                    }
                }
                if acc_alpha < 1e-3 {
                    return (bg_col, 0.0);
                }
                let out_c = if transparent { acc_col / acc_alpha } else { acc_col + bg_col * (1.0 - acc_alpha) };
                return (out_c, acc_alpha.clamp(0.0, 1.0));
            }

            let Some(hit) = bvh.intersect(&ray, 1e-5, 1e9) else {
                return (bg_col, 0.0);
            };
            let part = &scene.parts[hit.part_idx as usize];
            if part.material.shadow_catcher {
                return (bg_col, 0.0);
            }
            let (u, v) = hit.bary;
            let w_b = (1.0 - u - v).max(0.0);
            let d_edge = u.min(v).min(w_b);
            let mut sub_edge = 1.0f64;
            if st.wire_density > 1.05 {
                let d = st.wire_density;
                let fu = (u * d).fract();
                let fv = (v * d).fract();
                let fw = (w_b * d).fract();
                sub_edge = fu.min(1.0 - fu).min(fv.min(1.0 - fv)).min(fw.min(1.0 - fw)) / d;
            }
            let min_d = d_edge.min(sub_edge);
            let edge_mask = (1.0 - (min_d / st.wire_thickness.max(0.004)).clamp(0.0, 1.0)).powf(1.5);
            let vtx_dist = (1.0 - u).min(1.0 - v).min(1.0 - w_b);
            let vtx_mask = if st.show_vertices {
                (1.0 - (vtx_dist / (st.wire_thickness * 1.9).max(0.015)).clamp(0.0, 1.0)).powf(2.0)
            } else {
                0.0
            };
            let bp_s = eval_beat_pulse_for_part(st.beat_pulse.as_ref(), &part.name, hit.part_idx as usize, scene.parts.len(), hit.pos, t);
            let bp_glow = bp_s.map(|s| 1.0 + s.glow_boost * 0.85).unwrap_or(1.0);
            let bp_op = bp_s.map(|s| s.opacity_mul).unwrap_or(1.0);
            let pulse = 0.65 + 0.55 * (TAU * (t * 2.0 - hit.pos.len() * 3.2 - hit.tri_idx as f64 * 0.002)).sin();
            let l1 = Vec3::new(0.5, -0.5, 0.8).normalize();
            let fill_shade = part.material.albedo * (0.22 + 0.65 * hit.normal.dot(l1).max(0.0));
            let fill_a = if wire_only { st.wire_fill_opacity } else { st.wire_fill_opacity.max(0.92) };
            let wire_col = st.wire_color.lerp(st.color2, 0.25 * (1.0 - pulse).max(0.0)) * (pulse * st.glow.max(0.6) * bp_glow);
            let vtx_col = Vec3::ONE * (1.5 * st.glow.max(0.7) * bp_glow);
            let line_strength = edge_mask.max(vtx_mask);
            let col = fill_shade * fill_a + wire_col * edge_mask + vtx_col * vtx_mask;
            let alpha = (fill_a + line_strength * st.wire_opacity * bp_op).clamp(0.0, 1.0);
            if alpha < 1e-3 {
                (bg_col, 0.0)
            } else {
                (col, alpha)
            }
        }
        RenderMode::XRay => {
            let hits = bvh.intersect_all(&ray, 1e-5, 1e9, 10);
            if hits.is_empty() {
                return (bg_col, 0.0);
            }
            let mut acc_col = Vec3::ZERO;
            let mut acc_alpha = 0.0f64;
            let first_t = hits[0].t;
            let v = (-ray.dir).normalize();

            for (layer_i, hit) in hits.iter().enumerate() {
                let part = &scene.parts[hit.part_idx as usize];
                if part.material.shadow_catcher {
                    continue;
                }
                let env = st.xray_envelope.eval(hit.part_idx as usize, t);
                let bp_s = eval_beat_pulse_for_part(st.beat_pulse.as_ref(), &part.name, hit.part_idx as usize, scene.parts.len(), hit.pos, t);
                let eff_edge_glow = env.edge_glow * bp_s.map(|s| 1.0 + s.glow_boost * 0.85).unwrap_or(1.0);
                let eff_xray_int = env.xray_intensity * bp_s.map(|s| s.xray_intensity_mul).unwrap_or(1.0);
                let eff_op = env.opacity * bp_s.map(|s| s.opacity_mul).unwrap_or(1.0);
                let ndv = hit.normal.dot(v).abs().clamp(0.0, 1.0);
                let fresnel = (1.0 - ndv).powf(st.xray_edge_power);
                let depth_k = ((hit.t - first_t) * 2.5 * env.depth_visibility).clamp(0.0, 1.0);
                let layer_tint = st.xray_color.lerp(st.xray_edge_color, (fresnel * 0.75 + depth_k * 0.35).clamp(0.0, 1.0));

                // Animated internal scanline contour
                let scan = if st.xray_scan_density > 0.1 {
                    let s = (TAU * (hit.pos.z * st.xray_scan_density - t * 2.0)).sin();
                    0.75 + 0.55 * s.max(0.0).powf(3.0)
                } else {
                    1.0
                };

                // Optional simultaneous wireframe overlay
                let wire_boost = if st.xray_wire_overlay {
                    let (u, vb) = hit.bary;
                    let wb = (1.0 - u - vb).max(0.0);
                    let d_edge = u.min(vb).min(wb);
                    (1.0 - (d_edge / (st.wire_thickness * 0.85).max(0.005)).clamp(0.0, 1.0)).powf(2.0) * 0.65 * eff_edge_glow
                } else {
                    0.0
                };

                let solid_part = part.material.albedo * (0.3 + 0.6 * ndv) * st.xray_solid_mix;
                let layer_col = (layer_tint * (0.35 + fresnel * 1.45 * eff_edge_glow) * scan * eff_xray_int + st.xray_edge_color * wire_boost + solid_part)
                    * (0.88f64).powi(layer_i as i32);
                let layer_a = (st.xray_opacity * eff_op * (0.22 + 0.72 * fresnel + wire_boost * 0.45 + st.xray_solid_mix * 0.3)).clamp(0.0, 0.94);

                let rem = 1.0 - acc_alpha;
                acc_col += layer_col * (layer_a * rem);
                acc_alpha += layer_a * rem;
                if acc_alpha > 0.97 {
                    break;
                }
            }
            if acc_alpha < 1e-4 {
                (bg_col, 0.0)
            } else {
                let out_c = if transparent { acc_col / acc_alpha } else { acc_col + bg_col * (1.0 - acc_alpha) };
                (out_c, acc_alpha.clamp(0.0, 1.0))
            }
        }
        RenderMode::PathTrace => (bg_col, 0.0),
    }
}

fn render_styled_scene(scene: &Scene, opts: &RenderOptions) -> (Image, Vec<Vec3>, RenderStats) {
    let t0 = Instant::now();
    let bvh = Bvh::build(scene);
    let cam = opts
        .camera_override
        .clone()
        .unwrap_or_else(|| scene.active_camera(opts.camera_name.as_deref()));
    let w = opts.width.max(1);
    let h = opts.height.max(1);
    let aa_grid = if opts.spp >= 16 { 3usize } else { 2usize };
    let aa_total = aa_grid * aa_grid;

    let (cam_right, cam_up, cam_fwd) = cam.basis();
    let aspect = w as f64 / h as f64;
    let half_h = (cam.fov.to_radians() * 0.5).tan();
    let half_w = half_h * aspect;
    let ortho_half_h = cam.ortho_scale.max(0.01) * 0.5;
    let ortho_half_w = ortho_half_h * aspect;

    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let tile_size = 32usize;
    let tiles_x = (w + tile_size - 1) / tile_size;
    let tiles_y = (h + tile_size - 1) / tile_size;
    let total_tiles = tiles_x * tiles_y;
    let next_tile = AtomicUsize::new(0);

    let mut hdr_buf = vec![Vec3::ZERO; w * h];
    let mut alpha_buf = vec![0.0f64; w * h];
    let hdr_ptr = hdr_buf.as_mut_ptr() as usize;
    let alpha_ptr = alpha_buf.as_mut_ptr() as usize;

    std::thread::scope(|s| {
        for _ in 0..n_threads {
            s.spawn(|| {
                let c_ptr = hdr_ptr as *mut Vec3;
                let a_ptr = alpha_ptr as *mut f64;
                loop {
                    let tid = next_tile.fetch_add(1, Ordering::Relaxed);
                    if tid >= total_tiles {
                        break;
                    }
                    let tx = (tid % tiles_x) * tile_size;
                    let ty = (tid / tiles_x) * tile_size;
                    let x_end = (tx + tile_size).min(w);
                    let y_end = (ty + tile_size).min(h);
                    for py in ty..y_end {
                        for px in tx..x_end {
                            let idx = py * w + px;
                            let mut rng = Rng::new((px as u64).wrapping_mul(73856093) ^ (py as u64).wrapping_mul(19349663));
                            let mut acc_c = Vec3::ZERO;
                            let mut acc_a = 0.0f64;
                            for sy in 0..aa_grid {
                                for sx in 0..aa_grid {
                                    let jx = (sx as f64 + 0.5) / aa_grid as f64;
                                    let jy = (sy as f64 + 0.5) / aa_grid as f64;
                                    let ray = make_camera_ray(
                                        px, py, jx, jy, w, h, &cam, cam_right, cam_up, cam_fwd,
                                        half_w, half_h, ortho_half_w, ortho_half_h, &mut rng,
                                    );
                                    let (c, a) = eval_styled_ray(scene, &bvh, ray, opts);
                                    if opts.transparent {
                                        acc_c += c * a;
                                    } else {
                                        acc_c += c;
                                    }
                                    acc_a += a;
                                }
                            }
                            let mean_a = (acc_a / aa_total as f64).clamp(0.0, 1.0);
                            let out_c = if opts.transparent {
                                if acc_a > 1e-5 { acc_c / acc_a } else { Vec3::ZERO }
                            } else {
                                acc_c / aa_total as f64
                            };
                            unsafe {
                                *c_ptr.add(idx) = out_c;
                                *a_ptr.add(idx) = mean_a;
                            }
                        }
                    }
                }
            });
        }
    });

    let img = tonemap_to_image(&hdr_buf, &alpha_buf, w, h, opts.exposure, opts.transparent, opts.premultiplied);
    let stats = RenderStats {
        width: w,
        height: h,
        spp: aa_total,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        triangles: scene.parts.iter().map(|p| p.mesh.tris.len()).sum(),
        denoised: false,
    };
    (img, hdr_buf, stats)
}

fn tonemap_to_image(
    hdr: &[Vec3],
    alpha: &[f64],
    w: usize,
    h: usize,
    exposure: f64,
    transparent: bool,
    premultiplied: bool,
) -> Image {
    let mut img = if transparent { Image::new_rgba(w, h) } else { Image::new(w, h) };
    let exp = exposure.max(0.01);
    for i in 0..(w * h) {
        let mut c = aces_tonemap(hdr[i] * exp);
        let a_f = alpha[i].clamp(0.0, 1.0);
        if transparent && premultiplied {
            img.data[i * 3] = (linear_to_srgb_f(c.x) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            img.data[i * 3 + 1] = (linear_to_srgb_f(c.y) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            img.data[i * 3 + 2] = (linear_to_srgb_f(c.z) * a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        } else {
            if transparent && a_f < 1e-4 {
                c = Vec3::ZERO;
            }
            img.data[i * 3] = linear_to_srgb(c.x);
            img.data[i * 3 + 1] = linear_to_srgb(c.y);
            img.data[i * 3 + 2] = linear_to_srgb(c.z);
        }
        if let Some(ref mut a) = img.alpha {
            a[i] = (a_f * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
    img
}

// ==================== PROGRESSIVE & MEMORY-EFFICIENT TILED 4K/8K RENDERER ====================

/// Progressive & Tiled High-Resolution Renderer optimized for Apple Silicon M1.
/// - For `PathTrace` at <= 2560px (non-tiled): progressively accumulates samples in passes
///   (e.g. 2 -> 6 -> 16 -> 32 -> target spp), streaming live previews via `on_progress` and
///   honoring pause/cancel atomics!
/// - For 4K/8K or `opts.tiled == true`: renders in memory-bounded `tile_size x tile_size` tiles
///   (only ~10 MB peak HDR scratch even for 7680x4320 8K!), writing directly to the final RGB/RGBA image.
pub fn render_scene_progressive<F>(
    scene: &Scene,
    opts: &RenderOptions,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    mut on_progress: F,
) -> Option<(Image, Option<Vec<Vec3>>, RenderStats)>
where
    F: FnMut(usize, f64, Option<Image>),
{
    let t0 = Instant::now();
    let w = opts.width.max(1);
    let h = opts.height.max(1);
    let spp = opts.spp.max(1);
    let use_tiled = opts.tiled || w > 2560 || h > 2560;

    // Styled modes (Shader / Wireframe / XRay) are fast enough to run tiled at 4K/8K or direct!
    if opts.render_mode != RenderMode::PathTrace && !use_tiled {
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        let (img, hdr, stats) = render_styled_scene(scene, opts);
        on_progress(stats.spp, 1.0, Some(img.clone()));
        return Some((img, Some(hdr), stats));
    }

    let bvh = Bvh::build(scene);
    let cam = opts
        .camera_override
        .clone()
        .unwrap_or_else(|| scene.active_camera(opts.camera_name.as_deref()));
    let (cam_right, cam_up, cam_fwd) = cam.basis();
    let aspect = w as f64 / h as f64;
    let half_h = (cam.fov.to_radians() * 0.5).tan();
    let half_w = half_h * aspect;
    let ortho_half_h = cam.ortho_scale.max(0.01) * 0.5;
    let ortho_half_w = ortho_half_h * aspect;
    let n_threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);

    if use_tiled {
        // Memory-efficient tiled renderer for 4K (3840x2160) & 8K (7680x4320) on M1
        let tile_size = opts.tile_size.clamp(64, 512);
        let tiles_x = (w + tile_size - 1) / tile_size;
        let tiles_y = (h + tile_size - 1) / tile_size;
        let total_tiles = tiles_x * tiles_y;
        let mut final_img = if opts.transparent { Image::new_rgba(w, h) } else { Image::new(w, h) };
        let mut tiles_done = 0usize;

        for ty_i in 0..tiles_y {
            for tx_i in 0..tiles_x {
                if cancel.load(Ordering::SeqCst) {
                    return None;
                }
                while pause.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }

                let x0 = tx_i * tile_size;
                let y0 = ty_i * tile_size;
                let tw = (x0 + tile_size).min(w) - x0;
                let th = (y0 + tile_size).min(h) - y0;

                // Small per-tile scratch buffers (e.g. 256x256 -> only ~4 MB!)
                let mut t_col = vec![Vec3::ZERO; tw * th];
                let mut t_alb = vec![Vec3::ZERO; tw * th];
                let mut t_nrm = vec![Vec3::ZERO; tw * th];
                let mut t_alp = vec![0.0f64; tw * th];

                let c_ptr = t_col.as_mut_ptr() as usize;
                let a_ptr = t_alb.as_mut_ptr() as usize;
                let n_ptr = t_nrm.as_mut_ptr() as usize;
                let al_ptr = t_alp.as_mut_ptr() as usize;
                let next_row = AtomicUsize::new(0);

                std::thread::scope(|s| {
                    for _ in 0..n_threads {
                        s.spawn(|| {
                            let cp = c_ptr as *mut Vec3;
                            let ap = a_ptr as *mut Vec3;
                            let np = n_ptr as *mut Vec3;
                            let alp = al_ptr as *mut f64;
                            loop {
                                let ly = next_row.fetch_add(1, Ordering::Relaxed);
                                if ly >= th || cancel.load(Ordering::Relaxed) {
                                    break;
                                }
                                let py = y0 + ly;
                                for lx in 0..tw {
                                    let px = x0 + lx;
                                    let tidx = ly * tw + lx;
                                    let mut rng = Rng::new(
                                        ((px as u64).wrapping_mul(73856093))
                                            ^ ((py as u64).wrapping_mul(19349663))
                                            ^ 0x9E37_79B9_7F4A_7C15,
                                    );
                                    if opts.render_mode != RenderMode::PathTrace {
                                        let mut acc_c = Vec3::ZERO;
                                        let mut acc_a = 0.0;
                                        for sy in 0..2 {
                                            for sx in 0..2 {
                                                let ray = make_camera_ray(
                                                    px, py, (sx as f64 + 0.5) * 0.5, (sy as f64 + 0.5) * 0.5,
                                                    w, h, &cam, cam_right, cam_up, cam_fwd,
                                                    half_w, half_h, ortho_half_w, ortho_half_h, &mut rng,
                                                );
                                                let (c, a) = eval_styled_ray(scene, &bvh, ray, opts);
                                                acc_c += if opts.transparent { c * a } else { c };
                                                acc_a += a;
                                            }
                                        }
                                        let ma = (acc_a * 0.25).clamp(0.0, 1.0);
                                        let oc = if opts.transparent {
                                            if acc_a > 1e-5 { acc_c / acc_a } else { Vec3::ZERO }
                                        } else {
                                            acc_c * 0.25
                                        };
                                        unsafe {
                                            *cp.add(tidx) = oc;
                                            *alp.add(tidx) = ma;
                                        }
                                    } else {
                                        let mut acc_c = Vec3::ZERO;
                                        let mut acc_alb = Vec3::ZERO;
                                        let mut acc_nrm = Vec3::ZERO;
                                        let mut acc_a = 0.0;
                                        for _ in 0..spp {
                                            let ray = make_camera_ray(
                                                px, py, rng.f64(), rng.f64(), w, h, &cam,
                                                cam_right, cam_up, cam_fwd, half_w, half_h,
                                                ortho_half_w, ortho_half_h, &mut rng,
                                            );
                                            let (rad, alb, nrm, sa) = trace_path(
                                                scene, &bvh, ray, opts.max_bounces.max(1), opts.transparent, opts.dynamic_material.as_ref(), opts.anim_t, &mut rng,
                                            );
                                            acc_a += sa;
                                            if rad.is_finite() {
                                                let lum = rad.luminance();
                                                let cl = if lum > 7.5 { rad * (7.5 / lum) } else { rad };
                                                acc_c += if opts.transparent { cl * sa } else { cl };
                                            }
                                            acc_alb += alb;
                                            acc_nrm += nrm;
                                        }
                                        let inv = 1.0 / spp as f64;
                                        let ma = (acc_a * inv).clamp(0.0, 1.0);
                                        let oc = if opts.transparent {
                                            if acc_a > 1e-5 { acc_c / acc_a } else { Vec3::ZERO }
                                        } else {
                                            acc_c * inv
                                        };
                                        unsafe {
                                            *cp.add(tidx) = oc;
                                            *ap.add(tidx) = acc_alb * inv;
                                            *np.add(tidx) = acc_nrm * inv;
                                            *alp.add(tidx) = ma;
                                        }
                                    }
                                }
                            }
                        });
                    }
                });

                let denoised_tile = if opts.render_mode == RenderMode::PathTrace && opts.denoise && spp < 512 {
                    denoise_atrous(&t_col, &t_alb, &t_nrm, tw, th)
                } else {
                    t_col
                };
                let tile_img = tonemap_to_image(
                    &denoised_tile, &t_alp, tw, th, opts.exposure, opts.transparent, opts.premultiplied,
                );
                for ly in 0..th {
                    let py = y0 + ly;
                    for lx in 0..tw {
                        let px = x0 + lx;
                        let si = ly * tw + lx;
                        let di = py * w + px;
                        final_img.data[di * 3] = tile_img.data[si * 3];
                        final_img.data[di * 3 + 1] = tile_img.data[si * 3 + 1];
                        final_img.data[di * 3 + 2] = tile_img.data[si * 3 + 2];
                        if let (Some(ref sa), Some(ref mut da)) = (&tile_img.alpha, &mut final_img.alpha) {
                            da[di] = sa[si];
                        }
                    }
                }
                tiles_done += 1;
                let pct = tiles_done as f64 / total_tiles as f64;
                let send_preview = tiles_done == total_tiles || tiles_done % (tiles_x.max(1)) == 0;
                on_progress(spp, pct, if send_preview { Some(final_img.clone()) } else { None });
            }
        }

        let stats = RenderStats {
            width: w,
            height: h,
            spp,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            triangles: scene.parts.iter().map(|p| p.mesh.tris.len()).sum(),
            denoised: opts.render_mode == RenderMode::PathTrace && opts.denoise && spp < 512,
        };
        return Some((final_img, None, stats));
    }

    // Progressive Path-Trace Accumulation (passes: e.g. 2, 6, 16, 32, ...)
    let mut pass_batches = Vec::new();
    let mut rem = spp;
    let schedule = [2usize, 6, 16, 32, 64, 128];
    for &b in &schedule {
        if rem == 0 {
            break;
        }
        let take = rem.min(b);
        pass_batches.push(take);
        rem -= take;
    }
    while rem > 0 {
        let take = rem.min(128);
        pass_batches.push(take);
        rem -= take;
    }

    let mut acc_col = vec![Vec3::ZERO; w * h];
    let mut acc_alb = vec![Vec3::ZERO; w * h];
    let mut acc_nrm = vec![Vec3::ZERO; w * h];
    let mut acc_alp = vec![0.0f64; w * h];
    let mut done_spp = 0usize;

    let tile_size = 32usize;
    let tiles_x = (w + tile_size - 1) / tile_size;
    let tiles_y = (h + tile_size - 1) / tile_size;
    let total_tiles = tiles_x * tiles_y;

    for (pass_i, &batch_spp) in pass_batches.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        while pause.load(Ordering::SeqCst) && !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }

        let next_tile = AtomicUsize::new(0);
        let c_ptr = acc_col.as_mut_ptr() as usize;
        let a_ptr = acc_alb.as_mut_ptr() as usize;
        let n_ptr = acc_nrm.as_mut_ptr() as usize;
        let al_ptr = acc_alp.as_mut_ptr() as usize;
        let seed_base = (done_spp as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);

        std::thread::scope(|s| {
            for _ in 0..n_threads {
                s.spawn(|| {
                    let cp = c_ptr as *mut Vec3;
                    let ap = a_ptr as *mut Vec3;
                    let np = n_ptr as *mut Vec3;
                    let alp = al_ptr as *mut f64;
                    loop {
                        let tid = next_tile.fetch_add(1, Ordering::Relaxed);
                        if tid >= total_tiles || cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let tx = (tid % tiles_x) * tile_size;
                        let ty = (tid / tiles_x) * tile_size;
                        let x_end = (tx + tile_size).min(w);
                        let y_end = (ty + tile_size).min(h);
                        for py in ty..y_end {
                            for px in tx..x_end {
                                let idx = py * w + px;
                                let mut rng = Rng::new(
                                    ((px as u64).wrapping_mul(73856093))
                                        ^ ((py as u64).wrapping_mul(19349663))
                                        ^ seed_base
                                        ^ 0x9E37_79B9_7F4A_7C15,
                                );
                                let mut bc = Vec3::ZERO;
                                let mut ba = Vec3::ZERO;
                                let mut bn = Vec3::ZERO;
                                let mut bal = 0.0;
                                for _ in 0..batch_spp {
                                    let ray = make_camera_ray(
                                        px, py, rng.f64(), rng.f64(), w, h, &cam,
                                        cam_right, cam_up, cam_fwd, half_w, half_h,
                                        ortho_half_w, ortho_half_h, &mut rng,
                                    );
                                    let (rad, alb, nrm, sa) = trace_path(
                                        scene, &bvh, ray, opts.max_bounces.max(1), opts.transparent, opts.dynamic_material.as_ref(), opts.anim_t, &mut rng,
                                    );
                                    bal += sa;
                                    if rad.is_finite() {
                                        let lum = rad.luminance();
                                        let cl = if lum > 7.5 { rad * (7.5 / lum) } else { rad };
                                        bc += if opts.transparent { cl * sa } else { cl };
                                    }
                                    ba += alb;
                                    bn += nrm;
                                }
                                unsafe {
                                    *cp.add(idx) += bc;
                                    *ap.add(idx) += ba;
                                    *np.add(idx) += bn;
                                    *alp.add(idx) += bal;
                                }
                            }
                        }
                    }
                });
            }
        });

        if cancel.load(Ordering::SeqCst) {
            return None;
        }
        done_spp += batch_spp;
        let inv = 1.0 / done_spp as f64;
        let mut norm_col = vec![Vec3::ZERO; w * h];
        let mut norm_alb = vec![Vec3::ZERO; w * h];
        let mut norm_nrm = vec![Vec3::ZERO; w * h];
        let mut norm_alp = vec![0.0f64; w * h];
        for i in 0..(w * h) {
            let ma = (acc_alp[i] * inv).clamp(0.0, 1.0);
            norm_alp[i] = ma;
            norm_col[i] = if opts.transparent {
                if acc_alp[i] > 1e-5 { acc_col[i] / acc_alp[i] } else { Vec3::ZERO }
            } else {
                acc_col[i] * inv
            };
            norm_alb[i] = acc_alb[i] * inv;
            norm_nrm[i] = acc_nrm[i] * inv;
        }

        let is_last = pass_i + 1 == pass_batches.len();
        let hdr_out = if is_last && opts.denoise && done_spp < 512 {
            denoise_atrous(&norm_col, &norm_alb, &norm_nrm, w, h)
        } else {
            norm_col
        };
        let preview = tonemap_to_image(&hdr_out, &norm_alp, w, h, opts.exposure, opts.transparent, opts.premultiplied);
        on_progress(done_spp, done_spp as f64 / spp as f64, Some(preview.clone()));

        if is_last {
            let stats = RenderStats {
                width: w,
                height: h,
                spp: done_spp,
                elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                triangles: scene.parts.iter().map(|p| p.mesh.tris.len()).sum(),
                denoised: opts.denoise && done_spp < 512,
            };
            return Some((preview, Some(hdr_out), stats));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::eval_script_at;

    #[test]
    fn wireframe_only_and_solid_overlay_preserve_alpha_and_camera_selection() {
        let src = r##"
            part hero = box(0.4, 0.4, 0.4) | mat(color="#9b4dff")
            camera front(pos=[0.0, -1.2, 0.2], target=[0, 0, 0], fov=40)
            camera top(pos=[0.0, -0.01, 1.3], target=[0, 0, 0], fov=40)
            render(width=64, height=64, spp=2)
        "##;
        let scene = eval_script_at(src, None, 0.0, 0, 0.0).expect("scene");

        let mut opts_wo = RenderOptions::from_scene(&scene);
        opts_wo.width = 64;
        opts_wo.height = 64;
        opts_wo.transparent = true;
        opts_wo.render_mode = RenderMode::Wireframe;
        opts_wo.camera_name = Some("front".into());
        opts_wo.style.wire_overlay_mode = "wire_only".into();
        opts_wo.style.wire_see_through = true;
        opts_wo.style.wire_fill_opacity = 0.0;
        let (img_wo, _) = render_scene(&scene, &opts_wo);
        let a_wo = img_wo.alpha.as_ref().expect("wire_only alpha buffer");
        // Top-left corner pixel must be completely transparent
        assert_eq!(a_wo[0], 0);
        let transparent_interior = a_wo.iter().filter(|&&a| a == 0).count();
        let opaque_edges = a_wo.iter().filter(|&&a| a > 80).count();
        assert!(opaque_edges > 10, "expected wireframe edges rendered");
        assert!(transparent_interior > 2000, "expected transparent background & interiors in wire_only");

        let mut opts_so = opts_wo.clone();
        opts_so.style.wire_overlay_mode = "solid_overlay".into();
        let (img_so, _) = render_scene(&scene, &opts_so);
        let a_so = img_so.alpha.as_ref().expect("solid_overlay alpha buffer");
        let solid_px = a_so.iter().filter(|&&a| a > 200).count();
        assert!(solid_px > opaque_edges, "solid_overlay must fill more opaque pixels than wire_only");

        let mut opts_top = opts_wo.clone();
        opts_top.camera_name = Some("top".into());
        let (img_top, _) = render_scene(&scene, &opts_top);
        assert_ne!(img_wo.data, img_top.data, "camera selection must change rendered output");
    }

    #[test]
    fn xray_envelope_presets_loop_seamlessly_across_delayed_instances() {
        for preset in ["soft_fade", "sequential_scan", "cascading_xray", "continuous_pulse"] {
            let env = XrayEnvelopeConfig::from_preset(preset);
            let mut saw_diff = false;
            for idx in 0..12 {
                let s0 = env.eval(idx, 0.0);
                let s1 = env.eval(idx, 1.0);
                let sm = env.eval(idx, 0.35);
                assert!((s0.opacity - s1.opacity).abs() < 1e-9, "preset {preset} idx {idx} opacity mismatch");
                assert!((s0.edge_glow - s1.edge_glow).abs() < 1e-9, "preset {preset} idx {idx} edge mismatch");
                assert!((s0.xray_intensity - s1.xray_intensity).abs() < 1e-9, "preset {preset} idx {idx} int mismatch");
                if (s0.opacity - sm.opacity).abs() > 0.05 {
                    saw_diff = true;
                }
            }
            assert!(saw_diff, "preset {preset} must animate opacity across delayed instances");
        }
    }
}
