use crate::fx::Rng;
use crate::math::{Mat4, Vec3, PI, TAU};
use crate::mesh::Mesh;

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

/// Parametric `(p, q)` Torus Knot swept along an analytical Frenet-Bishop frame (watertight closed tube).
pub fn make_torus_knot(
    p: i32,
    q: i32,
    major: f64,
    minor: f64,
    tube: f64,
    segs: usize,
    tube_segs: usize,
) -> Mesh {
    let p = p.clamp(1, 12) as f64;
    let q = q.clamp(1, 12) as f64;
    let n = segs.clamp(32, 240);
    let m = tube_segs.clamp(8, 32);
    let major = major.max(0.03);
    let minor = minor.clamp(0.01, major * 0.85);
    let tube = tube.clamp(0.004, minor * 0.8);

    let knot_pt = |u: f64| -> Vec3 {
        let r = major + minor * (q * u).cos();
        Vec3::new(r * (p * u).cos(), r * (p * u).sin(), minor * (q * u).sin())
    };

    let mut verts = Vec::with_capacity(n * m);
    let mut tris = Vec::with_capacity(n * m * 2);

    for i in 0..n {
        let u = (i as f64 / n as f64) * TAU;
        let eps = 1e-4;
        let c = knot_pt(u);
        let tan = (knot_pt(u + eps) - knot_pt(u - eps)).normalize();
        let ref_up = if tan.z.abs() < 0.92 { Vec3::Z } else { Vec3::X };
        let bino = tan.cross(ref_up).normalize();
        let norm = bino.cross(tan).normalize();
        for j in 0..m {
            let v = (j as f64 / m as f64) * TAU;
            let off = norm * (v.cos() * tube) + bino * (v.sin() * tube);
            verts.push(c + off);
        }
    }

    for i in 0..n {
        let inext = (i + 1) % n;
        for j in 0..m {
            let jnext = (j + 1) % m;
            let a = (i * m + j) as u32;
            let b = (inext * m + j) as u32;
            let c = (inext * m + jnext) as u32;
            let d = (i * m + jnext) as u32;
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    Mesh { verts, tris, is_sheet: false }
}

/// 3D Flower of Life / Seed of Life interlocking sacred torus manifold.
pub fn make_flower_of_life_3d(radius: f64, rings: usize, tube: f64, segs: usize) -> Mesh {
    let rad = radius.max(0.04);
    let r_ring = rad * 0.42;
    let tube = tube.clamp(0.004, r_ring * 0.35);
    let s = segs.clamp(16, 40);
    let mut parts = Vec::new();
    let base = Mesh::make_torus(r_ring, tube, s, 10);
    parts.push(base.clone());

    let n_rings = rings.clamp(1, 2);
    for ring in 1..=n_rings {
        let count = 6 * ring;
        let dist = r_ring * ring as f64;
        for k in 0..count {
            let a = (k as f64 / count as f64) * TAU;
            let z_off = if ring == 2 && k % 2 == 1 { tube * 0.65 } else { 0.0 };
            parts.push(base.transformed(Mat4::translate(a.cos() * dist, a.sin() * dist, z_off)));
        }
    }
    // Enclosing sacred perimeter ring
    let outer = Mesh::make_torus(r_ring * (n_rings as f64 + 1.0), tube * 1.15, s + 8, 12);
    parts.push(outer);
    Mesh::merge_all(&parts)
}

/// 3D Metatron's Cube: 13 Fruit-of-Life spheres + interconnected sacred struts (Star Tetrahedron + Cube).
pub fn make_metatrons_cube_3d(radius: f64, node_r: f64, strut_r: f64) -> Mesh {
    let rad = radius.max(0.06);
    let nr = node_r.clamp(0.008, rad * 0.25);
    let sr = strut_r.clamp(0.003, nr * 0.6);
    let mut nodes = Vec::with_capacity(13);
    nodes.push(Vec3::ZERO);
    for ring in 1..=2 {
        let r = rad * 0.48 * ring as f64;
        let z_amp = if ring == 1 { rad * 0.22 } else { rad * 0.36 };
        for k in 0..6 {
            let a = (k as f64 / 6.0) * TAU;
            let z = if k % 2 == 0 { z_amp } else { -z_amp };
            nodes.push(Vec3::new(a.cos() * r, a.sin() * r, z));
        }
    }
    let mut parts = Vec::new();
    let sp = Mesh::make_sphere(nr, 12);
    for &p in &nodes {
        parts.push(sp.transformed(Mat4::translate(p.x, p.y, p.z)));
    }
    for i in 0..6 {
        let n1 = nodes[1 + i];
        let n1b = nodes[1 + (i + 1) % 6];
        let n1c = nodes[1 + (i + 2) % 6];
        let n2 = nodes[7 + i];
        let n2b = nodes[7 + (i + 1) % 6];
        let n2c = nodes[7 + (i + 2) % 6];
        parts.push(strut_between(nodes[0], n1, sr, 6));
        parts.push(strut_between(n1, n1b, sr, 6));
        parts.push(strut_between(n1, n1c, sr * 0.85, 6));
        parts.push(strut_between(n1, n2, sr, 6));
        parts.push(strut_between(n2, n2b, sr, 6));
        parts.push(strut_between(n2, n2c, sr * 0.85, 6));
    }
    Mesh::merge_all(&parts)
}

/// 3D Vesica Piscis: dual intersecting toroidal halos + harmonic central almond core.
pub fn make_vesica_piscis_3d(radius: f64, tube: f64, rings: usize) -> Mesh {
    let rad = radius.max(0.06);
    let tube = tube.clamp(0.004, rad * 0.22);
    let sep = rad * 0.5;
    let t = Mesh::make_torus(rad, tube, 36, 14);
    let mut parts = vec![
        t.transformed(Mat4::translate(-sep, 0.0, 0.0)),
        t.transformed(Mat4::translate(sep, 0.0, 0.0)),
        t.transformed(Mat4::rot_x(90.0) * Mat4::translate(-sep, 0.0, 0.0)),
        t.transformed(Mat4::rot_x(90.0) * Mat4::translate(sep, 0.0, 0.0)),
    ];
    let n = rings.clamp(1, 4);
    for k in 1..=n {
        let s = 0.25 + 0.18 * k as f64;
        parts.push(
            Mesh::make_torus(rad * s, tube * 0.7, 28, 10)
                .transformed(Mat4::rot_y(90.0)),
        );
    }
    Mesh::merge_all(&parts)
}

/// 3D Sri Yantra: terraced interlocking upward & downward triangular pyramids + concentric lotus ring.
pub fn make_sri_yantra_3d(radius: f64, layers: usize, height: f64) -> Mesh {
    let rad = radius.max(0.08);
    let h = height.max(0.02);
    let n = layers.clamp(2, 6);
    let mut parts = Vec::new();
    for k in 0..n {
        let f = 1.0 - (k as f64) / (n as f64 + 0.8);
        let r = rad * 0.85 * f;
        let z = (k as f64) * (h / n as f64);
        let th = (h / n as f64) * 0.82;
        let up = Mesh::make_cylinder(r, r * 0.88, th, 3)
            .transformed(Mat4::translate(0.0, 0.0, z) * Mat4::rot_z(90.0));
        let dn = Mesh::make_cylinder(r * 0.92, r * 0.80, th, 3)
            .transformed(Mat4::translate(0.0, 0.0, z + th * 0.35) * Mat4::rot_z(-90.0));
        parts.push(up);
        parts.push(dn);
    }
    parts.push(Mesh::make_sphere(rad * 0.08, 14).transformed(Mat4::translate(0.0, 0.0, h * 1.15)));
    parts.push(Mesh::make_torus(rad, rad * 0.045, 40, 12));
    Mesh::merge_all(&parts)
}

/// 3D Golden-Angle Fibonacci Phyllotaxis Spiral (137.50776° logarithmic spiral pods).
pub fn make_fibonacci_spiral_3d(count: usize, radius: f64, pod_r: f64, height: f64) -> Mesh {
    let n = count.clamp(12, 96);
    let rad = radius.max(0.06);
    let pr = pod_r.clamp(0.006, rad * 0.25);
    let golden_angle = 2.399_963_229_728_653; // PI * (3 - sqrt(5))
    let mut parts = Vec::with_capacity(n);
    let unit_pod = Mesh::make_sphere(1.0, 10);
    for i in 0..n {
        let f = (i as f64 + 0.5) / n as f64;
        let r = rad * f.sqrt();
        let a = (i as f64) * golden_angle;
        let z = (f - 0.5) * height + 0.025 * (f * TAU * 2.0).sin();
        let sc = pr * (0.45 + 0.85 * f);
        parts.push(unit_pod.transformed(Mat4::translate(r * a.cos(), r * a.sin(), z) * Mat4::scale(sc, sc, sc * 1.35)));
    }
    Mesh::merge_all(&parts)
}

/// Analytical Regular Icosahedron (or geodesic subdivided sphere / hollow sacred wireframe cage).
pub fn make_icosahedron_3d(radius: f64, subdiv: usize, cage_r: f64) -> Mesh {
    let rad = radius.max(0.04);
    let phi = (1.0 + 5.0f64.sqrt()) * 0.5;
    let raw = [
        (-1.0, phi, 0.0), (1.0, phi, 0.0), (-1.0, -phi, 0.0), (1.0, -phi, 0.0),
        (0.0, -1.0, phi), (0.0, 1.0, phi), (0.0, -1.0, -phi), (0.0, 1.0, -phi),
        (phi, 0.0, -1.0), (phi, 0.0, 1.0), (-phi, 0.0, -1.0), (-phi, 0.0, 1.0),
    ];
    let mut verts: Vec<Vec3> = raw.iter().map(|&(x, y, z)| Vec3::new(x, y, z).normalize() * rad).collect();
    let mut tris: Vec<[u32; 3]> = vec![
        [0,11,5],[0,5,1],[0,1,7],[0,7,10],[0,10,11],
        [1,5,9],[5,11,4],[11,10,2],[10,7,6],[7,1,8],
        [3,9,4],[3,4,2],[3,2,6],[3,6,8],[3,8,9],
        [4,9,5],[2,4,11],[6,2,10],[8,6,7],[9,8,1],
    ];
    for _ in 0..subdiv.min(2) {
        let mut next = Vec::with_capacity(tris.len() * 4);
        for &[a, b, c] in &tris {
            let va = verts[a as usize];
            let vb = verts[b as usize];
            let vc = verts[c as usize];
            let ab = ((va + vb) * 0.5).normalize() * rad;
            let bc = ((vb + vc) * 0.5).normalize() * rad;
            let ca = ((vc + va) * 0.5).normalize() * rad;
            let iab = verts.len() as u32; verts.push(ab);
            let ibc = verts.len() as u32; verts.push(bc);
            let ica = verts.len() as u32; verts.push(ca);
            next.push([a, iab, ica]);
            next.push([b, ibc, iab]);
            next.push([c, ica, ibc]);
            next.push([iab, ibc, ica]);
        }
        tris = next;
    }
    if cage_r > 1e-4 {
        let mut seen = std::collections::HashSet::new();
        let mut parts = Vec::new();
        let sr = cage_r.clamp(0.003, rad * 0.15);
        for &[a, b, c] in &tris {
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let key = (u.min(v), u.max(v));
                if seen.insert(key) {
                    parts.push(strut_between(verts[u as usize], verts[v as usize], sr, 6));
                }
            }
        }
        return Mesh::merge_all(&parts);
    }
    Mesh { verts, tris, is_sheet: false }
}

/// Analytical Regular Dodecahedron wireframe / sacred crystalline cage.
pub fn make_dodecahedron_3d(radius: f64, strut_r: f64) -> Mesh {
    let rad = radius.max(0.05);
    let phi = (1.0 + 5.0f64.sqrt()) * 0.5;
    let inv = 1.0 / phi;
    let mut pts = Vec::with_capacity(20);
    for &sx in &[-1.0, 1.0] {
        for &sy in &[-1.0, 1.0] {
            for &sz in &[-1.0, 1.0] {
                pts.push(Vec3::new(sx, sy, sz).normalize() * rad);
            }
        }
    }
    for &s1 in &[-1.0, 1.0] {
        for &s2 in &[-1.0, 1.0] {
            pts.push(Vec3::new(0.0, s1 * inv, s2 * phi).normalize() * rad);
            pts.push(Vec3::new(s1 * inv, s2 * phi, 0.0).normalize() * rad);
            pts.push(Vec3::new(s1 * phi, 0.0, s2 * inv).normalize() * rad);
        }
    }
    let target_edge = rad * (2.0 / (phi * 3.0f64.sqrt()));
    let sr = strut_r.clamp(0.004, rad * 0.16);
    let mut parts = Vec::new();
    let sp = Mesh::make_sphere(sr * 1.35, 10);
    for &p in &pts {
        parts.push(sp.transformed(Mat4::translate(p.x, p.y, p.z)));
    }
    for i in 0..pts.len() {
        for j in (i + 1)..pts.len() {
            let d = (pts[i] - pts[j]).len();
            if (d - target_edge).abs() < rad * 0.12 {
                parts.push(strut_between(pts[i], pts[j], sr, 8));
            }
        }
    }
    Mesh::merge_all(&parts)
}

/// Parametric Fourier Spherical-Harmonic Biomorphic Cell / Living Membrane.
pub fn make_biomorphic_cell_3d(
    radius: f64,
    lobes: usize,
    freq: f64,
    organic_amp: f64,
    segs: usize,
) -> Mesh {
    let rad = radius.max(0.05);
    let l = lobes.clamp(2, 12) as f64;
    let f = freq.clamp(1.0, 10.0);
    let amp = organic_amp.clamp(0.0, 0.55);
    let u_n = segs.clamp(18, 64);
    let mut m = Mesh::make_sphere(rad, u_n);
    for p in &mut m.verts {
        let len = p.len().max(1e-6);
        let dir = *p / len;
        let theta = dir.y.atan2(dir.x);
        let phi = dir.z.clamp(-1.0, 1.0).acos();
        let h1 = (l * theta).sin() * (f * phi).sin();
        let h2 = ((l * 0.5).max(2.0) * theta + 0.8).cos() * ((f * 1.5) * phi).cos();
        let h3 = (3.0 * theta - 2.0 * phi).sin() * 0.35;
        let scale = (1.0 + amp * (0.55 * h1 + 0.3 * h2 + 0.15 * h3)).max(0.28);
        *p = dir * (rad * scale);
    }
    m
}

/// 3D Recursive Octahedral / Sierpinski-inspired Self-Similar Fractal Cluster.
pub fn make_recursive_fractal_3d(radius: f64, depth: usize) -> Mesh {
    let rad = radius.max(0.06);
    let d = depth.clamp(1, 3);
    let mut centers = vec![(Vec3::ZERO, rad * 0.48)];
    let dirs = [
        Vec3::new(1.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.0, 0.0, -1.0),
    ];
    for _ in 0..d {
        let mut next = Vec::with_capacity(centers.len() * 6);
        for &(c, r) in &centers {
            for &dir in &dirs {
                next.push((c + dir * (r * 0.92), r * 0.48));
            }
        }
        centers = next;
        if centers.len() > 216 {
            centers.truncate(216);
            break;
        }
    }
    let unit = Mesh::make_cylinder(1.0, 0.01, 1.6, 4);
    let mut parts = Vec::with_capacity(centers.len());
    for (c, r) in centers {
        parts.push(unit.transformed(Mat4::translate(c.x, c.y, c.z) * Mat4::scale(r, r, r)));
    }
    Mesh::merge_all(&parts)
}

/// Interconnected 3D Organic Neural Ganglia & Synaptic Tubes.
pub fn make_neural_network_3d(radius: f64, nodes: usize, tube_r: f64, seed: u64) -> Mesh {
    let rad = radius.max(0.08);
    let n = nodes.clamp(6, 26);
    let tr = tube_r.clamp(0.004, rad * 0.1);
    let mut rng = Rng::new(seed ^ 0xA5A5_1234_9E37_79B9);
    let mut pts = Vec::with_capacity(n);
    pts.push(Vec3::ZERO);
    for i in 1..n {
        let f = i as f64 / n as f64;
        let phi = (1.0 - 2.0 * f).clamp(-1.0, 1.0).acos();
        let theta = (i as f64) * 2.399_963_23 + rng.range(-0.35, 0.35);
        let r = rad * (0.35 + 0.65 * rng.f01().sqrt());
        pts.push(Vec3::new(r * phi.sin() * theta.cos(), r * phi.sin() * theta.sin(), r * phi.cos()));
    }
    let mut parts = Vec::new();
    let sp = Mesh::make_sphere(tr * 2.2, 10);
    for &p in &pts {
        parts.push(sp.transformed(Mat4::translate(p.x, p.y, p.z)));
    }
    for i in 0..pts.len() {
        let mut dists: Vec<(f64, usize)> = (0..pts.len())
            .filter(|&j| j != i)
            .map(|j| ((pts[i] - pts[j]).len(), j))
            .collect();
        dists.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        for &(_, j) in dists.iter().take(2) {
            if i < j {
                parts.push(strut_between(pts[i], pts[j], tr, 6));
            }
        }
    }
    Mesh::merge_all(&parts)
}

/// Recursive Golden-Angle 3D Biomorphic Coral Branching Structure.
pub fn make_coral_branch_3d(radius: f64, depth: usize, spread_deg: f64, seed: u64) -> Mesh {
    let rad = radius.max(0.08);
    let max_d = depth.clamp(1, 4);
    let spread = spread_deg.clamp(12.0, 65.0).to_radians();
    let mut rng = Rng::new(seed ^ 0xC04A_1B37_517C_C1B7);
    let mut parts = Vec::new();

    fn grow(
        origin: Vec3,
        dir: Vec3,
        len: f64,
        r: f64,
        depth: usize,
        spread: f64,
        rng: &mut Rng,
        parts: &mut Vec<Mesh>,
    ) {
        let tip = origin + dir * len;
        parts.push(strut_between(origin, tip, r, 7));
        if depth == 0 {
            parts.push(Mesh::make_sphere(r * 1.45, 8).transformed(Mat4::translate(tip.x, tip.y, tip.z)));
            return;
        }
        let up = if dir.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
        let u = up.cross(dir).normalize();
        let v = dir.cross(u).normalize();
        let branches = if depth >= 3 { 3 } else { 2 };
        let base_ang = rng.range(0.0, TAU);
        for b in 0..branches {
            let az = base_ang + (b as f64 / branches as f64) * TAU + rng.range(-0.25, 0.25);
            let s = spread * rng.range(0.8, 1.2);
            let nd = (dir * s.cos() + (u * az.cos() + v * az.sin()) * s.sin()).normalize();
            grow(tip, nd, len * 0.72, r * 0.72, depth - 1, spread, rng, parts);
        }
    }

    grow(
        Vec3::new(0.0, 0.0, -rad * 0.55),
        Vec3::Z,
        rad * 0.48,
        rad * 0.09,
        max_d,
        spread,
        &mut rng,
        &mut parts,
    );
    Mesh::merge_all(&parts)
}

/// Parametric Radial N-Fold Sacred Mandala Bloom 3D Sculpture.
pub fn make_mandala_bloom_3d(radius: f64, petals: usize, layers: usize, wave_amp: f64) -> Mesh {
    let rad = radius.max(0.08);
    let n_petals = petals.clamp(4, 18);
    let n_layers = layers.clamp(1, 4);
    let mut parts = Vec::new();
    for ly in 0..n_layers {
        let lf = (ly as f64 + 1.0) / n_layers as f64;
        let r_ring = rad * (0.28 + 0.68 * lf);
        let z = (0.5 - lf) * rad * 0.24;
        for p in 0..n_petals {
            let a = (p as f64 / n_petals as f64) * TAU + (ly as f64) * (PI / n_petals as f64);
            let tilt = 18.0 + 32.0 * lf + wave_amp * 25.0 * (a * 2.0).sin();
            let pod = Mesh::make_capsule(rad * 0.055 * (1.2 - 0.35 * lf), rad * 0.28 * lf, 10)
                .transformed(
                    Mat4::translate(r_ring * a.cos(), r_ring * a.sin(), z)
                        * Mat4::rot_z(a.to_degrees())
                        * Mat4::rot_y(tilt),
                );
            parts.push(pod);
        }
    }
    parts.push(Mesh::make_torus(rad * 0.32, rad * 0.035, 32, 10));
    Mesh::merge_all(&parts)
}

/// Build an editable `.bobby` script for any Parametric / Sacred / Biomorphic 3D archetype.
pub fn build_parametric_script(kind: &str) -> (&'static str, String) {
    let (title, body) = match kind.trim().to_lowercase().as_str() {
        "torus_knot" => (
            "Parametric Torus Knot (3,5)",
            "let p = 3\nlet q = 5\nlet major = 0.24\nlet minor = 0.095\nlet tube = 0.032\n\
             part knot = torus_knot(p=p, q=q, major=major, minor=minor, tube=tube, segs=128, tube_segs=18) | mat(color=\"#9b4dff\", metallic=0.88, roughness=0.14, clearcoat=0.9)\n\
             part core = icosahedron(radius=0.095, subdiv=1, cage_r=0.008) | mat(color=\"#ff2247\", metallic=0.6, roughness=0.18, emit=\"#ff2247\", emit_strength=1.4)\n",
        ),
        "flower_of_life" => (
            "3D Flower of Life Manifold",
            "let radius = 0.34\nlet rings = 2\nlet tube = 0.014\n\
             part flower = flower_of_life(radius=radius, rings=rings, tube=tube, segs=28) | mat(color=\"#b474ff\", metallic=0.9, roughness=0.12, clearcoat=0.85)\n\
             part bindu = biomorphic_cell(radius=0.075, lobes=6, freq=3, amp=0.22, segs=24) | mat(color=\"#ff2247\", metallic=0.5, roughness=0.2, emit=\"#ff2247\", emit_strength=1.2)\n",
        ),
        "metatrons_cube" => (
            "3D Metatron's Cube",
            "let radius = 0.32\nlet node_r = 0.024\nlet strut_r = 0.007\n\
             part metatron = metatrons_cube(radius=radius, node_r=node_r, strut_r=strut_r) | mat(color=\"#c084fc\", metallic=0.92, roughness=0.14, clearcoat=0.8)\n\
             part heart = dodecahedron(radius=0.16, strut_r=0.006) | mat(color=\"#ff2247\", metallic=0.75, roughness=0.18, emit=\"#ff2247\", emit_strength=1.1)\n",
        ),
        "vesica_piscis" => (
            "3D Vesica Piscis Portal",
            "let radius = 0.24\nlet tube = 0.018\n\
             part vesica = vesica_piscis(radius=radius, tube=tube, rings=3) | mat(color=\"#9b4dff\", metallic=0.85, roughness=0.15, clearcoat=0.9)\n\
             part liquid_core = biomorphic_cell(radius=0.11, lobes=4, freq=4, amp=0.30, segs=28) | mat(color=\"#ff2247\", metallic=0.35, roughness=0.08, transmission=0.65, ior=1.45)\n",
        ),
        "sri_yantra" => (
            "3D Sri Yantra Temple",
            "let radius = 0.32\nlet layers = 4\nlet height = 0.14\n\
             part yantra = sri_yantra(radius=radius, layers=layers, height=height) | mat(color=\"#9b4dff\", metallic=0.86, roughness=0.16, clearcoat=0.8)\n",
        ),
        "fibonacci_spiral" => (
            "3D Fibonacci Phyllotaxis",
            "let count = 64\nlet radius = 0.34\nlet pod_r = 0.022\n\
             part spiral = fibonacci_spiral(count=count, radius=radius, pod_r=pod_r, height=0.16) | mat(color=\"#a855f7\", metallic=0.82, roughness=0.16, clearcoat=0.85)\n\
             part halo = torus(0.35, 0.012, segs=48, tube_segs=14) | mat(color=\"#ff2247\", metallic=0.7, roughness=0.18, emit=\"#ff2247\", emit_strength=1.2)\n",
        ),
        "icosahedron" => (
            "Geodesic Icosahedron Cage",
            "let radius = 0.28\n\
             part outer_cage = icosahedron(radius=radius, subdiv=1, cage_r=0.009) | mat(color=\"#c084fc\", metallic=0.92, roughness=0.12)\n\
             part inner_solid = icosahedron(radius=radius * 0.56, subdiv=0, cage_r=0) | mat(color=\"#ff2247\", metallic=0.5, roughness=0.15, emit=\"#ff2247\", emit_strength=0.9)\n",
        ),
        "dodecahedron" => (
            "Sacred Dodecahedron Frame",
            "let radius = 0.30\n\
             part dodeca = dodecahedron(radius=radius, strut_r=0.011) | mat(color=\"#9b4dff\", metallic=0.92, roughness=0.14)\n\
             part inner_knot = torus_knot(p=2, q=3, major=0.12, minor=0.045, tube=0.016, segs=96, tube_segs=14) | mat(color=\"#ff2247\", metallic=0.7, roughness=0.16, emit=\"#ff2247\", emit_strength=1.1)\n",
        ),
        "biomorphic_cell" => (
            "Fourier Biomorphic Membrane",
            "let radius = 0.26\nlet lobes = 5\nlet freq = 4\nlet amp = 0.32\n\
             part cell = biomorphic_cell(radius=radius, lobes=lobes, freq=freq, amp=amp, segs=44) | mat(color=\"#a855f7\", metallic=0.65, roughness=0.12, clearcoat=0.95)\n",
        ),
        "neural_network" => (
            "3D Neural Ganglia Web",
            "let radius = 0.32\nlet nodes = 20\n\
             part web = neural_network(radius=radius, nodes=nodes, tube_r=0.008, seed=108) | mat(color=\"#9b4dff\", metallic=0.82, roughness=0.16, emit=\"#ff2247\", emit_strength=0.55)\n",
        ),
        "coral_branch" => (
            "Recursive Biomorphic Coral",
            "let radius = 0.34\nlet depth = 3\nlet spread = 34\n\
             part coral = coral_branch(radius=radius, depth=depth, spread=spread, seed=77) | mat(color=\"#ff2247\", metallic=0.55, roughness=0.22, clearcoat=0.75)\n",
        ),
        "recursive_fractal" => (
            "3D Recursive Octahedral Fractal",
            "let radius = 0.34\nlet depth = 2\n\
             part fractal = recursive_fractal(radius=radius, depth=depth) | mat(color=\"#9b4dff\", metallic=0.88, roughness=0.14, clearcoat=0.85)\n",
        ),
        _ => (
            "3D Sacred Mandala Bloom",
            "let radius = 0.32\nlet petals = 12\nlet layers = 3\n\
             part mandala = mandala_bloom(radius=radius, petals=petals, layers=layers, wave=0.35) | mat(color=\"#9b4dff\", metallic=0.85, roughness=0.15, clearcoat=0.85)\n",
        ),
    };
    let full = format!(
        "// JackJester Parametric 3D — {}\n{}\n\
         camera(pos=[0.0, -0.82, 0.48], target=[0.0, 0.0, 0.0], fov=42)\n\
         light area(pos=[0.8, -0.7, 1.1], target=[0, 0, 0], size=[0.6, 0.6], power=60, color=\"#e9d5ff\")\n\
         light point(pos=[-0.6, 0.5, 0.6], power=45, radius=0.06, color=\"#ff4d6d\")\n\
         env solid(color=\"#07060a\")\n\
         render(width=800, height=800, spp=24, bounces=6, denoise=true)\n",
        title, body
    );
    (title, full)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::eval_script_at;

    #[test]
    fn parametric_sacred_and_biomorphic_3d_meshes_are_valid_and_nonempty() {
        let kinds = [
            "torus_knot",
            "flower_of_life",
            "metatrons_cube",
            "vesica_piscis",
            "sri_yantra",
            "fibonacci_spiral",
            "icosahedron",
            "dodecahedron",
            "biomorphic_cell",
            "neural_network",
            "coral_branch",
            "recursive_fractal",
            "mandala_bloom",
        ];
        for k in kinds {
            let (_title, src) = build_parametric_script(k);
            let scene = eval_script_at(&src, None, 0.0, 0, 0.0)
                .unwrap_or_else(|e| panic!("parametric '{}' script failed: {}\n{}", k, e, src));
            assert!(!scene.parts.is_empty(), "parametric '{}' produced 0 parts", k);
            for p in &scene.parts {
                assert!(!p.mesh.verts.is_empty() && !p.mesh.tris.is_empty(), "empty mesh in '{}'", k);
                for v in &p.mesh.verts {
                    assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite(), "NaN vertex in '{}'", k);
                }
            }
        }
    }
}
