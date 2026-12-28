use std::path::Path;

use crate::cad::measure_scene_json;
use crate::check::check_scene;
use crate::script::eval_script_at;

pub struct AiResponse {
    pub reply: String,
    pub updated_script: Option<String>,
    pub actions: Vec<String>,
}

/// Built-in 100% offline AI Assistant for JackJester.
/// Handles natural-language scene generation, incremental part/material/lighting/animation edits,
/// CAD metrology queries, and automated geometry diagnostic repair.
pub fn handle_ai_prompt(prompt: &str, current_script: &str, base_dir: Option<&Path>) -> AiResponse {
    let p = prompt.trim();
    let low = p.to_lowercase();

    // 1. Auto-fix geometry/scene diagnostics
    if low.contains("fix") || low.contains("repair") || low.contains("heal") {
        let (fixed, actions) = autofix_script(current_script, base_dir);
        if actions.is_empty() {
            return AiResponse {
                reply: "Checked the current scene — no auto-fixable errors or warnings were found.".into(),
                updated_script: None,
                actions,
            };
        }
        return AiResponse {
            reply: format!("Applied {} automatic fix(es):\n- {}", actions.len(), actions.join("\n- ")),
            updated_script: Some(fixed),
            actions,
        };
    }

    // 2. CAD measurement & inspection queries
    if low.contains("measure") || low.contains("dimension") || low.contains("size") || low.contains("volume") || low.contains("weight") || low.contains("hole") {
        match eval_script_at(current_script, base_dir, 0.0, 0, 0.0) {
            Ok(scene) => {
                let m = measure_scene_json(&scene);
                let mut lines = vec!["Precision Metrology Report:".to_string()];
                if let Some(arr) = m.get("overall_size_mm").and_then(|v| v.as_arr()) {
                    lines.push(format!(
                        "Overall Envelope: {:.2} × {:.2} × {:.2} mm",
                        arr[0].as_f64().unwrap_or(0.0),
                        arr[1].as_f64().unwrap_or(0.0),
                        arr[2].as_f64().unwrap_or(0.0),
                    ));
                }
                lines.push(format!(
                    "Total Volume: {:.3} cm³ | Surface Area: {:.2} cm²",
                    m.get("total_volume_cm3").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    m.get("total_surface_area_cm2").and_then(|v| v.as_f64()).unwrap_or(0.0),
                ));
                if let Some(parts) = m.get("parts").and_then(|v| v.as_arr()) {
                    for pt in parts {
                        if pt.get("is_sheet").and_then(|v| v.as_bool()).unwrap_or(false) {
                            continue;
                        }
                        let name = pt.get("name").and_then(|v| v.as_str()).unwrap_or("part");
                        let sz = pt.get("size_mm").and_then(|v| v.as_arr());
                        let vol = pt.get("volume_cm3").and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let pla = pt.get("estimated_mass").and_then(|x| x.get("pla_g")).and_then(|v| v.as_f64()).unwrap_or(0.0);
                        let steel = pt.get("estimated_mass").and_then(|x| x.get("steel_g")).and_then(|v| v.as_f64()).unwrap_or(0.0);
                        if let Some(s) = sz {
                            lines.push(format!(
                                "• {}: {:.2} × {:.2} × {:.2} mm | {:.2} cm³ (~{:.1}g PLA / {:.1}g Steel)",
                                name,
                                s[0].as_f64().unwrap_or(0.0),
                                s[1].as_f64().unwrap_or(0.0),
                                s[2].as_f64().unwrap_or(0.0),
                                vol,
                                pla,
                                steel
                            ));
                        }
                        if let Some(feats) = pt.get("features").and_then(|v| v.as_arr()) {
                            for f in feats.iter().take(4) {
                                let kind = f.get("kind").and_then(|v| v.as_str()).unwrap_or("");
                                if kind.contains("cyl") || kind.contains("sphere") {
                                    if let Some(lbl) = f.get("label").and_then(|v| v.as_str()) {
                                        lines.push(format!("    ↳ {}", lbl));
                                    }
                                }
                            }
                        }
                    }
                }
                return AiResponse {
                    reply: lines.join("\n"),
                    updated_script: None,
                    actions: vec!["computed CAD metrology".into()],
                };
            }
            Err(e) => {
                return AiResponse {
                    reply: format!("Cannot measure yet because the script has a syntax error: {}", e),
                    updated_script: None,
                    actions: vec![],
                };
            }
        }
    }

    // 3. Full scene generation templates
    if low.contains("cybernetic") || (low.contains("glass") && low.contains("sculpture")) {
        return AiResponse {
            reply: "Generated 'Cybernetic Glass Sculpture' using Pythonic BOB script syntax with chrome core, counter-orbiting glass rings, area key lighting, and 36-frame orbital animation.".into(),
            updated_script: Some(CYBERNETIC_SCULPTURE_SCRIPT.into()),
            actions: vec!["generated Cybernetic Glass Sculpture scene".into()],
        };
    }
    if (low.contains("create") || low.contains("make") || low.contains("generate") || low.contains("build"))
        && (low.contains("flange") || low.contains("bracket") || low.contains("cad") || low.contains("mechanical"))
    {
        return AiResponse {
            reply: "Generated a precision machined steel mounting bracket with beveled flange, 4 bolt holes, and a central shaft bore ready for CAD measurement and 3D printing.".into(),
            updated_script: Some(CAD_BRACKET_SCRIPT.into()),
            actions: vec!["generated precision CAD bracket".into()],
        };
    }
    if (low.contains("create") || low.contains("generate") || low.contains("build"))
        && (low.contains("goblet") || low.contains("still life") || low.contains("wine"))
    {
        return AiResponse {
            reply: "Generated a photoreal studio still life with a crystal goblet, marble pedestal, emerald glass sphere, and polished gold torus.".into(),
            updated_script: Some(STILL_LIFE_FALLBACK.into()),
            actions: vec!["generated studio still life".into()],
        };
    }

    // 4. Animation commands ("rotate ... slowly", "orbit ... opposite directions")
    if low.contains("orbit") || low.contains("rotate") || low.contains("spin") || low.contains("animate") {
        let mut lines: Vec<String> = current_script.lines().map(|s| s.to_string()).collect();
        let mut actions = Vec::new();
        let mut has_anim = lines.iter().any(|l| l.trim_start().starts_with("animate("));
        if !has_anim {
            lines.insert(0, "animate(frames=36, fps=24)".into());
            has_anim = true;
            actions.push("added 36-frame @ 24fps timeline".into());
        }
        let _ = has_anim;
        let opposite = low.contains("opposite");
        let mut ring_idx = 0usize;
        for line in &mut lines {
            let trimmed = line.trim();
            if trimmed.starts_with('#') || trimmed.starts_with("//") {
                continue;
            }
            let is_part = trimmed.starts_with("part ") && !trimmed.contains("floor") && !trimmed.contains("plane(");
            let is_torus_or_ring = trimmed.contains("torus(") || trimmed.contains("ring");
            if opposite && is_torus_or_ring && !trimmed.contains("t *") {
                let sign = if ring_idx % 2 == 0 { "" } else { "-" };
                ring_idx += 1;
                if trimmed.starts_with("part ") {
                    *line = format!("{} | rot(0, 0, {}t * 360)", line, sign);
                    actions.push(format!("animated ring #{} ({}360°)", ring_idx, sign));
                }
            } else if !opposite && is_part && !trimmed.contains("t *") && actions.len() < 4 {
                let label = trimmed.split('=').next().unwrap_or("part").trim().to_string();
                *line = format!("{} | rot(0, 0, t * 360)", line);
                actions.push(format!("added 360° rotation to `{}`", label));
            }
        }
        if actions.is_empty() {
            lines.push("# Animated camera orbit\ncamera(pos=[0.75 * cos(t * tau), -0.75 * sin(t * tau), 0.38], target=[0, 0, 0.14], fov=38)".into());
            actions.push("added orbital camera animation".into());
        }
        return AiResponse {
            reply: format!("Added procedural animation:\n- {}\nUse the Timeline below to scrub or press Play!", actions.join("\n- ")),
            updated_script: Some(lines.join("\n")),
            actions,
        };
    }

    // 5. Incremental material change ("make <part> <material>")
    let known_mats = [
        "gold", "chrome", "silver", "copper", "brass", "steel", "glass", "frosted_glass",
        "emerald_glass", "amber_glass", "crystal", "marble", "wood", "ceramic", "plastic",
        "matte", "jade", "wax", "concrete", "rubber",
    ];
    if let Some(&mat_name) = known_mats.iter().find(|&&m| low.contains(m)) {
        if low.contains("make ") || low.contains("change ") || low.contains("set ") || low.contains("material") {
            let mut lines: Vec<String> = current_script.lines().map(|s| s.to_string()).collect();
            let mut changed = Vec::new();
            for line in &mut lines {
                let pname = line
                    .trim()
                    .strip_prefix("part ")
                    .map(|r| r.split('=').next().unwrap_or("").trim().to_string())
                    .unwrap_or_default();
                if !pname.is_empty() && (low.contains(&pname.to_lowercase()) || low.contains("all")) {
                    // Replace trailing material pipe or append new material
                    if let Some(last_pipe) = line.rfind('|') {
                        let tail = line[last_pipe + 1..].trim();
                        let looks_mat = tail.starts_with("mat(")
                            || known_mats.iter().any(|m| tail.starts_with(m));
                        if looks_mat {
                            *line = format!("{}| {}", &line[..last_pipe], mat_name);
                        } else {
                            *line = format!("{} | {}", line, mat_name);
                        }
                    } else {
                        *line = format!("{} | {}", line, mat_name);
                    }
                    changed.push(format!("set `{}` material to `{}`", pname, mat_name));
                }
            }
            if !changed.is_empty() {
                return AiResponse {
                    reply: format!("Updated materials:\n- {}", changed.join("\n- ")),
                    updated_script: Some(lines.join("\n")),
                    actions: changed,
                };
            }
        }
    }

    // 6. Lighting / Environment / Depth of Field adjustments
    if low.contains("sky") || low.contains("outdoor") || low.contains("sunset") {
        let sun_z = if low.contains("sunset") { 0.14 } else { 0.58 };
        let new_env = format!("env sky(sun_dir=[0.55, -0.45, {:.2}], turbidity=2.5, exposure=1.0)\nlight sun(dir=[0.55, -0.45, {:.2}], power=4.5, angle=1.2, color=\"#fff4e0\")", sun_z, sun_z);
        let updated = replace_or_prepend(current_script, "env ", &new_env);
        return AiResponse {
            reply: "Switched environment to physical atmospheric sky with directional sun lighting.".into(),
            updated_script: Some(updated),
            actions: vec!["switched to physical sky & sun".into()],
        };
    }
    if low.contains("studio light") || low.contains("studio env") {
        let updated = replace_or_prepend(current_script, "env ", "env studio(intensity=0.85, warmth=0.2)");
        return AiResponse {
            reply: "Switched environment to softbox Studio lighting.".into(),
            updated_script: Some(updated),
            actions: vec!["switched to studio lighting".into()],
        };
    }
    if low.contains("depth of field") || low.contains("bokeh") || low.contains("dof") {
        let mut lines: Vec<String> = current_script.lines().map(|s| s.to_string()).collect();
        let mut patched = false;
        for l in &mut lines {
            if l.trim_start().starts_with("camera(") && !l.contains("aperture=") {
                if let Some(idx) = l.rfind(')') {
                    l.insert_str(idx, ", aperture=0.014");
                    patched = true;
                }
            }
        }
        if patched {
            return AiResponse {
                reply: "Enabled shallow Depth of Field (`aperture=0.014`) on the active camera.".into(),
                updated_script: Some(lines.join("\n")),
                actions: vec!["enabled camera Depth of Field".into()],
            };
        }
    }

    // 7. Incremental primitive addition ("add a gold sphere", "add a spotlight", "add a box")
    if low.contains("add ") {
        let mat = known_mats.iter().copied().find(|m| low.contains(m)).unwrap_or("gold");
        let snippet = if low.contains("spot") {
            "light spot(pos=[0.6, -0.6, 0.9], target=[0, 0, 0.12], power=90, angle=32, color=\"#fff4e6\")".to_string()
        } else if low.contains("light") {
            "light area(pos=[-0.7, -0.6, 0.9], target=[0, 0, 0.12], size=[0.4, 0.4], power=24, color=\"#e6f0ff\")".to_string()
        } else if low.contains("sphere") || low.contains("orb") || low.contains("ball") {
            format!("part added_sphere = sphere(0.055, segs=40) | ground() | move(0.18, 0.12, 0) | {}", mat)
        } else if low.contains("torus") || low.contains("ring") {
            format!("part added_ring = torus(0.075, 0.018, segs=48, tube_segs=24) | rot(75, 0, 20) | ground() | move(-0.18, 0.12, 0) | {}", mat)
        } else if low.contains("cylinder") || low.contains("pillar") {
            format!("part added_cyl = cylinder(0.045, 0.16, segs=36) | ground() | move(0.16, -0.14, 0) | {}", mat)
        } else if low.contains("cone") {
            format!("part added_cone = cone(0.055, 0.15, segs=36) | ground() | move(-0.16, -0.14, 0) | {}", mat)
        } else {
            format!("part added_box = box(0.10, 0.10, 0.10, bevel=0.006, segs=3) | ground() | move(0.16, 0.12, 0) | {}", mat)
        };
        let updated = format!("{}\n{}\n", current_script.trim_end(), snippet);
        return AiResponse {
            reply: format!("Added incrementally to scene:\n`{}`", snippet),
            updated_script: Some(updated),
            actions: vec![format!("added `{}`", snippet)],
        };
    }

    AiResponse {
        reply: "I can drive BOB directly! Try commands like:\n• \"Generate a cybernetic glass sculpture\"\n• \"Build a precision CAD bracket\"\n• \"Add a gold sphere\" or \"Add a spotlight\"\n• \"Make pedestal copper\" or \"Make gold_ring emerald_glass\"\n• \"Rotate the sculpture slowly\" / \"Orbit rings in opposite directions\"\n• \"Switch to outdoor sky\" / \"Enable depth of field\"\n• \"Measure dimensions and holes\"\n• \"Fix all geometry warnings\"".into(),
        updated_script: None,
        actions: vec![],
    }
}

