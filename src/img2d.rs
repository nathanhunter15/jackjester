use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use crate::json::Json;
use crate::math::{Vec3, PI, TAU};
use crate::mesh::{signed_area_2d, ExtrudeSculptConfig, Mesh};

#[derive(Debug, Clone)]
pub struct ExtractConfig {
    pub mode: String, // "auto"|"alpha"|"dark_on_light"|"light_on_dark"|"edge"
    pub threshold: f64,
    pub invert: bool,
    pub smooth_iters: usize,
    pub simplify_eps: f64,
    pub corner_angle_deg: f64,
    pub curve_subdiv: usize,
    pub min_area_pct: f64,
    pub max_parts: usize,
    pub work_res: usize,
}

impl Default for ExtractConfig {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            threshold: 0.50,
            invert: false,
            smooth_iters: 2,
            simplify_eps: 0.004,
            corner_angle_deg: 55.0,
            curve_subdiv: 1,
            min_area_pct: 0.0016,
            max_parts: 24,
            work_res: 256,
        }
    }
}

impl ExtractConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(s) = j.get("mode").and_then(|v| v.as_str()) { c.mode = s.to_lowercase(); }
        if let Some(v) = j.get("threshold").and_then(|v| v.as_f64()) { c.threshold = v.clamp(0.05, 0.95); }
        if let Some(b) = j.get("invert").and_then(|v| v.as_bool()) { c.invert = b; }
        if let Some(v) = j.get("smooth_iters").and_then(|v| v.as_f64()) { c.smooth_iters = (v.round() as usize).clamp(0, 6); }
        if let Some(v) = j.get("simplify_eps").and_then(|v| v.as_f64()) { c.simplify_eps = v.clamp(0.0005, 0.03); }
        if let Some(v) = j.get("corner_angle_deg").and_then(|v| v.as_f64()) { c.corner_angle_deg = v.clamp(15.0, 165.0); }
        if let Some(v) = j.get("curve_subdiv").and_then(|v| v.as_f64()) { c.curve_subdiv = (v.round() as usize).clamp(1, 4); }
        if let Some(v) = j.get("min_area_pct").and_then(|v| v.as_f64()) { c.min_area_pct = v.clamp(0.0001, 0.10); }
        if let Some(v) = j.get("max_parts").and_then(|v| v.as_f64()) { c.max_parts = (v.round() as usize).clamp(1, 48); }
        if let Some(v) = j.get("work_res").and_then(|v| v.as_f64()) { c.work_res = (v.round() as usize).clamp(96, 384); }
        c
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("mode", self.mode.clone().into());
        o.insert("threshold", self.threshold.into());
        o.insert("invert", self.invert.into());
        o.insert("smooth_iters", self.smooth_iters.into());
        o.insert("simplify_eps", self.simplify_eps.into());
        o.insert("corner_angle_deg", self.corner_angle_deg.into());
        o.insert("curve_subdiv", self.curve_subdiv.into());
        o.insert("min_area_pct", self.min_area_pct.into());
        o.insert("max_parts", self.max_parts.into());
        o.insert("work_res", self.work_res.into());
        o
    }
}

#[derive(Debug, Clone)]
pub struct ShapeRegion {
    pub id: usize,
    pub name: String,
    pub outer: Vec<(f64, f64)>,
    pub holes: Vec<Vec<(f64, f64)>>,
    pub area: f64,
    pub centroid: (f64, f64),
    pub layer: usize,
}

impl ShapeRegion {
    pub fn from_json(j: &Json, fallback_id: usize) -> Option<Self> {
        let parse_loop = |v: &Json| -> Vec<(f64, f64)> {
            let mut out = Vec::new();
            if let Some(arr) = v.as_arr() {
                for p in arr {
                    if let Some(pa) = p.as_arr() {
                        if pa.len() >= 2 {
                            if let (Some(x), Some(y)) = (pa[0].as_f64(), pa[1].as_f64()) {
                                if x.is_finite() && y.is_finite() {
                                    out.push((x, y));
                                }
                            }
                        }
                    }
                }
            }
            out
        };
        let outer = parse_loop(j.get("outer")?);
        if outer.len() < 3 {
            return None;
        }
        let mut holes = Vec::new();
        if let Some(ha) = j.get("holes").and_then(|v| v.as_arr()) {
            for h in ha {
                let hl = parse_loop(h);
                if hl.len() >= 3 {
                    holes.push(hl);
                }
            }
        }
        let id = j.get("id").and_then(|v| v.as_f64()).map(|x| x.round() as usize).unwrap_or(fallback_id);
        let name = j.get("name").and_then(|v| v.as_str()).map(|s| s.to_string()).unwrap_or_else(|| format!("shape_{:02}", id + 1));
        let layer = j.get("layer").and_then(|v| v.as_f64()).map(|x| x.round() as usize).unwrap_or(0);
        let area = signed_area_2d(&outer).abs();
        let centroid = poly_centroid(&outer);
        Some(Self { id, name, outer, holes, area, centroid, layer })
    }

    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.into());
        o.insert("name", self.name.clone().into());
        o.insert("area", self.area.into());
        o.insert("layer", self.layer.into());
        o.insert("centroid", Json::arr(vec![self.centroid.0.into(), self.centroid.1.into()]));
        o.insert("outer", Json::arr(self.outer.iter().map(|&(x, y)| Json::arr(vec![round4(x).into(), round4(y).into()])).collect()));
        o.insert(
            "holes",
            Json::arr(
                self.holes
                    .iter()
                    .map(|h| Json::arr(h.iter().map(|&(x, y)| Json::arr(vec![round4(x).into(), round4(y).into()])).collect()))
                    .collect(),
            ),
        );
        o
    }
}

fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

#[derive(Debug, Clone)]
pub struct ExtractResult {
    pub width: usize,
    pub height: usize,
    pub aspect: f64,
    pub has_alpha: bool,
    pub detected_polarity: String,
    pub regions: Vec<ShapeRegion>,
    pub total_outer_pts: usize,
    pub total_holes: usize,
}

impl ExtractResult {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("width", self.width.into());
        o.insert("height", self.height.into());
        o.insert("aspect", round4(self.aspect).into());
        o.insert("has_alpha", self.has_alpha.into());
        o.insert("detected_polarity", self.detected_polarity.clone().into());
        o.insert("total_outer_pts", self.total_outer_pts.into());
        o.insert("total_holes", self.total_holes.into());
        o.insert("region_count", self.regions.len().into());
        o.insert("regions", Json::arr(self.regions.iter().map(|r| r.to_json()).collect()));
        o
    }
}

#[derive(Debug, Clone)]
pub struct ImageTo3dBuildConfig {
    pub saved_path: String,
    pub regions: Vec<ShapeRegion>,
    pub extract: ExtractConfig,
    pub layer_mode: String, // "extrude"|"multi_layer"|"relief"
    pub target_scale: f64,
    pub separate_parts: bool,
    pub extrude: ExtrudeSculptConfig,
    pub cloner_mode: String, // "none"|"radial"|"circular"|"linear"|"grid"
    pub cloner_count: usize,
    pub cloner_radius: f64,
    pub cloner_spacing: f64,
    pub asymmetry_blend: f64,
    pub scale_variation: f64,
    pub depth_variation: f64,
    pub material_preset: String, // "purple_metal"|"crimson_chrome"|"glass"|"gold"|"matte"
    pub seed: u64,
}

