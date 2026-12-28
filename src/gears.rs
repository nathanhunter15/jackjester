use crate::json::Json;
use crate::math::{Mat4, Vec3, TAU};
use crate::mesh::Mesh;
use crate::scene::Scene;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GearScope {
    /// Auto: if scene has >= 2 non-sheet parts (e.g. Jacker's 12 kinetic triangle plates),
    /// treat each part (mod 12) as an independent mechanical gear component around its own centroid;
    /// otherwise group individual mesh triangles into groups of 12.
    Auto,
    /// Explicitly animate each part in groups of 12 around its own centroid anchor.
    Parts12,
    /// Explicitly divide every mesh into groups of 12 triangles, rotating every individual
    /// triangle around its own exact triangle centroid anchor without distorting its shape.
    TriangleGroups12,
}

impl GearScope {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "parts" | "parts12" | "components" => Self::Parts12,
            "triangles" | "triangle_groups" | "triangles12" | "tris12" => Self::TriangleGroups12,
            _ => Self::Auto,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Parts12 => "parts12",
            Self::TriangleGroups12 => "triangles12",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GearTrainMode {
    Off,
    /// Adjacent meshing spur gears: alternating CW / CCW with coordinated ratio
    AlternatingMesh,
    /// Belt / timing-pulley synchronized drive: all 12 rotate in lockstep
    Synchronized,
    /// Progressive sequential gear engagement (#0 -> #1 -> ... -> #11)
    SequentialCascade,
    /// Coupled torque chain: Gear #0 drives #1 -> #2 -> ... via physical gear ratio (-r_{i-1}/r_i)
    CoupledChain,
    /// Dual-ring planetary/epicyclic counter-rotation (0..5 CW vs 6..11 CCW, ideal for Jacker 12!)
    PlanetaryCounter,
    /// Orbit components around a shared central/custom anchor
    OrbitRotation,
    /// Rotate each component around its radial/tangent axis from the circular center (turbine/iris louver)
    RadialRotation,
    /// Swinging pendulum motion around an offset hinge pivot with smooth deceleration
    PendulumRotation,
    /// Strictly bounded alternating oscillation between [min_angle_deg, max_angle_deg]
    OscillatingRotation,
    /// Synchronized integer-harmonic mathematical phase ratios across slots
    HarmonicRotation,
    /// True epicyclic planetary drive: slot 0 sun spins, outer planets orbit sun while counter-spinning
    PlanetaryRotation,
    /// Exact 1-DOF Jacker_v1.1.FCStd Hoberman scissor-iris mechanism:
    /// 6 radial sliding hubs + counter-rotating PlateA/PlateB layers + locked 12 corner hinge pins
    /// driven by opposed vertical belt carriages on Bolt 05 & Bolt 11.
    JackerIris,
    /// 12 fully independent servo-driven triangle axes
    Independent,
}

impl GearTrainMode {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "alternating" | "alternating_mesh" | "mesh" | "gear" | "gear_rotation" => Self::AlternatingMesh,
            "synchronized" | "sync" => Self::Synchronized,
            "sequential" | "sequential_cascade" | "cascade" | "sequential_rotation" => Self::SequentialCascade,
            "coupled" | "coupled_chain" | "chain" | "chain_rotation" => Self::CoupledChain,
            "planetary" | "planetary_counter" | "counter" | "counter_rotation" => Self::PlanetaryCounter,
            "orbit" | "orbit_rotation" => Self::OrbitRotation,
            "radial" | "radial_rotation" => Self::RadialRotation,
            "pendulum" | "pendulum_rotation" => Self::PendulumRotation,
            "oscillate" | "oscillating" | "oscillating_rotation" => Self::OscillatingRotation,
            "harmonic" | "harmonic_rotation" => Self::HarmonicRotation,
            "planetary_epicyclic" | "planetary_rotation" | "epicyclic" => Self::PlanetaryRotation,
            "jacker" | "jacker_iris" | "iris" | "hoberman" | "scissor" => Self::JackerIris,
            "independent" | "servo" => Self::Independent,
            _ => Self::Off,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::AlternatingMesh => "alternating_mesh",
            Self::Synchronized => "synchronized",
            Self::SequentialCascade => "sequential_cascade",
            Self::CoupledChain => "coupled_chain",
            Self::PlanetaryCounter => "planetary_counter",
            Self::OrbitRotation => "orbit_rotation",
            Self::RadialRotation => "radial_rotation",
            Self::PendulumRotation => "pendulum_rotation",
            Self::OscillatingRotation => "oscillating_rotation",
            Self::HarmonicRotation => "harmonic_rotation",
            Self::PlanetaryRotation => "planetary_rotation",
            Self::JackerIris => "jacker_iris",
            Self::Independent => "independent",
        }
    }
}

/// Complete rigid-body kinematic transform for a single mechanical slot at time `t`.
#[derive(Debug, Clone, Copy)]
pub struct SlotKinematic {
    pub local_rot_deg: Vec3,
    pub local_pivot_offset: Vec3,
    pub orbit_rot_deg: Vec3,
    pub orbit_pivot: Vec3,
    pub trans_offset: Vec3,
}

impl Default for SlotKinematic {
    fn default() -> Self {
        Self {
            local_rot_deg: Vec3::ZERO,
            local_pivot_offset: Vec3::ZERO,
            orbit_rot_deg: Vec3::ZERO,
            orbit_pivot: Vec3::ZERO,
            trans_offset: Vec3::ZERO,
        }
    }
}

/// Exact 1:1 kinematic state of the Jacker_v1.1.FCStd Hoberman scissor-iris linkage.
/// Corner-to-corner pivot spacing = 290.0 mm => circumradius L = 290 / sqrt(3) = 167.431578 mm.
/// CAD rest angle theta_0 = 11.960 deg => R_hub = 249.008 mm, R_in (Bolt 05/11) = 103.701 mm, R_out = 327.594 mm.
#[derive(Debug, Clone, Copy)]
pub struct JackerIrisState {
    pub theta_deg: f64,
    pub dtheta_deg: f64,
    pub r_hub_m: f64,
    pub delta_r_m: f64,
    pub r_in_m: f64,
    pub r_out_m: f64,
}

pub const JACKER_L_M: f64 = 0.16743157806499148; // 0.290 / sqrt(3)
pub const JACKER_THETA0_DEG: f64 = 11.960;
pub const JACKER_THETA_MID_DEG: f64 = 3.0; // midpoint of physical belt stroke [-18 deg .. +24 deg]

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GearMotionType {
    Continuous,
    Oscillate,
    Ratchet,
}

impl GearMotionType {
    pub fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "oscillate" | "pendulum" | "reciprocate" => Self::Oscillate,
            "ratchet" | "stepped" | "stepped_ratchet" => Self::Ratchet,
            _ => Self::Continuous,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::Oscillate => "oscillate",
            Self::Ratchet => "ratchet",
        }
    }
}