/// Automatically repair common script diagnostics (floating parts, inverted normals, missing lights).
pub fn autofix_script(script: &str, base_dir: Option<&Path>) -> (String, Vec<String>) {
    let Ok(scene) = eval_script_at(script, base_dir, 0.0, 0, 0.0) else {
        return (script.to_string(), vec![]);
    };
    let report = check_scene(&scene);
    let mut lines: Vec<String> = script.lines().map(|s| s.to_string()).collect();
    let mut actions = Vec::new();

    for d in &report.diagnostics {
        match d.code {
            "part_floating" => {
                if let Some(pname) = d.parts.first() {
                    if patch_part_pipe(&mut lines, pname, "| ground()") {
                        actions.push(format!("grounded floating part `{}` with `| ground()`", pname));
                    }
                }
            }
            "inverted_normals" => {
                if let Some(pname) = d.parts.first() {
                    if patch_part_pipe(&mut lines, pname, "| flip()") {
                        actions.push(format!("flipped inverted normals on `{}`", pname));
                    }
                }
            }
            "not_watertight" => {
                if let Some(pname) = d.parts.first() {
                    if patch_part_pipe(&mut lines, pname, "| repair()") {
                        actions.push(format!("applied `| repair()` to `{}`", pname));
                    }
                }
            }
            "no_lighting" => {
                lines.insert(0, "env studio(intensity=0.9)\nlight area(pos=[0.8,-0.8,1.0], target=[0,0,0.1], size=[0.5,0.5], power=30)".into());
                actions.push("added studio environment and key softbox light".into());
            }
            _ => {}
        }
    }
    (lines.join("\n"), actions)
}

