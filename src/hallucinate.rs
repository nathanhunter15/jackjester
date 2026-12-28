use crate::delay::DelaySystemConfig;
use crate::fx::{
    EchoFx, EffectStackItem, FxStack, ParticleSystemConfig, Rng,
};
use crate::json::Json;
use crate::lighting::{build_lighting_preset, DynamicLightingConfig};
use crate::material_dyn::{DynamicMaterialConfig, MaterialLayer, UvMappingConfig};
use crate::math::Vec3;

#[derive(Debug, Clone)]
pub struct HallucinateConfig {
    pub seed: u64,
    pub dim_min: u8,
    pub dim_max: u8,
    pub intensity: f64,       // 0.0..=1.0
    pub chaos: f64,           // 0.0..=1.0
    pub anim_speed: f64,      // 1.0..=4.0
    pub style_bias: String,   // auto | parametric | biomorphic | modular | hybrid
    pub mutate_strength: f64, // 0.0..=1.0
    pub seamless: bool,
}

impl Default for HallucinateConfig {
    fn default() -> Self {
        Self {
            seed: 108,
            dim_min: 0,
            dim_max: 11,
            intensity: 0.78,
            chaos: 0.45,
            anim_speed: 1.0,
            style_bias: "auto".into(),
            mutate_strength: 0.35,
            seamless: true,
        }
    }
}