impl Default for ImageTo3dBuildConfig {
    fn default() -> Self {
        let mut extrude = ExtrudeSculptConfig::default();
        extrude.depth = 0.020;
        extrude.bevel = 0.003;
        extrude.bevel_segs = 2;
        extrude.profile = "straight".into();
        extrude.carve_pattern = "none".into();
        extrude.carve_depth = 0.0;
        Self {
            saved_path: String::new(),
            regions: Vec::new(),
            extract: ExtractConfig::default(),
            layer_mode: "extrude".into(),
            target_scale: 0.64,
            separate_parts: true,
            extrude,
            cloner_mode: "none".into(),
            cloner_count: 1,
            cloner_radius: 0.30,
            cloner_spacing: 0.28,
            asymmetry_blend: 0.0,
            scale_variation: 0.0,
            depth_variation: 0.0,
            material_preset: "purple_metal".into(),
            seed: 42,
        }
    }
}

impl ImageTo3dBuildConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(s) = j.get("saved_path").or_else(|| j.get("path")).and_then(|v| v.as_str()) {
            c.saved_path = s.to_string();
        }
        if let Some(ej) = j.get("extract") { c.extract = ExtractConfig::from_json(ej); }
        if let Some(arr) = j.get("regions").and_then(|v| v.as_arr()) {
            for (idx, rj) in arr.iter().enumerate() {
                if let Some(reg) = ShapeRegion::from_json(rj, idx) {
                    c.regions.push(reg);
                }
            }
        }
        if let Some(s) = j.get("layer_mode").and_then(|v| v.as_str()) { c.layer_mode = s.to_lowercase(); }
        if let Some(v) = j.get("target_scale").and_then(|v| v.as_f64()) { c.target_scale = v.clamp(0.15, 2.0); }
        if let Some(b) = j.get("separate_parts").and_then(|v| v.as_bool()) { c.separate_parts = b; }
        if let Some(xj) = j.get("extrude") { c.extrude = ExtrudeSculptConfig::from_json(xj); }
        if let Some(s) = j.get("cloner_mode").and_then(|v| v.as_str()) { c.cloner_mode = s.to_lowercase(); }
        if let Some(v) = j.get("cloner_count").and_then(|v| v.as_f64()) { c.cloner_count = (v.round() as usize).clamp(1, 16); }
        if let Some(v) = j.get("cloner_radius").and_then(|v| v.as_f64()) { c.cloner_radius = v.clamp(0.0, 0.9); }
        if let Some(v) = j.get("cloner_spacing").and_then(|v| v.as_f64()) { c.cloner_spacing = v.clamp(0.05, 0.9); }
        if let Some(v) = j.get("asymmetry_blend").and_then(|v| v.as_f64()) { c.asymmetry_blend = v.clamp(0.0, 1.0); }
        if let Some(v) = j.get("scale_variation").and_then(|v| v.as_f64()) { c.scale_variation = v.clamp(0.0, 0.5); }
        if let Some(v) = j.get("depth_variation").and_then(|v| v.as_f64()) { c.depth_variation = v.clamp(0.0, 0.5); }
        if let Some(s) = j.get("material_preset").and_then(|v| v.as_str()) { c.material_preset = s.to_lowercase(); }
        if let Some(v) = j.get("seed").and_then(|v| v.as_f64()) { c.seed = v.max(1.0) as u64; }
        c
    }
}

fn poly_centroid(pts: &[(f64, f64)]) -> (f64, f64) {
    let n = pts.len();
    if n == 0 {
        return (0.0, 0.0);
    }
    let a = signed_area_2d(pts);
    if a.abs() < 1e-10 {
        let sx: f64 = pts.iter().map(|p| p.0).sum();
        let sy: f64 = pts.iter().map(|p| p.1).sum();
        return (sx / n as f64, sy / n as f64);
    }
    let (mut cx, mut cy) = (0.0, 0.0);
    for i in 0..n {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % n];
        let cr = x0 * y1 - x1 * y0;
        cx += (x0 + x1) * cr;
        cy += (y0 + y1) * cr;
    }
    (cx / (6.0 * a), cy / (6.0 * a))
}

fn point_in_poly(p: (f64, f64), poly: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersect = ((yi > p.1) != (yj > p.1))
            && (p.0 < (xj - xi) * (p.1 - yi) / ((yj - yi).abs().max(1e-12) * if yj >= yi { 1.0 } else { -1.0 }) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Decode raster image (PNG/JPG/JPEG/WebP/BMP/TIFF/GIF) to tightly packed RGBA bytes via `ffmpeg`,
/// with macOS `sips` -> 24/32-bit BMP fallback.
pub fn decode_raster_rgba(path: &Path, max_dim: usize) -> Result<(usize, usize, Vec<u8>), String> {
    let md = max_dim.clamp(32, 512);
    // Query natural dimensions first via ffprobe
    let probe = Command::new("ffprobe")
        .args([
            "-v", "error", "-select_streams", "v:0",
            "-show_entries", "stream=width,height",
            "-of", "csv=s=x:p=0",
        ])
        .arg(path)
        .output();

    if let Ok(po) = probe {
        if po.status.success() {
            let txt = String::from_utf8_lossy(&po.stdout);
            let mut parts = txt.trim().split('x');
            if let (Some(ws), Some(hs)) = (parts.next(), parts.next()) {
                if let (Ok(nat_w), Ok(nat_h)) = (ws.parse::<usize>(), hs.parse::<usize>()) {
                    let scale = (md as f64 / nat_w.max(nat_h).max(1) as f64).min(1.0);
                    let tw = ((nat_w as f64 * scale).round() as usize).max(4);
                    let th = ((nat_h as f64 * scale).round() as usize).max(4);
                    let dec = Command::new("ffmpeg")
                        .args(["-v", "error", "-i"])
                        .arg(path)
                        .args([
                            "-vf", &format!("scale={}:{}", tw, th),
                            "-f", "rawvideo", "-pix_fmt", "rgba", "-",
                        ])
                        .output();
                    if let Ok(do_out) = dec {
                        if do_out.status.success() && do_out.stdout.len() == tw * th * 4 {
                            return Ok((tw, th, do_out.stdout));
                        }
                    }
                }
            }
        }
    }

    // Fallback: macOS `sips` -> BMP
    let tmp = std::env::temp_dir().join(format!("bobby_img2d_{}.bmp", std::process::id()));
    let sips = Command::new("sips")
        .args(["-Z", &md.to_string(), "-s", "format", "bmp"])
        .arg(path)
        .args(["--out"])
        .arg(&tmp)
        .output()
        .map_err(|e| format!("ffmpeg/sips image decode failed: {}", e))?;
    if !sips.status.success() {
        return Err(format!("could not decode image {}: {}", path.display(), String::from_utf8_lossy(&sips.stderr)));
    }
    let bmp = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&tmp);
    parse_bmp_rgba(&bmp)
}

fn parse_bmp_rgba(b: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    if b.len() < 54 || &b[0..2] != b"BM" {
        return Err("invalid BMP header".into());
    }
    let off = u32::from_le_bytes([b[10], b[11], b[12], b[13]]) as usize;
    let w = i32::from_le_bytes([b[18], b[19], b[20], b[21]]).unsigned_abs() as usize;
    let h_signed = i32::from_le_bytes([b[22], b[23], b[24], b[25]]);
    let h = h_signed.unsigned_abs() as usize;
    let bpp = u16::from_le_bytes([b[28], b[29]]) as usize;
    if (bpp != 24 && bpp != 32) || w == 0 || h == 0 {
        return Err("unsupported BMP format".into());
    }
    let ch = bpp / 8;
    let row_stride = ((w * ch + 3) / 4) * 4;
    let mut out = vec![255u8; w * h * 4];
    let top_down = h_signed < 0;
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y };
        let row_start = off + src_y * row_stride;
        if row_start + w * ch > b.len() {
            break;
        }
        for x in 0..w {
            let si = row_start + x * ch;
            let di = (y * w + x) * 4;
            out[di] = b[si + 2];
            out[di + 1] = b[si + 1];
            out[di + 2] = b[si];
            out[di + 3] = if ch == 4 { b[si + 3] } else { 255 };
        }
    }
    Ok((w, h, out))
}

