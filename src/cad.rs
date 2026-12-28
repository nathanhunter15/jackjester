use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::json::Json;
use crate::math::{Aabb, Vec3, PI, TAU};
use crate::mesh::Mesh;
use crate::scene::{Material, Part, Scene};

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CadFeature {
    pub kind: String,        // "cylinder_bore", "cylinder_boss", "planar_face", "circle_edge", "sphere"
    pub label: String,       // e.g. "Cylinder Ø12.000 mm"
    pub center: Vec3,        // meters
    pub axis: Vec3,          // unit normal/axis
    pub radius_m: f64,       // meters (0 for planes)
    pub depth_m: f64,        // meters (for cylinders)
    pub area_m2: f64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CadImportResult {
    pub format: String,
    pub source_units: String,
    pub unit_scale_to_m: f64,
    pub parts: Vec<Part>,
    pub features: Vec<CadFeature>,
    pub entity_count: usize,
    pub metadata: Vec<(String, String)>,
}

/// Import a CAD or 3D file (.step, .stp, .stl, .obj, .ply, .3mf, .dxf) into Bobby Parts
/// with exact double-precision coordinates converted to meters and analytical feature metadata.
pub fn import_cad_file(path: &Path, units_override: Option<&str>) -> Result<CadImportResult, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let bytes = std::fs::read(path)
        .map_err(|e| format!("failed to read CAD file '{}': {}", path.display(), e))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("cad_part")
        .to_string();

    import_cad_bytes(&bytes, &ext, &stem, units_override)
}

pub fn import_cad_bytes(
    bytes: &[u8],
    ext: &str,
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    match ext.to_lowercase().as_str() {
        "step" | "stp" => parse_step(bytes, default_name, units_override),
        "stl" => parse_stl(bytes, default_name, units_override),
        "obj" => parse_obj(bytes, default_name, units_override),
        "ply" => parse_ply(bytes, default_name, units_override),
        "3mf" => parse_3mf(bytes, default_name, units_override),
        "dxf" => parse_dxf(bytes, default_name, units_override),
        other => Err(format!(
            "unsupported CAD/mesh format '.{}' (supported: .step, .stp, .stl, .obj, .ply, .3mf, .dxf)",
            other
        )),
    }
}

fn unit_to_scale(u: &str) -> Option<(String, f64)> {
    match u.trim().to_lowercase().as_str() {
        "mm" | "millimeter" | "millimeters" | "millimetre" => Some(("mm".into(), 0.001)),
        "cm" | "centimeter" | "centimeters" => Some(("cm".into(), 0.01)),
        "m" | "meter" | "meters" | "metre" => Some(("m".into(), 1.0)),
        "in" | "inch" | "inches" => Some(("in".into(), 0.0254)),
        "ft" | "foot" | "feet" => Some(("ft".into(), 0.3048)),
        "um" | "micron" => Some(("um".into(), 1e-6)),
        _ => None,
    }
}

// ==================== ISO 10303-21 STEP (.step / .stp) READER ====================

struct StepEntity {
    kind: String,
    raw_args: String,
}

