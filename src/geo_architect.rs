use crate::fx::Rng;
use crate::json::Json;
use crate::math::{Mat4, Vec3, PI, TAU};
use crate::mesh::{ExtrudeSculptConfig, Mesh};

/// Symmetrical & asymmetrical procedural geometry controls.
#[derive(Debug, Clone)]
pub struct SymmetryConfig {
    pub mode: String, // "radial"|"circular"|"mirror_x"|"mirror_y"|"mirror_z"|"mirror_xyz"|"rotational"|"spherical"|"multi_axis"|"none"
    pub radial_count: usize,
    pub mirror_x: bool,
    pub mirror_y: bool,
    pub mirror_z: bool,
    pub keep_parts_separate: bool,
    pub asymmetry_blend: f64,      // 0.0 (pure symmetry) .. 1.0 (organic asymmetry)
    pub spacing_jitter: f64,       // 0.0..0.6
    pub scale_variation: f64,      // 0.0..0.6
    pub organic_displacement: f64, // 0.0..0.4
    pub irregular_drop: f64,       // 0.0..0.5
    pub seed: u64,
}

impl Default for SymmetryConfig {
    fn default() -> Self {
        Self {
            mode: "radial".into(),
            radial_count: 6,
            mirror_x: false,
            mirror_y: false,
            mirror_z: false,
            keep_parts_separate: true,
            asymmetry_blend: 0.0,
            spacing_jitter: 0.18,
            scale_variation: 0.22,
            organic_displacement: 0.08,
            irregular_drop: 0.0,
            seed: 42,
        }
    }
}

impl SymmetryConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(s) = j.get("mode").and_then(|v| v.as_str()) { c.mode = s.to_lowercase(); }
        if let Some(v) = j.get("radial_count").and_then(|v| v.as_u64()) { c.radial_count = (v as usize).clamp(2, 24); }
        if let Some(b) = j.get("mirror_x").and_then(|v| v.as_bool()) { c.mirror_x = b; }
        if let Some(b) = j.get("mirror_y").and_then(|v| v.as_bool()) { c.mirror_y = b; }
        if let Some(b) = j.get("mirror_z").and_then(|v| v.as_bool()) { c.mirror_z = b; }
        if let Some(b) = j.get("keep_parts_separate").and_then(|v| v.as_bool()) { c.keep_parts_separate = b; }
        if let Some(v) = j.get("asymmetry_blend").and_then(|v| v.as_f64()) { c.asymmetry_blend = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("spacing_jitter").and_then(|v| v.as_f64()) { c.spacing_jitter = v.clamp(0.0, 0.6); }
        if let Some(v) = j.get("scale_variation").and_then(|v| v.as_f64()) { c.scale_variation = v.clamp(0.0, 0.6); }
        if let Some(v) = j.get("organic_displacement").and_then(|v| v.as_f64()) {
            c.organic_displacement = v.clamp(0.0, 0.4);
        }
        if let Some(v) = j.get("irregular_drop").and_then(|v| v.as_f64()) { c.irregular_drop = v.clamp(0.0, 0.5); }
        if let Some(v) = j.get("seed").and_then(|v| v.as_u64()) { c.seed = v; }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("mode", self.mode.clone().into());
        o.insert("radial_count", self.radial_count.into());
        o.insert("mirror_x", self.mirror_x.into());
        o.insert("mirror_y", self.mirror_y.into());
        o.insert("mirror_z", self.mirror_z.into());
        o.insert("keep_parts_separate", self.keep_parts_separate.into());
        o.insert("asymmetry_blend", self.asymmetry_blend.into());
        o.insert("spacing_jitter", self.spacing_jitter.into());
        o.insert("scale_variation", self.scale_variation.into());
        o.insert("organic_displacement", self.organic_displacement.into());
        o.insert("irregular_drop", self.irregular_drop.into());
        o.insert("seed", (self.seed as i64).into());
        o
    }
}

/// Complete architectural circular geometry + extrusion + carving + symmetry config.
#[derive(Debug, Clone)]
pub struct GeoArchitectConfig {
    pub primary_shape: String,
    pub secondary_shape: String, // "none" or any library shape
    pub combine_op: String,      // "layer"|"union"|"difference"|"intersection"
    pub radius: f64,
    pub complexity: usize,       // 3..=48
    pub rings: usize,            // 1..=8
    pub extrude: ExtrudeSculptConfig,
    pub symmetry: SymmetryConfig,
}

impl Default for GeoArchitectConfig {
    fn default() -> Self {
        Self {
            primary_shape: "mandala_medallion".into(),
            secondary_shape: "none".into(),
            combine_op: "layer".into(),
            radius: 0.32,
            complexity: 12,
            rings: 3,
            extrude: ExtrudeSculptConfig::default(),
            symmetry: SymmetryConfig::default(),
        }
    }
}

impl GeoArchitectConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(s) = j.get("primary_shape").or_else(|| j.get("kind")).and_then(|v| v.as_str()) {
            c.primary_shape = s.to_lowercase();
        }
        if let Some(s) = j.get("secondary_shape").and_then(|v| v.as_str()) { c.secondary_shape = s.to_lowercase(); }
        if let Some(s) = j.get("combine_op").and_then(|v| v.as_str()) { c.combine_op = s.to_lowercase(); }
        if let Some(v) = j.get("radius").and_then(|v| v.as_f64()) { c.radius = v.clamp(0.08, 1.2); }
        if let Some(v) = j.get("complexity").and_then(|v| v.as_u64()) { c.complexity = (v as usize).clamp(3, 48); }
        if let Some(v) = j.get("rings").and_then(|v| v.as_u64()) { c.rings = (v as usize).clamp(1, 8); }
        if let Some(ej) = j.get("extrude") { c.extrude = ExtrudeSculptConfig::from_json(ej); }
        if let Some(sj) = j.get("symmetry") { c.symmetry = SymmetryConfig::from_json(sj); }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("primary_shape", self.primary_shape.clone().into());
        o.insert("secondary_shape", self.secondary_shape.clone().into());
        o.insert("combine_op", self.combine_op.clone().into());
        o.insert("radius", self.radius.into());
        o.insert("complexity", self.complexity.into());
        o.insert("rings", self.rings.into());
        o.insert("extrude", self.extrude.to_json());
        o.insert("symmetry", self.symmetry.to_json());
        o
    }
}