fn patch_part_pipe(lines: &mut [String], part_name: &str, pipe_suffix: &str) -> bool {
    let target = format!("part {} ", part_name);
    let target_eq = format!("part {}=", part_name);
    for line in lines.iter_mut() {
        let t = line.trim_start();
        if (t.starts_with(&target) || t.starts_with(&target_eq)) && !line.contains(pipe_suffix) {
            line.push(' ');
            line.push_str(pipe_suffix);
            return true;
        }
    }
    false
}

fn replace_or_prepend(script: &str, prefix: &str, replacement: &str) -> String {
    let mut lines: Vec<String> = script.lines().map(|s| s.to_string()).collect();
    for l in &mut lines {
        if l.trim_start().starts_with(prefix) {
            *l = replacement.to_string();
            return lines.join("\n");
        }
    }
    format!("{}\n{}", replacement, script)
}

pub const CYBERNETIC_SCULPTURE_SCRIPT: &str = r##"scene("Cybernetic Glass Sculpture")
env studio(intensity=0.85, warmth=0.15)
camera(position=(5.2, -6.4, 3.8), target=(0, 0, 1.3), focal_length=42, fstop=2.8)
render(resolution=(800, 600), spp=48, denoise=true)
animate(frames=36, fps=24)

material("chrome", metallic=1.0, roughness=0.08, color="#e8eef5")
material("glass", transmission=1.0, ior=1.48, roughness=0.015, color="#f4fbff")
material("amber", transmission=1.0, ior=1.52, roughness=0.02, absorption=(0.25, 1.2, 3.6))