impl HallucinateConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(v) = j.get("seed").and_then(|x| x.as_u64()) { c.seed = v; }
        if let Some(v) = j.get("dim_min").and_then(|x| x.as_u64()) { c.dim_min = (v as u8).min(11); }
        if let Some(v) = j.get("dim_max").and_then(|x| x.as_u64()) { c.dim_max = (v as u8).min(11); }
        if c.dim_min > c.dim_max {
            std::mem::swap(&mut c.dim_min, &mut c.dim_max);
        }
        if let Some(v) = j.get("intensity").and_then(|x| x.as_f64()) { c.intensity = v.clamp(0.05, 1.0); }
        if let Some(v) = j.get("chaos").and_then(|x| x.as_f64()) { c.chaos = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("anim_speed").and_then(|x| x.as_f64()) { c.anim_speed = v.clamp(0.25, 4.0); }
        if let Some(s) = j.get("style_bias").and_then(|x| x.as_str()) { c.style_bias = s.to_lowercase(); }
        if let Some(v) = j.get("mutate_strength").and_then(|x| x.as_f64()) { c.mutate_strength = v.clamp(0.05, 1.0); }
        if let Some(b) = j.get("seamless").and_then(|x| x.as_bool()) { c.seamless = b; }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("seed", (self.seed as f64).into());
        o.insert("dim_min", (self.dim_min as usize).into());
        o.insert("dim_max", (self.dim_max as usize).into());
        o.insert("intensity", self.intensity.into());
        o.insert("chaos", self.chaos.into());
        o.insert("anim_speed", self.anim_speed.into());
        o.insert("style_bias", self.style_bias.clone().into());
        o.insert("mutate_strength", self.mutate_strength.into());
        o.insert("seamless", self.seamless.into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct HallucinationResult {
    pub title: String,
    pub dimension: u8,
    pub dimension_label: String,
    pub archetype: String,
    pub summary: String,
    pub config: HallucinateConfig,
    pub script: String,
    pub fx_stack: FxStack,
    pub delay_system: DelaySystemConfig,
    pub dynamic_material: DynamicMaterialConfig,
    pub dynamic_lighting: DynamicLightingConfig,
    pub liquid_sim: crate::liquid::LiquidConfig,
    pub target: String,
    pub pattern: String,
    pub motion: String,
    pub en_x: bool,
    pub en_y: bool,
    pub en_z: bool,
    pub rot_x: f64,
    pub rot_y: f64,
    pub rot_z: f64,
    pub speed: f64,
    pub dir: f64,
    pub duration_sec: f64,
    pub render_mode: String,
    pub shader_style: String,
    pub color1: String,
    pub color2: String,
    pub glow: f64,
    pub emission: f64,
}

impl HallucinationResult {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("title", self.title.clone().into());
        o.insert("dimension", (self.dimension as usize).into());
        o.insert("dimension_label", self.dimension_label.clone().into());
        o.insert("archetype", self.archetype.clone().into());
        o.insert("summary", self.summary.clone().into());
        o.insert("config", self.config.to_json());
        o.insert("script", self.script.clone().into());
        o.insert("fx_stack", self.fx_stack.to_json());
        o.insert("delay_system", self.delay_system.to_json());
        o.insert("dynamic_material", self.dynamic_material.to_json());
        o.insert("dynamic_lighting", self.dynamic_lighting.to_json());
        o.insert("liquid_sim", self.liquid_sim.to_json());
        o.insert("render_mode", self.render_mode.clone().into());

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
        tl.insert("loop", self.config.seamless.into());
        o.insert("timeline", tl);

        let mut st = Json::obj();
        st.insert("shader_style", self.shader_style.clone().into());
        st.insert("color1", self.color1.clone().into());
        st.insert("color2", self.color2.clone().into());
        st.insert("wire_color", self.color1.clone().into());
        st.insert("xray_color", self.color2.clone().into());
        st.insert("xray_edge_color", self.color1.clone().into());
        st.insert("glow", self.glow.into());
        st.insert("emission", self.emission.into());
        o.insert("style", st);
        o
    }
}

pub fn dimension_meta(dim: u8) -> (&'static str, &'static str) {
    match dim.min(11) {
        0 => ("0D Singularity Monad", "parametric"),
        1 => ("1D Harmonic Filament", "parametric"),
        2 => ("2D Sacred Tessellation", "modular"),
        3 => ("3D Parametric Polytope", "parametric"),
        4 => ("4D Tesseract Projection", "parametric"),
        5 => ("5D Kaluza-Klein Fiber", "hybrid"),
        6 => ("6D Calabi-Yau Biomorph", "biomorphic"),
        7 => ("7D G2 Holonomy Lattice", "modular"),
        8 => ("8D E8 Quasicrystal", "modular"),
        9 => ("9D Hyper-Cellular Coral", "biomorphic"),
        10 => ("10D Superstring Brane", "hybrid"),
        _ => ("11D M-Theory Membrane", "hybrid"),
    }
}

/// Generate a mathematically controlled, reproducible 0D–11D procedural composition:
/// watertight editable `.bobby` 3D geometry + synchronized FX, Per-Object Delay,
/// Sacred Geometry UV Material, Dynamic Lighting, Multi-Particles & Seamless Loop!
pub fn generate_hallucination(cfg: &HallucinateConfig) -> HallucinationResult {
    let mut c = cfg.clone();
    if c.dim_min > c.dim_max {
        std::mem::swap(&mut c.dim_min, &mut c.dim_max);
    }
    let mut rng = Rng::new(c.seed ^ 0x517C_C1B7_2722_0A95);

    let span = (c.dim_max - c.dim_min) as usize + 1;
    let dim = c.dim_min + ((rng.next_u64() as usize) % span) as u8;
    let (dim_label, natural_arch) = dimension_meta(dim);
    let archetype = if c.style_bias == "auto" {
        natural_arch.to_string()
    } else {
        c.style_bias.clone()
    };

    // Cohesive cosmic purple/crimson/neon palettes
    let palettes: &[(&str, &str, &str)] = &[
        ("#9b4dff", "#ff2247", "Violet Crimson"),
        ("#c084fc", "#f43f5e", "Amethyst Pulse"),
        ("#7c3aed", "#ff007f", "Ultraviolet Magenta"),
        ("#a855f7", "#38bdf8", "Nebula Prism"),
        ("#ff2247", "#fbbf24", "Solar Eclipse"),
        ("#8b5cf6", "#00f5d4", "Bio-Quantum"),
    ];
    let (col1, col2, pal_name) = *rng.choose(palettes);

    let script = build_dimensional_script(dim, &archetype, &c, col1, col2, &mut rng);
    let spd_int = if c.seamless { c.anim_speed.round().max(1.0) } else { c.anim_speed };

    // 1. Per-Object Animation Delay
    let delay_modes = ["spiral", "center_outward", "radial", "group12", "sequential", "random_seeded"];
    let delay_easings = ["smoothstep", "ease_in_out", "elastic", "linear"];
    let delay_system = DelaySystemConfig {
        enabled: true,
        mode: (*rng.choose(&delay_modes)).into(),
        duration: (0.20 + 0.45 * c.intensity).clamp(0.15, 0.70),
        interval: (0.8 + 0.8 * c.chaos).clamp(0.5, 2.0),
        speed: spd_int,
        offset: 0.0,
        seed: c.seed.wrapping_add(19),
        range: (0.45 + 0.5 * c.chaos).clamp(0.2, 0.95),
        custom_dir: [1.0, 0.4, 0.2],
        easing: (*rng.choose(&delay_easings)).into(),
        per_object_overrides: Vec::new(),
        sync_rotation: true,
        sync_fx: true,
        sync_uv: true,
        sync_lighting: true,
        sync_particles: true,
    };

    // 2. Stackable FX + Timeline-Driven Echo + Multi-System Particles
    let mut fx = FxStack::default();
    fx.enabled = true;
    fx.seed = c.seed;
    fx.intensity = (0.55 + 0.65 * c.intensity).clamp(0.35, 1.45);
    fx.speed = spd_int;
    fx.seamless = c.seamless;
    fx.preset_name = format!("Hallucinate {}", dim_label);

    // Biomorphic / organic deformation driven by dimension + intensity
    if archetype == "biomorphic" || archetype == "hybrid" || dim >= 5 {
        fx.wobble.enabled = true;
        fx.wobble.intensity = 0.25 + 0.55 * c.intensity;
        fx.wobble.speed = spd_int;
        fx.wobble.frequency = (1.5 + 2.5 * c.chaos).round().max(1.0);
    }
    if dim >= 4 || c.intensity > 0.55 {
        fx.twist.enabled = rng.f01() < (0.45 + 0.4 * c.chaos);
        fx.twist.intensity = 0.35 + 0.5 * c.intensity;
        fx.twist.speed = spd_int;
        fx.twist.angle_deg = 30.0 + 75.0 * c.intensity;
        fx.twist.axis = (*rng.choose(&["z", "y", "x"])).into();
    }
    if dim >= 2 {
        fx.wave.enabled = true;
        fx.wave.intensity = 0.35 + 0.5 * c.intensity;
        fx.wave.speed = spd_int;
        fx.wave.mode = (*rng.choose(&["radial", "spiral", "linear"])).into();
        fx.wave.amplitude = 0.015 + 0.03 * c.intensity;
    }
    if archetype == "biomorphic" || dim == 6 || dim == 9 || dim == 11 {
        fx.morph.enabled = rng.f01() < (0.4 + 0.45 * c.intensity);
        fx.morph.intensity = 0.25 + 0.45 * c.intensity;
        fx.morph.speed = spd_int;
        fx.morph.target = (*rng.choose(&["vortex", "sphere", "ring", "star"])).into();
    }
    fx.pulse.enabled = true;
    fx.pulse.intensity = 0.45 + 0.45 * c.intensity;
    fx.pulse.speed = (spd_int * 2.0).round().max(1.0);
    fx.pulse.scale_amp = 0.05 + 0.09 * c.intensity;
    fx.pulse.glow_amp = 0.65 + 0.6 * c.intensity;

    // Echo & Modular Cloner
    let echo_dirs = ["spiral", "radial", "linear", "circular"];
    fx.echo = EchoFx {
        enabled: dim >= 3 || c.intensity > 0.45,
        count: (3 + ((c.intensity * 6.0) as usize)).clamp(2, 10),
        rot_step_deg: Vec3::new(
            if c.chaos > 0.4 { (rng.range(-12.0, 12.0)).round() } else { 0.0 },
            if c.chaos > 0.55 { (rng.range(-10.0, 10.0)).round() } else { 0.0 },
            (8.0 + 18.0 * c.intensity).round(),
        ),
        scale_step: (0.93 - 0.06 * c.intensity).clamp(0.82, 0.96),
        z_spacing: -0.018 - 0.02 * c.intensity,
        radial_spacing: if dim >= 6 { 0.025 + 0.025 * c.chaos } else { 0.015 },
        opacity_decay: 0.78,
        direction_mode: (*rng.choose(&echo_dirs)).into(),
        pos_offset: Vec3::new(0.0, 0.0, -0.022),
        rot_speed: spd_int,
        rot_direction: if rng.f01() > 0.5 { 1.0 } else { -1.0 },
        phase_offset: 0.0,
        temporal_delay: 0.025 + 0.02 * c.chaos,
        color_shift: 0.25 + 0.35 * c.intensity,
        cloner_interact: true,
        keyframes: Vec::new(),
    };

    if archetype == "modular" || dim == 2 || dim == 7 || dim == 8 || dim == 11 {
        fx.cloner.enabled = true;
        fx.cloner.mode = (*rng.choose(&["radial", "circular", "grid"])).into();
        fx.cloner.count = (3 + ((c.intensity * 4.0) as usize)).clamp(3, 7);
        fx.cloner.radius = 0.14 + 0.10 * c.intensity;
        fx.cloner.scale = 0.65;
    }

    if dim >= 8 && c.intensity > 0.65 {
        let mut echo2 = EchoFx::default();
        echo2.enabled = true;
        echo2.count = 4;
        echo2.direction_mode = "spiral".into();
        echo2.rot_step_deg = Vec3::new(4.0, 0.0, -18.0);
        echo2.scale_step = 0.86;
        echo2.radial_spacing = 0.04;
        echo2.temporal_delay = 0.035;
        fx.effect_stack.push(EffectStackItem {
            id: format!("halluc_echo_{}", dim),
            kind: "echo".into(),
            name: format!("{}D Spiral Echo", dim),
            enabled: true,
            intensity: 0.75,
            blend_mode: "add".into(),
            echo: Some(echo2),
            ..Default::default()
        });
    }

    // Multi-System Particles
    let p_modes = ["orbit", "sacred_ring", "burst", "drift", "vortex"];
    fx.particle_systems.push(ParticleSystemConfig {
        id: format!("halluc_ps_{}", c.seed),
        name: format!("{}D Quantum Swarm", dim),
        enabled: true,
        mode: (*rng.choose(&p_modes)).into(),
        count: (90 + ((c.intensity * 180.0) as usize)).clamp(60, 320),
        emission_rate: spd_int,
        lifetime: 1.0,
        velocity: [0.0, 0.0, 0.05 * c.intensity],
        size: 0.007 + 0.004 * c.intensity,
        size_variation: 0.45 + 0.35 * c.chaos,
        rotation_deg: 0.0,
        angular_velocity: 180.0,
        gravity: 0.0,
        attract_force: 0.18,
        repel_force: 0.10 * c.chaos,
        turbulence: 0.18 + 0.35 * c.chaos,
        trail_length: if c.intensity > 0.5 { 3 } else { 1 },
        color1: col1.into(),
        color2: col2.into(),
        opacity: 0.9,
        anim_delay: 0.0,
        seed: c.seed.wrapping_add(73),
        sync_with_delay: true,
    });

    // 3. Sacred Geometry + Dynamic UV Material
    let sacred_pool = [
        "flower_of_life", "metatrons_cube", "sri_yantra", "vesica_piscis",
        "fibonacci_spiral", "golden_ratio", "platonic_solids", "torus_geometry",
        "mandala_radial", "penrose_tiling", "recursive_tessellation", "fractal_geometry",
        "lsystem_branch",
    ];
    let pat1 = *rng.choose(&sacred_pool);
    let pat2 = *rng.choose(&["voronoi_cells", "plasma_flow", "contour_lines", "chromatic_wave", "hex_lattice"]);
    let uv_projs = ["triplanar", "polar", "radial", "fractal_uv", "spherical", "cylindrical"];
    let mut dm = DynamicMaterialConfig {
        enabled: true,
        preset_name: format!("{}D Sacred {}", dim, pal_name),
        target_part: "all".into(),
        seamless: c.seamless,
        speed: spd_int,
        base_metallic: 0.72,
        base_roughness: 0.18,
        base_clearcoat: 0.65,
        base_emission: 1.15 + 0.45 * c.intensity,
        displacement_strength: if archetype == "biomorphic" { 0.008 * c.intensity } else { 0.0 },
        uv: UvMappingConfig {
            projection: (*rng.choose(&uv_projs)).into(),
            uv_space: "part_local".into(),
            tile_mode: "repeat".into(),
            scale: [2.0 + 1.5 * c.intensity, 2.0 + 1.5 * c.intensity],
            scroll: [0.0, 0.0],
            rotation_deg: (rng.range(0.0, 90.0)).round(),
            rot_speed: if c.intensity > 0.5 { 1.0 } else { 0.0 },
            distortion_amp: 0.06 + 0.25 * c.chaos,
            distortion_freq: 2.5 + 2.5 * c.chaos,
            distortion_speed: spd_int,
            symmetry: (4 + (dim as usize % 9) * 2).clamp(4, 16) as f64,
            recursion_depth: (2 + (dim as usize / 3)).clamp(2, 5),
            line_thickness: 0.065,
            ..Default::default()
        },
        layers: vec![
            MaterialLayer {
                name: "Sacred Primary".into(),
                enabled: true,
                pattern: pat1.into(),
                blend_mode: "normal".into(),
                opacity: 1.0,
                color1: col1.into(),
                color2: col2.into(),
                scale: 1.4,
                speed: spd_int,
                emission_boost: 1.35,
                ..Default::default()
            },
            MaterialLayer {
                name: "Harmonic Overlay".into(),
                enabled: true,
                pattern: pat2.into(),
                blend_mode: "add".into(),
                opacity: 0.45 + 0.25 * c.intensity,
                color1: col2.into(),
                color2: "#ffffff".into(),
                scale: 1.6,
                speed: spd_int,
                emission_boost: 0.85,
                ..Default::default()
            },
        ],
        keyframes: Vec::new(),
    };
    dm.enforce_seamless();

    // 4. Dynamic Lighting & Shadows
    let light_presets = ["sacred_cathedral", "crimson_vortex", "volumetric_prism", "eclipse_fresnel"];
    let mut dl = build_lighting_preset(rng.choose(&light_presets));
    dl.enabled = true;
    dl.proj_pattern = pat1.into();
    dl.proj_color = col1.into();
    dl.fresnel_color = col2.into();
    dl.volumetric_color = col2.into();
    dl.proj_speed = spd_int;
    dl.shadow_speed = spd_int;

    // 5. Timeline Rotation (strictly seamless)
    let rot_z: f64 = *rng.choose(&[180.0, 360.0, -360.0]);
    let rot_x: f64 = if c.chaos > 0.35 { *rng.choose(&[0.0, 30.0, 45.0, 60.0]) } else { 0.0 };
    let rot_y: f64 = if c.chaos > 0.55 { *rng.choose(&[0.0, 30.0, 45.0]) } else { 0.0 };
    let render_mode = if c.chaos > 0.82 {
        (*rng.choose(&["shader", "wireframe", "xray"])).to_string()
    } else {
        "shader".to_string()
    };
    let shader_style = (*rng.choose(&["iridescent", "neon_pulse", "hologram", "plasma"])).to_string();

    // 6. Generative Liquid Simulation & Cross-Geometry Morphing (seamless 1-periodic)
    let liq_modes = ["mercury", "crystal_water", "plasma_fluid", "artistic"];
    let morph_tgts = ["none", "sphere", "torus", "flower_of_life", "fibonacci_spiral", "platonic", "cellular", "fractal", "droplets"];
    let liquid_sim = crate::liquid::LiquidConfig {
        enabled: archetype == "biomorphic" || dim == 6 || dim == 9 || dim == 10 || dim == 11 || c.intensity > 0.72,
        mode: (*rng.choose(&liq_modes)).into(),
        influence: (0.28 + 0.52 * c.intensity).clamp(0.15, 0.85),
        viscosity: (0.18 + 0.55 * (1.0 - c.chaos)).clamp(0.12, 0.85),
        density: 0.9 + 0.7 * c.chaos,
        pressure: 0.15 + 0.35 * c.intensity,
        gravity: if dim >= 6 { 0.18 } else { 0.08 },
        surface_tension: 0.32 + 0.35 * (1.0 - c.chaos),
        turbulence: 0.25 + 0.55 * c.chaos,
        swirl: (rng.range(-1.2, 1.2) * (0.5 + 0.5 * c.intensity)).clamp(-1.8, 1.8),
        splash_amp: 0.12 + 0.32 * c.chaos,
        drip_amp: if archetype == "biomorphic" { 0.32 + 0.25 * c.intensity } else { 0.14 },
        speed: spd_int,
        seamless: c.seamless,
        morph_target: if c.intensity > 0.5 { (*rng.choose(&morph_tgts)).into() } else { "none".into() },
        morph_blend: (0.35 + 0.4 * c.intensity).clamp(0.2, 0.78),
        morph_animate: true,
        morph_speed: spd_int,
        refraction_ior: 1.38 + 0.25 * c.intensity,
        dispersion: 0.25 + 0.4 * c.intensity,
        caustics: 0.55 + 0.5 * c.intensity,
        fresnel_boost: 1.2,
        color1: col1.into(),
        color2: col2.into(),
        opacity: 0.9,
    };

    let title = format!("{} #{}", dim_label, c.seed % 9999);
    let summary = format!(
        "{} ({}, {} palette) · Sacred '{}' + {}D geometry + {} delay + {}× {} echo + {} liquid + {} particles",
        title,
        archetype,
        pal_name,
        pat1,
        dim,
        delay_system.mode,
        fx.echo.count,
        fx.echo.direction_mode,
        if liquid_sim.enabled { liquid_sim.mode.as_str() } else { "off" },
        fx.particle_systems[0].count
    );

    HallucinationResult {
        title,
        dimension: dim,
        dimension_label: dim_label.into(),
        archetype,
        summary,
        config: c,
        script,
        fx_stack: fx,
        delay_system,
        dynamic_material: dm,
        dynamic_lighting: dl,
        liquid_sim,
        target: "triangles".into(),
        pattern: (*rng.choose(&["planetary_counter", "alternating_mesh", "sequential_cascade"])).into(),
        motion: (*rng.choose(&["oscillate", "continuous"])).into(),
        en_x: rot_x.abs() > 0.1,
        en_y: rot_y.abs() > 0.1,
        en_z: true,
        rot_x,
        rot_y,
        rot_z,
        speed: spd_int,
        dir: if rng.f01() > 0.5 { 1.0 } else { -1.0 },
        duration_sec: *rng.choose(&[4.0, 6.0, 8.0]),
        render_mode,
        shader_style,
        color1: col1.into(),
        color2: col2.into(),
        glow: 1.45 + 0.55 * cfg.intensity,
        emission: 1.25 + 0.45 * cfg.intensity,
    }
}

/// Evolve the current Hallucinate configuration gently without completely replacing it.
pub fn mutate_hallucination(prev: &HallucinateConfig) -> HallucinationResult {
    let mut rng = Rng::new(prev.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407));
    let mut next = prev.clone();
    let m = prev.mutate_strength.clamp(0.05, 1.0);
    // Keep seed close in structure while evolving parameters
    next.seed = prev.seed.wrapping_add(1 + ((rng.next_u64() % ((m * 12.0).max(2.0) as u64))));
    next.intensity = (prev.intensity + rng.range(-0.18 * m, 0.18 * m)).clamp(0.15, 1.0);
    next.chaos = (prev.chaos + rng.range(-0.22 * m, 0.22 * m)).clamp(0.0, 1.0);
    generate_hallucination(&next)
}