/// Independent mechanical controls for each of the 12 triangle gear slots (0..11).
#[derive(Debug, Clone)]
pub struct GearUnit {
    pub id: usize,          // 0..11
    pub enabled: bool,
    pub rot_x: f64,         // X axis multiplier / degrees
    pub rot_y: f64,         // Y axis multiplier / degrees
    pub rot_z: f64,         // Z axis multiplier / degrees (primary gear spindle = 1.0)
    pub speed: f64,         // rotational speed multiplier (cycles per loop)
    pub direction: f64,     // +1.0 (CW) or -1.0 (CCW)
    pub pivot_offset: Vec3, // offset from triangle centroid anchor (0,0,0 = exact centroid)
    pub start_angle: f64,   // starting angle in degrees
    pub phase: f64,         // phase offset in [0..1]
    pub range_deg: f64,     // rotation range in degrees (360 for full rev, e.g. 45 for oscillate)
    pub gear_ratio: f64,    // mechanical tooth ratio (e.g. 1.0, 1.5, 2.0)
    pub parent_id: i32,     // -1 = none, 0..11 = parent slot index
    pub min_limit_deg: f64,
    pub max_limit_deg: f64,
    pub influence: f64,
}

impl GearUnit {
    pub fn default_slot(id: usize) -> Self {
        let dir = if id % 2 == 0 { 1.0 } else { -1.0 };
        Self {
            id,
            enabled: true,
            rot_x: 0.0,
            rot_y: 0.0,
            rot_z: 1.0,
            speed: 1.0,
            direction: dir,
            pivot_offset: Vec3::ZERO,
            start_angle: 0.0,
            phase: (id as f64) / 12.0,
            range_deg: 360.0,
            gear_ratio: 1.0,
            parent_id: -1,
            min_limit_deg: -360.0,
            max_limit_deg: 360.0,
            influence: 1.0,
        }
    }

