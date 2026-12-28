use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::ai::autofix_script;
use crate::cad::measure_scene_json;
use crate::check::check_scene;
use crate::export::export_scene;
use crate::fx::{apply_fx_stack, build_projection_preset, parse_fx_prompt, randomise_animation, FxStack};
use crate::gears::{apply_gear_system, inspect_gear_anchors_json, GearScope, GearSystemConfig};
use crate::image::save_gif;
use crate::jobs::{JobManager, JobRequest};
use crate::json::{base64_encode, Json};
use crate::math::Vec3;
use crate::presets::{
    apply_rotation_variation, delete_preset, duplicate_preset, extract_part_snippet,
    generate_variations, list_presets, load_preset, rename_preset, save_preset,
    RotationGenParams, RotationVariation, ShapePreset,
};
use crate::render::{render_scene, render_scene_progressive, RenderMode, RenderOptions, RenderStyleConfig};
use crate::rot_engine::{
    apply_precision_rotation, generate_formula_variations, FormulaVariationGenParams,
    PrecisionRotationConfig,
};
use crate::scene::Projection;
use crate::script::eval_script_at;
use crate::trifx::{apply_tri_fx_to_scene, inspect_triangles_json, TriFxConfig};
use crate::video::{detect_video_capabilities, VideoEncodeConfig};
use crate::SPEC_TEXT;

