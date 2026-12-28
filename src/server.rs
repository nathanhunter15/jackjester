use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

use crate::ai::{autofix_script, handle_ai_prompt, CYBERNETIC_SCULPTURE_SCRIPT};
use crate::cad::{import_cad_bytes, measure_scene_json};
use crate::check::check_scene;
use crate::export::{encode_3mf, encode_glb, encode_obj_mtl, encode_ply, encode_stl, encode_usda, encode_usdz};
use crate::fx::{apply_fx_stack, build_projection_preset, parse_fx_prompt, randomise_animation, FxStack};
use crate::material_dyn::{apply_dynamic_material_displacement, build_material_preset, parse_material_prompt, randomise_material, DynamicMaterialConfig};
use crate::gears::{apply_gear_system, inspect_gear_anchors_json, GearScope, GearSystemConfig};
use crate::image::{encode_exr, encode_gif};
use crate::jobs::{JobManager, JobRequest};
use crate::json::{base64_encode, Json};
use crate::math::Vec3;
use crate::presets::{
    apply_rotation_variation, delete_preset, duplicate_preset, extract_part_snippet,
    generate_variations, list_presets, load_preset, rename_preset, save_preset,
    RotationGenParams, RotationVariation, ShapePreset,
};
use crate::render::{render_scene, render_scene_hdr, RenderMode, RenderOptions, RenderStyleConfig};
use crate::rot_engine::{
    apply_precision_rotation, generate_formula_variations, FormulaVariationGenParams,
    PrecisionRotationConfig,
};
use crate::scene::{Camera, Light, Material, Projection, Scene};
use crate::script::{eval_script_at, eval_script_with_overrides, ScriptError};
use crate::trifx::{apply_tri_fx_to_scene, inspect_triangles_json, TriFxConfig};
use crate::video::{detect_video_capabilities, VideoEncodeConfig};
use crate::SPEC_TEXT;

pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub watch_file: Option<PathBuf>,
    pub default_width: usize,
    pub default_height: usize,
    pub default_spp: usize,
}

struct WatchState {
    file_path: Option<PathBuf>,
    work_dir: PathBuf,
    project_dir: PathBuf,
    script: RwLock<String>,
    version: AtomicU64,
    default_width: usize,
    default_height: usize,
    default_spp: usize,
    // Independent saved viewpoints & active render camera (never mutates scene geometry!)
    saved_views: RwLock<Vec<Camera>>,
    active_view: RwLock<String>,
    viewport_cam: RwLock<Camera>,
    // Background progressive & tiled 4K/8K render queue
    jobs: Arc<JobManager>,
    // Cache of last evaluated (script_hash, t_bits, overrides_hash) -> Scene
    cache: RwLock<Option<(u64, u64, u64, Arc<Scene>)>>,
}

impl WatchState {
    fn eval_cached(
        &self,
        script: &str,
        base_dir: Option<&Path>,
        t: f64,
        frame: usize,
        time: f64,
        overrides: &HashMap<String, f64>,
    ) -> Result<Arc<Scene>, ScriptError> {
        let h = fnv1a_hash(script.as_bytes());
        let tb = t.to_bits();
        let mut ov_hash = 0xcbf2_9ce4_8422_2325u64;
        let mut keys: Vec<(&String, &f64)> = overrides.iter().collect();
        keys.sort_by_key(|(k, _)| *k);
        for (k, v) in keys {
            ov_hash ^= fnv1a_hash(k.as_bytes()) ^ v.to_bits();
            ov_hash = ov_hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        if let Ok(guard) = self.cache.read() {
            if let Some((ch, ct, co, ref sc)) = *guard {
                if ch == h && ct == tb && co == ov_hash {
                    return Ok(Arc::clone(sc));
                }
            }
        }
        let sc = Arc::new(eval_script_with_overrides(script, base_dir, t, frame, time, overrides)?);
        if let Ok(mut guard) = self.cache.write() {
            *guard = Some((h, tb, ov_hash, Arc::clone(&sc)));
        }
        Ok(sc)
    }
}

fn parse_overrides(json_opt: &Option<Json>) -> HashMap<String, f64> {
    let mut map = HashMap::new();
    if let Some(j) = json_opt {
        if let Some(Json::Obj(m)) = j.get("overrides") {
            for (k, v) in m {
                if let Some(n) = v.as_f64() {
                    map.insert(k.clone(), n);
                }
            }
        }
    }
    map
}

fn fnv1a_hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn run_server(cfg: ServerConfig) -> Result<(), String> {
    let initial_script = if let Some(ref p) = cfg.watch_file {
        std::fs::read_to_string(p)
            .map_err(|e| format!("failed to read {}: {}", p.display(), e))?
    } else {
        CYBERNETIC_SCULPTURE_SCRIPT.to_string()
    };

    let project_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let work_dir = cfg
        .watch_file
        .as_deref()
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| project_dir.clone());

    let state = Arc::new(WatchState {
        file_path: cfg.watch_file.clone(),
        work_dir,
        project_dir,
        script: RwLock::new(initial_script),
        version: AtomicU64::new(1),
        default_width: cfg.default_width,
        default_height: cfg.default_height,
        default_spp: cfg.default_spp,
        saved_views: RwLock::new(Vec::new()),
        active_view: RwLock::new("__viewport__".to_string()),
        viewport_cam: RwLock::new(Camera::default()),
        jobs: JobManager::new(),
        cache: RwLock::new(None),
    });

    if let Some(watch_path) = cfg.watch_file.clone() {
        let st = Arc::clone(&state);
        std::thread::spawn(move || {
            let mut last_mtime = file_mtime(&watch_path);
            let mut last_len = file_len(&watch_path);
            loop {
                std::thread::sleep(Duration::from_millis(150));
                let m = file_mtime(&watch_path);
                let l = file_len(&watch_path);
                if m != last_mtime || l != last_len {
                    last_mtime = m;
                    last_len = l;
                    if let Ok(text) = std::fs::read_to_string(&watch_path) {
                        if let Ok(mut guard) = st.script.write() {
                            if *guard != text {
                                *guard = text;
                                st.version.fetch_add(1, Ordering::SeqCst);
                                eprintln!("[bobby] reloaded {}", watch_path.display());
                            }
                        }
                    }
                }
            }
        });
    }

    let addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = TcpListener::bind(&addr)
        .map_err(|e| format!("failed to bind {}: {}", addr, e))?;

    if let Some(ref p) = cfg.watch_file {
        eprintln!("JackJester running at http://{} (watching {})", addr, p.display());
    } else {
        eprintln!("JackJester & HTTP API running at http://{}", addr);
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let st = Arc::clone(&state);
                std::thread::spawn(move || {
                    let _ = handle_connection(stream, st);
                });
            }
            Err(e) => eprintln!("[bobby] accept error: {}", e),
        }
    }
    Ok(())
}

fn file_mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).ok()?.modified().ok()
}

fn file_len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

struct HttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("empty connection".into());
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Err("malformed HTTP request".into());
    }
    let method = parts[0].to_string();
    let full_target = parts[1];
    let (path, query_str) = match full_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (full_target.to_string(), ""),
    };
    let mut query = HashMap::new();
    for pair in query_str.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            query.insert(k.to_string(), v.to_string());
        }
    }

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).map_err(|e| e.to_string())?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
        .min(64 * 1024 * 1024);

    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body).map_err(|e| e.to_string())?;
    }

    Ok(HttpRequest {
        method,
        path,
        query,
        headers,
        body,
    })
}

fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> Result<(), String> {
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n",
        status,
        content_type,
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{}: {}\r\n", k, v));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).map_err(|e| e.to_string())?;
    stream.write_all(body).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

fn script_err_json(e: &ScriptError) -> Json {
    let mut o = Json::obj();
    o.insert("ok", false.into());
    o.insert("error", e.message.clone().into());
    o.insert("line", e.line.into());
    o.insert("col", e.col.into());
    if let Some(ref s) = e.snippet {
        o.insert("snippet", s.clone().into());
    }
    o
}

fn parse_script_payload(req: &HttpRequest, fallback: &str) -> (String, Option<Json>) {
    let ct = req.headers.get("content-type").map(|s| s.as_str()).unwrap_or("");
    let text = String::from_utf8_lossy(&req.body).to_string();
    if ct.contains("application/json") || text.trim_start().starts_with('{') {
        if let Ok(j) = Json::parse(&text) {
            let script = j
                .get("script")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| fallback.to_string());
            return (script, Some(j));
        }
    }
    if text.trim().is_empty() {
        (fallback.to_string(), None)
    } else {
        (text, None)
    }
}