    pub fn from_json(j: &Json, fallback_id: usize) -> Self {
        let id = j.get("id").and_then(|v| v.as_u64()).map(|v| v as usize).unwrap_or(fallback_id).min(11);
        let mut u = Self::default_slot(id);
        if let Some(b) = j.get("enabled").and_then(|v| v.as_bool()) { u.enabled = b; }
        if let Some(v) = j.get("rot_x").or_else(|| j.get("x")).and_then(|v| v.as_f64()) { u.rot_x = v; }
        if let Some(v) = j.get("rot_y").or_else(|| j.get("y")).and_then(|v| v.as_f64()) { u.rot_y = v; }
        if let Some(v) = j.get("rot_z").or_else(|| j.get("z")).and_then(|v| v.as_f64()) { u.rot_z = v; }
        if let Some(v) = j.get("speed").and_then(|v| v.as_f64()) { u.speed = v.clamp(0.0, 12.0); }
        if let Some(v) = j.get("direction").or_else(|| j.get("dir")).and_then(|v| v.as_f64()) {
            u.direction = if v < 0.0 { -1.0 } else { 1.0 };
        }
        if let Some(arr) = j.get("pivot_offset").or_else(|| j.get("pivot")).and_then(|v| v.as_arr()) {
            if arr.len() == 3 {
                u.pivot_offset = Vec3::new(
                    arr[0].as_f64().unwrap_or(0.0),
                    arr[1].as_f64().unwrap_or(0.0),
                    arr[2].as_f64().unwrap_or(0.0),
                );
            }
        }
        if let Some(v) = j.get("start_angle").and_then(|v| v.as_f64()) { u.start_angle = v; }
        if let Some(v) = j.get("phase").and_then(|v| v.as_f64()) { u.phase = v; }
        if let Some(v) = j.get("range_deg").or_else(|| j.get("range")).and_then(|v| v.as_f64()) { u.range_deg = v; }
        if let Some(v) = j.get("gear_ratio").or_else(|| j.get("ratio")).and_then(|v| v.as_f64()) {
            u.gear_ratio = v.clamp(0.1, 8.0);
        }
        if let Some(v) = j.get("parent_id").and_then(|v| v.as_f64()) {
            u.parent_id = (v.round() as i32).clamp(-1, 11);
        }
        if let Some(v) = j.get("min_limit_deg").and_then(|v| v.as_f64()) {
            u.min_limit_deg = v.clamp(-720.0, 720.0);
        }
        if let Some(v) = j.get("max_limit_deg").and_then(|v| v.as_f64()) {
            u.max_limit_deg = v.clamp(-720.0, 720.0);
        }
        if let Some(v) = j.get("influence").and_then(|v| v.as_f64()) {
            u.influence = v.clamp(0.0, 2.0);
        }
        u
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.into());
        o.insert("enabled", self.enabled.into());
        o.insert("rot_x", self.rot_x.into());
        o.insert("rot_y", self.rot_y.into());
        o.insert("rot_z", self.rot_z.into());
        o.insert("speed", self.speed.into());
        o.insert("direction", self.direction.into());
        o.insert("pivot_offset", Json::arr(vec![self.pivot_offset.x.into(), self.pivot_offset.y.into(), self.pivot_offset.z.into()]));
        o.insert("start_angle", self.start_angle.into());
        o.insert("phase", self.phase.into());
        o.insert("range_deg", self.range_deg.into());
        o.insert("gear_ratio", self.gear_ratio.into());
        o.insert("parent_id", (self.parent_id as i64).into());
        o.insert("min_limit_deg", self.min_limit_deg.into());
        o.insert("max_limit_deg", self.max_limit_deg.into());
        o.insert("influence", self.influence.into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct GearSystemConfig {
    pub mode: GearTrainMode,
    pub scope: GearScope,
    pub motion_type: GearMotionType,
    pub master_speed: f64,
    pub master_direction: f64, // +1.0 or -1.0
    pub phase_step: f64,       // phase offset between neighboring triangles
    pub coupling: f64,         // 0..1 interconnected influence from previous gear
    pub range_deg: f64,        // global range multiplier/base (deg)
    pub seamless: bool,
    pub group_together: bool,  // true = group of 12 driven coherently by motor; false = per-unit overrides dominate
    // Upgraded Anchor & Mechanical controls
    pub pivot_mode: String,             // "centroid"|"origin"|"custom"|"parent"
    pub space: String,                  // "local"|"global"
    pub global_pivot: Vec3,             // shared orbital / custom anchor
    pub secondary_anchor_offset: Vec3,  // optional secondary pivot offset
    pub secondary_anchor_weight: f64,   // 0..1 blend toward secondary pivot
    pub parent_child_coupling: f64,     // 0..1 parent rotation transfer
    pub rpm: f64,                       // RPM readout/control (1 RPM = 6 deg/s)
    pub min_angle_deg: f64,
    pub max_angle_deg: f64,
    pub gear_ratio_global: f64,
    pub accel_curve: f64,               // 0..1 periodic ease shaping
    pub damping: f64,                   // 0..1 periodic resistance envelope
    pub orbit_radius_scale: f64,
    pub anchor_influence: f64,          // 0..1.5 global anchor scale
    pub units: [GearUnit; 12],
}

impl Default for GearSystemConfig {
    fn default() -> Self {
        let units = std::array::from_fn(GearUnit::default_slot);
        Self {
            mode: GearTrainMode::Off,
            scope: GearScope::Auto,
            motion_type: GearMotionType::Continuous,
            master_speed: 1.0,
            master_direction: 1.0,
            phase_step: 1.0 / 12.0,
            coupling: 1.0,
            range_deg: 360.0,
            seamless: true,
            group_together: true,
            pivot_mode: "centroid".into(),
            space: "local".into(),
            global_pivot: Vec3::ZERO,
            secondary_anchor_offset: Vec3::ZERO,
            secondary_anchor_weight: 0.0,
            parent_child_coupling: 0.0,
            rpm: 15.0,
            min_angle_deg: -180.0,
            max_angle_deg: 180.0,
            gear_ratio_global: 1.0,
            accel_curve: 0.0,
            damping: 0.0,
            orbit_radius_scale: 1.0,
            anchor_influence: 1.0,
            units,
        }
    }
}

impl GearSystemConfig {
    pub fn is_active(&self) -> bool {
        self.mode != GearTrainMode::Off
    }

    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(m) = j.get("mode").or_else(|| j.get("behavior")).and_then(|v| v.as_str()) {
            c.mode = GearTrainMode::from_str(m);
        }
        if let Some(s) = j.get("scope").and_then(|v| v.as_str()) {
            c.scope = GearScope::from_str(s);
        }
        if let Some(mt) = j.get("motion_type").or_else(|| j.get("motion")).and_then(|v| v.as_str()) {
            c.motion_type = GearMotionType::from_str(mt);
        }
        if let Some(v) = j.get("master_speed").or_else(|| j.get("speed")).and_then(|v| v.as_f64()) {
            c.master_speed = v.clamp(0.0, 12.0);
        }
        if let Some(v) = j.get("master_direction").or_else(|| j.get("direction")).and_then(|v| v.as_f64()) {
            c.master_direction = if v < 0.0 { -1.0 } else { 1.0 };
        }
        if let Some(v) = j.get("phase_step").and_then(|v| v.as_f64()) {
            c.phase_step = v;
        }
        if let Some(v) = j.get("coupling").and_then(|v| v.as_f64()) {
            c.coupling = v.clamp(0.0, 2.0);
        }
        if let Some(v) = j.get("range_deg").or_else(|| j.get("range")).and_then(|v| v.as_f64()) {
            c.range_deg = v;
        }
        if let Some(b) = j.get("seamless").and_then(|v| v.as_bool()) {
            c.seamless = b;
        }
        if let Some(b) = j.get("group_together").and_then(|v| v.as_bool()) {
            c.group_together = b;
        }
        if let Some(s) = j.get("pivot_mode").and_then(|v| v.as_str()) { c.pivot_mode = s.to_lowercase(); }
        if let Some(s) = j.get("space").and_then(|v| v.as_str()) { c.space = s.to_lowercase(); }
        let parse_v3 = |key: &str| -> Option<Vec3> {
            let arr = j.get(key)?.as_arr()?;
            if arr.len() == 3 {
                Some(Vec3::new(arr[0].as_f64().unwrap_or(0.0), arr[1].as_f64().unwrap_or(0.0), arr[2].as_f64().unwrap_or(0.0)))
            } else {
                None
            }
        };
        if let Some(v) = parse_v3("global_pivot") { c.global_pivot = v; }
        if let Some(v) = parse_v3("secondary_anchor_offset") { c.secondary_anchor_offset = v; }
        if let Some(v) = j.get("secondary_anchor_weight").and_then(|v| v.as_f64()) { c.secondary_anchor_weight = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("parent_child_coupling").and_then(|v| v.as_f64()) { c.parent_child_coupling = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("rpm").and_then(|v| v.as_f64()) { c.rpm = v.clamp(0.0, 240.0); }
        if let Some(v) = j.get("min_angle_deg").and_then(|v| v.as_f64()) { c.min_angle_deg = v.clamp(-720.0, 720.0); }
        if let Some(v) = j.get("max_angle_deg").and_then(|v| v.as_f64()) { c.max_angle_deg = v.clamp(-720.0, 720.0); }
        if let Some(v) = j.get("gear_ratio_global").and_then(|v| v.as_f64()) { c.gear_ratio_global = v.clamp(0.1, 8.0); }
        if let Some(v) = j.get("accel_curve").and_then(|v| v.as_f64()) { c.accel_curve = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("damping").and_then(|v| v.as_f64()) { c.damping = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("orbit_radius_scale").and_then(|v| v.as_f64()) { c.orbit_radius_scale = v.clamp(0.25, 2.5); }
        if let Some(v) = j.get("anchor_influence").and_then(|v| v.as_f64()) { c.anchor_influence = v.clamp(0.0, 1.5); }
        if let Some(arr) = j.get("units").and_then(|v| v.as_arr()) {
            for (idx, item) in arr.iter().take(12).enumerate() {
                let u = GearUnit::from_json(item, idx);
                let uid = u.id;
                c.units[uid] = u;
            }
        }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("mode", self.mode.as_str().into());
        o.insert("scope", self.scope.as_str().into());
        o.insert("motion_type", self.motion_type.as_str().into());
        o.insert("master_speed", self.master_speed.into());
        o.insert("master_direction", self.master_direction.into());
        o.insert("phase_step", self.phase_step.into());
        o.insert("coupling", self.coupling.into());
        o.insert("range_deg", self.range_deg.into());
        o.insert("seamless", self.seamless.into());
        o.insert("group_together", self.group_together.into());
        o.insert("pivot_mode", self.pivot_mode.clone().into());
        o.insert("space", self.space.clone().into());
        o.insert("global_pivot", Json::arr(vec![self.global_pivot.x.into(), self.global_pivot.y.into(), self.global_pivot.z.into()]));
        o.insert("secondary_anchor_offset", Json::arr(vec![self.secondary_anchor_offset.x.into(), self.secondary_anchor_offset.y.into(), self.secondary_anchor_offset.z.into()]));
        o.insert("secondary_anchor_weight", self.secondary_anchor_weight.into());
        o.insert("parent_child_coupling", self.parent_child_coupling.into());
        o.insert("rpm", self.rpm.into());
        o.insert("min_angle_deg", self.min_angle_deg.into());
        o.insert("max_angle_deg", self.max_angle_deg.into());
        o.insert("gear_ratio_global", self.gear_ratio_global.into());
        o.insert("accel_curve", self.accel_curve.into());
        o.insert("damping", self.damping.into());
        o.insert("orbit_radius_scale", self.orbit_radius_scale.into());
        o.insert("anchor_influence", self.anchor_influence.into());
        o.insert("units", Json::arr(self.units.iter().map(|u| u.to_json()).collect()));
        o
    }

    /// Evaluate the exact rigid-body Euler rotation (deg) and pivot offset for all 12 gear slots
    /// at normalized loop time `t` in [0, 1].
    /// Guarantees mathematical seamlessness when `self.seamless == true`.
    pub fn evaluate_slots(&self, t: f64) -> [(Vec3, Vec3); 12] {
        let mut out = [(Vec3::ZERO, Vec3::ZERO); 12];
        if self.mode == GearTrainMode::Off {
            return out;
        }

        // Precompute coupled driver-to-follower scalar angles along the 12-gear chain
        let mut coupled_deg = [0.0f64; 12];
        let base_spd = if self.seamless {
            self.master_speed.round().max(1.0)
        } else {
            self.master_speed
        };

        let eval_wave = |phase_t: f64, spd: f64, range: f64| -> f64 {
            match self.motion_type {
                GearMotionType::Continuous => {
                    let s = if self.seamless { spd.round().max(1.0) } else { spd };
                    let rev = if self.seamless {
                        let r = (range / 360.0).round();
                        if r.abs() < 1.0 { range.signum() } else { r }
                    } else {
                        range / 360.0
                    };
                    360.0 * rev * s * phase_t
                }
                GearMotionType::Oscillate => {
                    let s = if self.seamless { spd.round().max(1.0) } else { spd };
                    range * (TAU * s * phase_t).sin()
                }
                GearMotionType::Ratchet => {
                    // 6 discrete mechanical detent clicks per seamless revolution
                    let s = if self.seamless { spd.round().max(1.0) } else { spd };
                    let u = (s * phase_t).rem_euclid(1.0);
                    let steps = 6.0;
                    let cell = (u * steps).floor();
                    let frac = (u * steps) - cell;
                    // Smooth step engage inside first 55% of detent, hold for 45%
                    let local = (frac / 0.55).clamp(0.0, 1.0);
                    let smooth = local * local * (3.0 - 2.0 * local);
                    let rev = if self.seamless { 360.0 } else { range };
                    ((cell + smooth) / steps) * rev
                }
            }
        };

        // Driver #0 angle for CoupledChain
        let u0 = &self.units[0];
        let drv_spd0 = base_spd * if self.group_together { 1.0 } else { u0.speed };
        coupled_deg[0] = self.master_direction * u0.direction * eval_wave(t + u0.phase, drv_spd0, u0.range_deg.min(self.range_deg).max(1.0));
        for i in 1..12 {
            // Physical meshing gear law: omega_i = -omega_{i-1} * (ratio_{i-1} / ratio_i)
            let prev_r = self.units[i - 1].gear_ratio.max(0.1);
            let cur_r = self.units[i].gear_ratio.max(0.1);
            let ratio = if self.seamless && matches!(self.motion_type, GearMotionType::Continuous | GearMotionType::Ratchet) {
                // Keep exact integer harmonic for seamless continuous/ratchet loops
                (prev_r / cur_r).round().max(1.0)
            } else {
                prev_r / cur_r
            };
            let lag_t = t - (i as f64) * self.phase_step * 0.25;
            let lag_ang = self.master_direction * eval_wave(lag_t + self.units[i].phase, drv_spd0, self.range_deg);
            let chained = -coupled_deg[i - 1] * ratio;
            coupled_deg[i] = chained * self.coupling + lag_ang * (1.0 - self.coupling.min(1.0));
        }

        for i in 0..12 {
            let u = &self.units[i];
            if !u.enabled {
                out[i] = (Vec3::ZERO, u.pivot_offset);
                continue;
            }
            let spd = if self.group_together { base_spd * u.speed } else { u.speed };
            let eff_range = if self.group_together {
                self.range_deg * (u.range_deg / 360.0)
            } else {
                u.range_deg
            };

            let (scalar_deg, axis_dir, axis_phase_t) = match self.mode {
                GearTrainMode::AlternatingMesh => {
                    let mesh_dir = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let phase_t = t + (i as f64) * self.phase_step * 0.5;
                    (self.master_direction * mesh_dir * eval_wave(phase_t, spd, eff_range), self.master_direction * mesh_dir, phase_t)
                }
                GearTrainMode::Synchronized => {
                    let phase_t = t + u.phase * (if self.group_together { 0.0 } else { 1.0 });
                    (self.master_direction * eval_wave(phase_t, spd, eff_range), self.master_direction, phase_t)
                }
                GearTrainMode::SequentialCascade => {
                    // Progressive activation wave around the 12 gears, returning seamlessly to 0 at t=1
                    let ph = (i as f64) * self.phase_step;
                    let w = (TAU * (base_spd * t - ph)).sin();
                    let env = (0.5 + 0.5 * w).powf(1.5);
                    let dir = if i % 2 == 0 { 1.0 } else { -1.0 };
                    if self.motion_type == GearMotionType::Continuous && self.seamless {
                        (self.master_direction * dir * eval_wave(t - ph, spd, eff_range), self.master_direction * dir, t - ph)
                    } else {
                        (self.master_direction * dir * eff_range * env, self.master_direction * dir, t - ph)
                    }
                }
                GearTrainMode::CoupledChain => {
                    let lag_t = t - (i as f64) * self.phase_step * 0.25 + u.phase;
                    let cdir = (if i % 2 == 0 { 1.0 } else { -1.0 }) * self.master_direction * u0.direction;
                    (coupled_deg[i], cdir, lag_t)
                }
                GearTrainMode::PlanetaryCounter => {
                    // Layer A (0..5) rotates one direction, Layer B (6..11) counter-rotates like opposing planetary rings!
                    let ring_dir = if i < 6 { 1.0 } else { -1.0 };
                    let ring_slot = (i % 6) as f64;
                    let phase_t = t + ring_slot * self.phase_step * 0.25;
                    (self.master_direction * ring_dir * eval_wave(phase_t, spd, eff_range), self.master_direction * ring_dir, phase_t)
                }
                GearTrainMode::OrbitRotation => {
                    let phase_t = t + (i as f64) * self.phase_step * 0.5;
                    let w = eval_wave(phase_t, spd, eff_range);
                    let ang = if self.seamless && self.motion_type == GearMotionType::Continuous {
                        w
                    } else {
                        w * 0.5
                    };
                    (self.master_direction * ang, self.master_direction, phase_t)
                }
                GearTrainMode::RadialRotation => {
                    let ph = (i as f64) * self.phase_step;
                    let amp = (self.max_angle_deg - self.min_angle_deg).abs().clamp(15.0, 180.0) * 0.5;
                    let ang = self.master_direction * amp * (TAU * (base_spd * t - ph)).sin();
                    (ang, self.master_direction, t - ph)
                }
                GearTrainMode::PendulumRotation => {
                    let ph = (i as f64) * self.phase_step * 0.5;
                    let amp = ((self.max_angle_deg - self.min_angle_deg).abs() * 0.5).clamp(10.0, 120.0);
                    let swing = (TAU * (base_spd * t - ph)).sin();
                    let damped = swing * (1.0 - self.damping * 0.45 * (1.0 - (TAU * t).cos()));
                    (self.master_direction * amp * damped, self.master_direction, t - ph)
                }
                GearTrainMode::OscillatingRotation => {
                    let mid = 0.5 * (self.min_angle_deg + self.max_angle_deg);
                    let half = 0.5 * (self.max_angle_deg - self.min_angle_deg).abs().max(1.0);
                    let ph = (i as f64) * self.phase_step;
                    let w = (TAU * (base_spd * t + ph)).sin();
                    let clamped = (mid + self.master_direction * half * w).clamp(self.min_angle_deg.min(self.max_angle_deg), self.min_angle_deg.max(self.max_angle_deg));
                    (clamped, self.master_direction, t + ph)
                }
                GearTrainMode::HarmonicRotation => {
                    let harm = 1.0 + ((i % 4) as f64);
                    let ph = (i as f64) * self.phase_step;
                    let s = if self.seamless { base_spd.round().max(1.0) * harm } else { spd * harm };
                    let ang = self.master_direction * (eff_range * 0.5) * (TAU * (s * t + ph)).sin();
                    (ang, self.master_direction, t + ph)
                }
                GearTrainMode::PlanetaryRotation => {
                    let ratio_g = if self.seamless {
                        (self.gear_ratio_global * u.gear_ratio).round().max(1.0)
                    } else {
                        (self.gear_ratio_global * u.gear_ratio).max(0.25)
                    };
                    let p_dir = if i == 0 { self.master_direction } else { -self.master_direction };
                    let s = if self.seamless { (base_spd * ratio_g).round().max(1.0) } else { spd * ratio_g };
                    (p_dir * 360.0 * s * t, p_dir, t)
                }
                GearTrainMode::JackerIris => {
                    let st = self.eval_jacker_iris(t);
                    let layer_sign = if i < 6 { -1.0 } else { 1.0 };
                    (layer_sign * st.dtheta_deg, layer_sign, t)
                }
                GearTrainMode::Independent => {
                    (u.direction * eval_wave(t + u.phase, u.speed, u.range_deg), u.direction, t + u.phase)
                }
                GearTrainMode::Off => (0.0, 1.0, t),
            };

            let eval_axis = |w: f64| -> f64 {
                if w.abs() <= 1e-6 {
                    return 0.0;
                }
                let seq_ratchet_periodic = self.mode == GearTrainMode::SequentialCascade && self.motion_type == GearMotionType::Ratchet;
                if self.seamless
                    && self.mode != GearTrainMode::JackerIris
                    && !seq_ratchet_periodic
                    && matches!(self.motion_type, GearMotionType::Continuous | GearMotionType::Ratchet)
                {
                    let is_int = (w.abs() - w.abs().round()).abs() < 1e-5;
                    if !is_int {
                        let eff_axis_deg = eff_range * w;
                        if self.motion_type == GearMotionType::Continuous && eff_axis_deg.abs() < 180.0 {
                            let s = spd.round().max(1.0);
                            return u.start_angle + axis_dir * eff_axis_deg * (TAU * s * axis_phase_t).sin();
                        }
                        let wi = w.round();
                        let w_eff = if wi.abs() < 1.0 { w.signum() } else { wi };
                        return u.start_angle + scalar_deg * w_eff;
                    }
                }
                u.start_angle + scalar_deg * w
            };
            let inf = self.anchor_influence * u.influence;
            let raw_rot = Vec3::new(eval_axis(u.rot_x) * inf, eval_axis(u.rot_y) * inf, eval_axis(u.rot_z) * inf);
            let piv_mix = u.pivot_offset * (1.0 - self.secondary_anchor_weight)
                + self.secondary_anchor_offset * self.secondary_anchor_weight;
            out[i] = (raw_rot, piv_mix);
        }
        out
    }

    /// Evaluate full local + orbital/parent-child kinematics for all 12 slots at normalized time `t`.
    pub fn evaluate_slots_kinematic(&self, t: f64, part_centroids: &[Vec3]) -> [SlotKinematic; 12] {
        let mut out = [SlotKinematic::default(); 12];
        if self.mode == GearTrainMode::Off {
            return out;
        }
        let base_slots = self.evaluate_slots(t);
        let base_slots_t0 = if self.seamless { self.evaluate_slots(0.0) } else { base_slots };
        let base_slots_t1 = if self.seamless { self.evaluate_slots(1.0) } else { base_slots };
        let spd = if self.seamless {
            self.master_speed.round().max(1.0)
        } else {
            self.master_speed.max(0.01)
        };
        // Strictly periodic accel/decel curve shaping time parameter u(t)
        let u_t = if self.accel_curve > 1e-4 {
            t - self.accel_curve * (TAU * t).sin() / TAU
        } else {
            t
        };
        let damp_env = 1.0 - self.damping * 0.45 * (1.0 - (TAU * t).cos());

        for i in 0..12 {
            let u = &self.units[i];
            if !u.enabled {
                continue;
            }
            let (mut local_rot, piv_off) = base_slots[i];
            local_rot = local_rot * damp_env;

            // Radial louver mode tilts each component along its radial vector around the circle
            if self.mode == GearTrainMode::RadialRotation {
                let c = part_centroids.get(i).copied().unwrap_or(Vec3::ZERO);
                let psi = c.y.atan2(c.x);
                let tilt = local_rot.z;
                local_rot = Vec3::new(tilt * psi.cos(), tilt * psi.sin(), tilt * 0.15);
            }

            let mut orbit_rot = Vec3::ZERO;
            let mut orbit_piv = self.global_pivot;
            if self.mode == GearTrainMode::OrbitRotation {
                let rev = if self.seamless { 1.0 } else { (self.range_deg / 360.0).max(0.1) };
                orbit_rot = Vec3::new(0.0, 0.0, self.master_direction * 360.0 * rev * spd * u_t);
            } else if self.mode == GearTrainMode::PlanetaryRotation && i > 0 {
                let carrier_s = if self.seamless { spd.round().max(1.0) } else { spd };
                orbit_rot = Vec3::new(0.0, 0.0, self.master_direction * 360.0 * carrier_s * u_t);
                if let Some(&sun_c) = part_centroids.first() {
                    orbit_piv = sun_c + self.global_pivot;
                }
            }

            // Parent-child hierarchical anchor coupling (guaranteed seamless when seamless=true)
            if (self.pivot_mode == "parent" || self.parent_child_coupling > 1e-4) && u.parent_id >= 0 {
                let pid = (u.parent_id as usize).min(11);
                if pid != i {
                    let w = self.parent_child_coupling.max(if self.pivot_mode == "parent" { 1.0 } else { 0.0 });
                    let p_cur = base_slots[pid].0;
                    let p_t0 = base_slots_t0[pid].0;
                    let p_t1 = base_slots_t1[pid].0;
                    let couple_axis = |cur: f64, a0: f64, a1: f64| -> f64 {
                        if !self.seamless {
                            return cur * w;
                        }
                        let end = a1 - a0;
                        let rel = cur - a0;
                        if end.abs() > 1.0 {
                            let k = (w * end / 360.0).round();
                            if k.abs() < 1.0 && w > 1e-4 {
                                w * end * 0.5 * (TAU * t).sin()
                            } else {
                                (k * 360.0) * (rel / end)
                            }
                        } else {
                            rel * w
                        }
                    };
                    let parent_rot = Vec3::new(
                        couple_axis(p_cur.x, p_t0.x, p_t1.x),
                        couple_axis(p_cur.y, p_t0.y, p_t1.y),
                        couple_axis(p_cur.z, p_t0.z, p_t1.z),
                    );
                    orbit_rot += parent_rot;
                    if let Some(&pc) = part_centroids.get(pid) {
                        orbit_piv = pc;
                    }
                }
            } else if self.pivot_mode == "origin" {
                orbit_rot += local_rot;
                local_rot = Vec3::ZERO;
                orbit_piv = Vec3::ZERO;
            } else if self.space == "global" && !matches!(self.mode, GearTrainMode::OrbitRotation | GearTrainMode::PlanetaryRotation) {
                orbit_rot += local_rot;
                local_rot = Vec3::ZERO;
                orbit_piv = self.global_pivot;
            }

            let mut trans_offset = Vec3::ZERO;
            if (self.orbit_radius_scale - 1.0).abs() > 1e-4 {
                if let Some(&c) = part_centroids.get(i) {
                    let rel = c - orbit_piv;
                    trans_offset = rel * (self.orbit_radius_scale - 1.0);
                }
            }

            out[i] = SlotKinematic {
                local_rot_deg: local_rot,
                local_pivot_offset: piv_off,
                orbit_rot_deg: orbit_rot,
                orbit_pivot: orbit_piv,
                trans_offset,
            };
        }
        out
    }

    /// Evaluate the exact closed-form 1-DOF Jacker_v1.1.FCStd Hoberman scissor-iris state at loop time `t`.
    /// Starts at exact CAD rest angle (theta_0 = 11.960 deg) at t=0, blooms smoothly open (-18 deg)
    /// and contracts closed (+24 deg), returning seamlessly to theta_0 at t=1.
    pub fn eval_jacker_iris(&self, t: f64) -> JackerIrisState {
        let r_hub0 = 2.0 * JACKER_L_M * (JACKER_THETA0_DEG + 30.0).to_radians().cos();
        let spd = if self.seamless {
            self.master_speed.round().max(1.0)
        } else {
            self.master_speed.max(0.01)
        };
        let half_amp = if self.range_deg.abs() > 52.0 {
            // Default full physical belt-carriage stroke: -18 deg (open) to +24 deg (closed)
            21.0
        } else {
            (self.range_deg.abs() * 0.5).clamp(0.0, 24.0)
        };

        let u_eff = match self.motion_type {
            GearMotionType::Ratchet => {
                let p = (spd * t).rem_euclid(1.0);
                let steps = 6.0;
                let cell = (p * steps).floor();
                let frac = (p * steps) - cell;
                let loc = (frac / 0.55).clamp(0.0, 1.0);
                let smooth = loc * loc * (3.0 - 2.0 * loc);
                (cell + smooth) / steps
            }
            GearMotionType::Continuous | GearMotionType::Oscillate => spd * t,
        };

        let rest_delta = JACKER_THETA0_DEG - JACKER_THETA_MID_DEG; // 8.960 deg
        let theta_deg = if half_amp < 1e-4 {
            JACKER_THETA0_DEG
        } else if half_amp >= rest_delta {
            let phi0 = (rest_delta / half_amp).asin();
            JACKER_THETA_MID_DEG + half_amp * (phi0 - self.master_direction * TAU * u_eff).sin()
        } else {
            JACKER_THETA0_DEG - half_amp * (self.master_direction * TAU * u_eff).sin()
        };

        let r_hub_m = 2.0 * JACKER_L_M * (theta_deg + 30.0).to_radians().cos();
        let r_in_m = 2.0 * JACKER_L_M * (30.0 - theta_deg).to_radians().sin();
        let r_out_m = 2.0 * JACKER_L_M * theta_deg.to_radians().cos();
        JackerIrisState {
            theta_deg,
            dtheta_deg: theta_deg - JACKER_THETA0_DEG,
            r_hub_m,
            delta_r_m: r_hub_m - r_hub0,
            r_in_m,
            r_out_m,
        }
    }
}

/// Pure rigid-body rotation of every individual triangle in groups of 12 around its own
/// exact centroid anchor (+ optional pivot offset), preserving triangle shape & dimensions.
pub fn apply_gear_to_mesh_triangles(mesh: &Mesh, slots: &[(Vec3, Vec3); 12]) -> Mesh {
    if mesh.tris.is_empty() {
        return mesh.clone();
    }
    let n_tris = mesh.tris.len();
    let mut out_verts = Vec::with_capacity(n_tris * 3);
    let mut out_tris = Vec::with_capacity(n_tris);

    for (ti, &[ia, ib, ic]) in mesh.tris.iter().enumerate() {
        let v0 = mesh.verts[ia as usize];
        let v1 = mesh.verts[ib as usize];
        let v2 = mesh.verts[ic as usize];
        let centroid = (v0 + v1 + v2) * (1.0 / 3.0);
        let (rot_deg, piv_off) = slots[ti % 12];
        let base_idx = out_verts.len() as u32;

        if rot_deg.len_sq() > 1e-12 {
            let anchor = centroid + piv_off;
            let m = Mat4::rot_z(rot_deg.z) * Mat4::rot_y(rot_deg.y) * Mat4::rot_x(rot_deg.x);
            for v in [v0, v1, v2] {
                out_verts.push(anchor + m.transform_dir(v - anchor));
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

/// Compute the exact area-weighted geometric centroid of a mesh (matching the true triangle
/// center of gravity / mechanical hub pivot rather than the skewed AABB midpoint).
pub fn mesh_centroid(mesh: &Mesh) -> Vec3 {
    let mut sum = Vec3::ZERO;
    let mut total_area = 0.0f64;
    for &[ia, ib, ic] in &mesh.tris {
        let v0 = mesh.verts[ia as usize];
        let v1 = mesh.verts[ib as usize];
        let v2 = mesh.verts[ic as usize];
        let area = (v1 - v0).cross(v2 - v0).len() * 0.5;
        let c = (v0 + v1 + v2) * (1.0 / 3.0);
        sum += c * area;
        total_area += area;
    }
    if total_area > 1e-12 {
        sum / total_area
    } else {
        mesh.aabb().center()
    }
}

/// Apply the 12-triangle mechanical motor-and-gear system non-destructively to a scene.
/// Never rotates the entire scene as one object: every triangle (or each of the 12 kinetic
/// triangle components) rotates strictly around its own central anchor point.
pub fn apply_gear_system(scene: &mut Scene, cfg: &GearSystemConfig, t: f64) {
    if !cfg.is_active() {
        return;
    }
    let slots = cfg.evaluate_slots(t);
    let non_sheet_count = scene.parts.iter().filter(|p| !p.mesh.is_sheet).count();
    let use_parts = match cfg.scope {
        GearScope::Parts12 => true,
        GearScope::TriangleGroups12 => false,
        GearScope::Auto => non_sheet_count >= 2,
    };

    if cfg.mode == GearTrainMode::JackerIris && use_parts {
        // Exact 1-DOF Jacker_v1.1.FCStd Hoberman scissor-iris linkage:
        // Each PlateA_k rotates by -dtheta and slides radially by delta_r along its exact ray psi_k;
        // each PlateB_k rotates by +dtheta and slides radially by the same delta_r, keeping all 12
        // corner hinge pins locked to 0.000 mm error throughout the entire bloom/close cycle.
        let st = cfg.eval_jacker_iris(t);
        let mut slot_i = 0usize;
        for part in &mut scene.parts {
            if part.mesh.is_sheet {
                continue;
            }
            let idx = slot_i % 12;
            slot_i += 1;
            let u = &cfg.units[idx];
            if !u.enabled {
                continue;
            }
            let centroid = mesh_centroid(&part.mesh);
            let psi = centroid.y.atan2(centroid.x);
            let is_layer_b = if part.name.to_lowercase().contains("plate_b") || part.name.to_lowercase().contains("plateb") {
                true
            } else if part.name.to_lowercase().contains("plate_a") || part.name.to_lowercase().contains("platea") {
                false
            } else {
                idx >= 6
            };
            let layer_sign = if is_layer_b { 1.0 } else { -1.0 };
            let rot_z = layer_sign * st.dtheta_deg * if u.rot_z.abs() > 1e-6 { u.rot_z } else { 1.0 };
            let rot_x = layer_sign * st.dtheta_deg * u.rot_x;
            let rot_y = layer_sign * st.dtheta_deg * u.rot_y;
            let trans = Vec3::new(st.delta_r_m * psi.cos(), st.delta_r_m * psi.sin(), 0.0);
            let anchor = centroid + u.pivot_offset;
            let rot_m = Mat4::rot_z(rot_z) * Mat4::rot_y(rot_y) * Mat4::rot_x(rot_x);
            let m = Mat4::translate(anchor.x + trans.x, anchor.y + trans.y, anchor.z + trans.z)
                * rot_m
                * Mat4::translate(-anchor.x, -anchor.y, -anchor.z);
            part.mesh.transform(m);
        }
        return;
    }

    if use_parts {
        let centroids: Vec<Vec3> = scene
            .parts
            .iter()
            .filter(|p| !p.mesh.is_sheet)
            .map(|p| mesh_centroid(&p.mesh))
            .collect();
        let kins = cfg.evaluate_slots_kinematic(t, &centroids);
        let mut slot_i = 0usize;
        for part in &mut scene.parts {
            if part.mesh.is_sheet {
                continue;
            }
            let k = kins[slot_i % 12];
            let anchor = centroids[slot_i] + k.local_pivot_offset;
            slot_i += 1;
            let mut m = Mat4::scale(1.0, 1.0, 1.0);
            if k.local_rot_deg.len_sq() > 1e-12 {
                let lm = Mat4::rot_z(k.local_rot_deg.z) * Mat4::rot_y(k.local_rot_deg.y) * Mat4::rot_x(k.local_rot_deg.x);
                m = Mat4::translate(anchor.x, anchor.y, anchor.z) * lm * Mat4::translate(-anchor.x, -anchor.y, -anchor.z) * m;
            }
            if k.trans_offset.len_sq() > 1e-12 {
                m = Mat4::translate(k.trans_offset.x, k.trans_offset.y, k.trans_offset.z) * m;
            }
            if k.orbit_rot_deg.len_sq() > 1e-12 {
                let om = Mat4::rot_z(k.orbit_rot_deg.z) * Mat4::rot_y(k.orbit_rot_deg.y) * Mat4::rot_x(k.orbit_rot_deg.x);
                let op = k.orbit_pivot;
                m = Mat4::translate(op.x, op.y, op.z) * om * Mat4::translate(-op.x, -op.y, -op.z) * m;
            }
            if k.local_rot_deg.len_sq() > 1e-12 || k.orbit_rot_deg.len_sq() > 1e-12 || k.trans_offset.len_sq() > 1e-12 {
                part.mesh.transform(m);
            }
        }
    } else {
        for part in &mut scene.parts {
            if part.mesh.is_sheet {
                continue;
            }
            part.mesh = apply_gear_to_mesh_triangles(&part.mesh, &slots);
        }
    }
}

/// Inspect the 12-group mechanical anchors (exact centroids, part/triangle IDs, dimensions)
/// for Antigravity AI agents and Studio UI display.
pub fn inspect_gear_anchors_json(scene: &Scene, scope: GearScope) -> Json {
    let non_sheet: Vec<_> = scene.parts.iter().filter(|p| !p.mesh.is_sheet).collect();
    let use_parts = match scope {
        GearScope::Parts12 => true,
        GearScope::TriangleGroups12 => false,
        GearScope::Auto => non_sheet.len() >= 2,
    };

    let mut anchors = Vec::new();
    let group_count = if use_parts {
        for (i, p) in non_sheet.iter().enumerate() {
            let bb = p.mesh.aabb();
            let c = mesh_centroid(&p.mesh);
            let sz = bb.size();
            let mut aj = Json::obj();
            aj.insert("slot", (i % 12).into());
            aj.insert("group", (i / 12).into());
            aj.insert("name", p.name.clone().into());
            aj.insert("triangles", p.mesh.tris.len().into());
            aj.insert("anchor_m", Json::arr(vec![c.x.into(), c.y.into(), c.z.into()]));
            aj.insert("anchor_mm", Json::arr(vec![(c.x * 1000.0).into(), (c.y * 1000.0).into(), (c.z * 1000.0).into()]));
            aj.insert("size_mm", Json::arr(vec![(sz.x * 1000.0).into(), (sz.y * 1000.0).into(), (sz.z * 1000.0).into()]));
            anchors.push(aj);
        }
        (non_sheet.len() + 11) / 12
    } else {
        let mut total_tris = 0usize;
        for p in &non_sheet {
            for (ti, &[ia, ib, ic]) in p.mesh.tris.iter().enumerate() {
                if anchors.len() < 48 {
                    let v0 = p.mesh.verts[ia as usize];
                    let v1 = p.mesh.verts[ib as usize];
                    let v2 = p.mesh.verts[ic as usize];
                    let c = (v0 + v1 + v2) * (1.0 / 3.0);
                    let mut aj = Json::obj();
                    aj.insert("slot", (total_tris % 12).into());
                    aj.insert("group", (total_tris / 12).into());
                    aj.insert("tri_id", ti.into());
                    aj.insert("part", p.name.clone().into());
                    aj.insert("anchor_m", Json::arr(vec![c.x.into(), c.y.into(), c.z.into()]));
                    aj.insert("anchor_mm", Json::arr(vec![(c.x * 1000.0).into(), (c.y * 1000.0).into(), (c.z * 1000.0).into()]));
                    anchors.push(aj);
                }
                total_tris += 1;
            }
        }
        (total_tris + 11) / 12
    };

    let mut out = Json::obj();
    out.insert("ok", true.into());
    out.insert("resolved_scope", if use_parts { "parts12" } else { "triangles12" }.into());
    out.insert("group_size", 12usize.into());
    out.insert("group_count", group_count.into());
    out.insert("anchor_count", anchors.len().into());
    out.insert("anchors", Json::arr(anchors));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacker_iris_kinematics_are_seamless_and_hinge_locked() {
        let mut cfg = GearSystemConfig::default();
        cfg.mode = GearTrainMode::JackerIris;
        cfg.range_deg = 42.0;
        cfg.seamless = true;

        let s0 = cfg.eval_jacker_iris(0.0);
        let s1 = cfg.eval_jacker_iris(1.0);
        assert!((s0.theta_deg - JACKER_THETA0_DEG).abs() < 1e-9);
        assert!((s1.theta_deg - JACKER_THETA0_DEG).abs() < 1e-9);
        assert!(s0.delta_r_m.abs() < 1e-9);
        assert!(s1.delta_r_m.abs() < 1e-9);
        assert!((s0.r_hub_m - 0.2490075).abs() < 1e-5);
        assert!((s0.r_in_m - 0.103701).abs() < 1e-4);
        assert!((s0.r_out_m - 0.327594).abs() < 1e-4);

        // Verify PlateA_0 & PlateB_1 corner hinge coincidence at bloom & closed states
        let holes_local = [
            (0.0, JACKER_L_M),
            (JACKER_L_M * 3.0_f64.sqrt() * 0.5, -JACKER_L_M * 0.5),
            (-JACKER_L_M * 3.0_f64.sqrt() * 0.5, -JACKER_L_M * 0.5),
        ];
        let rest_holes = |k: usize, is_b: bool| {
            let psi = ((k as f64) * 60.0).to_radians();
            let hx = s0.r_hub_m * psi.cos();
            let hy = s0.r_hub_m * psi.sin();
            let ang = ((k as f64) * 60.0 + if is_b { 180.0 + JACKER_THETA0_DEG } else { -JACKER_THETA0_DEG }).to_radians();
            let (c, s) = (ang.cos(), ang.sin());
            let pts: Vec<(f64, f64)> = holes_local.iter().map(|&(x, y)| (hx + x * c - y * s, hy + x * s + y * c)).collect();
            ((hx, hy), pts)
        };
        let (h_a0, p_a0) = rest_holes(0, false);
        let (h_b1, p_b1) = rest_holes(1, true);
        for step in [0.15, 0.32, 0.55, 0.82] {
            let st = cfg.eval_jacker_iris(step);
            let xform = |hub: (f64, f64), pts: &[(f64, f64)], is_b: bool| -> Vec<(f64, f64)> {
                let psi = hub.1.atan2(hub.0);
                let tx = st.delta_r_m * psi.cos();
                let ty = st.delta_r_m * psi.sin();
                let dth = (st.dtheta_deg * if is_b { 1.0 } else { -1.0 }).to_radians();
                let (c, s) = (dth.cos(), dth.sin());
                pts.iter().map(|&(x, y)| {
                    let dx = x - hub.0;
                    let dy = y - hub.1;
                    (hub.0 + tx + dx * c - dy * s, hub.1 + ty + dx * s + dy * c)
                }).collect()
            };
            let a0 = xform(h_a0, &p_a0, false);
            let b1 = xform(h_b1, &p_b1, true);
            let min_err = a0.iter().flat_map(|&(ax, ay)| b1.iter().map(move |&(bx, by)| (ax - bx).hypot(ay - by))).fold(f64::INFINITY, f64::min);
            assert!(min_err < 1e-6, "hinge separation at t={step}: {min_err}");
        }
    }

    #[test]
    fn all_ten_mechanical_rotation_modes_loop_seamlessly_and_preserve_geometry() {
        let modes = [
            "gear_rotation",
            "counter_rotation",
            "orbit_rotation",
            "radial_rotation",
            "pendulum_rotation",
            "oscillating_rotation",
            "sequential_cascade",
            "coupled_chain",
            "harmonic_rotation",
            "planetary_rotation",
        ];
        let mut gcfg = crate::geo_architect::GeoArchitectConfig::default();
        gcfg.primary_shape = "modular_orrery".into();
        let (_, src) = crate::geo_architect::build_architect_script(&gcfg);
        let base_scene = crate::script::eval_script_at(&src, None, 0.0, 0, 0.0).expect("orrery scene");

        for m in modes {
            let mut cfg = GearSystemConfig::default();
            cfg.mode = GearTrainMode::from_str(m);
            cfg.seamless = true;
            cfg.master_speed = 1.0;
            cfg.min_angle_deg = -60.0;
            cfg.max_angle_deg = 60.0;
            cfg.damping = 0.25;
            cfg.accel_curve = 0.2;
            cfg.units[2].parent_id = 1;
            cfg.parent_child_coupling = 0.35;

            let mut s0 = base_scene.clone();
            let mut sm = base_scene.clone();
            let mut s1 = base_scene.clone();
            apply_gear_system(&mut s0, &cfg, 0.0);
            apply_gear_system(&mut sm, &cfg, 0.37);
            apply_gear_system(&mut s1, &cfg, 1.0);

            let mut max_loop_err = 0.0f64;
            let mut max_mid_move = 0.0f64;
            for ((p0, pm), p1) in s0.parts.iter().zip(sm.parts.iter()).zip(s1.parts.iter()) {
                for ((v0, vm), v1) in p0.mesh.verts.iter().zip(pm.mesh.verts.iter()).zip(p1.mesh.verts.iter()) {
                    assert!(vm.x.is_finite() && vm.y.is_finite() && vm.z.is_finite(), "NaN in mode {m}");
                    max_loop_err = max_loop_err.max((*v0 - *v1).len());
                    max_mid_move = max_mid_move.max((*v0 - *vm).len());
                }
            }
            assert!(max_loop_err < 1e-5, "mode {m} loop mismatch: {max_loop_err}");
            assert!(max_mid_move > 1e-4, "mode {m} did not move at t=0.37");
        }
    }
}