light("key", type="area", position=(4.5, -4.0, 6.0), target=(0, 0, 1.3), size=(3.0, 3.0), power=950, color="#fff2de")
light("rim", type="spot", position=(-5.0, 4.5, 4.8), target=(0, 0, 1.3), power=1200, angle=38, color="#8ec5ff")

part floor = plane(18, 18) | mat(color="#151820", roughness=0.30, clearcoat=0.25)
part base = cylinder(1.35, 0.24, segs=64) | ground() | marble

sphere("core", radius=0.88, material="chrome", position=(0, 0, 1.55 + 0.12 * sin(t * tau)))

group("orbital_rings", position=(0, 0, 1.55)) {
  part outer_ring = torus(1.85, 0.085, segs=64, tube_segs=28) | rot(68, 15, t * 360) | glass
  part inner_ring = torus(1.38, 0.065, segs=56, tube_segs=24) | rot(-58, 22, -t * 360) | amber
}
"##;

pub const CAD_BRACKET_SCRIPT: &str = r##"scene("Precision Mounting Bracket")
env studio(intensity=0.9)
light("key", type="area", position=(0.5, -0.6, 0.7), target=(0, 0, 0.04), size=(0.4, 0.4), power=26)
camera(position=(0.24, -0.32, 0.22), target=(0.0, 0.0, 0.035), focal_length=50)
render(resolution=(720, 540), spp=48, denoise=true)