fn handle_connection(mut stream: TcpStream, state: Arc<WatchState>) -> Result<(), String> {
    let req = read_http_request(&mut stream)?;
    if req.method == "OPTIONS" {
        return write_response(&mut stream, "204 No Content", "text/plain", &[], b"");
    }

    let base_dir = Some(state.work_dir.as_path());

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            let html = STUDIO_HTML
                .replace("__DEFAULT_W__", &state.default_width.to_string())
                .replace("__DEFAULT_H__", &state.default_height.to_string())
                .replace("__DEFAULT_SPP__", &state.default_spp.to_string());
            write_response(&mut stream, "200 OK", "text/html; charset=utf-8", &[], html.as_bytes())
        }
        ("GET", "/health") => {
            let mut j = Json::obj();
            j.insert("ok", true.into());
            j.insert("name", "bobby".into());
            j.insert("version", env!("CARGO_PKG_VERSION").into());
            write_response(&mut stream, "200 OK", "application/json", &[], j.to_string_compact().as_bytes())
        }
        ("GET", "/spec") => {
            write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", &[], SPEC_TEXT.as_bytes())
        }
        ("GET", "/api/state") => {
            let script = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let mut j = Json::obj();
            j.insert("version", (state.version.load(Ordering::SeqCst) as f64).into());
            j.insert("script", script.into());
            j.insert("writable", state.file_path.is_some().into());
            if let Some(ref p) = state.file_path {
                j.insert("file", p.display().to_string().into());
            }
            // List available example/import files for the Asset Browser
            let mut files = Vec::new();
            for dir_name in ["examples", "imports"] {
                let d = state.work_dir.join(dir_name);
                if let Ok(rd) = std::fs::read_dir(&d) {
                    for entry in rd.flatten() {
                        if let Some(name) = entry.file_name().to_str() {
                            files.push(format!("{}/{}", dir_name, name).into());
                        }
                    }
                }
            }
            j.insert("workspace_files", Json::arr(files));
            write_response(&mut stream, "200 OK", "application/json", &[], j.to_string_compact().as_bytes())
        }
        ("GET", "/api/version") => {
            let mut j = Json::obj();
            j.insert("version", (state.version.load(Ordering::SeqCst) as f64).into());
            write_response(&mut stream, "200 OK", "application/json", &[], j.to_string_compact().as_bytes())
        }
        ("POST", "/api/save") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, _) = parse_script_payload(&req, &cur);
            if let Some(ref path) = state.file_path {
                if let Err(e) = std::fs::write(path, &script) {
                    let mut j = Json::obj();
                    j.insert("ok", false.into());
                    j.insert("error", e.to_string().into());
                    return write_response(&mut stream, "500 Internal Server Error", "application/json", &[], j.to_string_compact().as_bytes());
                }
            }
            if let Ok(mut g) = state.script.write() {
                *g = script;
            }
            let v = state.version.fetch_add(1, Ordering::SeqCst) + 1;
            let mut j = Json::obj();
            j.insert("ok", true.into());
            j.insert("version", (v as f64).into());
            write_response(&mut stream, "200 OK", "application/json", &[], j.to_string_compact().as_bytes())
        }
        ("POST", "/api/load_file") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let rel = json_opt
                .as_ref()
                .and_then(|j| j.get("path"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let target = state.work_dir.join(rel);
            match std::fs::read_to_string(&target) {
                Ok(text) => {
                    let mut j = Json::obj();
                    j.insert("ok", true.into());
                    j.insert("script", text.into());
                    write_response(&mut stream, "200 OK", "application/json", &[], j.to_string_compact().as_bytes())
                }
                Err(e) => write_response(
                    &mut stream,
                    "404 Not Found",
                    "application/json",
                    &[],
                    format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes(),
                ),
            }
        }
        ("GET", "/api/cameras") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let scene_cams = state
                .eval_cached(&cur, base_dir, 0.0, 0, 0.0, &HashMap::new())
                .map(|s| s.cameras.clone())
                .unwrap_or_default();
            let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
            let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
            let active = state.active_view.read().map(|g| g.clone()).unwrap_or_else(|_| "__viewport__".into());

            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("active_view", active.into());
            out.insert("viewport", camera_to_json(&vp, "viewport"));
            out.insert("scene_cameras", Json::arr(scene_cams.iter().map(|c| camera_to_json(c, "scene")).collect()));
            out.insert("saved_views", Json::arr(saved.iter().map(|c| camera_to_json(c, "saved")).collect()));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_pretty().as_bytes())
        }
        ("POST", "/api/cameras") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let Some(j) = json_opt else {
                return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"expected JSON body\"}");
            };
            let action = j.get("action").and_then(|v| v.as_str()).unwrap_or("save");
            match action {
                "select" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("__viewport__").to_string();
                    if let Ok(mut a) = state.active_view.write() {
                        *a = name.clone();
                    }
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("active_view", name.into());
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                "sync_viewport" => {
                    let cam = parse_camera_json(&j, state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default());
                    if let Ok(mut vp) = state.viewport_cam.write() {
                        *vp = cam;
                    }
                    write_response(&mut stream, "200 OK", "application/json", &[], b"{\"ok\":true}")
                }
                "delete" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    if let Ok(mut sv) = state.saved_views.write() {
                        sv.retain(|c| c.name != name);
                    }
                    if let Ok(mut av) = state.active_view.write() {
                        if *av == name {
                            *av = "__viewport__".into();
                        }
                    }
                    write_response(&mut stream, "200 OK", "application/json", &[], b"{\"ok\":true}")
                }
                _ => {
                    // Save / update named viewpoint
                    let base = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
                    let mut cam = parse_camera_json(&j, base);
                    if cam.name.is_empty() || cam.name == "main" {
                        let idx = state.saved_views.read().map(|g| g.len()).unwrap_or(0) + 1;
                        cam.name = format!("view_{}", idx);
                    }
                    let saved_name = cam.name.clone();
                    if let Ok(mut sv) = state.saved_views.write() {
                        if let Some(ex) = sv.iter_mut().find(|c| c.name == saved_name) {
                            *ex = cam.clone();
                        } else {
                            sv.push(cam.clone());
                        }
                    }
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("camera", camera_to_json(&cam, "saved"));
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        ("POST", "/api/render_compare") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let t = json_opt.as_ref().and_then(|j| j.get("t")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let overrides = parse_overrides(&json_opt);
            let scene = match state.eval_cached(&script, base_dir, t, 0, t, &overrides) {
                Ok(s) => s,
                Err(e) => return write_response(&mut stream, "400 Bad Request", "application/json", &[], script_err_json(&e).to_string_compact().as_bytes()),
            };
            let w = json_opt.as_ref().and_then(|j| j.get("width")).and_then(|v| v.as_u64()).unwrap_or(360).clamp(64, 1024) as usize;
            let h = json_opt.as_ref().and_then(|j| j.get("height")).and_then(|v| v.as_u64()).unwrap_or(270).clamp(64, 1024) as usize;
            let spp = json_opt.as_ref().and_then(|j| j.get("spp")).and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;
            let transparent = json_opt.as_ref().and_then(|j| j.get("transparent")).and_then(|v| v.as_bool()).unwrap_or(scene.settings.transparent);

            let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
            let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();

            let mut targets: Vec<Camera> = Vec::new();
            if let Some(arr) = json_opt.as_ref().and_then(|j| j.get("cameras")).and_then(|v| v.as_arr()) {
                for item in arr {
                    if let Some(cname) = item.as_str() {
                        if let Some(c) = resolve_named_camera(cname, &scene, &saved, &vp) {
                            targets.push(c);
                        }
                    } else if matches!(item, Json::Obj(_)) {
                        targets.push(parse_camera_json(item, scene.active_camera(None)));
                    }
                }
            }
            if targets.is_empty() {
                let mut vp_c = vp.clone();
                vp_c.name = "Active Viewport".into();
                targets.push(vp_c);
                for c in &scene.cameras {
                    targets.push(c.clone());
                }
                for c in &saved {
                    targets.push(c.clone());
                }
            }

            let mut results = Vec::new();
            for cam in targets.into_iter().take(8) {
                let mut opts = RenderOptions::from_scene(&scene);
                opts.width = w;
                opts.height = h;
                opts.spp = spp;
                opts.transparent = transparent;
                opts.camera_override = Some(cam.clone());
                let (img, stats) = render_scene(&scene, &opts);
                let png = img.encode_png();
                let mut rj = Json::obj();
                rj.insert("name", cam.name.clone().into());
                rj.insert("projection", if cam.projection == Projection::Orthographic { "orthographic" } else { "perspective" }.into());
                rj.insert("focal_length_mm", cam.focal_length_mm().into());
                rj.insert("elapsed_ms", stats.elapsed_ms.into());
                rj.insert("image_base64", base64_encode(&png).into());
                results.push(rj);
            }
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("views", Json::arr(results));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        // ==================== SHAPE PRESETS CRUD ====================
        ("GET", "/api/presets") => {
            let list = list_presets(&state.project_dir);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("presets", Json::arr(list.iter().map(|p| p.to_json()).collect()));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/presets") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let Some(j) = json_opt else {
                return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"expected JSON body\"}");
            };
            let action = j.get("action").and_then(|v| v.as_str()).unwrap_or("create");
            match action {
                "create" | "save" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("shape_preset").to_string();
                    let part_name = j.get("part_name").and_then(|v| v.as_str()).unwrap_or("rosette_body").to_string();
                    let description = j.get("description").and_then(|v| v.as_str()).unwrap_or("Reusable procedural BOB shape preset").to_string();
                    let material = j.get("material").and_then(|v| v.as_str()).unwrap_or("anodized_body").to_string();
                    let render_mode = j.get("render_mode").and_then(|v| v.as_str()).unwrap_or("pathtrace").to_string();
                    let shader_config = j.get("shader_config").cloned().unwrap_or_else(Json::obj);
                    let tri_fx = j.get("tri_fx").map(TriFxConfig::from_json).unwrap_or_default();
                    let rotation_variation = j.get("rotation_variation").map(RotationVariation::from_json);
                    let default_width = j.get("width").and_then(|v| v.as_u64()).unwrap_or(1920) as usize;
                    let default_height = j.get("height").and_then(|v| v.as_u64()).unwrap_or(1080) as usize;
                    let default_spp = j.get("spp").and_then(|v| v.as_u64()).unwrap_or(48) as usize;
                    let default_transparent = j.get("transparent").and_then(|v| v.as_bool()).unwrap_or(true);
                    let snippet = j
                        .get("part_snippet")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| extract_part_snippet(&script, &part_name));
                    let preset = ShapePreset {
                        name,
                        description,
                        part_name,
                        script_source: script,
                        part_snippet: snippet,
                        material,
                        render_mode,
                        shader_config,
                        tri_fx,
                        rotation_variation,
                        default_width,
                        default_height,
                        default_spp,
                        default_transparent,
                    };
                    match save_preset(&state.project_dir, &preset) {
                        Ok(path) => {
                            let mut out = Json::obj();
                            out.insert("ok", true.into());
                            out.insert("path", path.display().to_string().into());
                            out.insert("preset", preset.to_json());
                            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                        }
                        Err(e) => write_response(&mut stream, "500 Internal Server Error", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
                    }
                }
                "import" => {
                    let target = j.get("preset").unwrap_or(&j);
                    match ShapePreset::from_json(target).and_then(|p| save_preset(&state.project_dir, &p).map(|_| p)) {
                        Ok(p) => {
                            let mut out = Json::obj();
                            out.insert("ok", true.into());
                            out.insert("preset", p.to_json());
                            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                        }
                        Err(e) => write_response(&mut stream, "400 Bad Request", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
                    }
                }
                "duplicate" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let new_name = j.get("new_name").and_then(|v| v.as_str()).unwrap_or("preset_copy");
                    match duplicate_preset(&state.project_dir, name, new_name) {
                        Ok(p) => {
                            let mut out = Json::obj();
                            out.insert("ok", true.into());
                            out.insert("preset", p.to_json());
                            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                        }
                        Err(e) => write_response(&mut stream, "404 Not Found", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
                    }
                }
                "rename" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let new_name = j.get("new_name").and_then(|v| v.as_str()).unwrap_or("renamed_preset");
                    match rename_preset(&state.project_dir, name, new_name) {
                        Ok(p) => {
                            let mut out = Json::obj();
                            out.insert("ok", true.into());
                            out.insert("preset", p.to_json());
                            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                        }
                        Err(e) => write_response(&mut stream, "404 Not Found", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
                    }
                }
                "delete" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let _ = delete_preset(&state.project_dir, name);
                    write_response(&mut stream, "200 OK", "application/json", &[], b"{\"ok\":true}")
                }
                "load" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    match load_preset(&state.project_dir, name) {
                        Ok(p) => {
                            let mut out = Json::obj();
                            out.insert("ok", true.into());
                            out.insert("preset", p.to_json());
                            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                        }
                        Err(e) => write_response(&mut stream, "404 Not Found", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
                    }
                }
                _ => write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"unknown preset action\"}"),
            }
        }
        // ==================== PROCEDURAL ROTATION VARIATIONS ====================
        ("POST", "/api/variations/generate") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let params = json_opt.as_ref().map(RotationGenParams::from_json).unwrap_or_default();
            let vars = generate_variations(&params);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("seed", (params.seed as f64).into());
            out.insert("variations", Json::arr(vars.iter().map(|v| v.to_json()).collect()));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        // ==================== PRECISION FORMULA-BASED ROTATION GENERATOR ====================
        ("POST", "/api/rot/generate") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let params = json_opt.as_ref().map(FormulaVariationGenParams::from_json).unwrap_or_default();
            let vars = generate_formula_variations(&params);
            let total_frames = vars.first().map(|v| v.total_frames()).unwrap_or_else(|| (params.duration_sec * params.fps).round().max(1.0) as usize);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("seed", (params.seed as f64).into());
            out.insert("total_frames", total_frames.into());
            out.insert("variations", Json::arr(vars.iter().map(|v| v.to_json()).collect()));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        // ==================== PROTECTED ANIMATION PRESETS ====================
        ("GET", "/api/anim_presets") => {
            let p_path = state.project_dir.join("presets").join("anim_presets.json");
            let arr = std::fs::read_to_string(&p_path)
                .ok()
                .and_then(|s| Json::parse(&s).ok())
                .and_then(|j| match j { Json::Arr(v) => Some(v), _ => None })
                .unwrap_or_default();
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("presets", Json::arr(arr));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/anim_presets") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let j = json_opt.unwrap_or_else(Json::obj);
            let action = j.get("action").and_then(|v| v.as_str()).unwrap_or("save");
            let p_dir = state.project_dir.join("presets");
            let _ = std::fs::create_dir_all(&p_dir);
            let p_path = p_dir.join("anim_presets.json");
            let mut list: Vec<Json> = std::fs::read_to_string(&p_path)
                .ok()
                .and_then(|s| Json::parse(&s).ok())
                .and_then(|v| match v { Json::Arr(a) => Some(a), _ => None })
                .unwrap_or_default();

            match action {
                "save" => {
                    let name = j.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
                    if name.is_empty() {
                        return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"preset name is required\"}");
                    }
                    if id == "cad_default" || name.to_lowercase().contains("cad default") {
                        return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"CAD Default preset is protected and cannot be overwritten\"}");
                    }
                    let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                    let clean_id = if id.is_empty() { format!("custom_{}", slug.trim_matches('_')) } else { id };
                    let mut entry = Json::obj();
                    entry.insert("id", clean_id.clone().into());
                    entry.insert("name", name.into());
                    entry.insert("protected", false.into());
                    entry.insert("created_at", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs() as f64).unwrap_or(0.0).into());
                    if let Some(data) = j.get("data") {
                        entry.insert("data", data.clone());
                    }
                    list.retain(|item| item.get("id").and_then(|v| v.as_str()) != Some(clean_id.as_str()));
                    list.push(entry);
                    let body = Json::arr(list.clone()).to_string_pretty();
                    let _ = std::fs::write(&p_path, body);
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("id", clean_id.into());
                    out.insert("presets", Json::arr(list));
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                "delete" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if id == "cad_default" {
                        return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"CAD Default preset is protected and cannot be deleted\"}");
                    }
                    list.retain(|item| item.get("id").and_then(|v| v.as_str()) != Some(id));
                    let _ = std::fs::write(&p_path, Json::arr(list.clone()).to_string_pretty());
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("presets", Json::arr(list));
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                _ => write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"unknown anim_presets action\"}"),
            }
        }
        // ==================== PROCEDURAL FX, RANDOMISER & PROJECTION MAPPING ====================
        ("POST", "/api/fx/randomise") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let seed = json_opt
                .as_ref()
                .and_then(|j| j.get("seed"))
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| {
                    SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map(|d| (d.subsec_nanos() as u64).wrapping_mul(2654435761) % 99999)
                        .unwrap_or(42)
                });
            let style_hint = json_opt.as_ref().and_then(|j| j.get("style")).and_then(|v| v.as_str());
            let rec = randomise_animation(seed, style_hint);
            write_response(&mut stream, "200 OK", "application/json", &[], rec.to_json().to_string_compact().as_bytes())
        }
        ("POST", "/api/fx/preset") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let name = json_opt.as_ref().and_then(|j| j.get("name")).and_then(|v| v.as_str()).unwrap_or("tunnel_vortex");
            let seed = json_opt.as_ref().and_then(|j| j.get("seed")).and_then(|v| v.as_u64()).unwrap_or(42);
            let rec = build_projection_preset(name, seed);
            write_response(&mut stream, "200 OK", "application/json", &[], rec.to_json().to_string_compact().as_bytes())
        }
        ("POST", "/api/fx/prompt") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let prompt = json_opt.as_ref().and_then(|j| j.get("prompt")).and_then(|v| v.as_str()).unwrap_or("");
            let rec = parse_fx_prompt(prompt);
            write_response(&mut stream, "200 OK", "application/json", &[], rec.to_json().to_string_compact().as_bytes())
        }
        // ==================== DYNAMIC 3D MATERIAL & UV MAPPING API ====================
        ("POST", "/api/material/preset") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let name = json_opt.as_ref().and_then(|j| j.get("name")).and_then(|v| v.as_str()).unwrap_or("liquid_chrome");
            let cfg = build_material_preset(name);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("material", cfg.to_json());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/parametric/generate") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let kind = json_opt
                .as_ref()
                .and_then(|j| j.get("kind"))
                .and_then(|v| v.as_str())
                .unwrap_or("torus_knot");
            let (title, script) = crate::parametric_geo::build_parametric_script(kind);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("kind", kind.into());
            out.insert("title", title.into());
            out.insert("script", script.into());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/geometry/build") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let j = json_opt.unwrap_or_else(Json::obj);
            let cfg = crate::geo_architect::GeoArchitectConfig::from_json(&j);
            let (title, script) = crate::geo_architect::build_architect_script(&cfg);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("kind", cfg.primary_shape.clone().into());
            out.insert("title", title.into());
            out.insert("script", script.into());
            out.insert("config", cfg.to_json());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("GET", "/api/image_to_3d/samples") => {
            let dir = state.project_dir.join("imports");
            let mut items = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&dir) {
                let mut entries: Vec<_> = rd.flatten().collect();
                entries.sort_by_key(|e| e.file_name());
                for ent in entries {
                    let fname = ent.file_name().to_string_lossy().to_string();
                    if fname.starts_with('.') { continue; }
                    let ext = Path::new(&fname).extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
                    if !matches!(ext.as_str(), "svg" | "png" | "jpg" | "jpeg" | "webp") { continue; }
                    let bytes = ent.metadata().map(|m| m.len()).unwrap_or(0);
                    let mut ij = Json::obj();
                    ij.insert("name", fname.clone().into());
                    ij.insert("saved_path", format!("imports/{}", fname).into());
                    ij.insert("url", format!("/imports/{}", fname).into());
                    ij.insert("ext", ext.into());
                    ij.insert("bytes", (bytes as usize).into());
                    items.push(ij);
                }
            }
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("samples", Json::arr(items));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/image_to_3d/import") => {
            let filename = req.query.get("name").cloned().unwrap_or_else(|| "upload.png".to_string());
            let safe_name: String = Path::new(&filename)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("upload.png")
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' })
                .collect();
            let imports_dir = state.project_dir.join("imports");
            let _ = std::fs::create_dir_all(&imports_dir);
            let saved = imports_dir.join(&safe_name);
            if let Err(e) = std::fs::write(&saved, &req.body) {
                let mut out = Json::obj();
                out.insert("ok", false.into());
                out.insert("error", format!("failed to save upload: {}", e).into());
                return write_response(&mut stream, "500 Internal Server Error", "application/json", &[], out.to_string_compact().as_bytes());
            }
            let ecfg = crate::img2d::ExtractConfig::default();
            match crate::img2d::extract_image_regions(&saved, &ecfg) {
                Ok(ex) => {
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("name", safe_name.clone().into());
                    out.insert("saved_path", format!("imports/{}", safe_name).into());
                    out.insert("url", format!("/imports/{}", safe_name).into());
                    out.insert("extract", ex.to_json());
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                Err(e) => {
                    let mut out = Json::obj();
                    out.insert("ok", false.into());
                    out.insert("error", e.into());
                    write_response(&mut stream, "400 Bad Request", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        ("POST", "/api/image_to_3d/extract") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let j = json_opt.unwrap_or_else(Json::obj);
            let sp = j.get("saved_path").or_else(|| j.get("path")).and_then(|v| v.as_str()).unwrap_or("");
            let fname = Path::new(sp).file_name().and_then(|s| s.to_str()).unwrap_or("");
            let target = state.project_dir.join("imports").join(fname);
            let ecfg = j.get("config").map(crate::img2d::ExtractConfig::from_json).unwrap_or_default();
            match crate::img2d::extract_image_regions(&target, &ecfg) {
                Ok(ex) => {
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("saved_path", format!("imports/{}", fname).into());
                    out.insert("url", format!("/imports/{}", fname).into());
                    out.insert("extract", ex.to_json());
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                Err(e) => {
                    let mut out = Json::obj();
                    out.insert("ok", false.into());
                    out.insert("error", e.into());
                    write_response(&mut stream, "400 Bad Request", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        ("POST", "/api/image_to_3d/build") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let j = json_opt.unwrap_or_else(Json::obj);
            let mut bcfg = crate::img2d::ImageTo3dBuildConfig::from_json(&j);
            if !bcfg.saved_path.is_empty() {
                if let Some(fname) = Path::new(&bcfg.saved_path).file_name().and_then(|s| s.to_str()) {
                    bcfg.saved_path = format!("imports/{}", fname);
                }
            }
            match crate::img2d::build_image_to_3d_script(&bcfg) {
                Ok((title, script)) => {
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("title", title.into());
                    out.insert("script", script.clone().into());
                    if let Ok(sc) = eval_script_at(&script, Some(&state.project_dir), 0.0, 0, 0.0) {
                        let tris: usize = sc.parts.iter().map(|p| p.mesh.tris.len()).sum();
                        let chk = check_scene(&sc);
                        out.insert("part_count", sc.parts.len().into());
                        out.insert("triangle_count", tris.into());
                        out.insert("check", chk.to_json());
                    }
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                Err(e) => {
                    let mut out = Json::obj();
                    out.insert("ok", false.into());
                    out.insert("error", e.into());
                    write_response(&mut stream, "400 Bad Request", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        ("POST", "/api/hallucinate") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let j = json_opt.unwrap_or_else(Json::obj);
            let action = j.get("action").and_then(|v| v.as_str()).unwrap_or("hallucinate");
            let mut cfg = crate::hallucinate::HallucinateConfig::from_json(&j);
            if j.get("seed").is_none() || action == "regenerate" {
                cfg.seed = SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .map(|d| (d.subsec_nanos() as u64).wrapping_mul(2654435761) ^ (d.as_secs() & 0xFFFF))
                    .unwrap_or(cfg.seed.wrapping_add(137)) % 99999 + 1;
            }
            let res = if action == "mutate" {
                crate::hallucinate::mutate_hallucination(&cfg)
            } else {
                crate::hallucinate::generate_hallucination(&cfg)
            };
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("result", res.to_json());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/material/randomise") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let seed = json_opt
                .as_ref()
                .and_then(|j| j.get("seed"))
                .and_then(|v| v.as_u64())
                .unwrap_or_else(|| {
                    SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map(|d| (d.subsec_nanos() as u64).wrapping_mul(2654435761) % 99999)
                        .unwrap_or(42)
                });
            let cfg = randomise_material(seed);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("seed", (seed as f64).into());
            out.insert("material", cfg.to_json());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/material/prompt") => {
            let (_, json_opt) = parse_script_payload(&req, "");
            let prompt = json_opt.as_ref().and_then(|j| j.get("prompt")).and_then(|v| v.as_str()).unwrap_or("");
            let cfg = parse_material_prompt(prompt);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("material", cfg.to_json());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        // ==================== 12-TRIANGLE MECHANICAL GEAR ANCHOR INSPECTION ====================
        ("POST", "/api/gears/inspect") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let scope = json_opt
                .as_ref()
                .and_then(|j| j.get("scope"))
                .and_then(|v| v.as_str())
                .map(GearScope::from_str)
                .unwrap_or(GearScope::Auto);
            let overrides = parse_overrides(&json_opt);
            match state.eval_cached(&script, base_dir, 0.0, 0, 0.0, &overrides) {
                Ok(scene) => {
                    let info = inspect_gear_anchors_json(&scene, scope);
                    write_response(&mut stream, "200 OK", "application/json", &[], info.to_string_compact().as_bytes())
                }
                Err(e) => write_response(&mut stream, "400 Bad Request", "application/json", &[], script_err_json(&e).to_string_compact().as_bytes()),
            }
        }
        // ==================== PER-TRIANGLE INSPECTION ====================
        ("POST", "/api/trifx/inspect") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let part_filter = json_opt.as_ref().and_then(|j| j.get("part")).and_then(|v| v.as_str());
            let limit = json_opt.as_ref().and_then(|j| j.get("limit")).and_then(|v| v.as_u64()).unwrap_or(64) as usize;
            let overrides = parse_overrides(&json_opt);
            match state.eval_cached(&script, base_dir, 0.0, 0, 0.0, &overrides) {
                Ok(scene) => {
                    let info = inspect_triangles_json(&scene, part_filter, limit);
                    write_response(&mut stream, "200 OK", "application/json", &[], info.to_string_compact().as_bytes())
                }
                Err(e) => write_response(&mut stream, "400 Bad Request", "application/json", &[], script_err_json(&e).to_string_compact().as_bytes()),
            }
        }
        // ==================== RENDER VARIATION EXPLORER (BATCH MATRIX) ====================
        ("POST", "/api/explorer") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let Some(j) = json_opt else {
                return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"expected JSON\"}");
            };
            let w = j.get("width").and_then(|v| v.as_u64()).unwrap_or(320).clamp(64, 1024) as usize;
            let h = j.get("height").and_then(|v| v.as_u64()).unwrap_or(240).clamp(64, 1024) as usize;
            let spp = j.get("spp").and_then(|v| v.as_u64()).unwrap_or(12).clamp(1, 64) as usize;
            let t = j.get("t").and_then(|v| v.as_f64()).unwrap_or(0.25);
            let overrides = parse_overrides(&Some(j.clone()));
            let base_scene = match state.eval_cached(&script, base_dir, t, 0, t, &overrides) {
                Ok(s) => s,
                Err(e) => return write_response(&mut stream, "400 Bad Request", "application/json", &[], script_err_json(&e).to_string_compact().as_bytes()),
            };
            let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
            let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
            let items = j.get("items").and_then(|v| v.as_arr()).map(|s| s.to_vec()).unwrap_or_default();

            let mut results = Vec::new();
            for item in items.into_iter().take(12) {
                let mut sc = (*base_scene).clone();
                let label = item.get("label").and_then(|v| v.as_str()).unwrap_or("Variation").to_string();
                let target_part = item.get("target_part").and_then(|v| v.as_str());
                if let Some(mat_name) = item.get("material").and_then(|v| v.as_str()) {
                    if let Some(m) = Material::preset(mat_name) {
                        for p in &mut sc.parts {
                            if !p.mesh.is_sheet && (target_part.is_none() || target_part == Some(p.name.as_str())) {
                                p.material = m.clone();
                            }
                        }
                    }
                }
                if let Some(rv_j) = item.get("rotation_variation") {
                    let rv = RotationVariation::from_json(rv_j);
                    apply_rotation_variation(&mut sc, target_part, &rv, t);
                }
                if let Some(gs_j) = item.get("gear_system") {
                    let gs = GearSystemConfig::from_json(gs_j);
                    apply_gear_system(&mut sc, &gs, t);
                }
                if let Some(pr_j) = item.get("precision_rotation").or_else(|| j.get("precision_rotation")) {
                    if !matches!(pr_j, Json::Null) {
                        apply_precision_rotation(&mut sc, &PrecisionRotationConfig::from_json(pr_j), t);
                    }
                }
                if let Some(tfx_j) = item.get("tri_fx") {
                    let tfx = TriFxConfig::from_json(tfx_j);
                    apply_tri_fx_to_scene(&mut sc, &tfx, t);
                }
                if let Some(fx_j) = item.get("fx_stack").or_else(|| j.get("fx_stack")) {
                    if !matches!(fx_j, Json::Null) {
                        apply_fx_stack(&mut sc, &FxStack::from_json(fx_j), t);
                    }
                }
                let mut opts = RenderOptions::from_scene(&sc);
                opts.width = w;
                opts.height = h;
                opts.spp = spp;
                opts.anim_t = t;
                opts.transparent = item.get("transparent").and_then(|v| v.as_bool()).unwrap_or(sc.settings.transparent);
                if let Some(rm) = item.get("render_mode").and_then(|v| v.as_str()) {
                    opts.render_mode = RenderMode::from_str(rm);
                }
                if let Some(st_j) = item.get("style") {
                    opts.style = RenderStyleConfig::from_json(st_j);
                }
                if let Some(cn) = item.get("camera_name").and_then(|v| v.as_str()) {
                    if let Some(c) = resolve_named_camera(cn, &sc, &saved, &vp) {
                        opts.camera_override = Some(c);
                    }
                }
                let (img, stats) = render_scene(&sc, &opts);
                let mut rj = Json::obj();
                rj.insert("label", label.into());
                rj.insert("render_mode", opts.render_mode.as_str().into());
                rj.insert("elapsed_ms", stats.elapsed_ms.into());
                rj.insert("image_base64", base64_encode(&img.encode_png()).into());
                results.push(rj);
            }
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("results", Json::arr(results));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        // ==================== VIDEO CAPABILITIES & FILE DOWNLOAD ====================
        ("GET", "/api/video/capabilities") => {
            let mut out = detect_video_capabilities().to_json();
            out.insert("ok", true.into());
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("GET", "/api/jobs/file") => {
            let id = req.query.get("id").map(|s| s.as_str()).unwrap_or("");
            let Some(fpath) = state.jobs.primary_output_path(id) else {
                return write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"ok\":false,\"error\":\"output file not found\"}");
            };
            match std::fs::read(&fpath) {
                Ok(bytes) => {
                    let ext = fpath.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_lowercase();
                    let ct = match ext.as_str() {
                        "mp4" => "video/mp4",
                        "mov" => "video/quicktime",
                        "webm" => "video/webm",
                        "png" => "image/png",
                        "gif" => "image/gif",
                        _ => "application/octet-stream",
                    };
                    let fname = fpath.file_name().and_then(|s| s.to_str()).unwrap_or("render.bin");
                    let disp = format!("inline; filename=\"{}_{}\"", id, fname);
                    write_response(&mut stream, "200 OK", ct, &[("Content-Disposition", disp.as_str())], &bytes)
                }
                Err(e) => write_response(&mut stream, "404 Not Found", "application/json", &[], format!("{{\"ok\":false,\"error\":\"{}\"}}", e).as_bytes()),
            }
        }
        // ==================== HIGH-RES PROGRESSIVE & TILED RENDER QUEUE ====================
        ("GET", "/api/jobs") => {
            let include_preview = req.query.get("preview").map(|s| s == "1" || s == "true").unwrap_or(false);
            if let Some(id) = req.query.get("id") {
                if let Some(j) = state.jobs.get(id, true) {
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("job", j);
                    return write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes());
                }
                return write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"ok\":false,\"error\":\"job not found\"}");
            }
            let out = state.jobs.list(include_preview);
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/jobs") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let Some(j) = json_opt else {
                return write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"ok\":false,\"error\":\"expected JSON\"}");
            };
            let action = j.get("action").and_then(|v| v.as_str()).unwrap_or("enqueue");
            match action {
                "cancel" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let ok = state.jobs.cancel(id);
                    write_response(&mut stream, "200 OK", "application/json", &[], format!("{{\"ok\":{}}}", ok).as_bytes())
                }
                "pause" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let ok = state.jobs.pause(id);
                    write_response(&mut stream, "200 OK", "application/json", &[], format!("{{\"ok\":{}}}", ok).as_bytes())
                }
                "resume" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let ok = state.jobs.resume(id);
                    write_response(&mut stream, "200 OK", "application/json", &[], format!("{{\"ok\":{}}}", ok).as_bytes())
                }
                "rerender_frame" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    let frame = j.get("frame").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    if let Some(snap) = state.jobs.rerender_frame(id, frame) {
                        let mut out = Json::obj();
                        out.insert("ok", true.into());
                        out.insert("job", snap.to_json(false));
                        write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                    } else {
                        write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"ok\":false,\"error\":\"job not found\"}")
                    }
                }
                "resume_disk" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(snap) = state.jobs.resume_from_disk(id) {
                        let mut out = Json::obj();
                        out.insert("ok", true.into());
                        out.insert("job", snap.to_json(false));
                        write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                    } else {
                        write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"ok\":false,\"error\":\"job not found\"}")
                    }
                }
                "retry_failed" => {
                    let id = j.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if let Some(snap) = state.jobs.retry_failed(id) {
                        let mut out = Json::obj();
                        out.insert("ok", true.into());
                        out.insert("job", snap.to_json(false));
                        write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                    } else {
                        write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"ok\":false,\"error\":\"job not found\"}")
                    }
                }
                _ => {
                    let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
                    let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
                    let overrides = parse_overrides(&Some(j.clone()));
                    let mut cam_override = if let Some(c) = j.get("camera") {
                        Some(parse_camera_json(c, vp.clone()))
                    } else if let Some(cn) = j.get("camera_name").and_then(|v| v.as_str()) {
                        if cn == "__viewport__" {
                            Some(vp.clone())
                        } else if let Ok(sc_res) = state.eval_cached(&script, Some(&state.work_dir), 0.0, 0, 0.0, &overrides) {
                            resolve_named_camera(cn, &sc_res, &saved, &vp)
                        } else {
                            saved.iter().find(|c| c.name == cn).cloned()
                        }
                    } else {
                        None
                    };
                    if let Some(cv) = j.get("camera_view").or_else(|| j.get("view_angle")).and_then(|v| v.as_str()) {
                        let base = if let Some(c) = cam_override.clone() {
                            c
                        } else if let Ok(sc_res) = state.eval_cached(&script, Some(&state.work_dir), 0.0, 0, 0.0, &overrides) {
                            sc_res.active_camera(None)
                        } else {
                            vp.clone()
                        };
                        cam_override = Some(apply_camera_view_angle(base, cv));
                    }
                    if let Some(cp) = j.get("camera_projection").or_else(|| j.get("projection")).and_then(|v| v.as_str()) {
                        let base = cam_override.clone().unwrap_or_else(|| vp.clone());
                        let mut c = base;
                        c.projection = if cp.to_lowercase().starts_with("ortho") { Projection::Orthographic } else { Projection::Perspective };
                        if let Some(os) = j.get("ortho_scale").and_then(|v| v.as_f64()) { c.ortho_scale = os.max(0.05); }
                        cam_override = Some(c);
                    }
                    let width = j.get("width").and_then(|v| v.as_u64()).unwrap_or(1920).clamp(64, 7680) as usize;
                    let height = j.get("height").and_then(|v| v.as_u64()).unwrap_or(1080).clamp(64, 4320) as usize;
                    let spp = j.get("spp").and_then(|v| v.as_u64()).unwrap_or(32).clamp(1, 512) as usize;
                    let mut vcfg = VideoEncodeConfig::from_json(&j);
                    let prec_rot = j.get("precision_rotation").filter(|v| !matches!(v, Json::Null)).map(PrecisionRotationConfig::from_json);
                    if let Some(ref pr) = prec_rot {
                        if j.get("fps").is_none() {
                            vcfg.fps = pr.fps;
                        }
                    }
                    let fps = vcfg.fps;
                    let frames = if let Some(f) = j.get("frames").and_then(|v| v.as_u64()) {
                        (f as usize).clamp(1, 3600)
                    } else if let Some(ref pr) = prec_rot {
                        pr.total_frames().clamp(1, 3600)
                    } else if let Some(dur) = j.get("duration_sec").or_else(|| j.get("duration")).and_then(|v| v.as_f64()) {
                        (dur * fps).round().clamp(1.0, 3600.0) as usize
                    } else if vcfg.is_video_container() || vcfg.format == "png_seq" || vcfg.format == "exr_seq" {
                        36
                    } else {
                        1
                    };
                    let req_transparent = if vcfg.requires_straight_alpha() {
                        true
                    } else {
                        j.get("transparent").and_then(|v| v.as_bool()).unwrap_or(vcfg.transparent)
                    };
                    let req_premultiplied = if vcfg.requires_straight_alpha() {
                        false
                    } else {
                        j.get("premultiplied").and_then(|v| v.as_bool()).unwrap_or(false)
                    };
                    let req_obj = JobRequest {
                        label: j.get("label").and_then(|v| v.as_str()).unwrap_or("High-Res Render").to_string(),
                        workflow: j.get("workflow").and_then(|v| v.as_str()).unwrap_or("final").to_string(),
                        script,
                        base_dir: Some(state.work_dir.clone()),
                        output_dir: state.project_dir.join("output").join("queue"),
                        video: vcfg,
                        width,
                        height,
                        spp,
                        bounces: j.get("bounces").and_then(|v| v.as_u64()).unwrap_or(8).clamp(1, 16) as usize,
                        denoise: j.get("denoise").and_then(|v| v.as_bool()).unwrap_or(true),
                        transparent: req_transparent,
                        premultiplied: req_premultiplied,
                        render_mode: j.get("render_mode").and_then(|v| v.as_str()).map(RenderMode::from_str).unwrap_or(RenderMode::PathTrace),
                        style: j.get("style").map(RenderStyleConfig::from_json).unwrap_or_default(),
                        camera_override: cam_override,
                        camera_name: j.get("camera_name").and_then(|v| v.as_str()).filter(|s| *s != "__viewport__").map(|s| s.to_string()),
                        overrides,
                        tri_fx: j.get("tri_fx").map(TriFxConfig::from_json),
                        gear_system: j.get("gear_system").map(GearSystemConfig::from_json),
                        precision_rotation: prec_rot,
                        fx_stack: j.get("fx_stack").filter(|v| !matches!(v, Json::Null)).map(FxStack::from_json),
                        dynamic_material: j.get("dynamic_material").filter(|v| !matches!(v, Json::Null)).map(DynamicMaterialConfig::from_json),
                        delay_system: j.get("delay_system").filter(|v| !matches!(v, Json::Null)).map(crate::delay::DelaySystemConfig::from_json),
                        beat_pulse: j.get("beat_pulse").filter(|v| !matches!(v, Json::Null)).map(crate::beat_pulse::BeatPulseConfig::from_json),
                        dynamic_lighting: j.get("dynamic_lighting").filter(|v| !matches!(v, Json::Null)).map(crate::lighting::DynamicLightingConfig::from_json),
                        liquid_sim: j.get("liquid_sim").filter(|v| !matches!(v, Json::Null)).map(crate::liquid::LiquidConfig::from_json),
                        rotation_variation: j.get("rotation_variation").map(RotationVariation::from_json),
                        target_part: j.get("target_part").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        frames,
                        start_frame: j.get("start_frame").and_then(|v| v.as_u64()).unwrap_or(0) as usize,
                        end_frame: j.get("end_frame").and_then(|v| v.as_u64()).map(|v| v as usize),
                        frame_step: j.get("frame_step").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 32) as usize,
                        fps,
                        playback_speed: j.get("playback_speed").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.05, 16.0),
                        seamless: j.get("seamless").and_then(|v| v.as_bool()).unwrap_or(true),
                        motion_blur_samples: j.get("motion_blur_samples").or_else(|| j.get("motion_blur")).and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 9) as usize,
                        shutter_angle: j.get("shutter_angle").and_then(|v| v.as_f64()).unwrap_or(180.0).clamp(0.0, 360.0),
                        single_frame: j.get("single_frame").and_then(|v| v.as_u64()).map(|v| v as usize),
                        only_frames: None,
                        skip_existing: j.get("skip_existing").and_then(|v| v.as_bool()).unwrap_or(false),
                        resume_job_id: j.get("resume_job_id").and_then(|v| v.as_str()).map(|s| s.to_string()),
                        t: j.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0),
                        tiled: j.get("tiled").and_then(|v| v.as_bool()).unwrap_or(width > 2560 || height > 2560),
                        tile_size: j.get("tile_size").and_then(|v| v.as_u64()).unwrap_or(256).clamp(64, 512) as usize,
                    };
                    let snap = state.jobs.enqueue(req_obj);
                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("job", snap.to_json(false));
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        // Real-time interactive WebGL2 viewport mesh + hierarchy + CAD metrology + diagnostics + params!
        ("POST", "/api/scene_mesh") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let t = json_opt.as_ref().and_then(|j| j.get("t")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let frame = json_opt.as_ref().and_then(|j| j.get("frame")).and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let overrides = parse_overrides(&json_opt);
            let base_scene = match state.eval_cached(&script, base_dir, t, frame, t, &overrides) {
                Ok(s) => s,
                Err(e) => {
                    return write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        &[],
                        script_err_json(&e).to_string_compact().as_bytes(),
                    );
                }
            };
            // Non-destructive rotation variation + per-triangle FX applied on cloned scene if requested
            let mut scene_owned = (*base_scene).clone();
            let target_part = json_opt.as_ref().and_then(|j| j.get("target_part")).and_then(|v| v.as_str());
            if let Some(rv_j) = json_opt.as_ref().and_then(|j| j.get("rotation_variation")) {
                if !matches!(rv_j, Json::Null) {
                    let rv = RotationVariation::from_json(rv_j);
                    apply_rotation_variation(&mut scene_owned, target_part, &rv, t);
                }
            }
            if let Some(gs_j) = json_opt.as_ref().and_then(|j| j.get("gear_system")) {
                if !matches!(gs_j, Json::Null) {
                    let gs = GearSystemConfig::from_json(gs_j);
                    apply_gear_system(&mut scene_owned, &gs, t);
                }
            }
            if let Some(pr_j) = json_opt.as_ref().and_then(|j| j.get("precision_rotation")) {
                if !matches!(pr_j, Json::Null) {
                    apply_precision_rotation(&mut scene_owned, &PrecisionRotationConfig::from_json(pr_j), t);
                }
            }
            if let Some(tfx_j) = json_opt.as_ref().and_then(|j| j.get("tri_fx")) {
                if !matches!(tfx_j, Json::Null) {
                    let tfx = TriFxConfig::from_json(tfx_j);
                    apply_tri_fx_to_scene(&mut scene_owned, &tfx, t);
                }
            }
            if let Some(fx_j) = json_opt.as_ref().and_then(|j| j.get("fx_stack")) {
                if !matches!(fx_j, Json::Null) {
                    apply_fx_stack(&mut scene_owned, &FxStack::from_json(fx_j), t);
                }
            }
            let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
            let active = state.active_view.read().map(|g| g.clone()).unwrap_or_else(|_| "__viewport__".into());
            let payload = build_viewport_scene_json(&scene_owned, &saved, &active);
            write_response(&mut stream, "200 OK", "application/json", &[], payload.to_string_compact().as_bytes())
        }
        // CAD file upload & precision inspection (.step, .stp, .stl, .obj, .ply, .3mf, .dxf)
        ("POST", "/api/import_cad") => {
            let filename = req
                .query
                .get("name")
                .cloned()
                .unwrap_or_else(|| "imported.step".to_string());
            let units = req.query.get("units").map(|s| s.as_str()).filter(|u| *u != "auto");
            let ext = Path::new(&filename)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("stl")
                .to_lowercase();
            let stem = Path::new(&filename)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("cad_part");

            match import_cad_bytes(&req.body, &ext, stem, units) {
                Ok(res) => {
                    let imports_dir = state.project_dir.join("imports");
                    let _ = std::fs::create_dir_all(&imports_dir);
                    let safe_name: String = filename
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' })
                        .collect();
                    let saved = imports_dir.join(&safe_name);
                    let _ = std::fs::write(&saved, &req.body);

                    let mut tmp_scene = Scene::default();
                    tmp_scene.parts = res.parts.clone();
                    tmp_scene.cad_features = res.features.clone();
                    let metrology = measure_scene_json(&tmp_scene);
                    let check = check_scene(&tmp_scene);

                    let snippet = format!(
                        "part {} = import_cad(\"imports/{}\", units=\"{}\") | ground() | steel(roughness=0.25)",
                        stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect::<String>(),
                        safe_name,
                        res.source_units
                    );

                    let mut out = Json::obj();
                    out.insert("ok", true.into());
                    out.insert("format", res.format.into());
                    out.insert("units", res.source_units.into());
                    out.insert("entity_count", res.entity_count.into());
                    out.insert("saved_path", format!("imports/{}", safe_name).into());
                    out.insert("snippet", snippet.into());
                    out.insert("metrology", metrology);
                    out.insert("check", check.to_json());
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
                }
                Err(e) => {
                    let mut out = Json::obj();
                    out.insert("ok", false.into());
                    out.insert("error", e.into());
                    write_response(&mut stream, "400 Bad Request", "application/json", &[], out.to_string_compact().as_bytes())
                }
            }
        }
        // Built-in Offline AI Assistant endpoint
        ("POST", "/api/ai") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let prompt = json_opt
                .as_ref()
                .and_then(|j| j.get("prompt"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let low = prompt.to_lowercase();
            let is_fx_prompt = [
                "projection", "psychedelic", "wobble", "echo", "cloner", "twist",
                "particle", "particles", "spark", "stardust", "swarm", "morph", "trail", "vortex", "tunnel", "mandala",
                "randomis", "randomiz", "propagation",
            ].iter().any(|k| low.contains(k));
            if is_fx_prompt {
                let rec = parse_fx_prompt(prompt);
                let mut out = Json::obj();
                out.insert("ok", true.into());
                out.insert("reply", rec.summary.clone().into());
                out.insert("fx_recipe", rec.to_json());
                out.insert("actions", Json::arr(vec!["Applied generative FX recipe".into()]));
                return write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes());
            }
            let is_mat_prompt = [
                "voronoi", "hex", "honeycomb", "marble", "circuit", "pcb", "liquid chrome",
                "triplanar", "polar uv", "uv scroll", "uv rotate", "uv distort", "animated texture",
                "dynamic material", "kintsugi", "brushed",
            ].iter().any(|k| low.contains(k));
            if is_mat_prompt {
                let dm = parse_material_prompt(prompt);
                let mut out = Json::obj();
                out.insert("ok", true.into());
                out.insert("reply", format!("Applied dynamic 3D material '{}' ({} UV, {} layers, seamless).", dm.preset_name, dm.uv.projection, dm.layers.len()).into());
                out.insert("dynamic_material", dm.to_json());
                out.insert("actions", Json::arr(vec!["Applied dynamic 3D material".into()]));
                return write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes());
            }
            let res = handle_ai_prompt(prompt, &script, base_dir);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("reply", res.reply.into());
            if let Some(ns) = res.updated_script {
                out.insert("script", ns.into());
            }
            out.insert(
                "actions",
                Json::arr(res.actions.into_iter().map(Into::into).collect()),
            );
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/api/autofix") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, _) = parse_script_payload(&req, &cur);
            let (fixed, actions) = autofix_script(&script, base_dir);
            let mut out = Json::obj();
            out.insert("ok", true.into());
            out.insert("script", fixed.into());
            out.insert("actions", Json::arr(actions.into_iter().map(Into::into).collect()));
            write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
        }
        ("POST", "/check") | ("POST", "/api/measure") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let t = json_opt.as_ref().and_then(|j| j.get("t")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let overrides = parse_overrides(&json_opt);
            match state.eval_cached(&script, base_dir, t, 0, t, &overrides) {
                Ok(scene) => {
                    let report = check_scene(&scene);
                    let cam = scene.active_camera(None);
                    let mut out = report.to_json();
                    out.insert("metrology", measure_scene_json(&scene));
                    let mut cj = Json::obj();
                    cj.insert("pos", Json::arr(vec![cam.pos.x.into(), cam.pos.y.into(), cam.pos.z.into()]));
                    cj.insert("target", Json::arr(vec![cam.target.x.into(), cam.target.y.into(), cam.target.z.into()]));
                    cj.insert("fov", cam.fov.into());
                    out.insert("camera", cj);
                    write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_pretty().as_bytes())
                }
                Err(e) => write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    &[],
                    script_err_json(&e).to_string_pretty().as_bytes(),
                ),
            }
        }
        ("POST", "/render") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let t = json_opt.as_ref().and_then(|j| j.get("t")).and_then(|v| v.as_f64()).unwrap_or(0.0);
            let overrides = parse_overrides(&json_opt);
            let base_scene = match state.eval_cached(&script, base_dir, t, 0, t, &overrides) {
                Ok(s) => s,
                Err(e) => {
                    return write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        &[],
                        script_err_json(&e).to_string_pretty().as_bytes(),
                    );
                }
            };
            let mut scene = (*base_scene).clone();
            scene.capture_rest_pose();
            let target_part = json_opt.as_ref().and_then(|j| j.get("target_part")).and_then(|v| v.as_str());
            if let Some(rv_j) = json_opt.as_ref().and_then(|j| j.get("rotation_variation")) {
                if !matches!(rv_j, Json::Null) {
                    apply_rotation_variation(&mut scene, target_part, &RotationVariation::from_json(rv_j), t);
                }
            }
            if let Some(gs_j) = json_opt.as_ref().and_then(|j| j.get("gear_system")) {
                if !matches!(gs_j, Json::Null) {
                    apply_gear_system(&mut scene, &GearSystemConfig::from_json(gs_j), t);
                }
            }
            if let Some(pr_j) = json_opt.as_ref().and_then(|j| j.get("precision_rotation")) {
                if !matches!(pr_j, Json::Null) {
                    apply_precision_rotation(&mut scene, &PrecisionRotationConfig::from_json(pr_j), t);
                }
            }
            if let Some(tfx_j) = json_opt.as_ref().and_then(|j| j.get("tri_fx")) {
                if !matches!(tfx_j, Json::Null) {
                    apply_tri_fx_to_scene(&mut scene, &TriFxConfig::from_json(tfx_j), t);
                }
            }
            let delay_sys = json_opt
                .as_ref()
                .and_then(|j| j.get("delay_system"))
                .filter(|v| !matches!(v, Json::Null))
                .map(crate::delay::DelaySystemConfig::from_json);
            let dyn_light = json_opt
                .as_ref()
                .and_then(|j| j.get("dynamic_lighting"))
                .filter(|v| !matches!(v, Json::Null))
                .map(crate::lighting::DynamicLightingConfig::from_json);
            let beat_pulse = json_opt
                .as_ref()
                .and_then(|j| j.get("beat_pulse"))
                .filter(|v| !matches!(v, Json::Null))
                .map(crate::beat_pulse::BeatPulseConfig::from_json);
            if let Some(fx_j) = json_opt.as_ref().and_then(|j| j.get("fx_stack")) {
                if !matches!(fx_j, Json::Null) {
                    crate::fx::apply_fx_stack_with_delay_and_pulse(&mut scene, &FxStack::from_json(fx_j), delay_sys.as_ref(), beat_pulse.as_ref(), t);
                }
            } else if let Some(ref bp) = beat_pulse {
                if bp.enabled {
                    crate::beat_pulse::apply_beat_pulse_to_scene(&mut scene, bp, delay_sys.as_ref(), t);
                }
            }
            let dyn_mat = json_opt
                .as_ref()
                .and_then(|j| j.get("dynamic_material"))
                .filter(|v| !matches!(v, Json::Null))
                .map(DynamicMaterialConfig::from_json);
            if let Some(ref dm) = dyn_mat {
                apply_dynamic_material_displacement(&mut scene, dm, t);
            }
            if let Some(liq_j) = json_opt.as_ref().and_then(|j| j.get("liquid_sim")) {
                if !matches!(liq_j, Json::Null) {
                    crate::liquid::apply_liquid_and_morph_to_scene(&mut scene, &crate::liquid::LiquidConfig::from_json(liq_j), t);
                }
            }

            let mut opts = RenderOptions::from_scene(&scene);
            opts.anim_t = t;
            opts.dynamic_material = dyn_mat;
            opts.delay_system = delay_sys;
            opts.dynamic_lighting = dyn_light;
            if let Some(ref j) = json_opt {
                if let Some(w) = j.get("width").and_then(|v| v.as_u64()) {
                    opts.width = (w as usize).clamp(32, 7680);
                }
                if let Some(h) = j.get("height").and_then(|v| v.as_u64()) {
                    opts.height = (h as usize).clamp(32, 4320);
                }
                if let Some(s) = j.get("spp").and_then(|v| v.as_u64()) {
                    opts.spp = (s as usize).clamp(1, 512);
                }
                if let Some(rm) = j.get("render_mode").or_else(|| j.get("mode")).and_then(|v| v.as_str()) {
                    opts.render_mode = RenderMode::from_str(rm);
                }
                if let Some(st) = j.get("style") {
                    opts.style = RenderStyleConfig::from_json(st);
                }
            }
            if opts.style.beat_pulse.is_none() {
                opts.style.beat_pulse = beat_pulse;
            }
            if let Some(ref j) = json_opt {
                if let Some(tl) = j.get("tiled").and_then(|v| v.as_bool()) {
                    opts.tiled = tl;
                }
                if let Some(d) = j.get("denoise").and_then(|v| v.as_bool()) {
                    opts.denoise = d;
                }
                if let Some(tr) = j.get("transparent").and_then(|v| v.as_bool()) {
                    opts.transparent = tr;
                }
                if let Some(pm) = j.get("premultiplied").and_then(|v| v.as_bool()) {
                    opts.premultiplied = pm;
                }
                if let Some(cn) = j.get("camera_name").and_then(|v| v.as_str()) {
                    let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
                    let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
                    if let Some(resolved) = resolve_named_camera(cn, &scene, &saved, &vp) {
                        opts.camera_override = Some(resolved);
                    }
                }
                if let Some(c) = j.get("camera") {
                    let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                    opts.camera_override = Some(parse_camera_json(c, base));
                }
                // Optional top-level camera_view / projection / camera_projection / focal_length / ortho_scale / crop overrides
                if let Some(cv) = j.get("camera_view").or_else(|| j.get("view_angle")).and_then(|v| v.as_str()) {
                    let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                    opts.camera_override = Some(apply_camera_view_angle(base, cv));
                }
                if j.get("projection").is_some() || j.get("camera_projection").is_some() || j.get("focal_length").is_some() || j.get("ortho_scale").is_some() || j.get("crop").is_some() {
                    let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                    let mut c = parse_camera_json(j, base);
                    if let Some(cp) = j.get("camera_projection").and_then(|v| v.as_str()) {
                        c.projection = if cp.to_lowercase().starts_with("ortho") { Projection::Orthographic } else { Projection::Perspective };
                    }
                    opts.camera_override = Some(c);
                }
            }

            let fmt = json_opt
                .as_ref()
                .and_then(|j| j.get("format"))
                .and_then(|v| v.as_str())
                .or_else(|| req.query.get("format").map(|s| s.as_str()))
                .unwrap_or("png");

            if fmt == "exr" {
                let (_img, hdr, _stats) = render_scene_hdr(&scene, &opts);
                let exr = encode_exr(&hdr, opts.width, opts.height);
                return write_response(
                    &mut stream,
                    "200 OK",
                    "application/octet-stream",
                    &[("Content-Disposition", "attachment; filename=\"bobby_render.exr\"")],
                    &exr,
                );
            }

            let report = check_scene(&scene);
            let (img, stats) = render_scene(&scene, &opts);
            let png = img.encode_png();

            if fmt == "json" {
                let mut out = Json::obj();
                out.insert("ok", true.into());
                out.insert("image_base64", base64_encode(&png).into());
                out.insert("width", stats.width.into());
                out.insert("height", stats.height.into());
                out.insert("spp", stats.spp.into());
                out.insert("elapsed_ms", stats.elapsed_ms.into());
                out.insert("triangles", stats.triangles.into());
                out.insert("check", report.to_json());
                write_response(&mut stream, "200 OK", "application/json", &[], out.to_string_compact().as_bytes())
            } else {
                write_response(&mut stream, "200 OK", "image/png", &[], &png)
            }
        }
        ("POST", "/export") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let fmt = req
                .query
                .get("format")
                .cloned()
                .or_else(|| json_opt.as_ref().and_then(|j| j.get("format")).and_then(|v| v.as_str()).map(|s| s.to_string()))
                .unwrap_or_else(|| "glb".to_string())
                .to_lowercase();
            let scale = req
                .query
                .get("scale")
                .and_then(|s| s.parse::<f64>().ok())
                .or_else(|| json_opt.as_ref().and_then(|j| j.get("scale")).and_then(|v| v.as_f64()))
                .unwrap_or(1.0);

            let overrides = parse_overrides(&json_opt);
            let scene = match state.eval_cached(&script, base_dir, 0.0, 0, 0.0, &overrides) {
                Ok(s) => s,
                Err(e) => {
                    return write_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        &[],
                        script_err_json(&e).to_string_pretty().as_bytes(),
                    );
                }
            };

            match fmt.as_str() {
                "glb" => write_response(&mut stream, "200 OK", "model/gltf-binary", &[("Content-Disposition", "attachment; filename=\"model.glb\"")], &encode_glb(&scene, scale)),
                "stl" => write_response(&mut stream, "200 OK", "application/octet-stream", &[("Content-Disposition", "attachment; filename=\"model.stl\"")], &encode_stl(&scene, scale)),
                "obj" => {
                    let (obj, _) = encode_obj_mtl(&scene, "model.mtl", scale);
                    write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", &[("Content-Disposition", "attachment; filename=\"model.obj\"")], obj.as_bytes())
                }
                "ply" => write_response(&mut stream, "200 OK", "application/octet-stream", &[("Content-Disposition", "attachment; filename=\"model.ply\"")], &encode_ply(&scene, scale)),
                "usda" => write_response(&mut stream, "200 OK", "text/plain; charset=utf-8", &[("Content-Disposition", "attachment; filename=\"model.usda\"")], encode_usda(&scene, scale).as_bytes()),
                "usdz" => write_response(&mut stream, "200 OK", "model/vnd.usdz+zip", &[("Content-Disposition", "attachment; filename=\"model.usdz\"")], &encode_usdz(&scene, scale)),
                "3mf" => write_response(&mut stream, "200 OK", "application/vnd.ms-package.3dmanufacturing-3dmodel+xml", &[("Content-Disposition", "attachment; filename=\"model.3mf\"")], &encode_3mf(&scene, scale)),
                _ => write_response(&mut stream, "400 Bad Request", "application/json", &[], b"{\"error\":\"format must be glb, stl, obj, ply, usda, usdz, or 3mf\"}"),
            }
        }
        ("POST", "/animate") => {
            let cur = state.script.read().map(|g| g.clone()).unwrap_or_default();
            let (script, json_opt) = parse_script_payload(&req, &cur);
            let frames = json_opt.as_ref().and_then(|j| j.get("frames")).and_then(|v| v.as_u64()).unwrap_or(24).clamp(2, 120) as usize;
            let fps = json_opt.as_ref().and_then(|j| j.get("fps")).and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 30) as usize;
            let width = json_opt.as_ref().and_then(|j| j.get("width")).and_then(|v| v.as_u64()).unwrap_or(360).clamp(64, 1024) as usize;
            let height = json_opt.as_ref().and_then(|j| j.get("height")).and_then(|v| v.as_u64()).unwrap_or(270).clamp(64, 1024) as usize;
            let spp = json_opt.as_ref().and_then(|j| j.get("spp")).and_then(|v| v.as_u64()).unwrap_or(16).clamp(1, 128) as usize;

            let mut imgs = Vec::with_capacity(frames);
            for f in 0..frames {
                let t = f as f64 / frames as f64;
                let time = f as f64 / fps as f64;
                let mut scene = match eval_script_at(&script, base_dir, t, f, time) {
                    Ok(s) => s,
                    Err(e) => {
                        return write_response(&mut stream, "400 Bad Request", "application/json", &[], script_err_json(&e).to_string_pretty().as_bytes());
                    }
                };
                let target_part = json_opt.as_ref().and_then(|j| j.get("target_part")).and_then(|v| v.as_str());
                if let Some(rv_j) = json_opt.as_ref().and_then(|j| j.get("rotation_variation")) {
                    if !matches!(rv_j, Json::Null) {
                        apply_rotation_variation(&mut scene, target_part, &RotationVariation::from_json(rv_j), t);
                    }
                }
                if let Some(gs_j) = json_opt.as_ref().and_then(|j| j.get("gear_system")) {
                    if !matches!(gs_j, Json::Null) {
                        apply_gear_system(&mut scene, &GearSystemConfig::from_json(gs_j), t);
                    }
                }
                if let Some(pr_j) = json_opt.as_ref().and_then(|j| j.get("precision_rotation")) {
                    if !matches!(pr_j, Json::Null) {
                        apply_precision_rotation(&mut scene, &PrecisionRotationConfig::from_json(pr_j), t);
                    }
                }
                if let Some(tfx_j) = json_opt.as_ref().and_then(|j| j.get("tri_fx")) {
                    if !matches!(tfx_j, Json::Null) {
                        apply_tri_fx_to_scene(&mut scene, &TriFxConfig::from_json(tfx_j), t);
                    }
                }
                if let Some(fx_j) = json_opt.as_ref().and_then(|j| j.get("fx_stack")) {
                    if !matches!(fx_j, Json::Null) {
                        apply_fx_stack(&mut scene, &FxStack::from_json(fx_j), t);
                    }
                }
                let dyn_mat = json_opt
                    .as_ref()
                    .and_then(|j| j.get("dynamic_material"))
                    .filter(|v| !matches!(v, Json::Null))
                    .map(DynamicMaterialConfig::from_json);
                if let Some(ref dm) = dyn_mat {
                    scene.capture_rest_pose();
                    apply_dynamic_material_displacement(&mut scene, dm, t);
                }
                let mut opts = RenderOptions::from_scene(&scene);
                opts.width = width;
                opts.height = height;
                opts.spp = spp;
                opts.anim_t = t;
                opts.dynamic_material = dyn_mat;
                if let Some(ref j) = json_opt {
                    if let Some(rm) = j.get("render_mode").or_else(|| j.get("mode")).and_then(|v| v.as_str()) {
                        opts.render_mode = RenderMode::from_str(rm);
                    }
                    if let Some(st) = j.get("style") {
                        opts.style = RenderStyleConfig::from_json(st);
                    }
                    if let Some(tr) = j.get("transparent").and_then(|v| v.as_bool()) {
                        opts.transparent = tr;
                    }
                    if let Some(cn) = j.get("camera_name").and_then(|v| v.as_str()) {
                        let saved = state.saved_views.read().map(|g| g.clone()).unwrap_or_default();
                        let vp = state.viewport_cam.read().map(|g| g.clone()).unwrap_or_default();
                        if let Some(resolved) = resolve_named_camera(cn, &scene, &saved, &vp) {
                            opts.camera_override = Some(resolved);
                        }
                    }
                    if let Some(c) = j.get("camera") {
                        let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                        opts.camera_override = Some(parse_camera_json(c, base));
                    }
                    if let Some(cv) = j.get("camera_view").or_else(|| j.get("view_angle")).and_then(|v| v.as_str()) {
                        let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                        opts.camera_override = Some(apply_camera_view_angle(base, cv));
                    }
                    if j.get("projection").is_some() || j.get("focal_length").is_some() || j.get("ortho_scale").is_some() || j.get("crop").is_some() {
                        let base = opts.camera_override.clone().unwrap_or_else(|| scene.active_camera(None));
                        opts.camera_override = Some(parse_camera_json(j, base));
                    }
                }
                let (img, _) = render_scene(&scene, &opts);
                imgs.push(img);
            }
            match encode_gif(&imgs, fps) {
                Ok(gif) => write_response(&mut stream, "200 OK", "image/gif", &[("Content-Disposition", "attachment; filename=\"bobby_animation.gif\"")], &gif),
                Err(e) => write_response(&mut stream, "500 Internal Server Error", "application/json", &[], format!("{{\"error\":\"{}\"}}", e).as_bytes()),
            }
        }
        _ if req.method == "GET" && req.path.starts_with("/imports/") => {
            let rel = &req.path["/imports/".len()..];
            let fname = Path::new(rel).file_name().and_then(|s| s.to_str()).unwrap_or("");
            if fname.is_empty() || fname.starts_with('.') || rel.contains("..") {
                return write_response(&mut stream, "403 Forbidden", "application/json", &[], b"{\"error\":\"forbidden\"}");
            }
            let fp = state.project_dir.join("imports").join(fname);
            match std::fs::read(&fp) {
                Ok(bytes) => {
                    let ct = match fp.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase().as_str() {
                        "svg" => "image/svg+xml",
                        "png" => "image/png",
                        "jpg" | "jpeg" => "image/jpeg",
                        "webp" => "image/webp",
                        _ => "application/octet-stream",
                    };
                    write_response(&mut stream, "200 OK", ct, &[], &bytes)
                }
                Err(_) => write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"error\":\"image not found\"}"),
            }
        }
        _ => write_response(&mut stream, "404 Not Found", "application/json", &[], b"{\"error\":\"not found\"}"),
    }
}