/// Build a valid, watertight, editable `.bobby` scene script for any dimension 0D..=11D.
fn build_dimensional_script(
    dim: u8,
    archetype: &str,
    cfg: &HallucinateConfig,
    col1: &str,
    col2: &str,
    rng: &mut Rng,
) -> String {
    let inten = cfg.intensity;
    let chaos = cfg.chaos;
    let count = (5 + ((inten * 7.0) as usize)).clamp(4, 12);
    let r_main = 0.22 + 0.14 * inten;
    let twist_deg = (15.0 + 45.0 * chaos).round();
    let bio_r = 0.045 + 0.035 * inten;
    let sides = (3 + ((rng.next_u64() as usize) % 6)).clamp(3, 8);

    let mut s = format!(
        "// HALLUCINATE MODE — {} ({}) · Seed {}\n\
         // All parameters below are live-editable in Script Editor & Props!\n\
         let count = {}\n\
         let radius = {:.3}\n\
         let twist_deg = {:.1}\n\
         let bio_r = {:.3}\n\
         \n\
         mat primary = mat(color=\"{}\", metallic=0.82, roughness=0.18, clearcoat=0.7)\n\
         mat accent = mat(color=\"{}\", metallic=0.45, roughness=0.22, emit=\"{}\", emit_strength=1.4)\n\
         mat glass_shell = mat(color=\"#d8b4fe\", metallic=0.05, roughness=0.06, transmission=0.88, ior=1.52)\n\
         \n",
        dimension_meta(dim).0,
        archetype,
        cfg.seed,
        count,
        r_main,
        twist_deg,
        bio_r,
        col1,
        col2,
        col2,
    );

    match dim {
        0 => {
            // 0D Singularity Point Cloud
            s.push_str(&format!(
                "part singularity_core = sphere(bio_r * 1.6, segs=24) | accent\n\
                 for i in 0..count {{\n\
                   let a = i * 360 / count\n\
                   let r = radius * (0.45 + 0.45 * abs(sin(deg(a * 2))))\n\
                   part monad = sphere(bio_r * 0.42, segs=16) | move(r * cos(deg(a)), r * sin(deg(a)), 0.05 * sin(deg(a * 3))) | primary\n\
                 }}\n"
            ));
        }
        1 => {
            // 1D Harmonic Filament / String Manifold
            s.push_str(&format!(
                "for i in 0..count {{\n\
                   let a = i * 360 / count\n\
                   let z = (i - count / 2) * 0.032\n\
                   part filament = capsule(bio_r * 0.24, radius * 1.35, segs=16) | rot(90, twist_deg * i / count, a) | move(0, 0, z) | primary\n\
                 }}\n\
                 part spine = cylinder(bio_r * 0.3, radius * 1.6, segs=20) | accent\n"
            ));
        }
        2 => {
            // 2D/3D Flower of Life Sacred Manifold
            s.push_str(
                "part flower = flower_of_life(radius=radius * 1.1, rings=2, tube=bio_r * 0.25, segs=26) | primary\n\
                 part seed_core = mandala_bloom(radius=radius * 0.65, petals=8, layers=2, wave=0.35) | accent\n"
            );
        }
        3 => {
            // 3D Parametric Polytope
            s.push_str(&format!(
                "part core_poly = prism({}, radius * 0.65, radius * 0.85) | rot(twist_deg, twist_deg * 0.5, 0) | primary\n\
                 for i in 0..count {{\n\
                   let a = i * 360 / count\n\
                   part rib = box(bio_r * 1.1, radius * 0.85, bio_r * 0.7, bevel=0.004, segs=2) | rot(twist_deg * 0.5, 0, a) | move(radius * 0.6 * cos(deg(a)), radius * 0.6 * sin(deg(a)), 0) | accent\n\
                 }}\n",
                sides
            ));
        }
        4 => {
            // 4D Tesseract / Hypercube Stereographic Projection
            s.push_str(
                "part inner_cube = cube(radius * 0.65, bevel=0.008, segs=2) | rot(35, 45, 0) | accent\n\
                 part outer_ring_xy = torus(radius * 1.05, bio_r * 0.26, segs=32, tube_segs=14) | primary\n\
                 part outer_ring_xz = torus(radius * 1.05, bio_r * 0.22, segs=32, tube_segs=14) | rot(90, 0, 0) | glass_shell\n\
                 part outer_ring_yz = torus(radius * 1.05, bio_r * 0.22, segs=32, tube_segs=14) | rot(0, 90, 0) | primary\n\
                 for i in 0..8 {\n\
                   let a = i * 45\n\
                   let z = (i % 2 - 0.5) * radius * 0.9\n\
                   part hyper_node = box(bio_r * 0.9, bio_r * 0.9, bio_r * 0.9, bevel=0.005, segs=2) | rot(a, twist_deg, a) | move(radius * 0.85 * cos(deg(a)), radius * 0.85 * sin(deg(a)), z) | primary\n\
                 }\n"
            );
        }
        5 => {
            // 5D Kaluza-Klein Compactified Fiber Torus
            s.push_str(
                "part macro_torus = torus(radius * 0.95, bio_r * 0.55, segs=36, tube_segs=16) | primary\n\
                 for i in 0..count {\n\
                   let a = i * 360 / count\n\
                   part curled_fiber = torus(bio_r * 1.35, bio_r * 0.26, segs=24, tube_segs=12) | rot(90, 0, a) | move(radius * 0.95 * cos(deg(a)), radius * 0.95 * sin(deg(a)), 0) | accent\n\
                 }\n\
                 part hub = sphere(bio_r * 1.3, segs=20) | glass_shell\n"
            );
        }
        6 | 9 => {
            // 6D Calabi-Yau Biomorphic Cell / 9D Coral + Neural Web
            if dim == 6 {
                s.push_str(
                    "part bio_membrane = biomorphic_cell(radius=radius * 0.85, lobes=6, freq=4, amp=0.32, segs=40) | primary\n\
                     part inner_knot = torus_knot(p=2, q=3, major=radius * 0.45, minor=radius * 0.16, tube=bio_r * 0.28, segs=96, tube_segs=14) | accent\n"
                );
            } else {
                s.push_str(
                    "part coral_form = coral_branch(radius=radius * 1.1, depth=3, spread=35, seed=77) | primary\n\
                     part neural_halo = neural_network(radius=radius * 0.95, nodes=16, tube_r=bio_r * 0.16, seed=108) | accent\n"
                );
            }
        }
        7 | 8 => {
            // 7D G2 Metatron / 8D E8 Quasicrystal Dodecahedron
            if dim == 7 {
                s.push_str(
                    "part metatron = metatrons_cube(radius=radius * 1.05, node_r=bio_r * 0.38, strut_r=bio_r * 0.14) | primary\n\
                     part inner_ico = icosahedron(radius=radius * 0.48, subdiv=1, cage_r=bio_r * 0.15) | accent\n"
                );
            } else {
                s.push_str(
                    "part e8_dodeca = dodecahedron(radius=radius * 1.05, strut_r=bio_r * 0.18) | primary\n\
                     part fib_core = fibonacci_spiral(count=48, radius=radius * 0.72, pod_r=bio_r * 0.32, height=radius * 0.45) | accent\n"
                );
            }
        }
        10 => {
            // 10D Superstring Brane Torus Knot Sculpture
            s.push_str(
                "part string_knot = torus_knot(p=3, q=5, major=radius * 0.85, minor=radius * 0.32, tube=bio_r * 0.38, segs=128, tube_segs=16) | primary\n\
                 part vesica_frame = vesica_piscis(radius=radius * 0.72, tube=bio_r * 0.22, rings=2) | glass_shell\n\
                 part core_cell = biomorphic_cell(radius=radius * 0.36, lobes=5, freq=3, amp=0.26, segs=28) | accent\n"
            );
        }
        _ => {
            // 11D M-Theory Hyper-Membrane (Parametric + Sacred + Biomorphic Synthesis)
            s.push_str(
                "part m_nucleus = biomorphic_cell(radius=radius * 0.42, lobes=6, freq=4, amp=0.28, segs=32) | glass_shell\n\
                 part m_knot = torus_knot(p=3, q=4, major=radius * 0.78, minor=radius * 0.26, tube=bio_r * 0.32, segs=112, tube_segs=14) | primary\n\
                 part m_cage = dodecahedron(radius=radius * 1.02, strut_r=bio_r * 0.15) | accent\n\
                 part m_flower = flower_of_life(radius=radius * 0.92, rings=1, tube=bio_r * 0.18, segs=24) | primary\n"
            );
        }
    }

    s.push_str(
        "\ncamera(pos=[0.0, -0.82, 0.52], target=[0.0, 0.0, 0.0], fov=42)\n\
         light area(pos=[0.7, -0.7, 1.1], target=[0, 0, 0], size=[0.6, 0.6], power=55, color=\"#e9d5ff\")\n\
         light point(pos=[-0.6, 0.5, 0.6], power=40, radius=0.06, color=\"#ff4d6d\")\n\
         env solid(color=\"#07060a\")\n\
         render(width=800, height=800, spp=24, bounces=6, denoise=true)\n"
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::apply_fx_stack_with_delay;
    use crate::script::eval_script_at;

    #[test]
    fn hallucinate_all_0d_to_11d_generate_valid_scripts_and_seamless_loops() {
        for dim in 0u8..=11u8 {
            let cfg = HallucinateConfig {
                seed: 2026 + dim as u64 * 37,
                dim_min: dim,
                dim_max: dim,
                intensity: 0.78,
                chaos: 0.5,
                anim_speed: 1.0,
                style_bias: "auto".into(),
                mutate_strength: 0.35,
                seamless: true,
            };
            let res = generate_hallucination(&cfg);
            assert_eq!(res.dimension, dim);

            // Verify generated script parses cleanly and yields non-empty valid geometry
            let base = eval_script_at(&res.script, None, 0.0, 0, 0.0)
                .unwrap_or_else(|e| panic!("{}D script failed to parse: {}\n{}", dim, e, res.script));
            assert!(!base.parts.is_empty(), "{}D generated 0 parts", dim);

            // Verify seamless FX + Delay loop continuity (t=0.0 == t=1.0)
            let mut s0 = base.clone();
            let mut s1 = base.clone();
            apply_fx_stack_with_delay(&mut s0, &res.fx_stack, Some(&res.delay_system), 0.0);
            apply_fx_stack_with_delay(&mut s1, &res.fx_stack, Some(&res.delay_system), 1.0);
            assert_eq!(s0.parts.len(), s1.parts.len(), "{}D part count mismatch", dim);
            let mut max_err = 0.0f64;
            for (p0, p1) in s0.parts.iter().zip(s1.parts.iter()) {
                for (v0, v1) in p0.mesh.verts.iter().zip(p1.mesh.verts.iter()) {
                    max_err = max_err.max((*v1 - *v0).len());
                }
            }
            assert!(max_err < 1e-6, "{}D hallucination not seamless: err={:.8}", dim, max_err);
        }

        // Verify mutate_hallucination evolves configuration cleanly
        let base_cfg = HallucinateConfig::default();
        let mutated = mutate_hallucination(&base_cfg);
        assert_ne!(mutated.config.seed, base_cfg.seed);
        assert!(eval_script_at(&mutated.script, None, 0.0, 0, 0.0).is_ok());
    }
}