/// Extract vector regions from any SVG, PNG, JPG, JPEG, or WebP file on disk.
pub fn extract_image_regions(path: &Path, cfg: &ExtractConfig) -> Result<ExtractResult, String> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    if ext == "svg" {
        let bytes = std::fs::read(path).map_err(|e| format!("failed to read SVG: {}", e))?;
        return extract_svg_regions(&bytes, cfg);
    }
    let (w, h, rgba) = decode_raster_rgba(path, cfg.work_res)?;
    Ok(extract_rgba_regions(w, h, &rgba, cfg))
}

/// Core raster contour extraction: alpha/polarity/edge detection -> blur -> Marching Squares ->
/// hole nesting -> corner-preserving Chaikin smoothing -> RDP simplification -> optional subdivision.
pub fn extract_rgba_regions(w: usize, h: usize, rgba: &[u8], cfg: &ExtractConfig) -> ExtractResult {
    let n_px = w * h;
    let mut trans_cnt = 0usize;
    let mut opaque_cnt = 0usize;
    let mut corner_luma = 0.0f64;
    let mut corner_n = 0usize;

    let luma_at = |x: usize, y: usize| -> f64 {
        let i = (y * w + x) * 4;
        (0.299 * rgba[i] as f64 + 0.587 * rgba[i + 1] as f64 + 0.114 * rgba[i + 2] as f64) / 255.0
    };
    for y in 0..h {
        for x in 0..w {
            let a = rgba[(y * w + x) * 4 + 3];
            if a < 240 { trans_cnt += 1; }
            if a > 245 { opaque_cnt += 1; }
            if (x < 4 || x >= w.saturating_sub(4)) && (y < 4 || y >= h.saturating_sub(4)) {
                corner_luma += luma_at(x, y);
                corner_n += 1;
            }
        }
    }
    let has_alpha = trans_cnt > n_px / 50 && opaque_cnt > n_px / 50;
    let avg_corner = if corner_n > 0 { corner_luma / corner_n as f64 } else { 1.0 };

    let polarity = match cfg.mode.as_str() {
        "alpha" => "alpha",
        "dark_on_light" => "dark_on_light",
        "light_on_dark" => "light_on_dark",
        "edge" => "edge",
        _ => {
            if has_alpha { "alpha" }
            else if avg_corner > 0.5 { "dark_on_light" }
            else { "light_on_dark" }
        }
    };

    // Build scalar mask [0..1] where > threshold = SOLID artwork
    let mut raw_field = vec![0.0f64; n_px];
    if polarity == "edge" {
        let mut max_g = 1e-4f64;
        for y in 1..(h - 1) {
            for x in 1..(w - 1) {
                let gx = -luma_at(x - 1, y - 1) + luma_at(x + 1, y - 1)
                    - 2.0 * luma_at(x - 1, y) + 2.0 * luma_at(x + 1, y)
                    - luma_at(x - 1, y + 1) + luma_at(x + 1, y + 1);
                let gy = -luma_at(x - 1, y - 1) - 2.0 * luma_at(x, y - 1) - luma_at(x + 1, y - 1)
                    + luma_at(x - 1, y + 1) + 2.0 * luma_at(x, y + 1) + luma_at(x + 1, y + 1);
                let g = gx.hypot(gy);
                raw_field[y * w + x] = g;
                max_g = max_g.max(g);
            }
        }
        for v in &mut raw_field {
            *v = (*v / max_g).clamp(0.0, 1.0);
        }
    } else {
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                let a = rgba[i + 3] as f64 / 255.0;
                let lum = luma_at(x, y);
                let val = match polarity {
                    "alpha" => a,
                    "dark_on_light" => (1.0 - lum) * a,
                    _ => lum * a,
                };
                raw_field[y * w + x] = if cfg.invert { 1.0 - val } else { val };
            }
        }
    }

    // Gentle 1-pass 3x3 smoothing + 1-pixel zero border pad (closes border-touching shapes watertightly!)
    let pw = w + 2;
    let ph = h + 2;
    let mut field = vec![0.0f64; pw * ph];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && nx < w as i32 && ny >= 0 && ny < h as i32 {
                        let wt = if dx == 0 && dy == 0 { 4.0 } else if dx == 0 || dy == 0 { 2.0 } else { 1.0 };
                        sum += raw_field[ny as usize * w + nx as usize] * wt;
                        cnt += wt;
                    }
                }
            }
            field[(y + 1) * pw + (x + 1)] = sum / cnt;
        }
    }

    let loops = marching_squares_loops(pw, ph, &field, cfg.threshold);
    let max_dim = w.max(h) as f64;
    let mut norm_loops: Vec<Vec<(f64, f64)>> = Vec::new();
    for raw_loop in loops {
        if raw_loop.len() < 4 {
            continue;
        }
        // Normalize from padded pixel coordinates to centered [-0.5, 0.5], Y-up
        let mut pts: Vec<(f64, f64)> = raw_loop
            .into_iter()
            .map(|(px, py)| {
                let x = (px - 1.0 - w as f64 * 0.5) / max_dim;
                let y = -(py - 1.0 - h as f64 * 0.5) / max_dim;
                (x, y)
            })
            .collect();
        let area_abs = signed_area_2d(&pts).abs();
        let img_norm_area = (w as f64 / max_dim) * (h as f64 / max_dim);
        // Keep smaller inner holes (min_area * 0.20) while aggressively rejecting tiny dust/copyright specks later
        if area_abs < cfg.min_area_pct * img_norm_area * 0.20 {
            continue;
        }
        pts = refine_closed_loop(pts, cfg);
        if pts.len() >= 4 && signed_area_2d(&pts).abs() >= cfg.min_area_pct * img_norm_area * 0.15 {
            norm_loops.push(pts);
        }
    }

    let regions = nest_loops_into_regions(norm_loops, cfg.max_parts, cfg.min_area_pct * (w as f64 / max_dim) * (h as f64 / max_dim));
    let total_outer_pts = regions.iter().map(|r| r.outer.len()).sum();
    let total_holes = regions.iter().map(|r| r.holes.len()).sum();
    ExtractResult {
        width: w,
        height: h,
        aspect: w as f64 / h.max(1) as f64,
        has_alpha,
        detected_polarity: polarity.into(),
        regions,
        total_outer_pts,
        total_holes,
    }
}