part floor = plane(2, 2) | mat(color="#20232b", roughness=0.55)

let flange = box(0.14, 0.09, 0.016, bevel=0.002, segs=2) | ground()
let bolt = cylinder(0.006, 0.04, segs=24)
let holes = merge(
  bolt | move(-0.052, -0.028, 0.008),
  bolt | move( 0.052, -0.028, 0.008),
  bolt | move(-0.052,  0.028, 0.008),
  bolt | move( 0.052,  0.028, 0.008)
)
let tower = box(0.054, 0.054, 0.072) | align_z(0.012)
let bore = cylinder(0.018, 0.09, segs=32) | rot_x(90) | move(0, 0, 0.052)

part bracket = flange | union(tower) | cut(holes) | cut(bore) | steel(roughness=0.22)
"##;

const STILL_LIFE_FALLBACK: &str = r##"scene("Studio Still Life")
env studio(intensity=0.75, warmth=0.25)
light area(pos=[0.95, -0.85, 1.05], target=[0.0, 0.0, 0.14], size=[0.55, 0.55], power=26, color="#ffefd6")
camera(pos=[0.46, -0.78, 0.35], target=[0.0, 0.0, 0.145], fov=36, aperture=0.009, focus=0.92)
part floor = plane(8, 8) | mat(color="#15171d", roughness=0.34, clearcoat=0.18)
let recess = cylinder(0.068, 0.04, segs=40) | move(0, 0, 0.048)
part pedestal = box(0.28, 0.24, 0.048, bevel=0.006, segs=4) | ground() | cut(recess) | marble
part goblet = lathe(points=[[0,0],[0.052,0],[0.052,0.006],[0.012,0.015],[0.009,0.08],[0.056,0.14],[0.068,0.21],[0.063,0.248],[0.058,0.248],[0.062,0.21],[0.050,0.142],[0.010,0.106],[0,0.104]], segs=48) | align_z(0.028) | glass
part gold_ring = torus(0.068, 0.019, segs=48, tube_segs=24) | rot(72, 0, -28) | ground() | move(0.245, -0.04, 0) | gold
part emerald_orb = sphere(0.048, segs=44) | ground() | move(-0.215, -0.09, 0) | emerald_glass
"##;