fn camera_to_json(cam: &Camera, source: &str) -> Json {
    let mut cj = Json::obj();
    cj.insert("name", cam.name.clone().into());
    cj.insert("source", source.into());
    cj.insert("pos", Json::arr(vec![cam.pos.x.into(), cam.pos.y.into(), cam.pos.z.into()]));
    cj.insert("target", Json::arr(vec![cam.target.x.into(), cam.target.y.into(), cam.target.z.into()]));
    cj.insert("fov", cam.fov.into());
    cj.insert("focal_length_mm", cam.focal_length_mm().into());
    cj.insert("projection", if cam.projection == Projection::Orthographic { "orthographic" } else { "perspective" }.into());
    cj.insert("ortho_scale", cam.ortho_scale.into());
    cj.insert("aperture", cam.aperture.into());
    cj.insert("crop", Json::arr(cam.crop.iter().map(|&v| v.into()).collect()));
    cj
}

fn parse_camera_json(j: &Json, mut cam: Camera) -> Camera {
    if let Some(n) = j.get("name").and_then(|v| v.as_str()) {
        cam.name = n.to_string();
    }
    if let Some(arr) = j.get("pos").or_else(|| j.get("position")).and_then(|v| v.as_arr()) {
        if arr.len() == 3 {
            cam.pos = Vec3::new(
                arr[0].as_f64().unwrap_or(cam.pos.x),
                arr[1].as_f64().unwrap_or(cam.pos.y),
                arr[2].as_f64().unwrap_or(cam.pos.z),
            );
        }
    }
    if let Some(arr) = j.get("target").and_then(|v| v.as_arr()) {
        if arr.len() == 3 {
            cam.target = Vec3::new(
                arr[0].as_f64().unwrap_or(cam.target.x),
                arr[1].as_f64().unwrap_or(cam.target.y),
                arr[2].as_f64().unwrap_or(cam.target.z),
            );
        }
    }
    if let Some(fl) = j.get("focal_length").or_else(|| j.get("focal_length_mm")).and_then(|v| v.as_f64()) {
        cam.set_focal_length_mm(fl);
    }
    if let Some(fov) = j.get("fov").and_then(|v| v.as_f64()) {
        cam.fov = fov.clamp(5.0, 150.0);
    }
    if let Some(p) = j.get("projection").and_then(|v| v.as_str()) {
        cam.projection = if p.to_lowercase().starts_with("ortho") {
            Projection::Orthographic
        } else {
            Projection::Perspective
        };
    }
    if let Some(os) = j.get("ortho_scale").and_then(|v| v.as_f64()) {
        cam.ortho_scale = os.max(0.01);
    }
    if let Some(ap) = j.get("aperture").and_then(|v| v.as_f64()) {
        cam.aperture = ap.max(0.0);
    }
    if let Some(cr) = j.get("crop").and_then(|v| v.as_arr()) {
        if cr.len() == 4 {
            let x0 = cr[0].as_f64().unwrap_or(0.0).clamp(0.0, 0.99);
            let y0 = cr[1].as_f64().unwrap_or(0.0).clamp(0.0, 0.99);
            let x1 = cr[2].as_f64().unwrap_or(1.0).clamp(x0 + 0.01, 1.0);
            let y1 = cr[3].as_f64().unwrap_or(1.0).clamp(y0 + 0.01, 1.0);
            cam.crop = [x0, y0, x1, y1];
        }
    }
    cam
}