/// Subpixel Marching Squares contour extractor producing closed loops via quantized vertex stitching.
fn marching_squares_loops(w: usize, h: usize, field: &[f64], thr: f64) -> Vec<Vec<(f64, f64)>> {
    let interp = |v0: f64, v1: f64| -> f64 {
        let d = v1 - v0;
        if d.abs() < 1e-8 { 0.5 } else { ((thr - v0) / d).clamp(0.01, 0.99) }
    };
    let mut adj: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    let key = |x: f64, y: f64| -> (i64, i64) { ((x * 1024.0).round() as i64, (y * 1024.0).round() as i64) };
    let mut add_seg = |a: (f64, f64), b: (f64, f64)| {
        let ka = key(a.0, a.1);
        let kb = key(b.0, b.1);
        if ka == kb {
            return;
        }
        adj.entry(ka).or_default().push(kb);
    };

    for y in 0..(h - 1) {
        for x in 0..(w - 1) {
            let v0 = field[y * w + x];           // TL
            let v1 = field[y * w + (x + 1)];     // TR
            let v2 = field[(y + 1) * w + (x + 1)]; // BR
            let v3 = field[(y + 1) * w + x];     // BL
            let mut mask = 0u8;
            if v0 >= thr { mask |= 8; }
            if v1 >= thr { mask |= 4; }
            if v2 >= thr { mask |= 2; }
            if v3 >= thr { mask |= 1; }
            if mask == 0 || mask == 15 {
                continue;
            }
            let xf = x as f64;
            let yf = y as f64;
            let top = (xf + interp(v0, v1), yf);
            let right = (xf + 1.0, yf + interp(v1, v2));
            let bottom = (xf + interp(v3, v2), yf + 1.0);
            let left = (xf, yf + interp(v0, v3));
            let ctr = 0.25 * (v0 + v1 + v2 + v3);

            // CCW oriented around inside (> thr) in Y-down image coords
            match mask {
                1 => add_seg(bottom, left),
                2 => add_seg(right, bottom),
                3 => add_seg(right, left),
                4 => add_seg(top, right),
                5 => {
                    if ctr >= thr { add_seg(top, left); add_seg(right, bottom); }
                    else { add_seg(top, right); add_seg(bottom, left); }
                }
                6 => add_seg(top, bottom),
                7 => add_seg(top, left),
                8 => add_seg(left, top),
                9 => add_seg(bottom, top),
                10 => {
                    if ctr >= thr { add_seg(left, bottom); add_seg(right, top); }
                    else { add_seg(left, top); add_seg(right, bottom); }
                }
                11 => add_seg(right, top),
                12 => add_seg(left, right),
                13 => add_seg(bottom, right),
                14 => add_seg(left, bottom),
                _ => {}
            }
        }
    }

    let mut loops = Vec::new();
    let keys: Vec<(i64, i64)> = adj.keys().copied().collect();
    for start in keys {
        loop {
            let next_opt = adj.get_mut(&start).and_then(|v| v.pop());
            let Some(mut cur) = next_opt else { break; };
            let mut chain = vec![start];
            let mut guard = 0usize;
            while cur != start && guard < 16000 {
                guard += 1;
                chain.push(cur);
                match adj.get_mut(&cur).and_then(|v| v.pop()) {
                    Some(nx) => cur = nx,
                    None => break,
                }
            }
            if cur == start && chain.len() >= 4 {
                loops.push(chain.into_iter().map(|(ix, iy)| (ix as f64 / 1024.0, iy as f64 / 1024.0)).collect());
            }
        }
    }
    loops
}