fn ring_loop_2d(r: f64, segs: usize) -> Vec<(f64, f64)> {
    let n = segs.clamp(8, 128);
    (0..n)
        .map(|i| {
            let a = (i as f64 / n as f64) * TAU;
            (r * a.cos(), r * a.sin())
        })
        .collect()
}

fn rose_loop_2d(r: f64, petals: usize, wave_amp: f64, segs: usize) -> Vec<(f64, f64)> {
    let n = segs.clamp(24, 160);
    let k = petals.clamp(3, 24) as f64;
    let amp = wave_amp.clamp(0.05, 0.45);
    (0..n)
        .map(|i| {
            let a = (i as f64 / n as f64) * TAU;
            let rad = r * (1.0 - amp + amp * (k * a).cos());
            (rad * a.cos(), rad * a.sin())
        })
        .collect()
}

fn vesica_loop_2d(r: f64, segs: usize) -> Vec<(f64, f64)> {
    let n = segs.clamp(20, 96);
    let half = n / 2;
    let sep = r * 0.48;
    let mut pts = Vec::with_capacity(n);
    // Right-facing arc from circle centered at (-sep, 0)
    let span = (r / r).min(1.0);
    let ang_max = (1.0 - (sep / r).powi(2)).max(0.05).sqrt().atan2(sep / r);
    let _ = span;
    for i in 0..half {
        let f = -1.0 + 2.0 * (i as f64 / half as f64);
        let a = f * ang_max;
        pts.push((-sep + r * a.cos(), r * a.sin()));
    }
    for i in 0..half {
        let f = 1.0 - 2.0 * (i as f64 / half as f64);
        let a = f * ang_max;
        pts.push((sep - r * a.cos(), r * a.sin()));
    }
    pts
}

fn strut_between(a: Vec3, b: Vec3, r: f64, segs: usize) -> Mesh {
    let d = b - a;
    let len = d.len();
    if len < 1e-6 {
        return Mesh::empty();
    }
    let mid = (a + b) * 0.5;
    let dir = d / len;
    let up = if dir.z.abs() < 0.95 { Vec3::Z } else { Vec3::X };
    let u = up.cross(dir).normalize();
    let v = dir.cross(u).normalize();
    let mut m = Mesh::make_cylinder(r, r, len, segs.max(6));
    for p in &mut m.verts {
        *p = mid + u * p.x + v * p.y + dir * p.z;
    }
    m
}

/// 1. Sculptural concentric rings with stepped elevation, bevels, and radial structural bridges.
pub fn make_concentric_rings(
    radius: f64,
    rings: usize,
    depth: f64,
    bevel: f64,
    carve_depth: f64,
    segs: usize,
) -> Mesh {
    let rad = radius.max(0.06);
    let nr = rings.clamp(2, 8);
    let d = depth.max(0.015);
    let s = segs.clamp(20, 72);
    let mut parts = Vec::new();

    for i in 0..nr {
        let f = (i as f64 + 1.0) / nr as f64;
        let r_cur = rad * (0.24 + 0.76 * f);
        let wall = (0.36 - 0.14 * f).clamp(0.14, 0.42);
        let tier_d = d * (1.18 - 0.45 * f);
        let cfg = ExtrudeSculptConfig {
            depth: tier_d,
            profile: if i % 2 == 0 { "stepped".into() } else { "crown".into() },
            layers: 2,
            inset: 0.08,
            bevel: bevel.min(tier_d * 0.35),
            bevel_segs: 2,
            bevel_style: "round".into(),
            hollow: true,
            wall_thickness: wall,
            carve_pattern: if carve_depth > 0.005 { "engraved_rings".into() } else { "none".into() },
            carve_depth,
            subdivisions: 2,
        };
        let z_off = ((nr as f64 - 1.0) * 0.5 - i as f64) * d * 0.22;
        let m = Mesh::make_sculpted_extrude(&ring_loop_2d(r_cur, s), &cfg)
            .transformed(Mat4::translate(0.0, 0.0, z_off));
        parts.push(m);
    }

    // Radial mechanical bridges connecting the tiers
    let bridge_n = 6;
    for k in 0..bridge_n {
        let a = (k as f64 / bridge_n as f64) * TAU;
        let p0 = Vec3::new(a.cos() * rad * 0.22, a.sin() * rad * 0.22, 0.0);
        let p1 = Vec3::new(a.cos() * rad * 0.96, a.sin() * rad * 0.96, 0.0);
        parts.push(strut_between(p0, p1, (d * 0.18).max(0.008), 8));
    }
    Mesh::merge_all(&parts)
}

/// 2. Intersecting circular grid & overlapping ring lattice.
pub fn make_circular_grid(radius: f64, count: usize, depth: f64, tube_w: f64, segs: usize) -> Mesh {
    let rad = radius.max(0.06);
    let n = count.clamp(3, 12);
    let d = depth.max(0.014);
    let tw = tube_w.clamp(0.006, rad * 0.16);
    let s = segs.clamp(18, 48);
    let mut parts = Vec::new();

    let cfg = ExtrudeSculptConfig {
        depth: d,
        profile: "straight".into(),
        layers: 1,
        inset: 0.0,
        bevel: (d * 0.22).min(0.012),
        bevel_segs: 2,
        bevel_style: "chamfer".into(),
        hollow: true,
        wall_thickness: (tw * 2.4 / (rad * 0.55)).clamp(0.14, 0.42),
        carve_pattern: "none".into(),
        carve_depth: 0.0,
        subdivisions: 2,
    };

    let sub_r = rad * 0.46;
    let ring = Mesh::make_sculpted_extrude(&ring_loop_2d(sub_r, s), &cfg);
    parts.push(ring.clone());
    for i in 0..n {
        let a = (i as f64 / n as f64) * TAU;
        let dist = rad * 0.52;
        let z = if i % 2 == 0 { d * 0.22 } else { -d * 0.22 };
        parts.push(ring.transformed(Mat4::translate(a.cos() * dist, a.sin() * dist, z)));
    }
    // Outer enclosing bezel
    let bezel_cfg = ExtrudeSculptConfig {
        depth: d * 1.4,
        profile: "crown".into(),
        layers: 2,
        inset: 0.05,
        bevel: (d * 0.25).min(0.015),
        bevel_segs: 3,
        bevel_style: "round".into(),
        hollow: true,
        wall_thickness: 0.14,
        carve_pattern: "radial_flutes".into(),
        carve_depth: 0.12,
        subdivisions: 2,
    };
    parts.push(Mesh::make_sculpted_extrude(&ring_loop_2d(rad * 1.02, s + 8), &bezel_cfg));
    Mesh::merge_all(&parts)
}