fn parse_step(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("ISO-10303-21") && !text.contains("DATA;") {
        return Err("not a valid ISO-10303-21 STEP ASCII file".into());
    }

    // Strip /* ... */ comments and unfold multi-line entity statements ending with `;`
    let cleaned = strip_step_comments(&text);
    let mut entities: HashMap<u32, StepEntity> = HashMap::new();
    let mut metadata: Vec<(String, String)> = Vec::new();

    // Extract HEADER FILE_NAME / FILE_DESCRIPTION if present
    if let Some(h_start) = cleaned.find("HEADER;") {
        if let Some(h_end) = cleaned[h_start..].find("ENDSEC;") {
            let header = &cleaned[h_start..h_start + h_end];
            for stmt in header.split(';') {
                let s = stmt.trim();
                if s.starts_with("FILE_NAME") {
                    metadata.push(("step_header".into(), s.to_string()));
                } else if s.starts_with("FILE_SCHEMA") {
                    metadata.push(("step_schema".into(), s.to_string()));
                }
            }
        }
    }

    let data_section = cleaned
        .find("DATA;")
        .map(|i| &cleaned[i + 5..])
        .unwrap_or(&cleaned);
    let data_section = data_section
        .find("ENDSEC;")
        .map(|i| &data_section[..i])
        .unwrap_or(data_section);

    for stmt in data_section.split(';') {
        let s = stmt.trim();
        if !s.starts_with('#') {
            continue;
        }
        let Some((id_str, rhs)) = s[1..].split_once('=') else {
            continue;
        };
        let Ok(id) = id_str.trim().parse::<u32>() else {
            continue;
        };
        let rhs = rhs.trim();
        // Handle simple `ENTITY_NAME(args)` and complex `(ENTITY_A(...) ENTITY_B(...))`
        if rhs.starts_with('(') {
            entities.insert(
                id,
                StepEntity {
                    kind: "COMPLEX".into(),
                    raw_args: rhs.to_string(),
                },
            );
        } else if let Some(lp) = rhs.find('(') {
            let kind = rhs[..lp].trim().to_uppercase();
            let inner = rhs[lp + 1..].trim();
            let raw_args = inner.strip_suffix(')').unwrap_or(inner).to_string();
            entities.insert(id, StepEntity { kind, raw_args });
        }
    }

    // Detect length units from SI_UNIT / CONVERSION_BASED_UNIT
    let mut detected_unit = "mm".to_string();
    let mut scale = 0.001f64;
    for ent in entities.values() {
        let up = format!("{} {}", ent.kind, ent.raw_args).to_uppercase();
        if up.contains("LENGTH_UNIT") || up.contains("SI_UNIT") {
            if up.contains(".MILLI.") && up.contains(".METRE.") {
                detected_unit = "mm".into();
                scale = 0.001;
            } else if up.contains(".CENTI.") && up.contains(".METRE.") {
                detected_unit = "cm".into();
                scale = 0.01;
            } else if up.contains("SI_UNIT($,.METRE.)") || up.contains("SI_UNIT( $ , .METRE. )") {
                detected_unit = "m".into();
                scale = 1.0;
            }
        }
        if ent.kind == "CONVERSION_BASED_UNIT" && up.contains("INCH") {
            detected_unit = "in".into();
            scale = 0.0254;
        }
    }
    if let Some(ov) = units_override {
        if let Some((u, s)) = unit_to_scale(ov) {
            detected_unit = u;
            scale = s;
        }
    }

    // Parse CARTESIAN_POINT, DIRECTION, AXIS2_PLACEMENT_3D, VERTEX_POINT
    let mut points: HashMap<u32, Vec3> = HashMap::new();
    let mut dirs: HashMap<u32, Vec3> = HashMap::new();
    for (&id, ent) in &entities {
        match ent.kind.as_str() {
            "CARTESIAN_POINT" => {
                if let Some(v) = parse_step_vec3(&ent.raw_args) {
                    points.insert(id, v * scale);
                }
            }
            "DIRECTION" => {
                if let Some(v) = parse_step_vec3(&ent.raw_args) {
                    dirs.insert(id, v.normalize());
                }
            }
            _ => {}
        }
    }

    #[derive(Clone, Copy)]
    struct Axis2 {
        origin: Vec3,
        z: Vec3,
        x: Vec3,
        y: Vec3,
    }
    let mut axes: HashMap<u32, Axis2> = HashMap::new();
    for (&id, ent) in &entities {
        if ent.kind == "AXIS2_PLACEMENT_3D" {
            let refs = extract_step_refs(&ent.raw_args);
            let origin = refs.first().and_then(|r| points.get(r)).copied().unwrap_or(Vec3::ZERO);
            let z = refs.get(1).and_then(|r| dirs.get(r)).copied().unwrap_or(Vec3::Z).normalize();
            let raw_x = refs.get(2).and_then(|r| dirs.get(r)).copied().unwrap_or_else(|| {
                if z.z.abs() < 0.9 { Vec3::Z.cross(z) } else { Vec3::X.cross(z) }
            });
            let x = (raw_x - z * raw_x.dot(z)).try_normalize().unwrap_or(Vec3::X);
            let y = z.cross(x).normalize();
            axes.insert(id, Axis2 { origin, z, x, y });
        }
    }

    let mut vert_pts: HashMap<u32, Vec3> = HashMap::new();
    for (&id, ent) in &entities {
        if ent.kind == "VERTEX_POINT" {
            if let Some(r) = extract_step_refs(&ent.raw_args).first() {
                if let Some(&p) = points.get(r) {
                    vert_pts.insert(id, p);
                }
            }
        }
    }

    // Parse CIRCLE / ELLIPSE / LINE curves and EDGE_CURVE
    #[derive(Clone)]
    enum Curve {
        Line,
        Circle { axis: Axis2, radius: f64 },
    }
    let mut curves: HashMap<u32, Curve> = HashMap::new();
    for (&id, ent) in &entities {
        match ent.kind.as_str() {
            "LINE" => {
                curves.insert(id, Curve::Line);
            }
            "CIRCLE" => {
                let refs = extract_step_refs(&ent.raw_args);
                let nums = extract_step_trailing_numbers(&ent.raw_args);
                if let (Some(ax), Some(&rad)) = (refs.first().and_then(|r| axes.get(r)), nums.last()) {
                    curves.insert(id, Curve::Circle { axis: *ax, radius: rad.abs() * scale });
                }
            }
            _ => {}
        }
    }

    #[derive(Clone)]
    struct EdgeCurve {
        v0: Vec3,
        v1: Vec3,
        curve_id: u32,
        same_sense: bool,
    }
    let mut edges: HashMap<u32, EdgeCurve> = HashMap::new();
    for (&id, ent) in &entities {
        if ent.kind == "EDGE_CURVE" {
            let refs = extract_step_refs(&ent.raw_args);
            if refs.len() >= 3 {
                if let (Some(&v0), Some(&v1)) = (vert_pts.get(&refs[0]), vert_pts.get(&refs[1])) {
                    let same_sense = !ent.raw_args.to_uppercase().contains(".F.");
                    edges.insert(
                        id,
                        EdgeCurve {
                            v0,
                            v1,
                            curve_id: refs[2],
                            same_sense,
                        },
                    );
                }
            }
        }
    }

    // Helper: sample an ORIENTED_EDGE into a polyline of 3D points
    let sample_oriented_edge = |oe_id: u32, segs_circle: usize| -> Vec<Vec3> {
        let Some(oe) = entities.get(&oe_id) else {
            return Vec::new();
        };
        let refs = extract_step_refs(&oe.raw_args);
        let Some(&ec_id) = refs.last() else {
            return Vec::new();
        };
        let Some(ec) = edges.get(&ec_id) else {
            return Vec::new();
        };
        let orient = !oe.raw_args.to_uppercase().contains(".F.");
        let (start, end) = if orient { (ec.v0, ec.v1) } else { (ec.v1, ec.v0) };

        if let Some(&Curve::Circle { axis, radius }) = curves.get(&ec.curve_id) {
            if radius > 1e-9 {
                let d0 = start - axis.origin;
                let d1 = end - axis.origin;
                let a0 = d0.dot(axis.y).atan2(d0.dot(axis.x));
                let a1 = d1.dot(axis.y).atan2(d1.dot(axis.x));
                let full_circle = (start - end).len() < 1e-6;
                let mut sweep = if full_circle {
                    if orient == ec.same_sense { TAU } else { -TAU }
                } else {
                    let mut diff = a1 - a0;
                    if orient == ec.same_sense {
                        while diff <= 1e-6 {
                            diff += TAU;
                        }
                    } else {
                        while diff >= -1e-6 {
                            diff -= TAU;
                        }
                    }
                    diff
                };
                if sweep.abs() < 1e-6 {
                    sweep = TAU;
                }
                let steps = ((sweep.abs() / TAU) * segs_circle as f64).ceil().max(4.0) as usize;
                let mut pts = Vec::with_capacity(steps);
                for k in 0..steps {
                    let ang = a0 + sweep * (k as f64 / steps as f64);
                    pts.push(axis.origin + (axis.x * ang.cos() + axis.y * ang.sin()) * radius);
                }
                return pts;
            }
        }
        vec![start]
    };

    // Helper: sample an EDGE_LOOP into a closed polygon
    let sample_loop = |loop_id: u32, segs_circle: usize| -> Vec<Vec3> {
        let Some(lp) = entities.get(&loop_id) else {
            return Vec::new();
        };
        let refs = extract_step_refs(&lp.raw_args);
        let mut pts = Vec::new();
        for r in refs {
            let ep = sample_oriented_edge(r, segs_circle);
            for p in ep {
                if let Some(&last) = pts.last() {
                    if (p - last).len() < 1e-6 {
                        continue;
                    }
                }
                pts.push(p);
            }
        }
        if pts.len() >= 2 && (pts[0] - *pts.last().unwrap()).len() < 1e-6 {
            pts.pop();
        }
        pts
    };

    // Tessellate all ADVANCED_FACE entities (PLANE, CYLINDRICAL_SURFACE, CONICAL_SURFACE, SPHERICAL_SURFACE, TOROIDAL_SURFACE)
    let mut verts: Vec<Vec3> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut features: Vec<CadFeature> = Vec::new();

    for ent in entities.values() {
        if ent.kind != "ADVANCED_FACE" {
            continue;
        }
        let refs = extract_step_refs(&ent.raw_args);
        if refs.len() < 2 {
            continue;
        }
        let surf_id = *refs.last().unwrap();
        let bound_ids = &refs[..refs.len() - 1];
        let same_sense = !ent.raw_args.to_uppercase().contains(".F.");

        let mut outer_loop: Vec<Vec3> = Vec::new();
        let mut inner_loops: Vec<Vec<Vec3>> = Vec::new();

        for &bid in bound_ids {
            let Some(b_ent) = entities.get(&bid) else {
                continue;
            };
            let b_refs = extract_step_refs(&b_ent.raw_args);
            let Some(&loop_id) = b_refs.first() else {
                continue;
            };
            let mut loop_pts = sample_loop(loop_id, 40);
            if b_ent.raw_args.to_uppercase().contains(".F.") {
                loop_pts.reverse();
            }
            if loop_pts.len() < 3 {
                continue;
            }
            if b_ent.kind == "FACE_OUTER_BOUND" && outer_loop.is_empty() {
                outer_loop = loop_pts;
            } else {
                inner_loops.push(loop_pts);
            }
        }
        if outer_loop.is_empty() && !inner_loops.is_empty() {
            outer_loop = inner_loops.remove(0);
        }

        let Some(surf) = entities.get(&surf_id) else {
            continue;
        };
        let surf_refs = extract_step_refs(&surf.raw_args);
        let surf_nums = extract_step_trailing_numbers(&surf.raw_args);

        match surf.kind.as_str() {
            "PLANE" => {
                if outer_loop.len() < 3 {
                    continue;
                }
                let ax = surf_refs.first().and_then(|r| axes.get(r)).copied().unwrap_or(Axis2 {
                    origin: outer_loop[0],
                    z: Vec3::Z,
                    x: Vec3::X,
                    y: Vec3::Y,
                });
                let normal = if same_sense { ax.z } else { -ax.z };
                let u_ax = ax.x;
                let v_ax = normal.cross(u_ax).normalize();

                // Project outer + inner holes into 2D, bridge holes, and ear-clip triangulate!
                let to_2d = |p: Vec3| -> (f64, f64) {
                    let d = p - ax.origin;
                    (d.dot(u_ax), d.dot(v_ax))
                };
                let mut outer_2d: Vec<(f64, f64)> = outer_loop.iter().map(|&p| to_2d(p)).collect();
                if poly_area_2d(&outer_2d) < 0.0 {
                    outer_2d.reverse();
                    outer_loop.reverse();
                }

                let mut holes_2d: Vec<(Vec<(f64, f64)>, Vec<Vec3>)> = Vec::new();
                for mut hl in inner_loops {
                    let mut h2: Vec<(f64, f64)> = hl.iter().map(|&p| to_2d(p)).collect();
                    if poly_area_2d(&h2) > 0.0 {
                        h2.reverse();
                        hl.reverse();
                    }
                    holes_2d.push((h2, hl));
                }

                let (merged_2d, merged_3d) = bridge_holes_2d(outer_2d, outer_loop, holes_2d);
                let face_tris = ear_clip_2d(&merged_2d);
                let base = verts.len() as u32;
                verts.extend_from_slice(&merged_3d);
                let mut area = 0.0;
                for [a, b, c] in face_tris {
                    let p0 = merged_3d[a];
                    let p1 = merged_3d[b];
                    let p2 = merged_3d[c];
                    area += 0.5 * (p1 - p0).cross(p2 - p0).len();
                    tris.push([base + a as u32, base + b as u32, base + c as u32]);
                }
                if area > 1e-7 {
                    features.push(CadFeature {
                        kind: "planar_face".into(),
                        label: format!("Planar face ({:.1} mm²)", area * 1e6),
                        center: ax.origin,
                        axis: normal,
                        radius_m: 0.0,
                        depth_m: 0.0,
                        area_m2: area,
                    });
                }
            }
            "CYLINDRICAL_SURFACE" => {
                let Some(ax) = surf_refs.first().and_then(|r| axes.get(r)).copied() else {
                    continue;
                };
                let radius = surf_nums.last().copied().unwrap_or(0.0).abs() * scale;
                if radius < 1e-7 {
                    continue;
                }
                // Determine Z extent and angular span from boundary loop vertices
                let all_pts: Vec<Vec3> = outer_loop
                    .iter()
                    .chain(inner_loops.iter().flatten())
                    .copied()
                    .collect();
                if all_pts.is_empty() {
                    continue;
                }
                let mut z_min = f64::INFINITY;
                let mut z_max = f64::NEG_INFINITY;
                for &p in &all_pts {
                    let z = (p - ax.origin).dot(ax.z);
                    z_min = z_min.min(z);
                    z_max = z_max.max(z);
                }
                let depth = (z_max - z_min).abs();
                if depth < 1e-7 {
                    continue;
                }
                let segs = 40usize;
                let base = verts.len() as u32;
                for s in 0..segs {
                    let ang = TAU * (s as f64 / segs as f64);
                    let radial = (ax.x * ang.cos() + ax.y * ang.sin()) * radius;
                    verts.push(ax.origin + ax.z * z_min + radial);
                    verts.push(ax.origin + ax.z * z_max + radial);
                }
                for s in 0..segs {
                    let n = (s + 1) % segs;
                    let b0 = base + (s * 2) as u32;
                    let t0 = b0 + 1;
                    let b1 = base + (n * 2) as u32;
                    let t1 = b1 + 1;
                    if same_sense {
                        tris.push([b0, b1, t1]);
                        tris.push([b0, t1, t0]);
                    } else {
                        tris.push([b0, t1, b1]);
                        tris.push([b0, t0, t1]);
                    }
                }
                let center = ax.origin + ax.z * ((z_min + z_max) * 0.5);
                let kind = if same_sense { "cylinder_boss" } else { "cylinder_bore" };
                features.push(CadFeature {
                    kind: kind.into(),
                    label: format!(
                        "{} Ø{:.3} mm × {:.3} mm",
                        if same_sense { "Shaft/Boss" } else { "Hole/Bore" },
                        radius * 2000.0,
                        depth * 1000.0
                    ),
                    center,
                    axis: ax.z,
                    radius_m: radius,
                    depth_m: depth,
                    area_m2: TAU * radius * depth,
                });
            }
            "CONICAL_SURFACE" => {
                let Some(ax) = surf_refs.first().and_then(|r| axes.get(r)).copied() else {
                    continue;
                };
                if surf_nums.len() < 2 {
                    continue;
                }
                let r0 = surf_nums[surf_nums.len() - 2].abs() * scale;
                let semi_angle = surf_nums[surf_nums.len() - 1];
                let all_pts: Vec<Vec3> = outer_loop.iter().chain(inner_loops.iter().flatten()).copied().collect();
                let mut z_min = f64::INFINITY;
                let mut z_max = f64::NEG_INFINITY;
                for &p in &all_pts {
                    let z = (p - ax.origin).dot(ax.z);
                    z_min = z_min.min(z);
                    z_max = z_max.max(z);
                }
                let r_lo = (r0 + z_min * semi_angle.tan()).max(0.0);
                let r_hi = (r0 + z_max * semi_angle.tan()).max(0.0);
                let segs = 40usize;
                let base = verts.len() as u32;
                for s in 0..segs {
                    let ang = TAU * (s as f64 / segs as f64);
                    let dir = ax.x * ang.cos() + ax.y * ang.sin();
                    verts.push(ax.origin + ax.z * z_min + dir * r_lo);
                    verts.push(ax.origin + ax.z * z_max + dir * r_hi);
                }
                for s in 0..segs {
                    let n = (s + 1) % segs;
                    let b0 = base + (s * 2) as u32;
                    let t0 = b0 + 1;
                    let b1 = base + (n * 2) as u32;
                    let t1 = b1 + 1;
                    if same_sense {
                        tris.push([b0, b1, t1]);
                        tris.push([b0, t1, t0]);
                    } else {
                        tris.push([b0, t1, b1]);
                        tris.push([b0, t0, t1]);
                    }
                }
            }
            "SPHERICAL_SURFACE" => {
                let Some(ax) = surf_refs.first().and_then(|r| axes.get(r)).copied() else {
                    continue;
                };
                let radius = surf_nums.last().copied().unwrap_or(0.0).abs() * scale;
                if radius > 1e-7 {
                    let mut sp = Mesh::make_sphere(radius, 36);
                    sp.translate(ax.origin.x, ax.origin.y, ax.origin.z);
                    if !same_sense {
                        sp.flip_normals();
                    }
                    let base = verts.len() as u32;
                    verts.extend_from_slice(&sp.verts);
                    for &[a, b, c] in &sp.tris {
                        tris.push([base + a, base + b, base + c]);
                    }
                    features.push(CadFeature {
                        kind: "sphere".into(),
                        label: format!("Sphere Ø{:.3} mm", radius * 2000.0),
                        center: ax.origin,
                        axis: Vec3::Z,
                        radius_m: radius,
                        depth_m: radius * 2.0,
                        area_m2: 4.0 * PI * radius * radius,
                    });
                }
            }
            _ => {
                // Fallback: fan-triangulate outer loop if available
                if outer_loop.len() >= 3 {
                    let base = verts.len() as u32;
                    verts.extend_from_slice(&outer_loop);
                    for k in 1..outer_loop.len() - 1 {
                        tris.push([base, base + k as u32, base + k as u32 + 1]);
                    }
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("STEP file contained no tessellatable faces (ensure B-Rep ADVANCED_FACE entities exist)".into());
    }

    let mut mesh = Mesh {
        verts,
        tris,
        is_sheet: false,
    };
    mesh.weld(1e-5);
    if mesh.signed_volume() < -1e-9 {
        mesh.flip_normals();
    }

    // Extract product name if present
    let mut part_name = default_name.to_string();
    for ent in entities.values() {
        if ent.kind == "PRODUCT" || ent.kind == "MANIFOLD_SOLID_BREP" {
            if let Some(first_str) = extract_first_step_string(&ent.raw_args) {
                if !first_str.is_empty() && first_str != "NONE" {
                    part_name = sanitize_name(&first_str);
                    break;
                }
            }
        }
    }

    let mut mat = Material::preset("steel").unwrap_or_default();
    mat.roughness = 0.28;

    Ok(CadImportResult {
        format: "STEP (ISO 10303-21)".into(),
        source_units: detected_unit,
        unit_scale_to_m: scale,
        parts: vec![Part {
            name: part_name,
            group: Some("CAD_Import".into()),
            mesh,
            material: mat,
            smooth_angle: 38.0,
        }],
        features,
        entity_count: entities.len(),
        metadata,
    })
}

fn strip_step_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

fn parse_step_vec3(args: &str) -> Option<Vec3> {
    let lp = args.find('(')?;
    let rp = args[lp..].find(')')?;
    let inner = &args[lp + 1..lp + rp];
    let nums: Vec<f64> = inner
        .split(',')
        .filter_map(|t| t.trim().parse::<f64>().ok())
        .collect();
    if nums.len() >= 3 {
        Some(Vec3::new(nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

fn extract_step_refs(args: &str) -> Vec<u32> {
    let mut refs = Vec::new();
    let bytes = args.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if let Ok(id) = args[start..i].parse::<u32>() {
                refs.push(id);
            }
        } else {
            i += 1;
        }
    }
    refs
}

fn extract_step_trailing_numbers(args: &str) -> Vec<f64> {
    let mut nums = Vec::new();
    for part in args.split(',') {
        let t = part.trim().trim_matches(|c| c == '(' || c == ')');
        if !t.starts_with('#') && !t.starts_with('\'') {
            if let Ok(n) = t.parse::<f64>() {
                nums.push(n);
            }
        }
    }
    nums
}

fn extract_first_step_string(args: &str) -> Option<String> {
    let s = args.find('\'')?;
    let e = args[s + 1..].find('\'')?;
    Some(args[s + 1..s + 1 + e].trim().to_string())
}

// ==================== STL (BINARY + ASCII) READER ====================

fn parse_stl(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    let is_binary = if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        bytes.len() == 84 + count * 50
    } else {
        false
    };

    let mut raw_verts: Vec<Vec3> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();

    if is_binary {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        raw_verts.reserve(count * 3);
        tris.reserve(count);
        for i in 0..count {
            let off = 84 + i * 50 + 12; // skip normal
            let v0 = read_f32_vec3(&bytes[off..off + 12]);
            let v1 = read_f32_vec3(&bytes[off + 12..off + 24]);
            let v2 = read_f32_vec3(&bytes[off + 24..off + 36]);
            let b = raw_verts.len() as u32;
            raw_verts.push(v0);
            raw_verts.push(v1);
            raw_verts.push(v2);
            tris.push([b, b + 1, b + 2]);
        }
    } else {
        let text = String::from_utf8_lossy(bytes);
        let mut cur = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("vertex ") {
                let nums: Vec<f64> = rest
                    .split_whitespace()
                    .filter_map(|s| s.parse::<f64>().ok())
                    .collect();
                if nums.len() >= 3 {
                    cur.push(Vec3::new(nums[0], nums[1], nums[2]));
                    if cur.len() == 3 {
                        let b = raw_verts.len() as u32;
                        raw_verts.extend_from_slice(&cur);
                        tris.push([b, b + 1, b + 2]);
                        cur.clear();
                    }
                }
            }
        }
    }

    if tris.is_empty() {
        return Err("STL file contained 0 triangles".into());
    }

    // Heuristic unit detection: STL models > 2.5 units across are almost always millimeters!
    let mut raw_bb = Aabb::EMPTY;
    for &v in &raw_verts {
        raw_bb.expand_point(v);
    }
    let max_dim = raw_bb.size().max_component();
    let (units, scale) = if let Some(ov) = units_override.and_then(unit_to_scale) {
        ov
    } else if max_dim > 2.5 {
        ("mm".into(), 0.001)
    } else {
        ("m".into(), 1.0)
    };

    for v in &mut raw_verts {
        *v = *v * scale;
    }

    let mut mesh = Mesh {
        verts: raw_verts,
        tris,
        is_sheet: false,
    };
    mesh.weld(1e-6);

    let features = detect_mesh_cad_features(&mesh);
    let mut mat = Material::preset("steel").unwrap_or_default();
    mat.roughness = 0.28;

    Ok(CadImportResult {
        format: if is_binary { "Binary STL" } else { "ASCII STL" }.into(),
        source_units: units,
        unit_scale_to_m: scale,
        parts: vec![Part {
            name: sanitize_name(default_name),
            group: Some("CAD_Import".into()),
            mesh,
            material: mat,
            smooth_angle: 35.0,
        }],
        features,
        entity_count: 1,
        metadata: vec![],
    })
}

fn read_f32_vec3(b: &[u8]) -> Vec3 {
    let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64;
    let y = f32::from_le_bytes([b[4], b[5], b[6], b[7]]) as f64;
    let z = f32::from_le_bytes([b[8], b[9], b[10], b[11]]) as f64;
    Vec3::new(x, y, z)
}

// ==================== OBJ READER ====================

fn parse_obj(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut global_verts: Vec<Vec3> = Vec::new();
    let mut groups: Vec<(String, Vec<[u32; 3]>)> = Vec::new();
    let mut cur_name = sanitize_name(default_name);
    let mut cur_tris: Vec<[u32; 3]> = Vec::new();

    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let toks: Vec<&str> = t.split_whitespace().collect();
        match toks[0] {
            "v" if toks.len() >= 4 => {
                if let (Ok(x), Ok(y), Ok(z)) = (
                    toks[1].parse::<f64>(),
                    toks[2].parse::<f64>(),
                    toks[3].parse::<f64>(),
                ) {
                    global_verts.push(Vec3::new(x, y, z));
                }
            }
            "o" | "g" if toks.len() >= 2 => {
                if !cur_tris.is_empty() {
                    groups.push((cur_name.clone(), std::mem::take(&mut cur_tris)));
                }
                cur_name = sanitize_name(toks[1]);
            }
            "f" if toks.len() >= 4 => {
                let mut idxs = Vec::new();
                for tok in &toks[1..] {
                    let v_str = tok.split('/').next().unwrap_or("");
                    if let Ok(iv) = v_str.parse::<isize>() {
                        let resolved = if iv < 0 {
                            (global_verts.len() as isize + iv) as usize
                        } else {
                            (iv - 1) as usize
                        };
                        if resolved < global_verts.len() {
                            idxs.push(resolved as u32);
                        }
                    }
                }
                for k in 1..idxs.len().saturating_sub(1) {
                    cur_tris.push([idxs[0], idxs[k], idxs[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if !cur_tris.is_empty() {
        groups.push((cur_name, cur_tris));
    }

    let mut raw_bb = Aabb::EMPTY;
    for &v in &global_verts {
        raw_bb.expand_point(v);
    }
    let (units, scale) = if let Some(ov) = units_override.and_then(unit_to_scale) {
        ov
    } else if raw_bb.size().max_component() > 5.0 {
        ("mm".into(), 0.001)
    } else {
        ("m".into(), 1.0)
    };
    for v in &mut global_verts {
        *v = *v * scale;
    }

    let mut parts = Vec::new();
    let mut all_features = Vec::new();
    for (name, gtris) in groups {
        let mut m = Mesh {
            verts: global_verts.clone(),
            tris: gtris,
            is_sheet: false,
        };
        m.weld(1e-6);
        all_features.extend(detect_mesh_cad_features(&m));
        parts.push(Part {
            name,
            group: Some("CAD_Import".into()),
            mesh: m,
            material: Material::preset("ceramic").unwrap_or_default(),
            smooth_angle: 40.0,
        });
    }
    if parts.is_empty() {
        return Err("OBJ file contained no faces".into());
    }
    Ok(CadImportResult {
        format: "Wavefront OBJ".into(),
        source_units: units,
        unit_scale_to_m: scale,
        parts,
        features: all_features,
        entity_count: global_verts.len(),
        metadata: vec![],
    })
}

// ==================== PLY (ASCII + BINARY LE) READER ====================

fn parse_ply(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    let header_end = bytes
        .windows(10)
        .position(|w| w == b"end_header")
        .ok_or("invalid PLY: missing end_header")?;
    let mut body_start = header_end + 10;
    while body_start < bytes.len() && (bytes[body_start] == b'\r' || bytes[body_start] == b'\n') {
        body_start += 1;
    }
    let header = String::from_utf8_lossy(&bytes[..header_end]);
    let mut is_binary = false;
    let mut n_verts = 0usize;
    let mut n_faces = 0usize;
    let mut in_vert = false;
    let mut vert_props: Vec<String> = Vec::new();

    for line in header.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        match toks[0] {
            "format" if toks.len() >= 2 => {
                is_binary = toks[1].contains("binary_little_endian");
            }
            "element" if toks.len() >= 3 => {
                in_vert = toks[1] == "vertex";
                if toks[1] == "vertex" {
                    n_verts = toks[2].parse().unwrap_or(0);
                } else if toks[1] == "face" {
                    n_faces = toks[2].parse().unwrap_or(0);
                }
            }
            "property" if in_vert && toks.len() >= 3 => {
                vert_props.push(toks[1].to_string());
            }
            _ => {}
        }
    }

    let mut verts = Vec::with_capacity(n_verts);
    let mut tris = Vec::with_capacity(n_faces);

    if !is_binary {
        let body = String::from_utf8_lossy(&bytes[body_start..]);
        let mut lines = body.lines().filter(|l| !l.trim().is_empty());
        for _ in 0..n_verts {
            if let Some(l) = lines.next() {
                let nums: Vec<f64> = l.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if nums.len() >= 3 {
                    verts.push(Vec3::new(nums[0], nums[1], nums[2]));
                }
            }
        }
        for _ in 0..n_faces {
            if let Some(l) = lines.next() {
                let nums: Vec<usize> = l.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if nums.len() >= 4 {
                    let k = nums[0];
                    for i in 1..k.saturating_sub(1) {
                        if i + 2 < nums.len() {
                            tris.push([nums[1] as u32, nums[1 + i] as u32, nums[2 + i] as u32]);
                        }
                    }
                }
            }
        }
    } else {
        let mut pos = body_start;
        let prop_size = |ty: &str| -> usize {
            match ty {
                "char" | "uchar" | "int8" | "uint8" => 1,
                "short" | "ushort" | "int16" | "uint16" => 2,
                "double" | "float64" => 8,
                _ => 4,
            }
        };
        let stride: usize = vert_props.iter().map(|p| prop_size(p)).sum();
        for _ in 0..n_verts {
            if pos + stride > bytes.len() {
                break;
            }
            let v = read_f32_vec3(&bytes[pos..pos + 12]);
            verts.push(v);
            pos += stride;
        }
        for _ in 0..n_faces {
            if pos >= bytes.len() {
                break;
            }
            let k = bytes[pos] as usize;
            pos += 1;
            if pos + k * 4 > bytes.len() {
                break;
            }
            let mut idxs = Vec::with_capacity(k);
            for _ in 0..k {
                let idx = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
                idxs.push(idx);
                pos += 4;
            }
            for i in 1..idxs.len().saturating_sub(1) {
                tris.push([idxs[0], idxs[i], idxs[i + 1]]);
            }
        }
    }

    let mut raw_bb = Aabb::EMPTY;
    for &v in &verts {
        raw_bb.expand_point(v);
    }
    let (units, scale) = if let Some(ov) = units_override.and_then(unit_to_scale) {
        ov
    } else if raw_bb.size().max_component() > 2.5 {
        ("mm".into(), 0.001)
    } else {
        ("m".into(), 1.0)
    };
    for v in &mut verts {
        *v = *v * scale;
    }

    let mut mesh = Mesh {
        verts,
        tris,
        is_sheet: false,
    };
    mesh.weld(1e-6);
    let features = detect_mesh_cad_features(&mesh);

    Ok(CadImportResult {
        format: if is_binary { "Binary PLY" } else { "ASCII PLY" }.into(),
        source_units: units,
        unit_scale_to_m: scale,
        parts: vec![Part {
            name: sanitize_name(default_name),
            group: Some("CAD_Import".into()),
            mesh,
            material: Material::preset("steel").unwrap_or_default(),
            smooth_angle: 35.0,
        }],
        features,
        entity_count: n_verts,
        metadata: vec![],
    })
}

// ==================== 3MF (ZIP + XML) READER ====================

fn parse_3mf(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    // Extract 3D/3dmodel.model from STORE ZIP archive
    let model_xml = extract_zip_store_entry(bytes, "3D/3dmodel.model")
        .or_else(|| extract_zip_store_entry(bytes, "3d/3dmodel.model"))
        .ok_or("could not read uncompressed 3D/3dmodel.model from 3MF archive")?;
    let text = String::from_utf8_lossy(&model_xml);

    let detected_unit = extract_xml_attr(&text, "unit").unwrap_or_else(|| "millimeter".into());
    let (units, scale) = if let Some(ov) = units_override.and_then(unit_to_scale) {
        ov
    } else {
        unit_to_scale(&detected_unit).unwrap_or(("mm".into(), 0.001))
    };

    let mut parts = Vec::new();
    let mut all_features = Vec::new();
    let mut cursor = 0usize;
    let mut obj_idx = 0usize;

    while let Some(rel) = text[cursor..].find("<object ") {
        let start = cursor + rel;
        let Some(end_rel) = text[start..].find("</object>") else {
            break;
        };
        let block = &text[start..start + end_rel];
        cursor = start + end_rel + 9;
        obj_idx += 1;

        let name = extract_xml_attr(block, "name")
            .map(|s| sanitize_name(&s))
            .unwrap_or_else(|| format!("{}_{}", sanitize_name(default_name), obj_idx));

        let mut verts = Vec::new();
        let mut tris = Vec::new();

        let mut vcur = 0;
        while let Some(vr) = block[vcur..].find("<vertex ") {
            let vs = vcur + vr;
            let Some(ve) = block[vs..].find('>') else { break };
            let tag = &block[vs..vs + ve];
            vcur = vs + ve + 1;
            let x: f64 = extract_xml_attr(tag, "x").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let y: f64 = extract_xml_attr(tag, "y").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let z: f64 = extract_xml_attr(tag, "z").and_then(|s| s.parse().ok()).unwrap_or(0.0);
            verts.push(Vec3::new(x * scale, y * scale, z * scale));
        }

        let mut tcur = 0;
        while let Some(tr) = block[tcur..].find("<triangle ") {
            let ts = tcur + tr;
            let Some(te) = block[ts..].find('>') else { break };
            let tag = &block[ts..ts + te];
            tcur = ts + te + 1;
            let v1: u32 = extract_xml_attr(tag, "v1").and_then(|s| s.parse().ok()).unwrap_or(0);
            let v2: u32 = extract_xml_attr(tag, "v2").and_then(|s| s.parse().ok()).unwrap_or(0);
            let v3: u32 = extract_xml_attr(tag, "v3").and_then(|s| s.parse().ok()).unwrap_or(0);
            if (v1 as usize) < verts.len() && (v2 as usize) < verts.len() && (v3 as usize) < verts.len() {
                tris.push([v1, v2, v3]);
            }
        }

        if !tris.is_empty() {
            let mut m = Mesh { verts, tris, is_sheet: false };
            m.weld(1e-6);
            all_features.extend(detect_mesh_cad_features(&m));
            parts.push(Part {
                name,
                group: Some("CAD_Import".into()),
                mesh: m,
                material: Material::preset("plastic").unwrap_or_default(),
                smooth_angle: 35.0,
            });
        }
    }

    if parts.is_empty() {
        return Err("3MF archive contained no mesh objects".into());
    }

    Ok(CadImportResult {
        format: "3MF".into(),
        source_units: units,
        unit_scale_to_m: scale,
        parts,
        features: all_features,
        entity_count: obj_idx,
        metadata: vec![],
    })
}

fn extract_zip_store_entry(zip: &[u8], target: &str) -> Option<Vec<u8>> {
    let mut i = 0;
    while i + 30 <= zip.len() {
        if &zip[i..i + 4] != b"PK\x03\x04" {
            break;
        }
        let method = u16::from_le_bytes([zip[i + 8], zip[i + 9]]);
        let comp_size = u32::from_le_bytes([zip[i + 18], zip[i + 19], zip[i + 20], zip[i + 21]]) as usize;
        let name_len = u16::from_le_bytes([zip[i + 26], zip[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([zip[i + 28], zip[i + 29]]) as usize;
        let name_start = i + 30;
        let data_start = name_start + name_len + extra_len;
        if data_start + comp_size > zip.len() {
            break;
        }
        let name = String::from_utf8_lossy(&zip[name_start..name_start + name_len]);
        if name.eq_ignore_ascii_case(target) && method == 0 {
            return Some(zip[data_start..data_start + comp_size].to_vec());
        }
        i = data_start + comp_size;
    }
    None
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let pat = format!("{}=\"", attr);
    let idx = tag.find(&pat)?;
    let rest = &tag[idx + pat.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

// ==================== DXF (2D/3D AutoCAD) READER ====================

fn parse_dxf(
    bytes: &[u8],
    default_name: &str,
    units_override: Option<&str>,
) -> Result<CadImportResult, String> {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().map(|l| l.trim()).collect();

    let mut units = "mm".to_string();
    let mut scale = 0.001f64;
    let mut verts: Vec<Vec3> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut features: Vec<CadFeature> = Vec::new();
    let mut poly_pts: Vec<(f64, f64)> = Vec::new();

    let mut i = 0;
    while i + 1 < lines.len() {
        let code = lines[i];
        let val = lines[i + 1];
        if code == "9" && val == "$INSUNITS" && i + 3 < lines.len() {
            match lines[i + 3] {
                "1" => { units = "in".into(); scale = 0.0254; }
                "4" => { units = "mm".into(); scale = 0.001; }
                "5" => { units = "cm".into(); scale = 0.01; }
                "6" => { units = "m".into(); scale = 1.0; }
                _ => {}
            }
        }
        if code == "0" && val == "CIRCLE" {
            let (mut cx, mut cy, mut cz, mut r) = (0.0, 0.0, 0.0, 0.0);
            i += 2;
            while i + 1 < lines.len() && lines[i] != "0" {
                match lines[i] {
                    "10" => cx = lines[i + 1].parse().unwrap_or(0.0),
                    "20" => cy = lines[i + 1].parse().unwrap_or(0.0),
                    "30" => cz = lines[i + 1].parse().unwrap_or(0.0),
                    "40" => r = lines[i + 1].parse().unwrap_or(0.0),
                    _ => {}
                }
                i += 2;
            }
            if r > 0.0 {
                let s = units_override.and_then(unit_to_scale).map(|x| x.1).unwrap_or(scale);
                let mut cyl = Mesh::make_cylinder(r * s, r * s, 0.004, 36);
                cyl.translate(cx * s, cy * s, cz * s);
                let b = verts.len() as u32;
                verts.extend_from_slice(&cyl.verts);
                for &[a, bb, c] in &cyl.tris {
                    tris.push([b + a, b + bb, b + c]);
                }
                features.push(CadFeature {
                    kind: "circle_edge".into(),
                    label: format!("DXF Circle Ø{:.3} mm", r * s * 2000.0),
                    center: Vec3::new(cx * s, cy * s, cz * s),
                    axis: Vec3::Z,
                    radius_m: r * s,
                    depth_m: 0.004,
                    area_m2: PI * (r * s) * (r * s),
                });
            }
            continue;
        }
        if code == "0" && val == "LWPOLYLINE" {
            poly_pts.clear();
            let mut cur_x = None;
            i += 2;
            while i + 1 < lines.len() && lines[i] != "0" {
                match lines[i] {
                    "10" => cur_x = lines[i + 1].parse::<f64>().ok(),
                    "20" => {
                        if let (Some(x), Ok(y)) = (cur_x.take(), lines[i + 1].parse::<f64>()) {
                            poly_pts.push((x, y));
                        }
                    }
                    _ => {}
                }
                i += 2;
            }
            if poly_pts.len() >= 3 {
                let s = units_override.and_then(unit_to_scale).map(|x| x.1).unwrap_or(scale);
                let scaled: Vec<(f64, f64)> = poly_pts.iter().map(|&(x, y)| (x * s, y * s)).collect();
                let ext = Mesh::make_extrude(&scaled, 0.005);
                let b = verts.len() as u32;
                verts.extend_from_slice(&ext.verts);
                for &[a, bb, c] in &ext.tris {
                    tris.push([b + a, b + bb, b + c]);
                }
            }
            continue;
        }
        if code == "0" && val == "3DFACE" {
            let mut p = [Vec3::ZERO; 4];
            let mut has_4 = false;
            i += 2;
            while i + 1 < lines.len() && lines[i] != "0" {
                let v: f64 = lines[i + 1].parse().unwrap_or(0.0);
                match lines[i] {
                    "10" => p[0].x = v, "20" => p[0].y = v, "30" => p[0].z = v,
                    "11" => p[1].x = v, "21" => p[1].y = v, "31" => p[1].z = v,
                    "12" => p[2].x = v, "22" => p[2].y = v, "32" => p[2].z = v,
                    "13" => { p[3].x = v; has_4 = true; }
                    "23" => p[3].y = v, "33" => p[3].z = v,
                    _ => {}
                }
                i += 2;
            }
            let s = units_override.and_then(unit_to_scale).map(|x| x.1).unwrap_or(scale);
            let b = verts.len() as u32;
            for k in 0..4 {
                verts.push(p[k] * s);
            }
            tris.push([b, b + 1, b + 2]);
            if has_4 && (p[2] - p[3]).len() > 1e-6 {
                tris.push([b, b + 2, b + 3]);
            }
            continue;
        }
        i += 2;
    }

    if let Some((u, s)) = units_override.and_then(unit_to_scale) {
        units = u;
        scale = s;
    }

    if tris.is_empty() {
        return Err("DXF file contained no supported LWPOLYLINE, CIRCLE, or 3DFACE geometry".into());
    }

    let mut mesh = Mesh { verts, tris, is_sheet: false };
    mesh.weld(1e-6);

    Ok(CadImportResult {
        format: "AutoCAD DXF".into(),
        source_units: units,
        unit_scale_to_m: scale,
        parts: vec![Part {
            name: sanitize_name(default_name),
            group: Some("CAD_Import".into()),
            mesh,
            material: Material::preset("steel").unwrap_or_default(),
            smooth_angle: 35.0,
        }],
        features,
        entity_count: 1,
        metadata: vec![],
    })
}

// ==================== PRECISION CAD METROLOGY ====================

/// Automatically detect cylindrical holes/bosses and major planar faces from any triangle mesh.
pub fn detect_mesh_cad_features(mesh: &Mesh) -> Vec<CadFeature> {
    let mut features = Vec::new();
    if mesh.tris.is_empty() {
        return features;
    }

    // Group coplanar triangles by quantized normal & plane offset to report major planar faces
    let mut plane_areas: HashMap<(i32, i32, i32, i32), (Vec3, Vec3, f64)> = HashMap::new();
    for &[ia, ib, ic] in &mesh.tris {
        let a = mesh.verts[ia as usize];
        let b = mesh.verts[ib as usize];
        let c = mesh.verts[ic as usize];
        let cr = (b - a).cross(c - a);
        let area = 0.5 * cr.len();
        if area < 1e-10 {
            continue;
        }
        let n = cr / (2.0 * area);
        let d = n.dot(a);
        let key = (
            (n.x * 100.0).round() as i32,
            (n.y * 100.0).round() as i32,
            (n.z * 100.0).round() as i32,
            (d * 2000.0).round() as i32,
        );
        let entry = plane_areas.entry(key).or_insert((Vec3::ZERO, n, 0.0));
        entry.0 += ((a + b + c) / 3.0) * area;
        entry.2 += area;
    }

    let mut top_planes: Vec<(Vec3, Vec3, f64)> = plane_areas
        .into_values()
        .filter(|(_, _, area)| *area > 5e-5)
        .collect();
    top_planes.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    for (w_center, n, area) in top_planes.into_iter().take(6) {
        features.push(CadFeature {
            kind: "planar_face".into(),
            label: format!("Planar face ({:.1} mm²)", area * 1e6),
            center: w_center / area,
            axis: n,
            radius_m: 0.0,
            depth_m: 0.0,
            area_m2: area,
        });
    }

    // Detect cylindrical rings (sets of vertices equidistant from an axis along X, Y, or Z)
    let mut seen_cyls: HashSet<(i32, i32, i32, i32)> = HashSet::new();
    for axis_idx in 0..3 {
        // Collect triangles whose normal is nearly perpendicular to axis_idx
        let mut ring_verts: Vec<Vec3> = Vec::new();
        for &[ia, ib, ic] in &mesh.tris {
            let a = mesh.verts[ia as usize];
            let b = mesh.verts[ib as usize];
            let c = mesh.verts[ic as usize];
            let Some(n) = (b - a).cross(c - a).try_normalize() else {
                continue;
            };
            if n.axis(axis_idx).abs() < 0.05 {
                // Check curved (non-axis-aligned normal)
                let other1 = (axis_idx + 1) % 3;
                let other2 = (axis_idx + 2) % 3;
                if n.axis(other1).abs() > 0.05 && n.axis(other2).abs() > 0.05 {
                    ring_verts.push(a);
                    ring_verts.push(b);
                    ring_verts.push(c);
                }
            }
        }
        if ring_verts.len() < 18 {
            continue;
        }
        // Cluster connected curved side-wall triangles via circle fit on slices
        let o1 = (axis_idx + 1) % 3;
        let o2 = (axis_idx + 2) % 3;
        let mut by_z: HashMap<i32, Vec<Vec3>> = HashMap::new();
        for v in ring_verts {
            by_z.entry((v.axis(axis_idx) * 2000.0).round() as i32).or_default().push(v);
        }
        for (_, pts) in by_z {
            if pts.len() < 12 {
                continue;
            }
            // Unique 2D points in the slice
            let mut u2: Vec<(f64, f64)> = Vec::new();
            for p in &pts {
                let q = (p.axis(o1), p.axis(o2));
                if !u2.iter().any(|&(x, y)| (x - q.0).hypot(y - q.1) < 1e-4) {
                    u2.push(q);
                }
            }
            if u2.len() < 8 {
                continue;
            }
            // Fit circle to centroid if uniform
            let cx: f64 = u2.iter().map(|p| p.0).sum::<f64>() / u2.len() as f64;
            let cy: f64 = u2.iter().map(|p| p.1).sum::<f64>() / u2.len() as f64;
            let radii: Vec<f64> = u2.iter().map(|p| (p.0 - cx).hypot(p.1 - cy)).collect();
            let r_mean: f64 = radii.iter().sum::<f64>() / radii.len() as f64;
            if r_mean < 1e-4 {
                continue;
            }
            let max_dev = radii.iter().map(|r| (r - r_mean).abs()).fold(0.0f64, f64::max);
            if max_dev / r_mean < 0.015 {
                let key = (
                    axis_idx as i32,
                    (cx * 500.0).round() as i32,
                    (cy * 500.0).round() as i32,
                    (r_mean * 500.0).round() as i32,
                );
                if seen_cyls.insert(key) {
                    let (center, ax_v) = match axis_idx {
                        0 => (Vec3::new(pts[0].x, cx, cy), Vec3::X),
                        1 => (Vec3::new(cy, pts[0].y, cx), Vec3::Y),
                        _ => (Vec3::new(cx, cy, pts[0].z), Vec3::Z),
                    };
                    features.push(CadFeature {
                        kind: "cylinder".into(),
                        label: format!("Cylindrical feature Ø{:.3} mm", r_mean * 2000.0),
                        center,
                        axis: ax_v,
                        radius_m: r_mean,
                        depth_m: 0.0,
                        area_m2: 0.0,
                    });
                }
            }
        }
    }

    features
}

/// Produce a detailed precision metrology JSON report for a Scene (in mm, cm, m, and inches).
pub fn measure_scene_json(scene: &Scene) -> Json {
    let mut root = Json::obj();
    let mut parts_arr = Vec::new();
    let mut total_vol_m3 = 0.0;
    let mut total_area_m2 = 0.0;
    let mut scene_bb = Aabb::EMPTY;

    for part in &scene.parts {
        let bb = part.mesh.aabb();
        if !part.mesh.is_sheet && !bb.is_empty() {
            scene_bb.expand_aabb(&bb);
        }
        let sz = bb.size();
        let vol_m3 = part.mesh.signed_volume().abs();
        let area_m2 = part.mesh.surface_area();
        if !part.mesh.is_sheet {
            total_vol_m3 += vol_m3;
            total_area_m2 += area_m2;
        }

        // Compute volume-weighted center of mass for closed solids
        let com = compute_center_of_mass(&part.mesh);
        let features = if !part.mesh.is_sheet {
            detect_mesh_cad_features(&part.mesh)
        } else {
            Vec::new()
        };

        let mut po = Json::obj();
        po.insert("name", part.name.clone().into());
        po.insert("is_sheet", part.mesh.is_sheet.into());
        po.insert("triangles", part.mesh.tris.len().into());
        po.insert("vertices", part.mesh.verts.len().into());
        po.insert(
            "size_mm",
            Json::arr(vec![(sz.x * 1000.0).into(), (sz.y * 1000.0).into(), (sz.z * 1000.0).into()]),
        );
        po.insert(
            "size_in",
            Json::arr(vec![
                (sz.x / 0.0254).into(),
                (sz.y / 0.0254).into(),
                (sz.z / 0.0254).into(),
            ]),
        );
        po.insert(
            "min_mm",
            Json::arr(vec![(bb.min.x * 1000.0).into(), (bb.min.y * 1000.0).into(), (bb.min.z * 1000.0).into()]),
        );
        po.insert(
            "max_mm",
            Json::arr(vec![(bb.max.x * 1000.0).into(), (bb.max.y * 1000.0).into(), (bb.max.z * 1000.0).into()]),
        );
        po.insert(
            "center_of_mass_mm",
            Json::arr(vec![(com.x * 1000.0).into(), (com.y * 1000.0).into(), (com.z * 1000.0).into()]),
        );
        po.insert("volume_mm3", (vol_m3 * 1e9).into());
        po.insert("volume_cm3", (vol_m3 * 1e6).into());
        po.insert("surface_area_cm2", (area_m2 * 1e4).into());
        // Estimated weight in common materials (grams): PLA 1.24, Al 2.70, Steel 7.85 g/cm^3
        let vol_cm3 = vol_m3 * 1e6;
        let mut mass = Json::obj();
        mass.insert("pla_g", (vol_cm3 * 1.24).into());
        mass.insert("aluminum_g", (vol_cm3 * 2.70).into());
        mass.insert("steel_g", (vol_cm3 * 7.85).into());
        po.insert("estimated_mass", mass);

        let feat_arr: Vec<Json> = features
            .iter()
            .map(|f| {
                let mut fo = Json::obj();
                fo.insert("kind", f.kind.clone().into());
                fo.insert("label", f.label.clone().into());
                fo.insert(
                    "center_mm",
                    Json::arr(vec![(f.center.x * 1000.0).into(), (f.center.y * 1000.0).into(), (f.center.z * 1000.0).into()]),
                );
                fo.insert("diameter_mm", (f.radius_m * 2000.0).into());
                fo.insert("depth_mm", (f.depth_m * 1000.0).into());
                fo.insert("area_mm2", (f.area_m2 * 1e6).into());
                fo
            })
            .collect();
        po.insert("features", Json::arr(feat_arr));
        parts_arr.push(po);
    }

    let ssz = scene_bb.size();
    root.insert("parts", Json::arr(parts_arr));
    root.insert(
        "overall_size_mm",
        Json::arr(vec![(ssz.x * 1000.0).into(), (ssz.y * 1000.0).into(), (ssz.z * 1000.0).into()]),
    );
    root.insert("total_volume_cm3", (total_vol_m3 * 1e6).into());
    root.insert("total_surface_area_cm2", (total_area_m2 * 1e4).into());
    root
}

fn compute_center_of_mass(mesh: &Mesh) -> Vec3 {
    let mut vol = 0.0;
    let mut com = Vec3::ZERO;
    for &[ia, ib, ic] in &mesh.tris {
        let a = mesh.verts[ia as usize];
        let b = mesh.verts[ib as usize];
        let c = mesh.verts[ic as usize];
        let dv = a.dot(b.cross(c)) / 6.0;
        vol += dv;
        com += (a + b + c) * (dv * 0.25);
    }
    if vol.abs() > 1e-12 {
        com / vol
    } else {
        mesh.aabb().center()
    }
}

// ==================== 2D HOLE BRIDGING & EAR CLIPPING FOR STEP PLANES ====================

fn poly_area_2d(pts: &[(f64, f64)]) -> f64 {
    let mut a = 0.0;
    for i in 0..pts.len() {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % pts.len()];
        a += x0 * y1 - x1 * y0;
    }
    a * 0.5
}

fn bridge_holes_2d(
    mut outer2: Vec<(f64, f64)>,
    mut outer3: Vec<Vec3>,
    mut holes: Vec<(Vec<(f64, f64)>, Vec<Vec3>)>,
) -> (Vec<(f64, f64)>, Vec<Vec3>) {
    // Sort holes by rightmost X descending so bridge edges don't cross other holes
    holes.sort_by(|a, b| {
        let max_a = a.0.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        let max_b = b.0.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
        max_b.partial_cmp(&max_a).unwrap_or(std::cmp::Ordering::Equal)
    });

    for (h2, h3) in holes {
        if h2.len() < 3 || outer2.len() < 3 {
            continue;
        }
        // Pick rightmost vertex of hole
        let (hi, &hp) = h2
            .iter()
            .enumerate()
            .max_by(|a, b| a.1 .0.partial_cmp(&b.1 .0).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap();

        // Connect to closest visible outer vertex with x >= hp.0 (fallback: closest overall)
        let oi = outer2
            .iter()
            .enumerate()
            .filter(|(_, p)| p.0 >= hp.0 - 1e-6)
            .min_by(|a, b| {
                let da = (a.1 .0 - hp.0).hypot(a.1 .1 - hp.1);
                let db = (b.1 .0 - hp.0).hypot(b.1 .1 - hp.1);
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            })
            .or_else(|| {
                outer2.iter().enumerate().min_by(|a, b| {
                    let da = (a.1 .0 - hp.0).hypot(a.1 .1 - hp.1);
                    let db = (b.1 .0 - hp.0).hypot(b.1 .1 - hp.1);
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
            })
            .map(|(idx, _)| idx)
            .unwrap_or(0);

        let mut new2 = Vec::with_capacity(outer2.len() + h2.len() + 2);
        let mut new3 = Vec::with_capacity(outer3.len() + h3.len() + 2);
        new2.extend_from_slice(&outer2[..=oi]);
        new3.extend_from_slice(&outer3[..=oi]);
        for k in 0..=h2.len() {
            let idx = (hi + k) % h2.len();
            new2.push(h2[idx]);
            new3.push(h3[idx]);
        }
        new2.push(outer2[oi]);
        new3.push(outer3[oi]);
        new2.extend_from_slice(&outer2[oi + 1..]);
        new3.extend_from_slice(&outer3[oi + 1..]);
        outer2 = new2;
        outer3 = new3;
    }
    (outer2, outer3)
}

fn ear_clip_2d(pts: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity(n - 2);
    let cross2 = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| -> f64 {
        (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
    };
    let in_tri = |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| -> bool {
        cross2(a, b, p) >= -1e-11 && cross2(b, c, p) >= -1e-11 && cross2(c, a, p) >= -1e-11
    };

    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let prev = idx[(i + m - 1) % m];
            let curr = idx[i];
            let next = idx[(i + 1) % m];
            let (a, b, c) = (pts[prev], pts[curr], pts[next]);
            if cross2(a, b, c) <= 1e-12 {
                continue;
            }
            let mut inside = false;
            for &other in &idx {
                if other == prev || other == curr || other == next {
                    continue;
                }
                let p = pts[other];
                if (p.0 - a.0).hypot(p.1 - a.1) < 1e-9
                    || (p.0 - b.0).hypot(p.1 - b.1) < 1e-9
                    || (p.0 - c.0).hypot(p.1 - c.1) < 1e-9
                {
                    continue;
                }
                if in_tri(p, a, b, c) {
                    inside = true;
                    break;
                }
            }
            if !inside {
                tris.push([prev, curr, next]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            for i in 1..idx.len() - 1 {
                tris.push([idx[0], idx[i], idx[i + 1]]);
            }
            return tris;
        }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

fn sanitize_name(s: &str) -> String {
    let clean: String = s
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if clean.is_empty() {
        "cad_part".into()
    } else {
        clean
    }
}