fn refine_closed_loop(mut pts: Vec<(f64, f64)>, cfg: &ExtractConfig) -> Vec<(f64, f64)> {
    // Corner-preserving Chaikin smoothing
    let cos_corner = cfg.corner_angle_deg.to_radians().cos();
    for _ in 0..cfg.smooth_iters {
        let n = pts.len();
        if n < 5 {
            break;
        }
        let mut next = Vec::with_capacity(n);
        for i in 0..n {
            let p0 = pts[(i + n - 1) % n];
            let p1 = pts[i];
            let p2 = pts[(i + 1) % n];
            let v0 = (p1.0 - p0.0, p1.1 - p0.1);
            let v1 = (p2.0 - p1.0, p2.1 - p1.1);
            let l0 = v0.0.hypot(v0.1).max(1e-12);
            let l1 = v1.0.hypot(v1.1).max(1e-12);
            let dot = (v0.0 * v1.0 + v0.1 * v1.1) / (l0 * l1);
            if dot < cos_corner {
                // Sharp geometric corner — anchor it!
                next.push(p1);
            } else {
                next.push((0.25 * p0.0 + 0.5 * p1.0 + 0.25 * p2.0, 0.25 * p0.1 + 0.5 * p1.1 + 0.25 * p2.1));
            }
        }
        pts = next;
    }

    // Closed-loop Ramer-Douglas-Peucker simplification
    pts = rdp_closed(&pts, cfg.simplify_eps);

    // Optional smooth Catmull-Rom subdivision
    if cfg.curve_subdiv > 1 && pts.len() >= 4 && pts.len() <= 48 {
        let s = cfg.curve_subdiv.min(3);
        let n = pts.len();
        let mut sub = Vec::with_capacity(n * s);
        for i in 0..n {
            let p0 = pts[(i + n - 1) % n];
            let p1 = pts[i];
            let p2 = pts[(i + 1) % n];
            let p3 = pts[(i + 2) % n];
            for k in 0..s {
                let t = k as f64 / s as f64;
                let t2 = t * t;
                let t3 = t2 * t;
                let x = 0.5 * ((2.0 * p1.0) + (-p0.0 + p2.0) * t + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2 + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
                let y = 0.5 * ((2.0 * p1.1) + (-p0.1 + p2.1) * t + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2 + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
                sub.push((x, y));
            }
        }
        pts = sub;
    }

    // Cap vertex count for snappy M1 script evaluation & 60 FPS editing
    while pts.len() > 88 {
        let mut thin = Vec::with_capacity(pts.len() / 2 + 1);
        for i in (0..pts.len()).step_by(2) {
            thin.push(pts[i]);
        }
        pts = thin;
    }
    pts
}

fn rdp_closed(pts: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    let n = pts.len();
    if n <= 6 {
        return pts.to_vec();
    }
    // Split closed loop at farthest pair of vertices
    let (mut idx_a, mut idx_b) = (0usize, n / 2);
    let mut best_d = 0.0;
    for i in 0..n {
        let d = (pts[i].0 - pts[0].0).hypot(pts[i].1 - pts[0].1);
        if d > best_d {
            best_d = d;
            idx_b = i;
        }
    }
    best_d = 0.0;
    for i in 0..n {
        let d = (pts[i].0 - pts[idx_b].0).hypot(pts[i].1 - pts[idx_b].1);
        if d > best_d {
            best_d = d;
            idx_a = i;
        }
    }
    if idx_a > idx_b {
        std::mem::swap(&mut idx_a, &mut idx_b);
    }
    let mut h1: Vec<(f64, f64)> = pts[idx_a..=idx_b].to_vec();
    let mut h2: Vec<(f64, f64)> = pts[idx_b..].iter().chain(pts[..=idx_a].iter()).copied().collect();
    h1 = rdp_open(&h1, eps);
    h2 = rdp_open(&h2, eps);
    if h1.len() >= 1 { h1.pop(); }
    if h2.len() >= 1 { h2.pop(); }
    let mut out = h1;
    out.extend(h2);
    if out.len() < 4 { pts.to_vec() } else { out }
}

fn rdp_open(pts: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let a = pts[0];
    let b = *pts.last().unwrap();
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = dx.hypot(dy).max(1e-12);
    let mut max_d = 0.0;
    let mut idx = 0usize;
    for i in 1..(pts.len() - 1) {
        let d = ((pts[i].0 - a.0) * dy - (pts[i].1 - a.1) * dx).abs() / len;
        if d > max_d {
            max_d = d;
            idx = i;
        }
    }
    if max_d > eps {
        let mut left = rdp_open(&pts[..=idx], eps);
        let right = rdp_open(&pts[idx..], eps);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![a, b]
    }
}

/// Nest arbitrary closed loops by containment depth into solid islands (CCW) with internal holes (CW).
fn nest_loops_into_regions(mut loops: Vec<Vec<(f64, f64)>>, max_parts: usize, min_outer_area: f64) -> Vec<ShapeRegion> {
    loops.sort_by(|a, b| signed_area_2d(b).abs().partial_cmp(&signed_area_2d(a).abs()).unwrap_or(std::cmp::Ordering::Equal));
    let n = loops.len();
    let mut parent: Vec<Option<usize>> = vec![None; n];
    let mut depth: Vec<usize> = vec![0; n];

    for i in 0..n {
        let probe = loops[i][0];
        let mut d = 0usize;
        let mut best_p: Option<usize> = None;
        for j in 0..i {
            if point_in_poly(probe, &loops[j]) {
                d += 1;
                best_p = Some(j); // smallest enclosing loop since sorted desc by area
            }
        }
        depth[i] = d;
        parent[i] = best_p;
    }

    let mut solid_idx_to_region: HashMap<usize, usize> = HashMap::new();
    let mut regions: Vec<ShapeRegion> = Vec::new();
    for i in 0..n {
        if depth[i] % 2 == 0 {
            if regions.len() >= max_parts {
                continue;
            }
            let mut outer = loops[i].clone();
            if signed_area_2d(&outer) < 0.0 {
                outer.reverse();
            }
            let area = signed_area_2d(&outer).abs();
            if area < min_outer_area {
                continue;
            }
            let centroid = poly_centroid(&outer);
            let rid = regions.len();
            solid_idx_to_region.insert(i, rid);
            regions.push(ShapeRegion {
                id: rid,
                name: format!("shape_{:02}", rid + 1),
                outer,
                holes: Vec::new(),
                area,
                centroid,
                layer: depth[i] / 2,
            });
        }
    }
    for i in 0..n {
        if depth[i] % 2 == 1 {
            if let Some(p) = parent[i] {
                if let Some(&rid) = solid_idx_to_region.get(&p) {
                    let mut h = loops[i].clone();
                    if signed_area_2d(&h) > 0.0 {
                        h.reverse();
                    }
                    regions[rid].holes.push(h);
                }
            }
        }
    }
    regions
}

/// Pure-Rust SVG parser handling `<path d="...">` (M/L/H/V/C/S/Q/T/A/Z), `<circle>`, `<ellipse>`,
/// `<rect>`, `<polygon>`, and `<polyline>`, preserving holes & exact aspect ratio.
pub fn extract_svg_regions(bytes: &[u8], cfg: &ExtractConfig) -> Result<ExtractResult, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut loops: Vec<Vec<(f64, f64)>> = Vec::new();

    // Parse basic tags naively & cleanly
    let mut pos = 0usize;
    while let Some(lt) = text[pos..].find('<') {
        let start = pos + lt;
        let Some(gt_rel) = text[start..].find('>') else { break; };
        let tag = &text[start + 1..start + gt_rel];
        pos = start + gt_rel + 1;
        let tl = tag.trim();
        if tl.starts_with('/') || tl.starts_with('?') || tl.starts_with('!') {
            continue;
        }
        let name = tl.split_whitespace().next().unwrap_or("").trim_end_matches('/');
        match name {
            "path" => {
                if let Some(d) = svg_attr(tl, "d") {
                    for sub in parse_svg_path_d(&d, 8) {
                        if sub.len() >= 3 {
                            loops.push(sub);
                        }
                    }
                }
            }
            "circle" => {
                let cx = svg_attr_num(tl, "cx").unwrap_or(0.0);
                let cy = svg_attr_num(tl, "cy").unwrap_or(0.0);
                let r = svg_attr_num(tl, "r").unwrap_or(0.0);
                if r > 1e-4 {
                    loops.push((0..32).map(|i| {
                        let a = (i as f64 / 32.0) * TAU;
                        (cx + r * a.cos(), cy + r * a.sin())
                    }).collect());
                }
            }
            "ellipse" => {
                let cx = svg_attr_num(tl, "cx").unwrap_or(0.0);
                let cy = svg_attr_num(tl, "cy").unwrap_or(0.0);
                let rx = svg_attr_num(tl, "rx").unwrap_or(0.0);
                let ry = svg_attr_num(tl, "ry").unwrap_or(0.0);
                if rx > 1e-4 && ry > 1e-4 {
                    loops.push((0..32).map(|i| {
                        let a = (i as f64 / 32.0) * TAU;
                        (cx + rx * a.cos(), cy + ry * a.sin())
                    }).collect());
                }
            }
            "rect" => {
                let x = svg_attr_num(tl, "x").unwrap_or(0.0);
                let y = svg_attr_num(tl, "y").unwrap_or(0.0);
                let w = svg_attr_num(tl, "width").unwrap_or(0.0);
                let h = svg_attr_num(tl, "height").unwrap_or(0.0);
                if w > 1e-4 && h > 1e-4 {
                    loops.push(vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)]);
                }
            }
            "polygon" | "polyline" => {
                if let Some(pts_s) = svg_attr(tl, "points") {
                    let nums = parse_svg_nums(&pts_s);
                    let mut p = Vec::new();
                    for ch in nums.chunks_exact(2) {
                        p.push((ch[0], ch[1]));
                    }
                    if p.len() >= 3 {
                        loops.push(p);
                    }
                }
            }
            _ => {}
        }
    }

    if loops.is_empty() {
        return Err("no vector paths found in SVG".into());
    }

    // Normalize bounding box to centered [-0.5, 0.5], flipping SVG Y-down -> 3D Y-up
    let (mut mnx, mut mxx, mut mny, mut mxy) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for l in &loops {
        for &(x, y) in l {
            mnx = mnx.min(x); mxx = mxx.max(x);
            mny = mny.min(y); mxy = mxy.max(y);
        }
    }
    let bw = (mxx - mnx).max(1e-4);
    let bh = (mxy - mny).max(1e-4);
    let scale = 0.88 / bw.max(bh);
    let cx = 0.5 * (mnx + mxx);
    let cy = 0.5 * (mny + mxy);

    let mut norm = Vec::new();
    for l in loops {
        let mut pts: Vec<(f64, f64)> = l.into_iter().map(|(x, y)| ((x - cx) * scale, -(y - cy) * scale)).collect();
        pts = rdp_closed(&pts, cfg.simplify_eps.max(0.001));
        if pts.len() >= 3 && signed_area_2d(&pts).abs() >= cfg.min_area_pct * 0.25 {
            norm.push(pts);
        }
    }
    let regions = nest_loops_into_regions(norm, cfg.max_parts, cfg.min_area_pct * 0.25);
    let total_outer_pts = regions.iter().map(|r| r.outer.len()).sum();
    let total_holes = regions.iter().map(|r| r.holes.len()).sum();
    Ok(ExtractResult {
        width: bw.round().max(1.0) as usize,
        height: bh.round().max(1.0) as usize,
        aspect: bw / bh,
        has_alpha: true,
        detected_polarity: "svg_vector".into(),
        regions,
        total_outer_pts,
        total_holes,
    })
}

fn svg_attr(tag: &str, attr: &str) -> Option<String> {
    let needle_eq = format!("{}=", attr);
    let mut from = 0usize;
    while let Some(rel) = tag[from..].find(&needle_eq) {
        let idx = from + rel;
        if idx > 0 {
            let prev = tag.as_bytes()[idx - 1];
            if prev.is_ascii_alphanumeric() || prev == b'-' || prev == b'_' {
                from = idx + needle_eq.len();
                continue;
            }
        }
        let rest = tag[idx + needle_eq.len()..].trim_start();
        let q = rest.chars().next()?;
        if q == '"' || q == '\'' {
            let inner = &rest[1..];
            let end = inner.find(q)?;
            return Some(inner[..end].to_string());
        }
        break;
    }
    None
}

fn svg_attr_num(tag: &str, attr: &str) -> Option<f64> {
    svg_attr(tag, attr)?.trim().trim_end_matches("px").parse::<f64>().ok()
}

fn parse_svg_nums(s: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        if bytes[i] == b'-' || bytes[i] == b'+' {
            i += 1;
        }
        let mut saw_dot = false;
        while i < bytes.len() {
            let c = bytes[i];
            if c.is_ascii_digit() {
                i += 1;
            } else if c == b'.' && !saw_dot {
                saw_dot = true;
                i += 1;
            } else if (c == b'e' || c == b'E') && i > start {
                i += 1;
                if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
                    i += 1;
                }
            } else {
                break;
            }
        }
        if i > start {
            if let Ok(v) = s[start..i].parse::<f64>() {
                out.push(v);
            }
        } else {
            i += 1;
        }
    }
    out
}