/// 3. Twisted fluted sculptural torus with harmonic ribs.
pub fn make_twisted_torus(
    major: f64,
    minor: f64,
    twists: i32,
    ribs: i32,
    rib_depth: f64,
    segs: usize,
    tube_segs: usize,
) -> Mesh {
    let maj = major.max(0.06);
    let min_r = minor.clamp(0.015, maj * 0.72);
    let tw = twists.clamp(1, 12) as f64;
    let rb = ribs.clamp(3, 16) as f64;
    let rd = rib_depth.clamp(0.0, 0.45);
    let n = segs.clamp(36, 160);
    let m = tube_segs.clamp(14, 48);

    let mut verts = Vec::with_capacity(n * m);
    let mut tris = Vec::with_capacity(n * m * 2);
    for i in 0..n {
        let u = (i as f64 / n as f64) * TAU;
        let cu = u.cos();
        let su = u.sin();
        let c = Vec3::new(maj * cu, maj * su, 0.0);
        let rad_dir = Vec3::new(cu, su, 0.0);
        for j in 0..m {
            let v = (j as f64 / m as f64) * TAU;
            let phase = v + tw * u;
            let r_mod = min_r * (1.0 + rd * (rb * phase).cos());
            let pt = c + rad_dir * (r_mod * v.cos()) + Vec3::Z * (r_mod * v.sin());
            verts.push(pt);
        }
    }
    for i in 0..n {
        let inx = (i + 1) % n;
        for j in 0..m {
            let jnx = (j + 1) % m;
            let a = (i * m + j) as u32;
            let b = (inx * m + j) as u32;
            let c = (inx * m + jnx) as u32;
            let d = (i * m + jnx) as u32;
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    Mesh { verts, tris, is_sheet: false }
}

/// 4. Thickened architectural geodesic polyhedral shell with sculpted face apertures.
pub fn make_polyhedral_shell(radius: f64, subdiv: usize, depth: f64, aperture: f64) -> Mesh {
    let rad = radius.max(0.08);
    let thick = depth.clamp(0.015, rad * 0.35);
    let ap = aperture.clamp(0.18, 0.72);
    let phi = (1.0 + 5.0_f64.sqrt()) * 0.5;
    let raw_v = vec![
        Vec3::new(-1.0, phi, 0.0), Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0), Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi), Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi), Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0), Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0), Vec3::new(-phi, 0.0, 1.0),
    ];
    let mut verts: Vec<Vec3> = raw_v.into_iter().map(|v| v.normalize()).collect();
    let mut faces: Vec<[usize; 3]> = vec![
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
        [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
        [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
        [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
    ];
    for _ in 0..subdiv.min(1) {
        let mut nf = Vec::with_capacity(faces.len() * 4);
        for [a, b, c] in faces {
            let ab = verts.len();
            verts.push(((verts[a] + verts[b]) * 0.5).normalize());
            let bc = verts.len();
            verts.push(((verts[b] + verts[c]) * 0.5).normalize());
            let ca = verts.len();
            verts.push(((verts[c] + verts[a]) * 0.5).normalize());
            nf.push([a, ab, ca]);
            nf.push([b, bc, ab]);
            nf.push([c, ca, bc]);
            nf.push([ab, bc, ca]);
        }
        faces = nf;
    }

    // Build sculpted thick perforated face struts + corner hubs
    let mut parts = Vec::new();
    let hub_r = (thick * 0.72).max(0.012);
    let strut_r = (thick * 0.34).max(0.007);
    let sp = Mesh::make_sphere(hub_r, 8);
    for &v in &verts {
        let p = v * rad;
        parts.push(sp.transformed(Mat4::translate(p.x, p.y, p.z)));
    }
    for [a, b, c] in faces {
        let pa = verts[a] * rad;
        let pb = verts[b] * rad;
        let pc = verts[c] * rad;
        let center = (pa + pb + pc) * (1.0 / 3.0);
        let ia = center + (pa - center) * ap;
        let ib = center + (pb - center) * ap;
        let ic = center + (pc - center) * ap;
        parts.push(strut_between(pa, pb, strut_r, 6));
        parts.push(strut_between(pb, pc, strut_r, 6));
        parts.push(strut_between(pc, pa, strut_r, 6));
        parts.push(strut_between(ia, ib, strut_r * 0.7, 6));
        parts.push(strut_between(ib, ic, strut_r * 0.7, 6));
        parts.push(strut_between(ic, ia, strut_r * 0.7, 6));
    }
    parts.push(Mesh::make_sphere(rad * 0.44, 18));
    Mesh::merge_all(&parts)
}

/// 5. Architectural radial lattice & interconnected circular network.
pub fn make_radial_lattice(radius: f64, spokes: usize, rings: usize, depth: f64, bevel: f64) -> Mesh {
    let rad = radius.max(0.08);
    let n_spokes = spokes.clamp(4, 24);
    let n_rings = rings.clamp(2, 6);
    let d = depth.max(0.018);
    let mut parts = Vec::new();

    for r in 0..n_rings {
        let f = (r as f64 + 1.0) / n_rings as f64;
        let rr = rad * (0.24 + 0.76 * f);
        let cfg = ExtrudeSculptConfig {
            depth: d * (1.05 - 0.18 * f),
            profile: "crown".into(),
            layers: 1,
            inset: 0.04,
            bevel: bevel.min(d * 0.3),
            bevel_segs: 2,
            bevel_style: "chamfer".into(),
            hollow: true,
            wall_thickness: 0.18,
            carve_pattern: "none".into(),
            carve_depth: 0.0,
            subdivisions: 2,
        };
        parts.push(Mesh::make_sculpted_extrude(&ring_loop_2d(rr, 40), &cfg));
    }

    let hub_cfg = ExtrudeSculptConfig {
        depth: d * 1.45,
        profile: "stepped".into(),
        layers: 3,
        inset: 0.14,
        bevel: bevel.min(d * 0.3),
        bevel_segs: 2,
        bevel_style: "round".into(),
        hollow: false,
        wall_thickness: 0.25,
        carve_pattern: "concentric_grooves".into(),
        carve_depth: 0.16,
        subdivisions: 2,
    };
    parts.push(Mesh::make_sculpted_extrude(&ring_loop_2d(rad * 0.22, 32), &hub_cfg));

    let sr = (d * 0.24).clamp(0.007, 0.028);
    for k in 0..n_spokes {
        let a = (k as f64 / n_spokes as f64) * TAU;
        let p0 = Vec3::new(a.cos() * rad * 0.18, a.sin() * rad * 0.18, 0.0);
        let p1 = Vec3::new(a.cos() * rad * 0.98, a.sin() * rad * 0.98, 0.0);
        parts.push(strut_between(p0, p1, sr, 8));
        // Diagonal truss brace between rings
        let a2 = ((k as f64 + 0.5) / n_spokes as f64) * TAU;
        let m0 = Vec3::new(a.cos() * rad * 0.45, a.sin() * rad * 0.45, d * 0.25);
        let m1 = Vec3::new(a2.cos() * rad * 0.78, a2.sin() * rad * 0.78, -d * 0.25);
        parts.push(strut_between(m0, m1, sr * 0.72, 6));
    }
    Mesh::merge_all(&parts)
}

/// 6. Golden-ratio spiral wheel with stepped logarithmic arcs.
pub fn make_golden_spiral_wheel(radius: f64, count: usize, depth: f64, bevel: f64) -> Mesh {
    let rad = radius.max(0.08);
    let arms = count.clamp(4, 16);
    let d = depth.max(0.018);
    let golden_angle = 2.399_963_229_728_653;
    let mut parts = Vec::new();

    // Sculpted outer bezel
    let rim_cfg = ExtrudeSculptConfig {
        depth: d * 1.15,
        profile: "stepped".into(),
        layers: 2,
        inset: 0.08,
        bevel: bevel.min(d * 0.3),
        bevel_segs: 2,
        bevel_style: "round".into(),
        hollow: true,
        wall_thickness: 0.16,
        carve_pattern: "engraved_rings".into(),
        carve_depth: 0.14,
        subdivisions: 2,
    };
    parts.push(Mesh::make_sculpted_extrude(&ring_loop_2d(rad, 48), &rim_cfg));

    // Curved logarithmic spiral arms
    let segs_per_arm = 8;
    for arm in 0..arms {
        let base_a = (arm as f64 / arms as f64) * TAU;
        let mut prev = Vec3::new(0.0, 0.0, 0.0);
        for s in 1..=segs_per_arm {
            let f = s as f64 / segs_per_arm as f64;
            let r = rad * 0.92 * f.powf(0.82);
            let a = base_a + f * golden_angle * 0.68;
            let z = (0.5 - (f - 0.5).abs()) * d * 0.55;
            let cur = Vec3::new(a.cos() * r, a.sin() * r, z);
            if s > 1 {
                let sr = (d * (0.28 - 0.12 * f)).clamp(0.007, 0.032);
                parts.push(strut_between(prev, cur, sr, 8));
            }
            prev = cur;
        }
        // Sculpted golden node disc along tip
        let tip = prev;
        let node = Mesh::make_sculpted_extrude(
            &ring_loop_2d(rad * 0.065, 16),
            &ExtrudeSculptConfig {
                depth: d * 0.85,
                profile: "crown".into(),
                layers: 1,
                inset: 0.0,
                bevel: bevel * 0.5,
                bevel_segs: 2,
                bevel_style: "round".into(),
                hollow: false,
                wall_thickness: 0.2,
                carve_pattern: "none".into(),
                carve_depth: 0.0,
                subdivisions: 1,
            },
        )
        .transformed(Mat4::translate(tip.x, tip.y, tip.z));
        parts.push(node);
    }
    Mesh::merge_all(&parts)
}

/// 7. Sculpted parametric rose / rhodonea curve with full extrusion & carving controls.
pub fn make_parametric_rose(radius: f64, petals: usize, cfg: &ExtrudeSculptConfig, segs: usize) -> Mesh {
    let pts = rose_loop_2d(radius.max(0.06), petals, 0.28, segs.clamp(36, 128));
    Mesh::make_sculpted_extrude(&pts, cfg)
}

/// 8. Multi-layer stepped architectural Mandala Medallion with carved relief & bezel.
pub fn make_mandala_medallion(radius: f64, petals: usize, layers: usize, cfg: &ExtrudeSculptConfig) -> Mesh {
    let rad = radius.max(0.08);
    let n_petals = petals.clamp(6, 24);
    let n_layers = layers.clamp(2, 5);
    let mut parts = Vec::new();

    for ly in 0..n_layers {
        let f = 1.0 - (ly as f64) * (0.72 / n_layers as f64);
        let r_ly = rad * f;
        let mut lcfg = cfg.clone();
        lcfg.depth = (cfg.depth * (0.55 + 0.55 * (1.0 - f))).max(0.015);
        lcfg.carve_depth = cfg.carve_depth;
        if ly == 0 {
            // Thick carved base plate
            let pts = rose_loop_2d(r_ly, n_petals, 0.14, (n_petals * 6).clamp(48, 120));
            parts.push(Mesh::make_sculpted_extrude(&pts, &lcfg));
        } else {
            let z = (ly as f64) * cfg.depth * 0.28;
            let rot = (ly as f64) * (180.0 / n_petals as f64);
            let pts = rose_loop_2d(r_ly, n_petals, 0.22 + 0.04 * ly as f64, (n_petals * 5).clamp(40, 108));
            let m = Mesh::make_sculpted_extrude(&pts, &lcfg)
                .transformed(Mat4::translate(0.0, 0.0, z) * Mat4::rot_z(rot));
            parts.push(m);
        }
    }

    // Center sculpted jewel boss
    let boss_cfg = ExtrudeSculptConfig {
        depth: cfg.depth * 1.1,
        profile: "taper".into(),
        layers: 2,
        inset: 0.24,
        bevel: cfg.bevel.min(cfg.depth * 0.25),
        bevel_segs: 3,
        bevel_style: "ogee".into(),
        hollow: false,
        wall_thickness: 0.25,
        carve_pattern: "radial_flutes".into(),
        carve_depth: cfg.carve_depth * 0.8,
        subdivisions: 2,
    };
    let z_top = (n_layers as f64) * cfg.depth * 0.26;
    parts.push(
        Mesh::make_sculpted_extrude(&ring_loop_2d(rad * 0.22, 24), &boss_cfg)
            .transformed(Mat4::translate(0.0, 0.0, z_top)),
    );
    Mesh::merge_all(&parts)
}

/// 9. Thick carved architectural Vesica Piscis concentric portal.
pub fn make_vesica_arch(radius: f64, layers: usize, cfg: &ExtrudeSculptConfig) -> Mesh {
    let rad = radius.max(0.08);
    let n_layers = layers.clamp(1, 5);
    let mut parts = Vec::new();
    for ly in 0..n_layers {
        let f = 1.0 - (ly as f64) * (0.58 / n_layers as f64);
        let mut lcfg = cfg.clone();
        lcfg.depth = cfg.depth * (1.0 + 0.24 * ly as f64);
        lcfg.hollow = true;
        lcfg.wall_thickness = cfg.wall_thickness.clamp(0.14, 0.42);
        let pts = vesica_loop_2d(rad * f, 48);
        parts.push(Mesh::make_sculpted_extrude(&pts, &lcfg));
    }
    // Enclosing circular halo frame
    let mut rim = cfg.clone();
    rim.hollow = true;
    rim.wall_thickness = 0.14;
    parts.push(Mesh::make_sculpted_extrude(&ring_loop_2d(rad * 0.94, 48), &rim));
    Mesh::merge_all(&parts)
}

/// 10. Multi-part modular circular Orrery (central sun + orbiting satellite medallions + carrier ring).
pub fn make_modular_orrery(radius: f64, satellites: usize, cfg: &ExtrudeSculptConfig) -> Vec<(String, Mesh)> {
    let rad = radius.max(0.10);
    let n_sat = satellites.clamp(3, 10);
    let mut out = Vec::new();

    // Slot 0: central carved Sun gear
    let mut sun_cfg = cfg.clone();
    sun_cfg.depth = (cfg.depth * 1.25).max(0.005);
    sun_cfg.hollow = false;
    let sun = Mesh::make_sculpted_extrude(&rose_loop_2d(rad * 0.30, 12, 0.16, 48), &sun_cfg);
    out.push(("sun_gear".into(), sun));

    // Slots 1..=n_sat: orbiting sculpted planetary medallions (each gets its own independent centroid anchor!)
    let orbit_r = rad * 0.66;
    let mut sat_cfg = cfg.clone();
    sat_cfg.depth = (cfg.depth * 0.95).max(0.004);
    sat_cfg.hollow = true;
    sat_cfg.wall_thickness = cfg.wall_thickness.clamp(0.22, 0.44);
    for i in 0..n_sat {
        let a = (i as f64 / n_sat as f64) * TAU;
        let sat_rad = rad * (0.15 + 0.03 * ((i % 2) as f64));
        let pts = rose_loop_2d(sat_rad, 6 + (i % 4) * 2, 0.18, 36);
        let z_off = ((i % 2) as f64 - 0.5) * cfg.depth * 0.32;
        let sat = Mesh::make_sculpted_extrude(&pts, &sat_cfg)
            .transformed(Mat4::translate(a.cos() * orbit_r, a.sin() * orbit_r, z_off));
        out.push((format!("planet_{:02}", i + 1), sat));
    }

    // Outer carrier ring
    let mut rim_cfg = cfg.clone();
    rim_cfg.depth = (cfg.depth * 0.72).max(0.004);
    rim_cfg.hollow = true;
    rim_cfg.wall_thickness = 0.12;
    let rim = Mesh::make_sculpted_extrude(&ring_loop_2d(rad * 0.98, 56), &rim_cfg);
    out.push(("carrier_ring".into(), rim));
    out
}

/// Apply deterministic seeded organic / asymmetrical displacement to a mesh.
pub fn apply_asymmetry_to_mesh(mesh: &mut Mesh, blend: f64, organic: f64, seed: u64) {
    let b = blend.clamp(0.0, 1.0);
    let org = organic.clamp(0.0, 0.5) * b;
    if b <= 1e-5 || org <= 1e-5 {
        return;
    }
    let s_f = (seed % 997) as f64 * 0.013;
    for v in &mut mesh.verts {
        let r = v.len();
        if r < 1e-6 {
            continue;
        }
        let d = (v.x * 11.0 + s_f).sin() * (v.y * 9.0 - s_f * 0.7).cos()
            + 0.45 * (v.z * 14.0 + v.x * 7.0 + s_f * 1.3).sin();
        let scale = 1.0 + d * org * 0.32;
        v.x *= scale;
        v.y *= scale;
        v.z *= 1.0 + (v.x * 8.0 - v.y * 6.0 + s_f).cos() * org * 0.22;
    }
}

/// Apply symmetry + controlled asymmetry blend to a base mesh, returning named parts.
pub fn apply_symmetry_to_mesh(base: &Mesh, cfg: &SymmetryConfig) -> Vec<(String, Mesh)> {
    let mode = cfg.mode.trim().to_lowercase();
    let mut rng = Rng::new(cfg.seed.max(1));
    let b = cfg.asymmetry_blend.clamp(0.0, 1.0);
    let mut out = Vec::new();

    if mode == "none" {
        let mut m = base.clone();
        apply_asymmetry_to_mesh(&mut m, b, cfg.organic_displacement, cfg.seed);
        out.push(("part_01".into(), m));
        return out;
    }

    let push_with_asym = |out: &mut Vec<(String, Mesh)>, name: String, mut m: Mesh, rng: &mut Rng, idx: usize| {
        if b > 1e-5 && cfg.irregular_drop > 1e-4 && idx > 0 {
            if rng.f01() < cfg.irregular_drop * b {
                return;
            }
        }
        if b > 1e-5 && cfg.scale_variation > 1e-4 {
            let sv = cfg.scale_variation * b;
            let sx = 1.0 + (rng.f01() * 2.0 - 1.0) * sv;
            let sy = 1.0 + (rng.f01() * 2.0 - 1.0) * sv;
            let sz = 1.0 + (rng.f01() * 2.0 - 1.0) * sv * 0.8;
            m.transform(Mat4::scale(sx, sy, sz));
        }
        apply_asymmetry_to_mesh(&mut m, b, cfg.organic_displacement, cfg.seed.wrapping_add(idx as u64 * 17));
        out.push((name, m));
    };

    if matches!(mode.as_str(), "radial" | "circular" | "rotational" | "spherical" | "multi_axis") {
        let n = cfg.radial_count.clamp(2, 24);
        for i in 0..n {
            let jitter = if b > 1e-5 { (rng.f01() * 2.0 - 1.0) * cfg.spacing_jitter * b * (360.0 / n as f64) } else { 0.0 };
            let ang = (i as f64 / n as f64) * 360.0 + jitter;
            let mut m = base.transformed(Mat4::rot_z(ang));
            if mode == "spherical" {
                let tilt = if i % 2 == 0 { 54.735 } else { -54.735 };
                m.transform(Mat4::rot_x(tilt));
            } else if mode == "multi_axis" && i % 3 == 1 {
                m.transform(Mat4::rot_x(90.0));
            } else if mode == "multi_axis" && i % 3 == 2 {
                m.transform(Mat4::rot_y(90.0));
            }
            push_with_asym(&mut out, format!("sym_{:02}", i + 1), m, &mut rng, i);
        }
    } else {
        push_with_asym(&mut out, "sym_01".into(), base.clone(), &mut rng, 0);
    }

    let do_mx = cfg.mirror_x || mode == "mirror_x" || mode == "mirror_xyz" || mode == "multi_axis";
    let do_my = cfg.mirror_y || mode == "mirror_y" || mode == "mirror_xyz";
    let do_mz = cfg.mirror_z || mode == "mirror_z" || mode == "mirror_xyz";
    if do_mx {
        let snap = out.clone();
        for (nm, m) in snap {
            out.push((format!("{}_mx", nm), m.transformed(Mat4::scale(-1.0, 1.0, 1.0))));
        }
    }
    if do_my {
        let snap = out.clone();
        for (nm, m) in snap {
            out.push((format!("{}_my", nm), m.transformed(Mat4::scale(1.0, -1.0, 1.0))));
        }
    }
    if do_mz {
        let snap = out.clone();
        for (nm, m) in snap {
            out.push((format!("{}_mz", nm), m.transformed(Mat4::scale(1.0, 1.0, -1.0))));
        }
    }

    if !cfg.keep_parts_separate && out.len() > 1 {
        let meshes: Vec<Mesh> = out.into_iter().map(|(_, m)| m).collect();
        return vec![("sculpted_assembly".into(), Mesh::merge_all(&meshes))];
    }
    out
}

fn shape_call_expr(kind: &str, cfg: &GeoArchitectConfig, r_expr: &str) -> String {
    let e = &cfg.extrude;
    let c = cfg.complexity.clamp(3, 48);
    let rings = cfg.rings.clamp(1, 8);
    let hollow = if e.hollow { "true" } else { "false" };
    match kind.trim().to_lowercase().as_str() {
        "concentric_rings" => format!(
            "concentric_rings(radius={r_expr}, rings={rings}, depth={:.3}, bevel={:.3}, carve_depth={:.3}, segs={})",
            e.depth, e.bevel, e.carve_depth, (c * 4).clamp(24, 64)
        ),
        "circular_grid" => format!(
            "circular_grid(radius={r_expr}, count={}, depth={:.3}, tube_w={:.3}, segs=32)",
            c.clamp(4, 12), e.depth, (e.depth * 0.25).clamp(0.008, 0.03)
        ),
        "twisted_torus" => format!(
            "twisted_torus(major={}, minor={}, twists={}, ribs={}, rib_depth={:.2}, segs=96, tube_segs=24)",
            cfg.radius * 0.72, cfg.radius * 0.24, rings.clamp(1, 8), c.clamp(4, 14), (e.carve_depth * 0.9 + 0.08).clamp(0.05, 0.38)
        ),
        "polyhedral_shell" => format!(
            "polyhedral_shell(radius={r_expr}, subdiv=0, depth={:.3}, aperture=0.42)",
            e.depth.clamp(0.015, 0.06)
        ),
        "radial_lattice" => format!(
            "radial_lattice(radius={r_expr}, spokes={c}, rings={rings}, depth={:.3}, bevel={:.3})",
            e.depth, e.bevel
        ),
        "golden_spiral_wheel" => format!(
            "golden_spiral_wheel(radius={r_expr}, count={}, depth={:.3}, bevel={:.3})",
            c.clamp(4, 16), e.depth, e.bevel
        ),
        "parametric_rose" => format!(
            "parametric_rose(radius={r_expr}, petals={c}, depth={:.3}, profile=\"{}\", layers={}, inset={:.2}, bevel={:.3}, bevel_style=\"{}\", hollow={hollow}, wall={:.2}, carve=\"{}\", carve_depth={:.2}, subdiv={})",
            e.depth, e.profile, e.layers, e.inset, e.bevel, e.bevel_style, e.wall_thickness, e.carve_pattern, e.carve_depth, e.subdivisions
        ),
        "vesica_arch" => format!(
            "vesica_arch(radius={r_expr}, layers={rings}, depth={:.3}, profile=\"{}\", bevel={:.3}, bevel_style=\"{}\", wall={:.2}, carve=\"{}\", carve_depth={:.2})",
            e.depth, e.profile, e.bevel, e.bevel_style, e.wall_thickness, e.carve_pattern, e.carve_depth
        ),
        "modular_orrery" => format!(
            "modular_orrery(radius={r_expr}, satellites={}, depth={:.3}, profile=\"{}\", layers={}, bevel={:.3}, bevel_style=\"{}\", wall={:.2}, carve=\"{}\", carve_depth={:.2})",
            c.clamp(3, 10), e.depth, e.profile, e.layers, e.bevel, e.bevel_style, e.wall_thickness, e.carve_pattern, e.carve_depth
        ),
        "flower_of_life" => format!("flower_of_life(radius={r_expr}, rings={}, tube={:.3}, segs=28)", rings.clamp(1, 2), (e.depth * 0.22).clamp(0.008, 0.025)),
        "metatrons_cube" => format!("metatrons_cube(radius={r_expr}, node_r={:.3}, strut_r={:.3})", (cfg.radius * 0.075).max(0.012), (cfg.radius * 0.022).max(0.005)),
        "sri_yantra" => format!("sri_yantra(radius={r_expr}, layers={rings}, height={:.3})", e.depth * 1.5),
        "fibonacci_spiral" => format!("fibonacci_spiral(count={}, radius={r_expr}, pod_r={:.3}, height={:.3})", (c * 4).clamp(24, 80), (cfg.radius * 0.065).max(0.01), e.depth * 1.4),
        "biomorphic_cell" => format!("biomorphic_cell(radius={r_expr}, lobes={}, freq={rings}, amp=0.28, segs=36)", c.clamp(3, 12)),
        "torus_knot" => format!("torus_knot(p=3, q=5, major={}, minor={}, tube={}, segs=96, tube_segs=16)", cfg.radius * 0.72, cfg.radius * 0.28, (e.depth * 0.35).clamp(0.014, 0.045)),
        "recursive_fractal" => format!("recursive_fractal(radius={r_expr}, depth=2)"),
        "mandala_bloom" => format!("mandala_bloom(radius={r_expr}, petals={c}, layers={rings}, wave=0.35)"),
        _ => format!(
            "mandala_medallion(radius={r_expr}, petals={c}, layers={rings}, depth={:.3}, profile=\"{}\", inset={:.2}, bevel={:.3}, bevel_style=\"{}\", hollow={hollow}, wall={:.2}, carve=\"{}\", carve_depth={:.2}, subdiv={})",
            e.depth, e.profile, e.inset, e.bevel, e.bevel_style, e.wall_thickness, e.carve_pattern, e.carve_depth, e.subdivisions
        ),
    }
}

/// Generate a live-editable `.bobby` scene script for any circular/architectural configuration.
pub fn build_architect_script(cfg: &GeoArchitectConfig) -> (&'static str, String) {
    let kind = cfg.primary_shape.trim().to_lowercase();
    if kind == "jacker_triangles" {
        if let Ok(src) = std::fs::read_to_string("examples/jacker_v1_1_top12.bobby") {
            return ("Jacker v1.1 12-Triangle CAD Preset", src);
        }
    }

    let title = match kind.as_str() {
        "concentric_rings" => "Sculpted Concentric Rings",
        "circular_grid" => "Intersecting Circular Grid",
        "twisted_torus" => "Twisted Fluted Torus",
        "polyhedral_shell" => "Geodesic Polyhedral Shell",
        "radial_lattice" => "Architectural Radial Lattice",
        "golden_spiral_wheel" => "Golden Spiral Wheel",
        "parametric_rose" => "Parametric Rose Extrusion",
        "vesica_arch" => "Vesica Piscis Carved Arch",
        "modular_orrery" => "Modular Circular Orrery",
        "flower_of_life" => "3D Flower of Life Manifold",
        "metatrons_cube" => "3D Metatron's Cube",
        "sri_yantra" => "3D Sri Yantra Temple",
        "fibonacci_spiral" => "3D Fibonacci Spiral",
        "biomorphic_cell" => "Biomorphic Membrane",
        "torus_knot" => "Parametric Torus Knot",
        "recursive_fractal" => "Recursive Fractal Solid",
        "mandala_bloom" => "Mandala Bloom Sculpture",
        _ => "Mandala Carved Medallion",
    };

    let asym_pipe = if cfg.symmetry.asymmetry_blend > 0.005 {
        format!(
            " | sym_asymmetry(blend={:.2}, organic={:.2}, seed={})",
            cfg.symmetry.asymmetry_blend, cfg.symmetry.organic_displacement, cfg.symmetry.seed
        )
    } else {
        String::new()
    };

    let mut body = format!(
        "let radius = {:.3}\nlet depth = {:.3}\nlet sym_count = {}\nlet asym = {:.2}\n\n",
        cfg.radius, cfg.extrude.depth, cfg.symmetry.radial_count, cfg.symmetry.asymmetry_blend
    );

    if kind == "modular_orrery" {
        let n_sat = cfg.complexity.clamp(3, 10);
        let e = &cfg.extrude;
        body.push_str(&format!(
            "part sun_gear = parametric_rose(radius=radius * 0.30, petals=12, depth=depth * 1.25, profile=\"{}\", layers={}, bevel={:.3}, bevel_style=\"{}\", carve=\"{}\", carve_depth={:.2}) | mat(color=\"#ff2247\", metallic=0.82, roughness=0.14, emit=\"#ff2247\", emit_strength=0.45)\n\
             for i in 0..{n_sat} {{\n\
               let a = i * (360 / {n_sat})\n\
               let ox = cos(rad(a)) * radius * 0.66\n\
               let oy = sin(rad(a)) * radius * 0.66\n\
               let oz = ((i % 2) - 0.5) * depth * 0.30\n\
               part planet = parametric_rose(radius=radius * 0.16, petals=8, depth=depth * 0.92, profile=\"{}\", hollow=true, wall={:.2}, bevel={:.3}, bevel_style=\"{}\", carve=\"{}\", carve_depth={:.2}){asym_pipe} | move(ox, oy, oz) | mat(color=\"#9b4dff\", metallic=0.90, roughness=0.13, clearcoat=0.9)\n\
             }}\n\
             part carrier_ring = concentric_rings(radius=radius * 0.99, rings=1, depth=depth * 0.72, bevel={:.3}, carve_depth={:.2}, segs=56) | mat(color=\"#c084fc\", metallic=0.88, roughness=0.16)\n",
            e.profile, e.layers, e.bevel, e.bevel_style, e.carve_pattern, e.carve_depth,
            e.profile, e.wall_thickness.clamp(0.18, 0.44), e.bevel, e.bevel_style, e.carve_pattern, e.carve_depth,
            e.bevel, e.carve_depth
        ));
    } else if kind == "concentric_rings" && cfg.symmetry.keep_parts_separate {
        let nr = cfg.rings.clamp(2, 8);
        let e = &cfg.extrude;
        body.push_str(&format!(
            "for i in 0..{nr} {{\n\
               let f = (i + 1) / {nr}\n\
               let rr = radius * (0.24 + 0.76 * f)\n\
               let td = depth * (1.18 - 0.42 * f)\n\
               let zoff = (({nr} - 1) * 0.5 - i) * depth * 0.22\n\
               part ring = parametric_rose(radius=rr, petals={}, depth=td, profile=\"{}\", layers=2, inset=0.06, bevel={:.3}, bevel_style=\"{}\", hollow=true, wall=0.22, carve=\"{}\", carve_depth={:.2}){asym_pipe} | move(0, 0, zoff) | mat(color=\"#a855f7\", metallic=0.90, roughness=0.14, clearcoat=0.85)\n\
             }}\n",
            (cfg.complexity * 2).clamp(12, 36),
            e.profile, e.bevel, e.bevel_style, e.carve_pattern, e.carve_depth
        ));
    } else {
        let p_expr = shape_call_expr(&kind, cfg, "radius");
        let has_sec = cfg.secondary_shape != "none" && !cfg.secondary_shape.is_empty();
        let combined_primary = if has_sec && cfg.combine_op != "layer" {
            let s_expr = shape_call_expr(&cfg.secondary_shape, cfg, "radius * 0.68");
            match cfg.combine_op.as_str() {
                "union" => format!("({p_expr}) + ({s_expr})"),
                "difference" => format!("({p_expr}) - ({s_expr})"),
                "intersection" => format!("({p_expr}) | intersect({s_expr})"),
                _ => p_expr.clone(),
            }
        } else {
            p_expr.clone()
        };

        let sym_mode = cfg.symmetry.mode.trim().to_lowercase();
        if cfg.symmetry.keep_parts_separate && matches!(sym_mode.as_str(), "radial" | "circular" | "rotational") && cfg.symmetry.radial_count >= 2 && kind != "twisted_torus" && kind != "mandala_medallion" && kind != "radial_lattice" {
            let n = cfg.symmetry.radial_count.clamp(2, 16);
            body.push_str(&format!(
                "for i in 0..{n} {{\n\
                   let ang = i * (360 / {n})\n\
                   let ox = cos(rad(ang)) * radius * 0.42\n\
                   let oy = sin(rad(ang)) * radius * 0.42\n\
                   part seg = {combined_primary}{asym_pipe} | scale(0.54) | rot_z(ang) | move(ox, oy, 0) | mat(color=\"#9b4dff\", metallic=0.88, roughness=0.14, clearcoat=0.88)\n\
                 }}\n"
            ));
        } else {
            body.push_str(&format!(
                "part hero = {combined_primary}{asym_pipe} | mat(color=\"#9b4dff\", metallic=0.89, roughness=0.14, clearcoat=0.90)\n"
            ));
        }

        if has_sec && cfg.combine_op == "layer" {
            let s_expr = shape_call_expr(&cfg.secondary_shape, cfg, "radius * 0.62");
            body.push_str(&format!(
                "part inlay = {s_expr} | move(0, 0, depth * 0.35) | mat(color=\"#ff2247\", metallic=0.72, roughness=0.16, emit=\"#ff2247\", emit_strength=0.65)\n"
            ));
        }
        if cfg.symmetry.mirror_z {
            body.push_str("part mirror_base = hero | mirror(\"z\", keep=false) | move(0, 0, -depth * 1.15) | mat(color=\"#c084fc\", metallic=0.85, roughness=0.18)\n");
        }
    }

    let full = format!(
        "// JackJester Geometry Architect — {}\n{}\n\
         camera(pos=[0.0, -0.78, 0.62], target=[0.0, 0.0, 0.0], fov=42)\n\
         light area(pos=[0.85, -0.7, 1.15], target=[0, 0, 0], size=[0.65, 0.65], power=68, color=\"#f3e8ff\")\n\
         light point(pos=[-0.65, 0.55, 0.65], power=52, radius=0.06, color=\"#ff4d6d\")\n\
         env solid(color=\"#07060a\")\n\
         render(width=800, height=800, spp=24, bounces=6, denoise=true)\n",
        title, body
    );
    let _ = PI;
    (title, full)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::eval_script_at;

    #[test]
    fn all_circular_shapes_extrusion_carving_and_symmetry_build_valid_meshes() {
        let kinds = [
            "concentric_rings",
            "circular_grid",
            "twisted_torus",
            "polyhedral_shell",
            "radial_lattice",
            "golden_spiral_wheel",
            "parametric_rose",
            "mandala_medallion",
            "vesica_arch",
            "modular_orrery",
        ];
        for k in kinds {
            let mut cfg = GeoArchitectConfig::default();
            cfg.primary_shape = k.into();
            cfg.extrude.depth = 0.09;
            cfg.extrude.bevel = 0.012;
            cfg.extrude.carve_pattern = "concentric_grooves".into();
            cfg.extrude.carve_depth = 0.16;
            cfg.symmetry.asymmetry_blend = 0.0;
            let (_title, src) = build_architect_script(&cfg);
            let scene = eval_script_at(&src, None, 0.0, 0, 0.0)
                .unwrap_or_else(|e| panic!("architect '{}' script failed: {}\n{}", k, e, src));
            assert!(!scene.parts.is_empty(), "architect '{}' produced 0 parts", k);
            for p in &scene.parts {
                assert!(!p.mesh.verts.is_empty() && !p.mesh.tris.is_empty(), "empty mesh in '{}'", k);
                for v in &p.mesh.verts {
                    assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite(), "NaN vertex in '{}'", k);
                }
            }
        }

        // Verify hollow + stepped + carved sculpt_extrude directly
        let pts = ring_loop_2d(0.28, 32);
        let sc_cfg = ExtrudeSculptConfig {
            depth: 0.12,
            profile: "stepped".into(),
            layers: 4,
            inset: 0.15,
            bevel: 0.012,
            bevel_segs: 3,
            bevel_style: "ogee".into(),
            hollow: true,
            wall_thickness: 0.28,
            carve_pattern: "radial_flutes".into(),
            carve_depth: 0.22,
            subdivisions: 3,
        };
        let hollow_m = Mesh::make_sculpted_extrude(&pts, &sc_cfg);
        assert!(!hollow_m.verts.is_empty() && !hollow_m.tris.is_empty());

        // Verify symmetry + asymmetry blend
        let mut sym = SymmetryConfig::default();
        sym.mode = "radial".into();
        sym.radial_count = 6;
        sym.asymmetry_blend = 0.65;
        sym.organic_displacement = 0.15;
        let parts = apply_symmetry_to_mesh(&hollow_m, &sym);
        assert_eq!(parts.len(), 6);

        // Verify secondary pattern layering + carving combine
        let mut combo = GeoArchitectConfig::default();
        combo.primary_shape = "parametric_rose".into();
        combo.secondary_shape = "concentric_rings".into();
        combo.combine_op = "layer".into();
        combo.symmetry.asymmetry_blend = 0.45;
        let (_, combo_src) = build_architect_script(&combo);
        let combo_sc = eval_script_at(&combo_src, None, 0.0, 0, 0.0).expect("layered combo failed");
        assert!(combo_sc.parts.len() >= 2);
    }
}