/// Zero-dependency Model Context Protocol (MCP) JSON-RPC 2.0 server over stdio.
pub fn run_mcp_server() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(e) => return Err(format!("stdin read error: {}", e)),
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req = match Json::parse(trimmed) {
            Ok(j) => j,
            Err(e) => {
                let resp = rpc_error(Json::Null, -32700, format!("parse error: {}", e));
                writeln!(out, "{}", resp.to_string_compact()).map_err(|e| e.to_string())?;
                out.flush().map_err(|e| e.to_string())?;
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or(Json::Null);

        // Notifications have no id -> no response required
        let Some(req_id) = id else {
            continue;
        };

        let resp = match method {
            "initialize" => {
                let mut caps = Json::obj();
                caps.insert("tools", Json::obj());
                let mut info = Json::obj();
                info.insert("name", "jackjester".into());
                info.insert("version", env!("CARGO_PKG_VERSION").into());
                let mut res = Json::obj();
                res.insert("protocolVersion", "2024-11-05".into());
                res.insert("capabilities", caps);
                res.insert("serverInfo", info);
                rpc_ok(req_id, res)
            }
            "ping" => rpc_ok(req_id, Json::obj()),
            "tools/list" => {
                let mut res = Json::obj();
                res.insert("tools", tool_definitions());
                rpc_ok(req_id, res)
            }
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(Json::obj);
                let result = dispatch_tool(name, &args);
                rpc_ok(req_id, result)
            }
            _ => rpc_error(req_id, -32601, format!("method not found: {}", method)),
        };

        writeln!(out, "{}", resp.to_string_compact()).map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn rpc_ok(id: Json, result: Json) -> Json {
    let mut o = Json::obj();
    o.insert("jsonrpc", "2.0".into());
    o.insert("id", id);
    o.insert("result", result);
    o
}

fn rpc_error(id: Json, code: i64, message: String) -> Json {
    let mut err = Json::obj();
    err.insert("code", code.into());
    err.insert("message", message.into());
    let mut o = Json::obj();
    o.insert("jsonrpc", "2.0".into());
    o.insert("id", id);
    o.insert("error", err);
    o
}

fn tool_text(text: String, is_error: bool) -> Json {
    let mut item = Json::obj();
    item.insert("type", "text".into());
    item.insert("text", text.into());
    let mut res = Json::obj();
    res.insert("content", Json::arr(vec![item]));
    if is_error {
        res.insert("isError", true.into());
    }
    res
}

fn dispatch_tool(name: &str, args: &Json) -> Json {
    match name {
        "bobby_spec" => tool_text(SPEC_TEXT.to_string(), false),
        "bobby_check" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0);
            match eval_script_at(script, None, t, 0, t) {
                Ok(scene) => {
                    let report = check_scene(&scene);
                    tool_text(report.to_json().to_string_pretty(), !report.ok)
                }
                Err(e) => tool_text(e.to_string(), true),
            }
        }
        "bobby_render" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let mut scene = match eval_script_at(script, None, t, 0, t) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            let target_part = args.get("target_part").and_then(|v| v.as_str());
            if let Some(rv_j) = args.get("rotation_variation") {
                apply_rotation_variation(&mut scene, target_part, &RotationVariation::from_json(rv_j), t);
            }
            if let Some(gs_j) = args.get("gear_system") {
                apply_gear_system(&mut scene, &GearSystemConfig::from_json(gs_j), t);
            }
            if let Some(pr_j) = args.get("precision_rotation") {
                apply_precision_rotation(&mut scene, &PrecisionRotationConfig::from_json(pr_j), t);
            }
            if let Some(tfx_j) = args.get("tri_fx") {
                apply_tri_fx_to_scene(&mut scene, &TriFxConfig::from_json(tfx_j), t);
            }
            if let Some(fx_j) = args.get("fx_stack") {
                let bp = args.get("beat_pulse").filter(|v| !matches!(v, Json::Null)).map(crate::beat_pulse::BeatPulseConfig::from_json);
                crate::fx::apply_fx_stack_with_delay_and_pulse(&mut scene, &FxStack::from_json(fx_j), None, bp.as_ref(), t);
            } else if let Some(bp_j) = args.get("beat_pulse").filter(|v| !matches!(v, Json::Null)) {
                let bp = crate::beat_pulse::BeatPulseConfig::from_json(bp_j);
                if bp.enabled {
                    crate::beat_pulse::apply_beat_pulse_to_scene(&mut scene, &bp, None, t);
                }
            }
            let mut opts = RenderOptions::from_scene(&scene);
            opts.anim_t = t;
            if let Some(w) = args.get("width").and_then(|v| v.as_u64()) {
                opts.width = (w as usize).clamp(32, 7680);
            }
            if let Some(h) = args.get("height").and_then(|v| v.as_u64()) {
                opts.height = (h as usize).clamp(32, 4320);
            }
            if let Some(s) = args.get("spp").and_then(|v| v.as_u64()) {
                opts.spp = (s as usize).clamp(1, 512);
            }
            if let Some(rm) = args.get("render_mode").or_else(|| args.get("mode")).and_then(|v| v.as_str()) {
                opts.render_mode = RenderMode::from_str(rm);
            }
            if let Some(st) = args.get("style") {
                opts.style = RenderStyleConfig::from_json(st);
            }
            if opts.style.beat_pulse.is_none() {
                opts.style.beat_pulse = args.get("beat_pulse").filter(|v| !matches!(v, Json::Null)).map(crate::beat_pulse::BeatPulseConfig::from_json);
            }
            if let Some(ss) = args.get("shader_style").and_then(|v| v.as_str()) {
                opts.style.shader_style = ss.to_lowercase();
            }
            opts.tiled = args.get("tiled").and_then(|v| v.as_bool()).unwrap_or(opts.width > 2560 || opts.height > 2560);
            if let Some(d) = args.get("denoise").and_then(|v| v.as_bool()) {
                opts.denoise = d;
            }
            if let Some(c) = args.get("camera").and_then(|v| v.as_str()) {
                opts.camera_name = Some(c.to_string());
            }
            if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) {
                opts.transparent = tr;
            }
            if let Some(pm) = args.get("premultiplied").and_then(|v| v.as_bool()) {
                opts.premultiplied = pm;
            }
            if args.get("camera_view").is_some()
                || args.get("view_angle").is_some()
                || args.get("projection").is_some()
                || args.get("focal_length").is_some()
                || args.get("ortho_scale").is_some()
                || args.get("camera_pos").is_some()
                || args.get("camera_target").is_some()
                || args.get("crop").is_some()
            {
                let mut cam = scene.active_camera(opts.camera_name.as_deref());
                if let Some(cv) = args.get("camera_view").or_else(|| args.get("view_angle")).and_then(|v| v.as_str()) {
                    cam = crate::server::apply_camera_view_angle(cam, cv);
                }
                if let Some(arr) = args.get("camera_pos").and_then(|v| v.as_arr()) {
                    if arr.len() == 3 {
                        cam.pos = Vec3::new(arr[0].as_f64().unwrap_or(cam.pos.x), arr[1].as_f64().unwrap_or(cam.pos.y), arr[2].as_f64().unwrap_or(cam.pos.z));
                    }
                }
                if let Some(arr) = args.get("camera_target").and_then(|v| v.as_arr()) {
                    if arr.len() == 3 {
                        cam.target = Vec3::new(arr[0].as_f64().unwrap_or(cam.target.x), arr[1].as_f64().unwrap_or(cam.target.y), arr[2].as_f64().unwrap_or(cam.target.z));
                    }
                }
                if let Some(fl) = args.get("focal_length").and_then(|v| v.as_f64()) {
                    cam.set_focal_length_mm(fl);
                }
                if let Some(p) = args.get("projection").and_then(|v| v.as_str()) {
                    cam.projection = if p.to_lowercase().starts_with("ortho") { Projection::Orthographic } else { Projection::Perspective };
                }
                if let Some(os) = args.get("ortho_scale").and_then(|v| v.as_f64()) {
                    cam.ortho_scale = os.max(0.01);
                }
                if let Some(cr) = args.get("crop").and_then(|v| v.as_arr()) {
                    if cr.len() == 4 {
                        let x0 = cr[0].as_f64().unwrap_or(0.0).clamp(0.0, 0.99);
                        let y0 = cr[1].as_f64().unwrap_or(0.0).clamp(0.0, 0.99);
                        let x1 = cr[2].as_f64().unwrap_or(1.0).clamp(x0 + 0.01, 1.0);
                        let y1 = cr[3].as_f64().unwrap_or(1.0).clamp(y0 + 0.01, 1.0);
                        cam.crop = [x0, y0, x1, y1];
                    }
                }
                opts.camera_override = Some(cam);
            }

            let report = check_scene(&scene);
            let (img, stats) = if opts.tiled {
                let c = std::sync::atomic::AtomicBool::new(false);
                let p = std::sync::atomic::AtomicBool::new(false);
                let res = render_scene_progressive(&scene, &opts, &c, &p, |_, _, _| {}).unwrap();
                (res.0, res.2)
            } else {
                render_scene(&scene, &opts)
            };
            let png = img.encode_png();

            let mut saved_msg = String::new();
            if let Some(path_str) = args.get("output_path").and_then(|v| v.as_str()) {
                if let Err(e) = std::fs::write(path_str, &png) {
                    return tool_text(format!("failed to write {}: {}", path_str, e), true);
                }
                saved_msg = format!("Saved PNG to {}\n", path_str);
            }

            let mut summary = Json::obj();
            summary.insert("width", stats.width.into());
            summary.insert("height", stats.height.into());
            summary.insert("spp", stats.spp.into());
            summary.insert("elapsed_ms", stats.elapsed_ms.into());
            summary.insert("triangles", stats.triangles.into());
            summary.insert("check", report.to_json());

            let mut txt = Json::obj();
            txt.insert("type", "text".into());
            txt.insert("text", format!("{}{}", saved_msg, summary.to_string_pretty()).into());

            let mut img_item = Json::obj();
            img_item.insert("type", "image".into());
            img_item.insert("data", base64_encode(&png).into());
            img_item.insert("mimeType", "image/png".into());

            let mut res = Json::obj();
            res.insert("content", Json::arr(vec![txt, img_item]));
            res
        }
        "bobby_export" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let Some(out_path) = args.get("output_path").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'output_path'".into(), true);
            };
            let scale = args.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.0);
            let scene = match eval_script_at(script, None, 0.0, 0, 0.0) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            let report = check_scene(&scene);
            if let Err(e) = export_scene(&scene, Path::new(out_path), scale) {
                return tool_text(e, true);
            }
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("output_path", out_path.into());
            out.insert("check", report.to_json());
            tool_text(out.to_string_pretty(), false)
        }
        "bobby_animate" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let Some(out_path) = args.get("output_path").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'output_path'".into(), true);
            };
            let frames = args.get("frames").and_then(|v| v.as_u64()).unwrap_or(24).clamp(2, 180) as usize;
            let fps = args.get("fps").and_then(|v| v.as_u64()).unwrap_or(18).clamp(1, 30) as usize;
            let width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(400).clamp(64, 1280) as usize;
            let height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(300).clamp(64, 1280) as usize;
            let spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(20).clamp(1, 128) as usize;

            let mut imgs = Vec::with_capacity(frames);
            for f in 0..frames {
                let t = f as f64 / frames as f64;
                let time = f as f64 / fps as f64;
                let scene = match eval_script_at(script, None, t, f, time) {
                    Ok(s) => s,
                    Err(e) => return tool_text(e.to_string(), true),
                };
                let mut opts = RenderOptions::from_scene(&scene);
                opts.width = width;
                opts.height = height;
                opts.spp = spp;
                let (img, _) = render_scene(&scene, &opts);
                imgs.push(img);
            }
            if let Err(e) = save_gif(&imgs, fps, Path::new(out_path)) {
                return tool_text(e, true);
            }
            tool_text(
                format!("Saved {}-frame ({} fps) GIF to {}", frames, fps, out_path),
                false,
            )
        }
        "bobby_cameras" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            match eval_script_at(script, None, 0.0, 0, 0.0) {
                Ok(scene) => {
                    let mut list = Vec::new();
                    let cams = if scene.cameras.is_empty() {
                        vec![scene.active_camera(None)]
                    } else {
                        scene.cameras.clone()
                    };
                    for c in cams {
                        let mut o = Json::obj();
                        o.insert("name", c.name.clone().into());
                        o.insert("projection", if c.projection == Projection::Orthographic { "orthographic" } else { "perspective" }.into());
                        o.insert("pos", Json::arr(vec![c.pos.x.into(), c.pos.y.into(), c.pos.z.into()]));
                        o.insert("target", Json::arr(vec![c.target.x.into(), c.target.y.into(), c.target.z.into()]));
                        o.insert("fov", c.fov.into());
                        o.insert("focal_length_mm", c.focal_length_mm().into());
                        o.insert("ortho_scale", c.ortho_scale.into());
                        o.insert("aperture", c.aperture.into());
                        list.push(o);
                    }
                    let mut root = Json::obj();
                    root.insert("camera_count", list.len().into());
                    root.insert("cameras", Json::arr(list));
                    tool_text(root.to_string_pretty(), false)
                }
                Err(e) => tool_text(e.to_string(), true),
            }
        }
        "bobby_compare_views" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let scene = match eval_script_at(script, None, 0.0, 0, 0.0) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            let w = args.get("width").and_then(|v| v.as_u64()).unwrap_or(360).clamp(64, 1024) as usize;
            let h = args.get("height").and_then(|v| v.as_u64()).unwrap_or(360).clamp(64, 1024) as usize;
            let spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;
            let transparent = args.get("transparent").and_then(|v| v.as_bool()).unwrap_or(scene.settings.transparent);

            let mut cams = Vec::new();
            if let Some(arr) = args.get("cameras").and_then(|v| v.as_arr()) {
                for item in arr {
                    if let Some(name) = item.as_str() {
                        cams.push(scene.active_camera(Some(name)));
                    }
                }
            }
            if cams.is_empty() {
                cams = if scene.cameras.is_empty() { vec![scene.active_camera(None)] } else { scene.cameras.clone() };
            }

            let mut content = Vec::new();
            let mut meta_lines = Vec::new();
            for cam in cams.into_iter().take(6) {
                let mut opts = RenderOptions::from_scene(&scene);
                opts.width = w;
                opts.height = h;
                opts.spp = spp;
                opts.transparent = transparent;
                opts.camera_override = Some(cam.clone());
                let (img, stats) = render_scene(&scene, &opts);
                let png = img.encode_png();
                meta_lines.push(format!(
                    "• {} ({}, {:.1}mm, {:.0} ms)",
                    cam.name,
                    if cam.projection == Projection::Orthographic { "ortho" } else { "persp" },
                    cam.focal_length_mm(),
                    stats.elapsed_ms
                ));
                let mut img_item = Json::obj();
                img_item.insert("type", "image".into());
                img_item.insert("data", base64_encode(&png).into());
                img_item.insert("mimeType", "image/png".into());
                content.push(img_item);
            }
            let mut txt = Json::obj();
            txt.insert("type", "text".into());
            txt.insert("text", format!("Rendered {} camera views:\n{}", content.len(), meta_lines.join("\n")).into());
            content.insert(0, txt);
            let mut res = Json::obj();
            res.insert("content", Json::arr(content));
            res
        }
        "bobby_measure" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            match eval_script_at(script, None, 0.0, 0, 0.0) {
                Ok(scene) => tool_text(measure_scene_json(&scene).to_string_pretty(), false),
                Err(e) => tool_text(e.to_string(), true),
            }
        }
        "bobby_presets" => {
            let work_dir = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("list");
            match action {
                "list" => {
                    let list = list_presets(&work_dir);
                    let mut o = Json::obj();
                    o.insert("presets", Json::arr(list.iter().map(|p| p.to_json()).collect()));
                    tool_text(o.to_string_pretty(), false)
                }
                "create" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("ai_preset").to_string();
                    let part_name = args.get("part_name").and_then(|v| v.as_str()).unwrap_or("shape").to_string();
                    let script = args.get("script").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let preset = ShapePreset {
                        name,
                        description: args.get("description").and_then(|v| v.as_str()).unwrap_or("AI-generated procedural shape preset").to_string(),
                        part_snippet: extract_part_snippet(&script, &part_name),
                        part_name,
                        script_source: script,
                        material: args.get("material").and_then(|v| v.as_str()).unwrap_or("chrome").to_string(),
                        render_mode: args.get("render_mode").and_then(|v| v.as_str()).unwrap_or("pathtrace").to_string(),
                        shader_config: args.get("shader_config").cloned().unwrap_or_else(Json::obj),
                        tri_fx: args.get("tri_fx").map(TriFxConfig::from_json).unwrap_or_default(),
                        rotation_variation: args.get("rotation_variation").map(RotationVariation::from_json),
                        default_width: args.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as usize,
                        default_height: args.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as usize,
                        default_spp: args.get("spp").and_then(|v| v.as_u64()).unwrap_or(48) as usize,
                        default_transparent: args.get("transparent").and_then(|v| v.as_bool()).unwrap_or(true),
                    };
                    match save_preset(&work_dir, &preset) {
                        Ok(p) => tool_text(format!("Saved preset '{}' to {}\n{}", preset.name, p.display(), preset.to_json().to_string_pretty()), false),
                        Err(e) => tool_text(e, true),
                    }
                }
                "load" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    match load_preset(&work_dir, name) {
                        Ok(p) => tool_text(p.to_json().to_string_pretty(), false),
                        Err(e) => tool_text(e, true),
                    }
                }
                "duplicate" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let new_name = args.get("new_name").and_then(|v| v.as_str()).unwrap_or("preset_copy");
                    match duplicate_preset(&work_dir, name, new_name) {
                        Ok(p) => tool_text(p.to_json().to_string_pretty(), false),
                        Err(e) => tool_text(e, true),
                    }
                }
                "rename" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let new_name = args.get("new_name").and_then(|v| v.as_str()).unwrap_or("renamed");
                    match rename_preset(&work_dir, name, new_name) {
                        Ok(p) => tool_text(p.to_json().to_string_pretty(), false),
                        Err(e) => tool_text(e, true),
                    }
                }
                "delete" => {
                    let name = args.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    match delete_preset(&work_dir, name) {
                        Ok(()) => tool_text(format!("Deleted preset '{}'", name), false),
                        Err(e) => tool_text(e, true),
                    }
                }
                other => tool_text(format!("unknown preset action '{}'", other), true),
            }
        }
        "bobby_rotation_variations" => {
            let params = RotationGenParams::from_json(args);
            let vars = generate_variations(&params);
            let mut o = Json::obj();
            o.insert("seed", (params.seed as f64).into());
            o.insert("count", vars.len().into());
            o.insert("variations", Json::arr(vars.iter().map(|v| v.to_json()).collect()));
            tool_text(o.to_string_pretty(), false)
        }
        "bobby_render_video" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("render");
            if action == "capabilities" {
                return tool_text(detect_video_capabilities().to_json().to_string_pretty(), false);
            }
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let vcfg = VideoEncodeConfig::from_json(args);
            let (mut width, mut height) = (1920usize, 1080usize);
            if let Some(res_s) = args.get("resolution").and_then(|v| v.as_str()) {
                match res_s.to_lowercase().as_str() {
                    "720p" => { width = 1280; height = 720; }
                    "1080p" | "fhd" => { width = 1920; height = 1080; }
                    "1440p" | "2k" => { width = 2560; height = 1440; }
                    "4k" | "2160p" => { width = 3840; height = 2160; }
                    "5k" | "2880p" => { width = 5120; height = 2880; }
                    "8k" | "4320p" => { width = 7680; height = 4320; }
                    _ => {}
                }
            }
            if let Some(w) = args.get("width").and_then(|v| v.as_u64()) { width = (w as usize).clamp(64, 7680); }
            if let Some(h) = args.get("height").and_then(|v| v.as_u64()) { height = (h as usize).clamp(64, 4320); }
            let fps = vcfg.fps;
            let frames = if let Some(f) = args.get("frames").and_then(|v| v.as_u64()) {
                (f as usize).clamp(2, 3600)
            } else if let Some(dur) = args.get("duration_sec").or_else(|| args.get("duration")).and_then(|v| v.as_f64()) {
                (dur * fps).round().clamp(2.0, 3600.0) as usize
            } else {
                36
            };
            let out_path_str = args
                .get("output_path")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("output/bobby_video.{}", if vcfg.is_video_container() { vcfg.file_extension() } else { "png" }));
            let out_p = std::path::PathBuf::from(&out_path_str);
            let out_dir = out_p.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("output")).to_path_buf();
            let job_id_str = format!("mcp_{}", out_p.file_stem().and_then(|s| s.to_str()).unwrap_or("video"));

            let jm = JobManager::new();
            let snap = jm.enqueue(JobRequest {
                label: format!("MCP Video ({})", vcfg.format),
                workflow: args.get("workflow").and_then(|v| v.as_str()).unwrap_or("final").to_string(),
                script: script.to_string(),
                base_dir: std::env::current_dir().ok(),
                output_dir: out_dir,
                video: vcfg.clone(),
                width,
                height,
                spp: args.get("spp").and_then(|v| v.as_u64()).unwrap_or(24).clamp(1, 512) as usize,
                bounces: args.get("bounces").and_then(|v| v.as_u64()).unwrap_or(6).clamp(1, 16) as usize,
                denoise: args.get("denoise").and_then(|v| v.as_bool()).unwrap_or(true),
                transparent: vcfg.transparent,
                premultiplied: args.get("premultiplied").and_then(|v| v.as_bool()).unwrap_or(false),
                render_mode: args.get("render_mode").and_then(|v| v.as_str()).map(RenderMode::from_str).unwrap_or(RenderMode::PathTrace),
                style: args.get("style").map(RenderStyleConfig::from_json).unwrap_or_default(),
                camera_override: args
                    .get("camera_view")
                    .or_else(|| args.get("view_angle"))
                    .and_then(|v| v.as_str())
                    .map(|cv| {
                        let base = eval_script_at(script, None, 0.0, 0, 0.0)
                            .map(|s| s.active_camera(args.get("camera").and_then(|v| v.as_str())))
                            .unwrap_or_default();
                        crate::server::apply_camera_view_angle(base, cv)
                    }),
                camera_name: args.get("camera").and_then(|v| v.as_str()).map(|s| s.to_string()),
                overrides: std::collections::HashMap::new(),
                tri_fx: args.get("tri_fx").map(TriFxConfig::from_json),
                gear_system: args.get("gear_system").map(GearSystemConfig::from_json),
                precision_rotation: args.get("precision_rotation").filter(|v| !matches!(v, Json::Null)).map(PrecisionRotationConfig::from_json),
                fx_stack: args.get("fx_stack").filter(|v| !matches!(v, Json::Null)).map(FxStack::from_json),
                dynamic_material: args.get("dynamic_material").filter(|v| !matches!(v, Json::Null)).map(crate::material_dyn::DynamicMaterialConfig::from_json),
                delay_system: args.get("delay_system").filter(|v| !matches!(v, Json::Null)).map(crate::delay::DelaySystemConfig::from_json),
                beat_pulse: args.get("beat_pulse").filter(|v| !matches!(v, Json::Null)).map(crate::beat_pulse::BeatPulseConfig::from_json),
                dynamic_lighting: args.get("dynamic_lighting").filter(|v| !matches!(v, Json::Null)).map(crate::lighting::DynamicLightingConfig::from_json),
                liquid_sim: args.get("liquid_sim").filter(|v| !matches!(v, Json::Null)).map(crate::liquid::LiquidConfig::from_json),
                rotation_variation: args.get("rotation_variation").map(RotationVariation::from_json),
                target_part: args.get("target_part").and_then(|v| v.as_str()).map(|s| s.to_string()),
                frames,
                start_frame: args.get("start_frame").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                end_frame: args.get("end_frame").and_then(|v| v.as_u64()).map(|v| v as usize),
                frame_step: args.get("frame_step").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 32) as usize,
                fps,
                playback_speed: args.get("playback_speed").and_then(|v| v.as_f64()).unwrap_or(1.0),
                seamless: args.get("seamless").and_then(|v| v.as_bool()).unwrap_or(true),
                motion_blur_samples: args.get("motion_blur_samples").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 9) as usize,
                shutter_angle: args.get("shutter_angle").and_then(|v| v.as_f64()).unwrap_or(180.0),
                single_frame: None,
                only_frames: None,
                skip_existing: action == "resume" || args.get("resume").and_then(|v| v.as_bool()).unwrap_or(false),
                resume_job_id: Some(job_id_str),
                t: 0.0,
                tiled: width > 2560 || height > 2560,
                tile_size: 256,
            });
            loop {
                std::thread::sleep(std::time::Duration::from_millis(120));
                if let Some(j) = jm.get(&snap.id, false) {
                    let st = j.get("status").and_then(|v| v.as_str()).unwrap_or("");
                    if matches!(st, "completed" | "failed" | "cancelled") {
                        if let Some(vf) = j.get("video_file").and_then(|v| v.as_str()) {
                            if vcfg.is_video_container() && Path::new(vf) != out_p {
                                let _ = std::fs::copy(vf, &out_p);
                            }
                        }
                        return tool_text(j.to_string_pretty(), st != "completed");
                    }
                }
            }
        }
        "bobby_precision_rotation" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("generate");
            if action == "generate" {
                let gp = FormulaVariationGenParams::from_json(args);
                let vars = generate_formula_variations(&gp);
                let mut out = Json::obj();
                out.insert("ok", true.into());
                out.insert("seed", (gp.seed as f64).into());
                out.insert("total_frames", ((gp.duration_sec * gp.fps).round().max(1.0) as usize).into());
                out.insert("variations", Json::arr(vars.iter().map(|v| v.to_json()).collect()));
                return tool_text(out.to_string_pretty(), false);
            }
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script' for preview".into(), true);
            };
            let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
            let mut scene = match eval_script_at(script, None, t, 0, t) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            let mut cfg = PrecisionRotationConfig::from_json(args);
            cfg.enabled = true;
            apply_precision_rotation(&mut scene, &cfg, t);
            let mut opts = RenderOptions::from_scene(&scene);
            opts.width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;
            opts.anim_t = t;
            if let Some(rm) = args.get("render_mode").and_then(|v| v.as_str()) {
                opts.render_mode = RenderMode::from_str(rm);
            }
            if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) {
                opts.transparent = tr;
            }
            let (img, stats) = render_scene(&scene, &opts);
            let png = img.encode_png();
            if let Some(path_str) = args.get("output_path").and_then(|v| v.as_str()) {
                let _ = std::fs::write(path_str, &png);
            }
            let mut txt = Json::obj();
            txt.insert("type", "text".into());
            txt.insert("text", format!("Precision anchor rotation '{}' ({} rpm / {:.1}°/s, {} frames @ {}fps, {}x{}, {:.0} ms)", cfg.formula.as_str(), cfg.rpm, cfg.deg_per_sec, cfg.total_frames(), cfg.fps, stats.width, stats.height, stats.elapsed_ms).into());
            let mut img_item = Json::obj();
            img_item.insert("type", "image".into());
            img_item.insert("data", base64_encode(&png).into());
            img_item.insert("mimeType", "image/png".into());
            let mut res = Json::obj();
            res.insert("content", Json::arr(vec![txt, img_item]));
            return res;
        }
        "bobby_fx" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("randomise");
            match action {
                "randomise" | "randomize" => {
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
                    let style = args.get("style").and_then(|v| v.as_str());
                    return tool_text(randomise_animation(seed, style).to_json().to_string_pretty(), false);
                }
                "preset" => {
                    let name = args.get("preset").and_then(|v| v.as_str()).unwrap_or("tunnel_vortex");
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
                    return tool_text(build_projection_preset(name, seed).to_json().to_string_pretty(), false);
                }
                "prompt" => {
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    return tool_text(parse_fx_prompt(prompt).to_json().to_string_pretty(), false);
                }
                _ => {
                    let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                        return tool_text("missing required argument 'script' for action='render'".into(), true);
                    };
                    let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
                    let mut scene = match eval_script_at(script, None, t, 0, t) {
                        Ok(s) => s,
                        Err(e) => return tool_text(e.to_string(), true),
                    };
                    let fx = if let Some(fx_j) = args.get("fx_stack") {
                        FxStack::from_json(fx_j)
                    } else if let Some(pname) = args.get("preset").and_then(|v| v.as_str()) {
                        build_projection_preset(pname, args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42)).fx_stack
                    } else if let Some(pr) = args.get("prompt").and_then(|v| v.as_str()) {
                        parse_fx_prompt(pr).fx_stack
                    } else {
                        randomise_animation(args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42), None).fx_stack
                    };
                    apply_fx_stack(&mut scene, &fx, t);
                    let mut opts = RenderOptions::from_scene(&scene);
                    opts.width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
                    opts.height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
                    opts.spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;
                    opts.anim_t = t;
                    if let Some(rm) = args.get("render_mode").and_then(|v| v.as_str()) {
                        opts.render_mode = RenderMode::from_str(rm);
                    }
                    if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) {
                        opts.transparent = tr;
                    }
                    let (img, stats) = render_scene(&scene, &opts);
                    let png = img.encode_png();
                    if let Some(path_str) = args.get("output_path").and_then(|v| v.as_str()) {
                        let _ = std::fs::write(path_str, &png);
                    }
                    let mut txt = Json::obj();
                    txt.insert("type", "text".into());
                    txt.insert("text", format!("Rendered procedural FX '{}' ({}x{}, {:.0} ms)", fx.preset_name, stats.width, stats.height, stats.elapsed_ms).into());
                    let mut img_item = Json::obj();
                    img_item.insert("type", "image".into());
                    img_item.insert("data", base64_encode(&png).into());
                    img_item.insert("mimeType", "image/png".into());
                    let mut res = Json::obj();
                    res.insert("content", Json::arr(vec![txt, img_item]));
                    return res;
                }
            }
        }
        "bobby_dynamic_material" => {
            use crate::material_dyn::{apply_dynamic_material_displacement, build_material_preset, parse_material_prompt, randomise_material, DynamicMaterialConfig};
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("preset");
            match action {
                "randomise" | "randomize" => {
                    let seed = args.get("seed").and_then(|v| v.as_u64()).unwrap_or(42);
                    return tool_text(randomise_material(seed).to_json().to_string_pretty(), false);
                }
                "prompt" => {
                    let prompt = args.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
                    return tool_text(parse_material_prompt(prompt).to_json().to_string_pretty(), false);
                }
                "render" => {
                    let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                        return tool_text("missing required argument 'script' for action='render'".into(), true);
                    };
                    let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
                    let mut scene = match eval_script_at(script, None, t, 0, t) {
                        Ok(s) => s,
                        Err(e) => return tool_text(e.to_string(), true),
                    };
                    scene.capture_rest_pose();
                    let dm = if let Some(mj) = args.get("dynamic_material") {
                        DynamicMaterialConfig::from_json(mj)
                    } else if let Some(pr) = args.get("prompt").and_then(|v| v.as_str()) {
                        parse_material_prompt(pr)
                    } else {
                        build_material_preset(args.get("preset").and_then(|v| v.as_str()).unwrap_or("liquid_chrome"))
                    };
                    apply_dynamic_material_displacement(&mut scene, &dm, t);
                    let mut opts = RenderOptions::from_scene(&scene);
                    opts.width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
                    opts.height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
                    opts.spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;
                    opts.anim_t = t;
                    opts.dynamic_material = Some(dm.clone());
                    if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) { opts.transparent = tr; }
                    let (img, stats) = render_scene(&scene, &opts);
                    let png = img.encode_png();
                    let mut txt = Json::obj();
                    txt.insert("type", "text".into());
                    txt.insert("text", format!("Rendered dynamic material '{}' ({}x{}, {:.0} ms)", dm.preset_name, stats.width, stats.height, stats.elapsed_ms).into());
                    let mut img_item = Json::obj();
                    img_item.insert("type", "image".into());
                    img_item.insert("data", base64_encode(&png).into());
                    img_item.insert("mimeType", "image/png".into());
                    let mut res = Json::obj();
                    res.insert("content", Json::arr(vec![txt, img_item]));
                    return res;
                }
                _ => {
                    let name = args.get("preset").and_then(|v| v.as_str()).unwrap_or("liquid_chrome");
                    return tool_text(build_material_preset(name).to_json().to_string_pretty(), false);
                }
            }
        }
        "bobby_parametric_geometry" => {
            let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("torus_knot");
            let (title, script) = crate::parametric_geo::build_parametric_script(kind);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("kind", kind.into());
            out.insert("title", title.into());
            out.insert("script", script.into());
            return tool_text(out.to_string_pretty(), false);
        }
        "bobby_geometry_architect" => {
            let cfg = crate::geo_architect::GeoArchitectConfig::from_json(args);
            let (title, script) = crate::geo_architect::build_architect_script(&cfg);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("kind", cfg.primary_shape.clone().into());
            out.insert("title", title.into());
            out.insert("script", script.clone().into());
            out.insert("config", cfg.to_json());
            if let Ok(sc) = eval_script_at(&script, None, 0.0, 0, 0.0) {
                let tris: usize = sc.parts.iter().map(|p| p.mesh.tris.len()).sum();
                out.insert("part_count", sc.parts.len().into());
                out.insert("triangle_count", tris.into());
            }
            return tool_text(out.to_string_pretty(), false);
        }
        "bobby_image_to_3d" => {
            let mut bcfg = crate::img2d::ImageTo3dBuildConfig::from_json(args);
            if bcfg.saved_path.is_empty() {
                return tool_text("missing required argument 'path'".into(), true);
            }
            let extract = match crate::img2d::extract_image_regions(std::path::Path::new(&bcfg.saved_path), &bcfg.extract) {
                Ok(ex) => ex,
                Err(e) => return tool_text(format!("image extraction failed: {}", e), true),
            };
            if bcfg.regions.is_empty() {
                bcfg.regions = extract.regions.clone();
            }
            let (title, script) = match crate::img2d::build_image_to_3d_script(&bcfg) {
                Ok(r) => r,
                Err(e) => return tool_text(format!("build failed: {}", e), true),
            };
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("title", title.into());
            out.insert("region_count", extract.regions.len().into());
            out.insert("total_holes", extract.total_holes.into());
            out.insert("detected_polarity", extract.detected_polarity.clone().into());
            out.insert("script", script.clone().into());
            if let Ok(sc) = eval_script_at(&script, None, 0.0, 0, 0.0) {
                let tris: usize = sc.parts.iter().map(|p| p.mesh.tris.len()).sum();
                out.insert("part_count", sc.parts.len().into());
                out.insert("triangle_count", tris.into());
                out.insert("check", check_scene(&sc).to_json());
            }
            return tool_text(out.to_string_pretty(), false);
        }
        "bobby_hallucinate" => {
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("hallucinate");
            let cfg = crate::hallucinate::HallucinateConfig::from_json(args);
            let res = if action == "mutate" {
                crate::hallucinate::mutate_hallucination(&cfg)
            } else {
                crate::hallucinate::generate_hallucination(&cfg)
            };
            return tool_text(res.to_json().to_string_pretty(), false);
        }
        "bobby_gears" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("inspect");
            let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
            let mut scene = match eval_script_at(script, None, t, 0, t) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            if action == "inspect" {
                let scope = args.get("scope").and_then(|v| v.as_str()).map(GearScope::from_str).unwrap_or(GearScope::Auto);
                return tool_text(inspect_gear_anchors_json(&scene, scope).to_string_pretty(), false);
            }
            let gs = GearSystemConfig::from_json(args);
            apply_gear_system(&mut scene, &gs, t);
            let mut opts = RenderOptions::from_scene(&scene);
            opts.width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(20).clamp(1, 128) as usize;
            opts.anim_t = t;
            if let Some(rm) = args.get("render_mode").and_then(|v| v.as_str()) {
                opts.render_mode = RenderMode::from_str(rm);
            }
            if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) {
                opts.transparent = tr;
            }
            let (img, stats) = render_scene(&scene, &opts);
            let png = img.encode_png();
            if let Some(path_str) = args.get("output_path").and_then(|v| v.as_str()) {
                let _ = std::fs::write(path_str, &png);
            }
            let mut txt = Json::obj();
            txt.insert("type", "text".into());
            txt.insert("text", format!("Rendered 12-Triangle Mechanical Gear System '{}' (scope={}, {}x{}, {:.0} ms)", gs.mode.as_str(), gs.scope.as_str(), stats.width, stats.height, stats.elapsed_ms).into());
            let mut img_item = Json::obj();
            img_item.insert("type", "image".into());
            img_item.insert("data", base64_encode(&png).into());
            img_item.insert("mimeType", "image/png".into());
            let mut res = Json::obj();
            res.insert("content", Json::arr(vec![txt, img_item]));
            res
        }
        "bobby_trifx" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("inspect");
            let t = args.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
            let mut scene = match eval_script_at(script, None, t, 0, t) {
                Ok(s) => s,
                Err(e) => return tool_text(e.to_string(), true),
            };
            if action == "inspect" {
                let part = args.get("part").and_then(|v| v.as_str());
                let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(48) as usize;
                return tool_text(inspect_triangles_json(&scene, part, limit).to_string_pretty(), false);
            }
            let tfx = TriFxConfig::from_json(args);
            apply_tri_fx_to_scene(&mut scene, &tfx, t);
            let mut opts = RenderOptions::from_scene(&scene);
            opts.width = args.get("width").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.height = args.get("height").and_then(|v| v.as_u64()).unwrap_or(512).clamp(64, 2048) as usize;
            opts.spp = args.get("spp").and_then(|v| v.as_u64()).unwrap_or(20).clamp(1, 128) as usize;
            opts.anim_t = t;
            if let Some(rm) = args.get("render_mode").and_then(|v| v.as_str()) {
                opts.render_mode = RenderMode::from_str(rm);
            }
            if let Some(tr) = args.get("transparent").and_then(|v| v.as_bool()) {
                opts.transparent = tr;
            }
            let (img, stats) = render_scene(&scene, &opts);
            let png = img.encode_png();
            if let Some(path_str) = args.get("output_path").and_then(|v| v.as_str()) {
                let _ = std::fs::write(path_str, &png);
            }
            let mut txt = Json::obj();
            txt.insert("type", "text".into());
            txt.insert("text", format!("Rendered Per-Triangle FX '{}' ({}x{}, {} tris, {:.0} ms)", tfx.behavior.as_str(), stats.width, stats.height, stats.triangles, stats.elapsed_ms).into());
            let mut img_item = Json::obj();
            img_item.insert("type", "image".into());
            img_item.insert("data", base64_encode(&png).into());
            img_item.insert("mimeType", "image/png".into());
            let mut res = Json::obj();
            res.insert("content", Json::arr(vec![txt, img_item]));
            res
        }
        "bobby_autofix" => {
            let Some(script) = args.get("script").and_then(|v| v.as_str()) else {
                return tool_text("missing required argument 'script'".into(), true);
            };
            let (fixed, actions) = autofix_script(script, None);
            let mut o = Json::obj();
            o.insert("script", fixed.into());
            o.insert("actions", Json::arr(actions.into_iter().map(Into::into).collect()));
            tool_text(o.to_string_pretty(), false)
        }
        _ => tool_text(format!("unknown tool '{}'", name), true),
    }
}