fn parse_svg_path_d(d: &str, bez_steps: usize) -> Vec<Vec<(f64, f64)>> {
    let mut loops = Vec::new();
    let mut cur_loop: Vec<(f64, f64)> = Vec::new();
    let mut cur = (0.0f64, 0.0f64);
    let mut start = (0.0f64, 0.0f64);
    let mut last_ctrl = (0.0f64, 0.0f64);
    let mut last_cmd = ' ';
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let mut cmd = 'M';

    let read_num = |i: &mut usize| -> Option<f64> {
        while *i < bytes.len() && (bytes[*i].is_ascii_whitespace() || bytes[*i] == b',') {
            *i += 1;
        }
        if *i >= bytes.len() || bytes[*i].is_ascii_alphabetic() {
            return None;
        }
        let st = *i;
        if bytes[*i] == b'-' || bytes[*i] == b'+' { *i += 1; }
        let mut dot = false;
        while *i < bytes.len() {
            let c = bytes[*i];
            if c.is_ascii_digit() { *i += 1; }
            else if c == b'.' && !dot { dot = true; *i += 1; }
            else if (c == b'e' || c == b'E') && *i > st {
                *i += 1;
                if *i < bytes.len() && (bytes[*i] == b'-' || bytes[*i] == b'+') { *i += 1; }
            } else { break; }
        }
        if *i > st { d[st..*i].parse::<f64>().ok() } else { None }
    };

    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        if i >= bytes.len() { break; }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i] as char;
            i += 1;
        }
        match cmd {
            'M' | 'm' => {
                if cur_loop.len() >= 3 { loops.push(std::mem::take(&mut cur_loop)); }
                else { cur_loop.clear(); }
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else { break; };
                cur = if cmd == 'm' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                start = cur;
                cur_loop.push(cur);
                cmd = if cmd == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                while let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) {
                    cur = if cmd == 'l' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    cur_loop.push(cur);
                }
            }
            'H' | 'h' => {
                while let Some(x) = read_num(&mut i) {
                    cur.0 = if cmd == 'h' { cur.0 + x } else { x };
                    cur_loop.push(cur);
                }
            }
            'V' | 'v' => {
                while let Some(y) = read_num(&mut i) {
                    cur.1 = if cmd == 'v' { cur.1 + y } else { y };
                    cur_loop.push(cur);
                }
            }
            'C' | 'c' => {
                while let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i), read_num(&mut i), read_num(&mut i),
                    read_num(&mut i), read_num(&mut i), read_num(&mut i),
                ) {
                    let p0 = cur;
                    let p1 = if cmd == 'c' { (cur.0 + x1, cur.1 + y1) } else { (x1, y1) };
                    let p2 = if cmd == 'c' { (cur.0 + x2, cur.1 + y2) } else { (x2, y2) };
                    let p3 = if cmd == 'c' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    for s in 1..=bez_steps {
                        let t = s as f64 / bez_steps as f64;
                        let u = 1.0 - t;
                        let px = u*u*u*p0.0 + 3.0*u*u*t*p1.0 + 3.0*u*t*t*p2.0 + t*t*t*p3.0;
                        let py = u*u*u*p0.1 + 3.0*u*u*t*p1.1 + 3.0*u*t*t*p2.1 + t*t*t*p3.1;
                        cur_loop.push((px, py));
                    }
                    last_ctrl = p2;
                    cur = p3;
                    last_cmd = 'C';
                }
            }
            'S' | 's' => {
                while let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    read_num(&mut i), read_num(&mut i), read_num(&mut i), read_num(&mut i),
                ) {
                    let p0 = cur;
                    let p1 = if last_cmd == 'C' { (2.0 * cur.0 - last_ctrl.0, 2.0 * cur.1 - last_ctrl.1) } else { cur };
                    let p2 = if cmd == 's' { (cur.0 + x2, cur.1 + y2) } else { (x2, y2) };
                    let p3 = if cmd == 's' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    for s in 1..=bez_steps {
                        let t = s as f64 / bez_steps as f64;
                        let u = 1.0 - t;
                        cur_loop.push((
                            u*u*u*p0.0 + 3.0*u*u*t*p1.0 + 3.0*u*t*t*p2.0 + t*t*t*p3.0,
                            u*u*u*p0.1 + 3.0*u*u*t*p1.1 + 3.0*u*t*t*p2.1 + t*t*t*p3.1,
                        ));
                    }
                    last_ctrl = p2;
                    cur = p3;
                    last_cmd = 'C';
                }
            }
            'Q' | 'q' => {
                while let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    read_num(&mut i), read_num(&mut i), read_num(&mut i), read_num(&mut i),
                ) {
                    let p0 = cur;
                    let p1 = if cmd == 'q' { (cur.0 + x1, cur.1 + y1) } else { (x1, y1) };
                    let p2 = if cmd == 'q' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    for s in 1..=bez_steps {
                        let t = s as f64 / bez_steps as f64;
                        let u = 1.0 - t;
                        cur_loop.push((u*u*p0.0 + 2.0*u*t*p1.0 + t*t*p2.0, u*u*p0.1 + 2.0*u*t*p1.1 + t*t*p2.1));
                    }
                    last_ctrl = p1;
                    cur = p2;
                    last_cmd = 'Q';
                }
            }
            'T' | 't' => {
                while let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) {
                    let p0 = cur;
                    let p1 = if last_cmd == 'Q' { (2.0 * cur.0 - last_ctrl.0, 2.0 * cur.1 - last_ctrl.1) } else { cur };
                    let p2 = if cmd == 't' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    for s in 1..=bez_steps {
                        let t = s as f64 / bez_steps as f64;
                        let u = 1.0 - t;
                        cur_loop.push((u*u*p0.0 + 2.0*u*t*p1.0 + t*t*p2.0, u*u*p0.1 + 2.0*u*t*p1.1 + t*t*p2.1));
                    }
                    last_ctrl = p1;
                    cur = p2;
                    last_cmd = 'Q';
                }
            }
            'A' | 'a' => {
                while let (Some(rx), Some(ry), Some(_rot), Some(_laf), Some(_sf), Some(x), Some(y)) = (
                    read_num(&mut i), read_num(&mut i), read_num(&mut i),
                    read_num(&mut i), read_num(&mut i), read_num(&mut i), read_num(&mut i),
                ) {
                    let p1 = if cmd == 'a' { (cur.0 + x, cur.1 + y) } else { (x, y) };
                    let r_est = rx.abs().max(ry.abs()).max(1e-4);
                    let steps = (bez_steps).max(4);
                    for s in 1..=steps {
                        let f = s as f64 / steps as f64;
                        let bulge = (f * PI).sin() * (r_est * 0.12).min((p1.0 - cur.0).hypot(p1.1 - cur.1) * 0.25);
                        cur_loop.push((cur.0 + (p1.0 - cur.0) * f + bulge * 0.0, cur.1 + (p1.1 - cur.1) * f));
                    }
                    cur = p1;
                }
            }
            'Z' | 'z' => {
                if cur_loop.len() >= 3 {
                    loops.push(std::mem::take(&mut cur_loop));
                }
                cur = start;
                last_cmd = 'Z';
            }
            _ => {
                let _ = read_num(&mut i);
            }
        }
    }
    if cur_loop.len() >= 3 {
        loops.push(cur_loop);
    }
    loops
}