pub(crate) fn apply_camera_view_angle(mut cam: Camera, view: &str) -> Camera {
    let d = (cam.pos - cam.target).len().max(0.05);
    let auto_ortho = (2.0 * d * (cam.fov.to_radians() * 0.5).tan()).max(0.05);
    match view.trim().to_lowercase().as_str() {
        "top" => {
            // Tiny -Y offset ensures +X right / +Y up without gimbal lock along +Z
            cam.pos = Vec3::new(cam.target.x, cam.target.y - d * 0.005, cam.target.z + d);
            if cam.ortho_scale <= 0.02 || (cam.ortho_scale - 0.65).abs() < 1e-4 {
                cam.ortho_scale = auto_ortho;
            }
        }
        "side" => {
            cam.pos = Vec3::new(cam.target.x + d, cam.target.y, cam.target.z);
            if cam.ortho_scale <= 0.02 || (cam.ortho_scale - 0.65).abs() < 1e-4 {
                cam.ortho_scale = auto_ortho;
            }
        }
        "perspective" | "persp" => {
            cam.projection = Projection::Perspective;
        }
        _ => {}
    }
    cam
}

fn resolve_named_camera(name: &str, scene: &Scene, saved: &[Camera], vp: &Camera) -> Option<Camera> {
    if name == "__viewport__" || name == "viewport" {
        return Some(vp.clone());
    }
    if let Some(c) = saved.iter().find(|c| c.name == name) {
        return Some(c.clone());
    }
    if let Some(c) = scene.cameras.iter().find(|c| c.name == name) {
        return Some(c.clone());
    }
    None
}