fn tool_definitions() -> Json {
    let mut t_spec = Json::obj();
    t_spec.insert("name", "bobby_spec".into());
    t_spec.insert("description", "Return the complete JackJester scene scripting syntax, primitives, CSG, materials, lighting, and camera reference.".into());
    t_spec.insert("inputSchema", schema_obj(&[], &[]));

    let mut t_check = Json::obj();
    t_check.insert("name", "bobby_check".into());
    t_check.insert("description", "Validate a JackJester scene script in milliseconds. Reports watertightness, open boundary edges, non-manifold edges, inverted normals, almost-touching gaps, overlapping parts, floating parts, and camera/lighting issues as structured JSON.".into());
    t_check.insert("inputSchema", schema_obj(&[("script", "string", "Bobby scene script source"), ("t", "number", "Optional animation time t in [0,1]")], &["script"]));

    let mut t_render = Json::obj();
    t_render.insert("name", "bobby_render".into());
    t_render.insert("description", "Render a JackJester scene in PathTrace, Shader, Wireframe (wire_only alpha or solid_overlay, see-through back edges), or X-Ray mode (with seamless X-Ray Envelope presets: soft_fade, sequential_scan, cascading_xray, continuous_pulse) up to 4K/8K tiled with RGBA transparency, per-triangle FX, and camera selection.".into());
    t_render.insert("inputSchema", schema_obj(&[
        ("script", "string", "Bobby scene script source"),
        ("output_path", "string", "Optional file path to save the rendered PNG"),
        ("render_mode", "string", "Render mode: pathtrace | shader | wireframe | xray"),
        ("shader_style", "string", "Shader preset: hologram | plasma | cyber_grid | iridescent | noise_warp | neon_pulse"),
        ("style", "object", "{ wire_color, wire_thickness, wire_opacity, wire_density, show_vertices, wire_overlay_mode ('wire_only'|'solid_overlay'), wire_see_through, xray_color, xray_edge_color, xray_opacity, xray_envelope: { enabled, preset, duration, delay_interval, fade_in, hold, fade_out, xray_intensity, edge_glow, depth_visibility, sync_rotation, seamless } }"),
        ("beat_pulse", "object", "{ enabled, source ('sequence'|'keyframes'|'manual'|'audio_mic'|'audio_file'), curve (Resolume preset e.g. '4_to_the_floor', 'adsr', 'bungee', 'wop_wop', 'tangga_4_step'), attack, decay, sustain, release, pulse_intensity, rotation_amount, rot_axes [x,y,z], variation ('cascading'|'alternating'|'radial'|'sync_group'), echo_count, echo_rot_boost, echo_scale_pulse, echo_offset_pulse, delay_interval, glow_amount, opacity_amount, pulse_speed, seamless, keyframes [] }"),
        ("width", "number", "Image width in pixels (up to 7680 for 8K)"),
        ("height", "number", "Image height in pixels (up to 4320 for 8K)"),
        ("spp", "number", "Samples per pixel (e.g. 24-128)"),
        ("denoise", "boolean", "Enable edge-preserving wavelet denoiser"),
        ("tiled", "boolean", "Use memory-efficient tiled renderer (auto for 4K/8K)"),
        ("camera", "string", "Optional named camera"),
        ("camera_view", "string", "Optional view derived from active camera: 'perspective' | 'top' | 'side'"),
        ("projection", "string", "Optional projection mode: 'perspective' or 'orthographic'"),
        ("camera_projection", "string", "Optional camera projection override: 'perspective' or 'orthographic'"),
        ("ortho_scale", "number", "Visible vertical height in meters for orthographic projection"),
        ("focal_length", "number", "Optional 35mm-equivalent focal length in mm"),
        ("transparent", "boolean", "Render RGBA PNG with transparent background"),
        ("premultiplied", "boolean", "Use premultiplied alpha instead of straight alpha"),
        ("t", "number", "Optional animation time t in [0,1]"),
    ], &["script"]));

    let mut t_export = Json::obj();
    t_export.insert("name", "bobby_export".into());
    t_export.insert("description", "Export a JackJester scene script to .glb (glTF 2.0), .stl, .obj (+ .mtl), or .3mf for Blender, 3D printing, or game engines.".into());
    t_export.insert("inputSchema", schema_obj(&[
        ("script", "string", "Bobby scene script source"),
        ("output_path", "string", "Output file path ending in .glb, .stl, .obj, or .3mf"),
        ("scale", "number", "Optional unit scale multiplier (e.g. 1000 to export meters as millimeters for STL)"),
    ], &["script", "output_path"]));

    let mut t_anim = Json::obj();
    t_anim.insert("name", "bobby_animate".into());
    t_anim.insert("description", "Render an animated GIF from a JackJester scene script using the built-in `t` (0..1) animation variable.".into());
    t_anim.insert("inputSchema", schema_obj(&[
        ("script", "string", "Bobby scene script source"),
        ("output_path", "string", "Output .gif file path"),
        ("frames", "number", "Number of frames"),
        ("fps", "number", "Frames per second"),
        ("width", "number", "Frame width in pixels"),
        ("height", "number", "Frame height in pixels"),
        ("spp", "number", "Samples per pixel per frame"),
    ], &["script", "output_path"]));

    let mut t_measure = Json::obj();
    t_measure.insert("name", "bobby_measure".into());
    t_measure.insert("description", "Compute precision CAD metrology (exact X/Y/Z in mm & inches, volume in mm3/cm3, surface area, center of mass, estimated PLA/Aluminum/Steel weight, and detected cylindrical holes/shafts/planar faces).".into());
    t_measure.insert("inputSchema", schema_obj(&[("script", "string", "Bobby scene script source (may include import_cad(...))")], &["script"]));

    let mut t_fix = Json::obj();
    t_fix.insert("name", "bobby_autofix".into());
    t_fix.insert("description", "Automatically repair common geometry and scene issues in a Bobby script (ground floating parts, flip inverted normals, repair open meshes, add missing lights).".into());
    t_fix.insert("inputSchema", schema_obj(&[("script", "string", "Bobby scene script source")], &["script"]));

    let mut t_cams = Json::obj();
    t_cams.insert("name", "bobby_cameras".into());
    t_cams.insert("description", "List all cameras defined in a Bobby scene script with exact positions, targets, projections (perspective/orthographic), focal lengths, FOV, and aperture.".into());
    t_cams.insert("inputSchema", schema_obj(&[("script", "string", "Bobby scene script source")], &["script"]));

    let mut t_cmp = Json::obj();
    t_cmp.insert("name", "bobby_compare_views".into());
    t_cmp.insert("description", "Render previews from multiple camera angles in one call and return all PNGs inline for multi-view visual comparison.".into());
    t_cmp.insert("inputSchema", schema_obj(&[
        ("script", "string", "Bobby scene script source"),
        ("width", "number", "Preview width in pixels"),
        ("height", "number", "Preview height in pixels"),
        ("spp", "number", "Samples per pixel"),
        ("transparent", "boolean", "Render with RGBA transparent background"),
    ], &["script"]));

    let mut t_presets = Json::obj();
    t_presets.insert("name", "bobby_presets".into());
    t_presets.insert("description", "Create, list, load, duplicate, rename, or delete reusable procedural Shape Presets without flattening geometry.".into());
    t_presets.insert("inputSchema", schema_obj(&[
        ("action", "string", "list | create | load | duplicate | rename | delete"),
        ("name", "string", "Preset name"),
        ("new_name", "string", "New preset name for duplicate/rename"),
        ("part_name", "string", "Target part name to extract when creating a preset"),
        ("script", "string", "Bobby scene script source (required for create)"),
        ("render_mode", "string", "Default render mode: pathtrace | shader | wireframe | xray"),
    ], &["action"]));

    let mut t_vars = Json::obj();
    t_vars.insert("name", "bobby_rotation_variations".into());
    t_vars.insert("description", "Generate a deterministic seeded list of randomized X/Y/Z procedural rotation variations with seamless looping support.".into());
    t_vars.insert("inputSchema", schema_obj(&[
        ("count", "number", "Number of variations to generate"),
        ("seed", "number", "Random seed for reproducible results"),
        ("min_angle", "number", "Minimum rotation angle in degrees"),
        ("max_angle", "number", "Maximum rotation angle in degrees"),
        ("min_speed", "number", "Minimum rotation speed"),
        ("max_speed", "number", "Maximum rotation speed"),
        ("intensity", "number", "Randomization intensity (0..2)"),
        ("axes", "string", "Active axes: x, y, z, xy, xz, yz, or xyz"),
        ("seamless", "boolean", "Ensure mathematically seamless animation loops"),
    ], &[]));

    let mut t_trifx = Json::obj();
    t_trifx.insert("name", "bobby_trifx".into());
    t_trifx.insert("description", "Inspect individual mesh triangles (IDs, centroids, normals, areas) or preview per-triangle rotation/explosion/scatter/wave/echo/reassemble/morph animations.".into());
    t_trifx.insert("inputSchema", schema_obj(&[
        ("action", "string", "inspect | preview"),
        ("script", "string", "Bobby scene script source"),
        ("part", "string", "Optional target part name"),
        ("preset", "string", "explode | spin | echo | wave | scatter | reassemble | morph | random | sequential | radial | alternating | noise"),
        ("intensity", "number", "Effect intensity (0..4; 0 restores exact original mesh)"),
        ("seed", "number", "Randomization seed"),
        ("pct", "number", "Fraction of triangles affected (0..1)"),
        ("pivot", "string", "centroid | vertex | origin"),
        ("spacing", "number", "Separation/scatter distance in meters"),
        ("render_mode", "string", "pathtrace | shader | wireframe | xray"),
        ("t", "number", "Animation time t in [0,1]"),
        ("output_path", "string", "Optional path to save preview PNG"),
    ], &["script"]));

    let mut t_gears = Json::obj();
    t_gears.insert("name", "bobby_gears".into());
    t_gears.insert("description", "Inspect 12-slot centroid anchors or render mechanical anchor rotation with 10+ modes: alternating_mesh (gear_rotation), planetary_counter (counter_rotation), orbit_rotation, radial_rotation, pendulum_rotation, oscillating_rotation, sequential_cascade, coupled_chain, harmonic_rotation, planetary_rotation (epicyclic), jacker_iris (CAD), synchronized, and independent. Supports pivot_mode, space, global_pivot, parent_child_coupling, rpm, min_angle_deg, max_angle_deg, gear_ratio_global, accel_curve, damping, and anchor_influence.".into());
    t_gears.insert("inputSchema", schema_obj(&[
        ("action", "string", "inspect | preview"),
        ("script", "string", "Bobby scene script source"),
        ("mode", "string", "jacker_iris | alternating_mesh | synchronized | sequential_cascade | coupled_chain | planetary_counter | independent"),
        ("scope", "string", "auto | parts12 | triangles12"),
        ("motion_type", "string", "continuous | oscillate | ratchet"),
        ("master_speed", "number", "Master motor speed multiplier"),
        ("master_direction", "number", "1 for CW, -1 for CCW"),
        ("phase_step", "number", "Phase offset between neighbouring triangles"),
        ("coupling", "number", "Coupling strength for coupled_chain (0..1)"),
        ("range_deg", "number", "Rotation range in degrees"),
        ("seamless", "boolean", "Ensure mathematically seamless animation loops"),
        ("render_mode", "string", "pathtrace | shader | wireframe | xray"),
        ("t", "number", "Animation time t in [0,1]"),
        ("output_path", "string", "Optional file path to save preview PNG"),
    ], &["script"]));

    let mut t_video = Json::obj();
    t_video.insert("name", "bobby_render_video".into());
    t_video.insert("description", "Render high-resolution animated videos (Resolume DXV 3 with Alpha [DXD3], MOV ProRes 422/4444/4444 XQ with Alpha, MP4 H.264/HEVC with M1 VideoToolbox, WebM VP9/AV1, PNG/EXR sequences) up to 4K/5K/8K with seamless loops, motion blur, and resumeable frame caching.".into());
    t_video.insert("inputSchema", schema_obj(&[
        ("action", "string", "render | capabilities | resume"),
        ("script", "string", "Bobby scene script source"),
        ("output_path", "string", "Output path (.mov, .mp4, .webm, or sequence dir)"),
        ("format", "string", "dxv | mov | mp4 | webm | png_seq | exr_seq"),
        ("codec", "string", "dxv_hq_alpha | dxv_hq | dxv_normal_alpha | dxv_normal | prores_422 | prores_4444 | prores_4444_xq | h264 | h265 | vp9 | av1"),
        ("resolution", "string", "1080p | 2k | 4k | 5k | 8k (or pass width/height)"),
        ("width", "number", "Custom width in pixels (up to 7680)"),
        ("height", "number", "Custom height in pixels (up to 4320)"),
        ("fps", "number", "Frame rate (24, 25, 30, 50, 60, or custom)"),
        ("duration_sec", "number", "Animation duration in seconds"),
        ("frames", "number", "Explicit total frames"),
        ("start_frame", "number", "Start frame index"),
        ("end_frame", "number", "End frame index"),
        ("frame_step", "number", "Frame stepping (default 1)"),
        ("loop_count", "number", "Number of seamless loop repetitions"),
        ("seamless", "boolean", "Seamless loop without duplicated endpoint frames"),
        ("transparent", "boolean", "Enable RGBA alpha transparency (ProRes 4444 / VP9 / PNG / EXR)"),
        ("premultiplied", "boolean", "Use premultiplied alpha workflow"),
        ("render_mode", "string", "pathtrace | shader | wireframe | xray"),
        ("spp", "number", "Samples per pixel"),
        ("motion_blur_samples", "number", "Temporal motion blur sub-frames (1=off, 3-5=smooth)"),
        ("shutter_angle", "number", "Motion blur shutter angle in degrees (default 180)"),
        ("hw_accel", "boolean", "Use Apple Silicon VideoToolbox hardware encoding when supported"),
        ("bitrate_mbps", "number", "Target video bitrate in Mbps"),
        ("crf", "number", "Constant rate factor quality (0..51, lower = better)"),
        ("bit_depth", "number", "8 | 10 | 12"),
        ("audio_path", "string", "Optional audio file path to mux"),
        ("camera", "string", "Named scene camera"),
        ("beat_pulse", "object", "Optional Beat-Reactive Pulse config (curve, attack, decay, sustain, release, pulse_intensity, rotation_amount, variation, echo_count, delay_interval, glow_amount, opacity_amount, pulse_speed, keyframes)"),
        ("camera_view", "string", "Optional view derived from active camera: 'perspective' | 'top' | 'side'"),
    ], &[]));

    let mut t_fx = Json::obj();
    t_fx.insert("name", "bobby_fx".into());
    t_fx.insert("description", "Generate reproducible randomised procedural animations, apply curated projection-mapping presets (tunnel_vortex, cyber_contour, psychedelic_echo, xray_pulse, particle_swarm, kinetic_mandala), parse natural-language FX prompts, or render stacked FX (wobble, echo, cloner, twist, wave, displacement, explode, pulse, particle, morph, trail).".into());
    t_fx.insert("inputSchema", schema_obj(&[
        ("action", "string", "randomise | preset | prompt | render"),
        ("seed", "number", "Deterministic seed for reproducible randomisation"),
        ("preset", "string", "tunnel_vortex | cyber_contour | psychedelic_echo | xray_pulse | particle_swarm | kinetic_mandala"),
        ("style", "string", "Optional style hint for randomise"),
        ("prompt", "string", "Natural-language projection-mapping animation description"),
        ("script", "string", "Bobby scene script (required for action='render')"),
        ("fx_stack", "object", "Explicit FxStack JSON override"),
        ("render_mode", "string", "shader | wireframe | xray | pathtrace"),
        ("transparent", "boolean", "Enable RGBA alpha background"),
        ("width", "number", "Output width px"),
        ("height", "number", "Output height px"),
        ("spp", "number", "Samples per pixel"),
        ("t", "number", "Animation time in [0,1]"),
        ("output_path", "string", "Optional PNG output path"),
    ], &[]));

    let mut t_prec = Json::obj();
    t_prec.insert("name", "bobby_precision_rotation".into());
    t_prec.insert("description", "Precision anchor-based rotation controller and deterministic formula-based randomised variation generator (RPM / deg-per-sec, duration, FPS, auto frame count, sine/cosine/spin/harmonic/radial/neighbor-coupled formulas, smooth periodic seamless loops).".into());
    t_prec.insert("inputSchema", schema_obj(&[
        ("action", "string", "generate | preview"),
        ("seed", "number", "Deterministic seed"),
        ("count", "number", "Number of variations to generate"),
        ("rpm", "number", "Rotation speed in RPM (1 RPM = 6 deg/s)"),
        ("deg_per_sec", "number", "Rotation speed in degrees per second"),
        ("duration_sec", "number", "Animation duration in seconds"),
        ("fps", "number", "Frames per second (total frames auto-calculated)"),
        ("formula", "string", "sine_harmonic | cosine_wave | continuous_spin | harmonic_blend | radial_ripple | neighbor_coupled"),
        ("pattern", "string", "seeded_harmonic | grouped | sequential | radial | alternating"),
        ("easing", "string", "smoothstep | sine_ease | linear | ease_in_out"),
        ("scope", "string", "auto | parts | triangles"),
        ("selection_pct", "number", "Fraction of triangles animated (0.05..1)"),
        ("intensity", "number", "Rotation intensity"),
        ("phase_variation", "number", "Phase variation spread across anchors"),
        ("script", "string", "Bobby scene script (for preview)"),
        ("render_mode", "string", "shader | wireframe | xray | pathtrace"),
        ("transparent", "boolean", "RGBA alpha background"),
        ("t", "number", "Normalized time t in [0,1]"),
        ("output_path", "string", "Optional PNG output path"),
    ], &[]));

    let mut t_mat = Json::obj();
    t_mat.insert("name", "bobby_dynamic_material".into());
    t_mat.insert("description", "Dynamic 3D Material System: animated textures, up to 4 blendable procedural layers (plasma_flow, voronoi_cells, contour_lines, circuit_grid, liquid_marble, hex_lattice, brushed_aniso, chromatic_wave), 5 UV projections (triplanar, planar, polar, cylindrical, spherical), rest-space UV preservation, distortion, vertex displacement, and cyclic timeline keyframes.".into());
    t_mat.insert("inputSchema", schema_obj(&[
        ("action", "string", "preset | randomise | prompt | render"),
        ("preset", "string", "liquid_chrome | neon_circuit | cyber_voronoi | solar_plasma | hex_hologram | kinetic_marble"),
        ("seed", "number", "Deterministic seed for randomise"),
        ("prompt", "string", "Natural-language material / texture / UV description"),
        ("dynamic_material", "object", "Explicit DynamicMaterialConfig JSON"),
        ("script", "string", "Bobby scene script (for render)"),
        ("width", "number", "Output width px"),
        ("height", "number", "Output height px"),
        ("spp", "number", "Samples per pixel"),
        ("t", "number", "Normalized time t in [0,1]"),
        ("transparent", "boolean", "RGBA alpha background"),
    ], &[]));

    let mut t_hal = Json::obj();
    t_hal.insert("name", "bobby_hallucinate".into());
    t_hal.insert("description", "Hallucinate Mode: 0D-11D procedural generative exploration engine combining parametric geometry, biomorphic forms, modular design systems, sacred geometry UV/light projections, per-object delays, stacked echoes, multi-particles, and mathematically seamless animation loops.".into());
    t_hal.insert("inputSchema", schema_obj(&[
        ("action", "string", "hallucinate | mutate | regenerate"),
        ("seed", "number", "Deterministic PRNG seed"),
        ("dim_min", "number", "Minimum dimension (0..11)"),
        ("dim_max", "number", "Maximum dimension (0..11)"),
        ("intensity", "number", "Geometric complexity & unpredictability (0.05..1.0)"),
        ("chaos", "number", "Randomness vs structural symmetry (0.0..1.0)"),
        ("anim_speed", "number", "Animation speed multiplier (1..4)"),
        ("style_bias", "string", "auto | parametric | biomorphic | modular | hybrid"),
        ("mutate_strength", "number", "Mutation step strength (0.05..1.0)"),
        ("seamless", "boolean", "Enforce mathematically seamless loop"),
    ], &[]));

    let mut t_para = Json::obj();
    t_para.insert("name", "bobby_parametric_geometry".into());
    t_para.insert("description", "Generate mathematically constructed parametric, sacred geometry, and biomorphic 3D scene scripts (torus_knot, flower_of_life, metatrons_cube, vesica_piscis, sri_yantra, fibonacci_spiral, icosahedron, dodecahedron, biomorphic_cell, neural_network, coral_branch, recursive_fractal, mandala_bloom).".into());
    t_para.insert("inputSchema", schema_obj(&[
        ("kind", "string", "torus_knot | flower_of_life | metatrons_cube | vesica_piscis | sri_yantra | fibonacci_spiral | icosahedron | dodecahedron | biomorphic_cell | neural_network | coral_branch | recursive_fractal | mandala_bloom"),
    ], &["kind"]));

    let mut t_arch = Json::obj();
    t_arch.insert("name", "bobby_geometry_architect".into());
    t_arch.insert("description", "Build sculpted circular, radial, architectural, and carved 3D geometry with symmetry/asymmetry blending and multi-pattern combining (concentric_rings, circular_grid, twisted_torus, polyhedral_shell, radial_lattice, golden_spiral_wheel, parametric_rose, mandala_medallion, vesica_arch, modular_orrery, jacker_triangles).".into());
    t_arch.insert("inputSchema", schema_obj(&[
        ("primary_shape", "string", "concentric_rings | circular_grid | twisted_torus | polyhedral_shell | radial_lattice | golden_spiral_wheel | parametric_rose | mandala_medallion | vesica_arch | modular_orrery | jacker_triangles"),
        ("secondary_shape", "string", "none or any shape to combine"),
        ("combine_op", "string", "layer | union | difference | intersection"),
        ("radius", "number", "Outer radius in meters (default 0.32)"),
        ("complexity", "number", "Petals, spokes, or satellite count (3..48)"),
        ("rings", "number", "Ring or tier count (1..8)"),
        ("extrude", "object", "{ depth, profile, layers, inset, bevel, bevel_style, hollow, wall_thickness, carve_pattern, carve_depth, subdivisions }"),
        ("symmetry", "object", "{ mode, radial_count, mirror_x, mirror_y, mirror_z, keep_parts_separate, asymmetry_blend, spacing_jitter, scale_variation, organic_displacement, irregular_drop, seed }"),
    ], &[]));

    let mut t_img3d = Json::obj();
    t_img3d.insert("name", "bobby_image_to_3d".into());
    t_img3d.insert("description", "Convert a 2D image (SVG, PNG with alpha, JPG/JPEG, WebP, or B&W silhouette) into editable 3D extruded geometry with full hole preservation, bevels, carving, relief mode, and cloner support.".into());
    t_img3d.insert("inputSchema", schema_obj(&[
        ("path", "string", "Path to SVG, PNG, JPG, JPEG, or WebP file"),
        ("layer_mode", "string", "extrude | multi_layer | relief"),
        ("target_scale", "number", "Largest output dimension in meters (default 0.64)"),
        ("separate_parts", "boolean", "Keep each extracted island as its own part with independent centroid anchor"),
        ("extract", "object", "{ mode, threshold, invert, smooth_iters, simplify_eps, corner_angle_deg, curve_subdiv, min_area_pct }"),
        ("extrude", "object", "{ depth, profile, layers, inset, bevel, bevel_segs, bevel_style, hollow, wall_thickness, carve_pattern, carve_depth, subdivisions }"),
        ("cloner_mode", "string", "none | radial | circular | linear | grid"),
        ("cloner_count", "number", "Cloner repeat count (1..12)"),
        ("cloner_radius", "number", "Radial/circular cloner radius in meters"),
        ("material_preset", "string", "purple_metal | crimson_chrome | glass | gold | matte"),
    ], &["path"]));

    Json::arr(vec![t_spec, t_check, t_cams, t_measure, t_fix, t_presets, t_vars, t_prec, t_gears, t_trifx, t_fx, t_mat, t_arch, t_img3d, t_para, t_hal, t_render, t_video, t_cmp, t_export, t_anim])
}

fn schema_obj(props: &[(&str, &str, &str)], required: &[&str]) -> Json {
    let mut p = Json::obj();
    for &(name, ty, desc) in props {
        let mut o = Json::obj();
        o.insert("type", ty.into());
        o.insert("description", desc.into());
        p.insert(name, o);
    }
    let mut s = Json::obj();
    s.insert("type", "object".into());
    s.insert("properties", p);
    s.insert(
        "required",
        Json::arr(required.iter().map(|r| (*r).into()).collect()),
    );
    s
}