/// Watertight 3D relief / displacement slab generated directly from an image luminance/alpha map.
pub fn make_image_relief_mesh(path: &Path, width: f64, depth: f64, res: usize, invert: bool) -> Result<Mesh, String> {
    let r = res.clamp(24, 128);
    let (w, h, rgba) = decode_raster_rgba(path, r)?;
    let max_dim = w.max(h) as f64;
    let sx = width.max(0.1) * (w as f64 / max_dim);
    let sy = width.max(0.1) * (h as f64 / max_dim);
    let base_z = -depth.abs() * 0.5;

    let mut verts = Vec::with_capacity(w * h * 2);
    let mut tris = Vec::new();
    // Front displaced grid (0 .. w*h)
    for y in 0..h {
        let vy = (0.5 - y as f64 / (h - 1).max(1) as f64) * sy;
        for x in 0..w {
            let vx = (x as f64 / (w - 1).max(1) as f64 - 0.5) * sx;
            let i = (y * w + x) * 4;
            let lum = (0.299 * rgba[i] as f64 + 0.587 * rgba[i + 1] as f64 + 0.114 * rgba[i + 2] as f64) / 255.0;
            let a = rgba[i + 3] as f64 / 255.0;
            let m = if invert { (1.0 - lum) * a } else { lum * a };
            verts.push(Vec3::new(vx, vy, base_z + depth.abs() * (0.22 + 0.78 * m)));
        }
    }
    // Back flat grid (w*h .. 2*w*h)
    let back = (w * h) as u32;
    for y in 0..h {
        let vy = (0.5 - y as f64 / (h - 1).max(1) as f64) * sy;
        for x in 0..w {
            let vx = (x as f64 / (w - 1).max(1) as f64 - 0.5) * sx;
            verts.push(Vec3::new(vx, vy, base_z));
        }
    }

    for y in 0..(h - 1) {
        for x in 0..(w - 1) {
            let a = (y * w + x) as u32;
            let b = a + 1;
            let c = a + w as u32 + 1;
            let d = a + w as u32;
            // Front face (+Z)
            tris.push([a, d, c]);
            tris.push([a, c, b]);
            // Back face (-Z)
            tris.push([back + a, back + b, back + c]);
            tris.push([back + a, back + c, back + d]);
        }
    }
    // Side walls closing all 4 edges watertightly
    for x in 0..(w - 1) {
        let f0 = x as u32;
        let f1 = f0 + 1;
        tris.push([f0, f1, back + f1]);
        tris.push([f0, back + f1, back + f0]);
        let bf0 = ((h - 1) * w + x) as u32;
        let bf1 = bf0 + 1;
        tris.push([bf0, back + bf1, bf1]);
        tris.push([bf0, back + bf0, back + bf1]);
    }
    for y in 0..(h - 1) {
        let f0 = (y * w) as u32;
        let f1 = f0 + w as u32;
        tris.push([f0, back + f1, f1]);
        tris.push([f0, back + f0, back + f1]);
        let rf0 = (y * w + w - 1) as u32;
        let rf1 = rf0 + w as u32;
        tris.push([rf0, rf1, back + rf1]);
        tris.push([rf0, back + rf1, back + rf0]);
    }
    Ok(Mesh { verts, tris, is_sheet: false })
}

fn mat_clause(preset: &str, idx: usize) -> String {
    match preset {
        "crimson_chrome" => "mat(color=\"#ff2247\", metallic=0.92, roughness=0.14, clearcoat=0.9)".into(),
        "glass" => "mat(color=\"#c084fc\", metallic=0.1, roughness=0.06, transmission=0.78, ior=1.5)".into(),
        "gold" => "mat(color=\"#f5c451\", metallic=0.95, roughness=0.16, clearcoat=0.8)".into(),
        "matte" => "mat(color=\"#d8b4fe\", metallic=0.05, roughness=0.65)".into(),
        _ => {
            if idx % 3 == 2 {
                "mat(color=\"#ff2247\", metallic=0.82, roughness=0.16, clearcoat=0.88)".into()
            } else {
                "mat(color=\"#9b4dff\", metallic=0.90, roughness=0.14, clearcoat=0.92)".into()
            }
        }
    }
}

fn fmt_pts(pts: &[(f64, f64)], scale: f64) -> String {
    let items: Vec<String> = pts
        .iter()
        .map(|&(x, y)| format!("[{:.4},{:.4}]", x * scale, y * scale))
        .collect();
    format!("[{}]", items.join(","))
}