/// Serialize full interactive WebGL2 viewport mesh payload (positions, smooth normals, materials,
/// hierarchy, lights, cameras, saved viewpoints, metrology, and diagnostics).
fn build_viewport_scene_json(scene: &Scene, saved_views: &[Camera], active_view: &str) -> Json {
    let report = check_scene(scene);
    let metrology = measure_scene_json(scene);
    let cam = scene.active_camera(None);

    let mut parts_json = Vec::with_capacity(scene.parts.len());
    for (pi, part) in scene.parts.iter().enumerate() {
        let smooth = part.mesh.compute_smooth_normals(part.smooth_angle);
        let n_verts = part.mesh.tris.len() * 3;
        let mut pos_bytes = Vec::with_capacity(n_verts * 12);
        let mut nrm_bytes = Vec::with_capacity(n_verts * 12);

        for (ti, &[ia, ib, ic]) in part.mesh.tris.iter().enumerate() {
            let vs = [
                part.mesh.verts[ia as usize],
                part.mesh.verts[ib as usize],
                part.mesh.verts[ic as usize],
            ];
            let ns = smooth[ti];
            for k in 0..3 {
                pos_bytes.extend_from_slice(&(vs[k].x as f32).to_le_bytes());
                pos_bytes.extend_from_slice(&(vs[k].y as f32).to_le_bytes());
                pos_bytes.extend_from_slice(&(vs[k].z as f32).to_le_bytes());
                nrm_bytes.extend_from_slice(&(ns[k].x as f32).to_le_bytes());
                nrm_bytes.extend_from_slice(&(ns[k].y as f32).to_le_bytes());
                nrm_bytes.extend_from_slice(&(ns[k].z as f32).to_le_bytes());
            }
        }

        let bb = part.mesh.aabb();
        let centroid = crate::gears::mesh_centroid(&part.mesh);
        let m = &part.material;
        let mut mat_j = Json::obj();
        mat_j.insert("name", m.name.clone().into());
        mat_j.insert("albedo", Json::arr(vec![m.albedo.x.into(), m.albedo.y.into(), m.albedo.z.into()]));
        mat_j.insert("metallic", m.metallic.into());
        mat_j.insert("roughness", m.roughness.into());
        mat_j.insert("transmission", m.transmission.into());
        mat_j.insert("ior", m.ior.into());
        mat_j.insert("clearcoat", m.clearcoat.into());

        let mut pj = Json::obj();
        pj.insert("index", pi.into());
        pj.insert("name", part.name.clone().into());
        if let Some(ref g) = part.group {
            pj.insert("group", g.clone().into());
        }
        pj.insert("is_sheet", part.mesh.is_sheet.into());
        pj.insert("triangles", part.mesh.tris.len().into());
        pj.insert("pos_b64", base64_encode(&pos_bytes).into());
        pj.insert("nrm_b64", base64_encode(&nrm_bytes).into());
        pj.insert("material", mat_j);
        if !bb.is_empty() {
            pj.insert("min", Json::arr(vec![bb.min.x.into(), bb.min.y.into(), bb.min.z.into()]));
            pj.insert("max", Json::arr(vec![bb.max.x.into(), bb.max.y.into(), bb.max.z.into()]));
            pj.insert("centroid", Json::arr(vec![centroid.x.into(), centroid.y.into(), centroid.z.into()]));
        }
        parts_json.push(pj);
    }

    let lights_json: Vec<Json> = scene
        .lights
        .iter()
        .map(|l| {
            let mut o = Json::obj();
            match l {
                Light::Point { name, pos, color, power, .. } => {
                    o.insert("name", name.clone().into());
                    o.insert("type", "point".into());
                    o.insert("pos", Json::arr(vec![pos.x.into(), pos.y.into(), pos.z.into()]));
                    o.insert("color", Json::arr(vec![color.x.into(), color.y.into(), color.z.into()]));
                    o.insert("power", (*power).into());
                }
                Light::Area { name, pos, color, power, .. } => {
                    o.insert("name", name.clone().into());
                    o.insert("type", "area".into());
                    o.insert("pos", Json::arr(vec![pos.x.into(), pos.y.into(), pos.z.into()]));
                    o.insert("color", Json::arr(vec![color.x.into(), color.y.into(), color.z.into()]));
                    o.insert("power", (*power).into());
                }
                Light::Spot { name, pos, color, power, .. } => {
                    o.insert("name", name.clone().into());
                    o.insert("type", "spot".into());
                    o.insert("pos", Json::arr(vec![pos.x.into(), pos.y.into(), pos.z.into()]));
                    o.insert("color", Json::arr(vec![color.x.into(), color.y.into(), color.z.into()]));
                    o.insert("power", (*power).into());
                }
                Light::Sun { name, dir, color, power, .. } => {
                    o.insert("name", name.clone().into());
                    o.insert("type", "sun".into());
                    o.insert("dir", Json::arr(vec![dir.x.into(), dir.y.into(), dir.z.into()]));
                    o.insert("color", Json::arr(vec![color.x.into(), color.y.into(), color.z.into()]));
                    o.insert("power", (*power).into());
                }
            }
            o
        })
        .collect();

    let cam_j = camera_to_json(&cam, "scene");
    let mut all_cams: Vec<Json> = scene.cameras.iter().map(|c| camera_to_json(c, "scene")).collect();
    for sv in saved_views {
        all_cams.push(camera_to_json(sv, "saved"));
    }

    let params_json: Vec<Json> = scene
        .params
        .iter()
        .map(|p| {
            let mut o = Json::obj();
            o.insert("name", p.name.clone().into());
            o.insert("value", p.value.into());
            o.insert("min", p.min.into());
            o.insert("max", p.max.into());
            o.insert("step", p.step.into());
            o.insert("unit", p.unit.clone().into());
            o
        })
        .collect();

    let mut out = Json::obj();
    out.insert("ok", true.into());
    out.insert("title", scene.title.clone().into());
    out.insert("frames", scene.settings.frames.max(24).into());
    out.insert("fps", scene.settings.fps.into());
    out.insert("transparent", scene.settings.transparent.into());
    out.insert("premultiplied", scene.settings.premultiplied.into());
    out.insert("params", Json::arr(params_json));
    out.insert("camera", cam_j);
    out.insert("cameras", Json::arr(all_cams));
    out.insert("active_view", active_view.into());
    out.insert("parts", Json::arr(parts_json));
    out.insert("lights", Json::arr(lights_json));
    out.insert("check", report.to_json());
    out.insert("metrology", metrology);
    out
}