/// Generate a live-editable `.bobby` scene script from extracted/edited 2D image regions.
pub fn build_image_to_3d_script(cfg: &ImageTo3dBuildConfig) -> Result<(&'static str, String), String> {
    let src_name = Path::new(&cfg.saved_path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("artwork");

    if cfg.layer_mode == "relief" {
        if cfg.saved_path.is_empty() {
            return Err("relief mode requires an imported image path".into());
        }
        let body = format!(
            "let width = {:.3}\nlet depth = {:.3}\n\
             part relief = image_relief(path=\"{}\", width=width, depth=depth, res=84, invert={}) | {}\n",
            cfg.target_scale,
            cfg.extrude.depth.max(0.025),
            cfg.saved_path.replace('"', ""),
            if cfg.extract.invert { "true" } else { "false" },
            mat_clause(&cfg.material_preset, 0)
        );
        return Ok(("Image Relief 3D", wrap_script(src_name, &body)));
    }

    let regions = if !cfg.regions.is_empty() {
        cfg.regions.clone()
    } else if !cfg.saved_path.is_empty() {
        extract_image_regions(Path::new(&cfg.saved_path), &cfg.extract)?.regions
    } else {
        return Err("no regions or image path provided".into());
    };
    if regions.is_empty() {
        return Err("no contours extracted — try adjusting Threshold or Mode".into());
    }

    let e = &cfg.extrude;
    let sc = cfg.target_scale;
    let hollow = if e.hollow { "true" } else { "false" };
    let mut body = format!(
        "let depth = {:.4}\nlet bevel = {:.4}\nlet scale = {:.3}\n\n",
        e.depth, e.bevel, sc
    );

    let emit_region = |reg: &ShapeRegion, name: &str, d_mul: f64, z_off: f64, xy_scale: f64, extra_pipe: &str, mat_idx: usize| -> String {
        let outer_s = fmt_pts(&reg.outer, sc * xy_scale);
        let holes_s = if reg.holes.is_empty() {
            "[]".into()
        } else {
            let hs: Vec<String> = reg.holes.iter().map(|h| fmt_pts(h, sc * xy_scale)).collect();
            format!("[{}]", hs.join(","))
        };
        let move_z = if z_off.abs() > 1e-4 { format!(" | move(0, 0, {:.4})", z_off) } else { String::new() };
        format!(
            "part {} = extrude_holes(outer={}, holes={}, depth=depth*{:.2}, profile=\"{}\", layers={}, inset={:.2}, bevel=bevel, bevel_segs={}, bevel_style=\"{}\", hollow={}, wall={:.2}, carve=\"{}\", carve_depth={:.2}, subdiv={}){}{} | {}\n",
            name, outer_s, holes_s, d_mul,
            e.profile, e.layers, e.inset, e.bevel_segs.clamp(1, 5), e.bevel_style,
            hollow, e.wall_thickness, e.carve_pattern, e.carve_depth, e.subdivisions.clamp(1, 4),
            extra_pipe, move_z, mat_clause(&cfg.material_preset, mat_idx)
        )
    };

    if cfg.cloner_mode != "none" && cfg.cloner_count > 1 {
        let n = cfg.cloner_count.clamp(2, 12);
        let base_reg = &regions[0];
        let cols = (n as f64).sqrt().ceil() as usize;
        for c in 0..n {
            let f = c as f64 / n as f64;
            let (tx, ty, rz) = match cfg.cloner_mode.as_str() {
                "radial" | "circular" => {
                    let a = f * TAU;
                    (cfg.cloner_radius * a.cos(), cfg.cloner_radius * a.sin(), a.to_degrees())
                }
                "grid" => {
                    let gx = (c % cols) as f64 - (cols as f64 - 1.0) * 0.5;
                    let gy = (c / cols) as f64 - ((n + cols - 1) / cols - 1) as f64 * 0.5;
                    (gx * cfg.cloner_spacing, gy * cfg.cloner_spacing, 0.0)
                }
                _ => ((c as f64 - (n as f64 - 1.0) * 0.5) * cfg.cloner_spacing, 0.0, 0.0),
            };
            let s_var = 1.0 + ((c as f64 * 1.7 + cfg.seed as f64).sin()) * cfg.scale_variation * 0.5;
            let d_var = 1.0 + ((c as f64 * 2.3 + cfg.seed as f64).cos()) * cfg.depth_variation * 0.5;
            let asym_p = if cfg.asymmetry_blend > 0.005 {
                format!(" | sym_asymmetry(blend={:.2}, organic=0.10, seed={})", cfg.asymmetry_blend, cfg.seed + c as u64 * 19)
            } else {
                String::new()
            };
            let tr = format!("{} | rot_z({:.2}) | move({:.4}, {:.4}, 0)", asym_p, rz, tx, ty);
            body.push_str(&emit_region(base_reg, &format!("clone_{:02}", c + 1), d_var, 0.0, 0.42 * s_var, &tr, c));
        }
    } else if cfg.layer_mode == "multi_layer" {
        for (idx, reg) in regions.iter().enumerate().take(12) {
            body.push_str(&emit_region(reg, &format!("img_L0_{:02}", idx + 1), 1.0, 0.0, 1.0, "", idx));
            body.push_str(&emit_region(reg, &format!("img_L1_{:02}", idx + 1), 0.72, e.depth * 0.48, 0.90, "", idx + 2));
        }
    } else if cfg.separate_parts || regions.len() == 1 {
        for (idx, reg) in regions.iter().enumerate() {
            let asym_p = if cfg.asymmetry_blend > 0.005 {
                format!(" | sym_asymmetry(blend={:.2}, organic=0.08, seed={})", cfg.asymmetry_blend, cfg.seed + idx as u64 * 13)
            } else {
                String::new()
            };
            body.push_str(&emit_region(reg, &format!("img_{:02}", idx + 1), 1.0, 0.0, 1.0, &asym_p, idx));
        }
    } else {
        let mut exprs = Vec::new();
        for reg in regions.iter().take(16) {
            let outer_s = fmt_pts(&reg.outer, sc);
            let holes_s = if reg.holes.is_empty() {
                "[]".into()
            } else {
                format!("[{}]", reg.holes.iter().map(|h| fmt_pts(h, sc)).collect::<Vec<_>>().join(","))
            };
            exprs.push(format!(
                "extrude_holes(outer={}, holes={}, depth=depth, bevel=bevel, profile=\"{}\", carve=\"{}\", carve_depth={:.2})",
                outer_s, holes_s, e.profile, e.carve_pattern, e.carve_depth
            ));
        }
        body.push_str(&format!("part artwork = {} | {}\n", exprs.join(" + "), mat_clause(&cfg.material_preset, 0)));
    }

    Ok(("Image to 3D Extrusion", wrap_script(src_name, &body)))
}

fn wrap_script(src_name: &str, body: &str) -> String {
    format!(
        "// JackJester Image-to-3D — {}\n{}\n\
         camera(pos=[0.0, -0.78, 0.62], target=[0.0, 0.0, 0.0], fov=42)\n\
         light area(pos=[0.85, -0.7, 1.15], target=[0, 0, 0], size=[0.65, 0.65], power=72, color=\"#f3e8ff\")\n\
         light point(pos=[-0.65, 0.55, 0.65], power=54, radius=0.06, color=\"#ff4d6d\")\n\
         env solid(color=\"#07060a\")\n\
         render(width=800, height=800, spp=24, bounces=6, denoise=true)\n",
        src_name, body
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::check_scene;
    use crate::script::eval_script_at;

    #[test]
    fn svg_and_multi_hole_extrusion_produce_watertight_manifold_meshes() {
        let svg = r#"<svg viewBox="0 0 200 200">
          <path d="M 20 20 L 180 20 L 180 180 L 20 180 Z"/>
          <circle cx="70" cy="100" r="24"/>
          <circle cx="135" cy="100" r="22"/>
        </svg>"#;
        let ecfg = ExtractConfig::default();
        let ex = extract_svg_regions(svg.as_bytes(), &ecfg).expect("svg parse");
        assert_eq!(ex.regions.len(), 1);
        assert_eq!(ex.total_holes, 2, "expected 2 internal circular holes");

        let mut bcfg = ImageTo3dBuildConfig::default();
        bcfg.saved_path = "test.svg".into();
        bcfg.regions = ex.regions;
        bcfg.extrude.depth = 0.08;
        bcfg.extrude.bevel = 0.006;
        let (_, src) = build_image_to_3d_script(&bcfg).expect("build svg script");
        let scene = eval_script_at(&src, None, 0.0, 0, 0.0).expect("eval svg script");
        assert_eq!(scene.parts.len(), 1);
        let rep = check_scene(&scene);
        assert!(rep.ok, "unexpected errors: {:?}", rep.diagnostics);
        assert!(
            rep.diagnostics.iter().all(|i| !i.code.contains("open_boundary")),
            "expected watertight multi-hole mesh, got {:?}",
            rep.diagnostics
        );
    }

    #[test]
    fn uploaded_bw_artwork_extracts_holes_and_multiple_islands_cleanly() {
        let cfg = ExtractConfig::default();
        let meta = Path::new("imports/metaball_grid.jpg");
        if meta.exists() {
            let ex = extract_image_regions(meta, &cfg).expect("metaball_grid extract");
            assert!(ex.regions.len() >= 10, "expected >=10 islands in metaball_grid, got {}", ex.regions.len());
            assert!(ex.total_holes >= 5, "expected >=5 holes in metaball_grid, got {}", ex.total_holes);
            let mut bc = ImageTo3dBuildConfig::default();
            bc.saved_path = "imports/metaball_grid.jpg".into();
            bc.regions = ex.regions;
            let (_, src) = build_image_to_3d_script(&bc).expect("metaball script");
            let sc = eval_script_at(&src, None, 0.0, 0, 0.0).expect("metaball eval");
            assert!(sc.parts.len() >= 10);
        }

        let rad = Path::new("imports/radial_metaball_ring.png");
        if rad.exists() {
            let ex = extract_image_regions(rad, &cfg).expect("radial_metaball_ring extract");
            assert_eq!(ex.regions.len(), 8, "expected 8 islands (center + 7 lobes), got {}", ex.regions.len());
        }

        let turb = Path::new("imports/turbine_vortex_5blade.png");
        if turb.exists() {
            let ex = extract_image_regions(turb, &cfg).expect("turbine_vortex_5blade extract");
            assert_eq!(ex.detected_polarity, "light_on_dark");
            assert_eq!(ex.regions.len(), 4, "expected 4 split vortex blades (copyright glyph filtered), got {}", ex.regions.len());
        }

        let swirl = Path::new("imports/swirl_emblem_4fold.png");
        if swirl.exists() {
            let ex = extract_image_regions(swirl, &cfg).expect("swirl_emblem_4fold extract");
            assert_eq!(ex.detected_polarity, "dark_on_light");
            assert_eq!(ex.regions.len(), 4);
        }

        let star = Path::new("imports/compass_star_4petal.png");
        if star.exists() {
            let ex = extract_image_regions(star, &cfg).expect("compass_star_4petal extract");
            assert_eq!(ex.detected_polarity, "light_on_dark");
            assert_eq!(ex.regions.len(), 5);
        }

        let bio = Path::new("imports/biomorphic_chain.png");
        if bio.exists() {
            let ex = extract_image_regions(bio, &cfg).expect("biomorphic_chain extract");
            assert_eq!(ex.regions.len(), 9);
        }

        let hex = Path::new("imports/hex_labyrinth.png");
        if hex.exists() {
            let ex = extract_image_regions(hex, &cfg).expect("hex_labyrinth extract");
            assert_eq!(ex.detected_polarity, "light_on_dark");
            assert_eq!(ex.regions.len(), 7);
            let relief = make_image_relief_mesh(hex, 0.55, 0.06, 48, false).expect("relief mesh");
            assert!(!relief.verts.is_empty() && !relief.tris.is_empty());
        }
    }
}