const STUDIO_HTML: &str = include_str!("studio_ui.html");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_view_top_side_and_perspective_derive_from_active_camera() {
        let mut base = Camera::default();
        base.pos = Vec3::new(0.4, -0.7, 0.5);
        base.target = Vec3::new(0.05, 0.02, 0.03);
        let base_d = (base.pos - base.target).len();

        let top = apply_camera_view_angle(base.clone(), "top");
        assert!(top.pos.z > top.target.z + base_d * 0.99);
        assert!(((top.pos - top.target).len() - base_d).abs() < 1e-3);
        assert!(top.pos.x.is_finite() && top.pos.y.is_finite() && top.pos.z.is_finite());

        let side = apply_camera_view_angle(base.clone(), "side");
        assert!(side.pos.x > side.target.x + base_d * 0.99);
        assert!((side.pos.z - side.target.z).abs() < 1e-6);
        assert!(((side.pos - side.target).len() - base_d).abs() < 1e-3);

        let mut ortho_cam = base.clone();
        ortho_cam.projection = Projection::Orthographic;
        let persp = apply_camera_view_angle(ortho_cam, "perspective");
        assert_eq!(persp.projection, Projection::Perspective);
        assert!((persp.pos - base.pos).len() < 1e-9);

        let sc = eval_script_at(
            "part b = box(0.25, 0.12, 0.40) | move(0.05, 0.02, 0.03) | steel()\nrender(width=48, height=48, spp=2)",
            None, 0.0, 0, 0.0,
        ).unwrap();
        let mut opts = RenderOptions::from_scene(&sc);
        opts.width = 48;
        opts.height = 48;
        opts.spp = 2;
        opts.render_mode = RenderMode::Wireframe;
        opts.camera_override = Some(top);
        let (img_top, _) = render_scene(&sc, &opts);
        opts.camera_override = Some(side);
        let (img_side, _) = render_scene(&sc, &opts);
        opts.camera_override = Some(persp);
        let (img_persp, _) = render_scene(&sc, &opts);
        assert_ne!(img_top.data, img_side.data);
        assert_ne!(img_top.data, img_persp.data);
        assert_ne!(img_side.data, img_persp.data);
    }
}
