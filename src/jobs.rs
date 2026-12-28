use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use crate::fx::FxStack;
use crate::gears::{apply_gear_system, GearSystemConfig};
use crate::image::{save_exr, Image};
use crate::json::Json;
use crate::presets::{apply_rotation_variation, RotationVariation};
use crate::render::{render_scene_progressive, RenderMode, RenderOptions, RenderStyleConfig};
use crate::rot_engine::{apply_precision_rotation, PrecisionRotationConfig};
use crate::scene::Camera;
use crate::script::eval_script_with_overrides;
use crate::trifx::{apply_tri_fx_to_scene, TriFxConfig};
use crate::video::{encode_video_from_frames, VideoEncodeConfig};

#[derive(Debug, Clone)]
pub struct JobRequest {
    pub label: String,
    pub workflow: String, // "preview" | "final"
    pub script: String,
    pub base_dir: Option<PathBuf>,
    pub output_dir: PathBuf,
    pub video: VideoEncodeConfig,
    pub width: usize,
    pub height: usize,
    pub spp: usize,
    pub bounces: usize,
    pub denoise: bool,
    pub transparent: bool,
    pub premultiplied: bool,
    pub render_mode: RenderMode,
    pub style: RenderStyleConfig,
    pub camera_override: Option<Camera>,
    pub camera_name: Option<String>,
    pub overrides: HashMap<String, f64>,
    pub tri_fx: Option<TriFxConfig>,
    pub gear_system: Option<GearSystemConfig>,
    pub precision_rotation: Option<PrecisionRotationConfig>,
    pub fx_stack: Option<FxStack>,
    pub dynamic_material: Option<crate::material_dyn::DynamicMaterialConfig>,
    pub delay_system: Option<crate::delay::DelaySystemConfig>,
    pub beat_pulse: Option<crate::beat_pulse::BeatPulseConfig>,
    pub dynamic_lighting: Option<crate::lighting::DynamicLightingConfig>,
    pub liquid_sim: Option<crate::liquid::LiquidConfig>,
    pub rotation_variation: Option<RotationVariation>,
    pub target_part: Option<String>,
    // Timeline & Animation controls
    pub frames: usize,
    pub start_frame: usize,
    pub end_frame: Option<usize>, // exclusive; None => frames
    pub frame_step: usize,
    pub fps: f64,
    pub playback_speed: f64,
    pub seamless: bool,
    pub motion_blur_samples: usize, // 1 = off, 2..9 = temporal shutter-angle sub-frame accumulation
    pub shutter_angle: f64,         // degrees (default 180.0 = 0.5 frame exposure)
    pub single_frame: Option<usize>,
    pub only_frames: Option<Vec<usize>>, // for retrying specific failed frames
    pub skip_existing: bool,             // true when resuming an interrupted job from disk
    pub resume_job_id: Option<String>,
    pub t: f64,
    pub tiled: bool,
    pub tile_size: usize,
}

#[derive(Debug, Clone)]
pub struct JobSnapshot {
    pub id: String,
    pub label: String,
    pub workflow: String,
    pub status: String, // "queued" | "running" | "encoding" | "paused" | "completed" | "cancelled" | "failed"
    pub format: String,
    pub codec: String,
    pub render_mode: String,
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub target_spp: usize,
    pub current_spp: usize,
    pub frames_total: usize,
    pub frames_done: usize,
    pub failed_frames: Vec<usize>,
    pub progress: f64, // 0..100
    pub elapsed_ms: f64,
    pub eta_sec: Option<f64>,
    pub output_files: Vec<String>,
    pub video_file: Option<String>,
    pub encoder_used: Option<String>,
    pub probe_info: Option<String>,
    pub error: Option<String>,
    pub preview_png_b64: Option<String>,
    pub tiled: bool,
    pub transparent: bool,
    pub motion_blur_samples: usize,
}

impl JobSnapshot {
    pub fn to_json(&self, include_preview: bool) -> Json {
        let mut o = Json::obj();
        o.insert("id", self.id.clone().into());
        o.insert("label", self.label.clone().into());
        o.insert("workflow", self.workflow.clone().into());
        o.insert("status", self.status.clone().into());
        o.insert("format", self.format.clone().into());
        o.insert("codec", self.codec.clone().into());
        o.insert("render_mode", self.render_mode.clone().into());
        o.insert("width", self.width.into());
        o.insert("height", self.height.into());
        o.insert("fps", self.fps.into());
        o.insert("target_spp", self.target_spp.into());
        o.insert("current_spp", self.current_spp.into());
        o.insert("frames_total", self.frames_total.into());
        o.insert("frames_done", self.frames_done.into());
        o.insert(
            "failed_frames",
            Json::arr(self.failed_frames.iter().map(|&f| f.into()).collect()),
        );
        o.insert("progress", self.progress.into());
        o.insert("elapsed_ms", self.elapsed_ms.into());
        if let Some(eta) = self.eta_sec {
            o.insert("eta_sec", eta.into());
        }
        o.insert("tiled", self.tiled.into());
        o.insert("transparent", self.transparent.into());
        o.insert("motion_blur_samples", self.motion_blur_samples.into());
        o.insert(
            "output_files",
            Json::arr(self.output_files.iter().map(|s| s.clone().into()).collect()),
        );
        if let Some(ref vf) = self.video_file {
            o.insert("video_file", vf.clone().into());
        }
        if let Some(ref enc) = self.encoder_used {
            o.insert("encoder_used", enc.clone().into());
        }
        if let Some(ref pi) = self.probe_info {
            o.insert("probe_info", pi.clone().into());
        }
        if let Some(ref e) = self.error {
            o.insert("error", e.clone().into());
        }
        if include_preview {
            if let Some(ref b64) = self.preview_png_b64 {
                o.insert("preview_base64", b64.clone().into());
            }
        }
        o
    }
}

struct JobEntry {
    req: JobRequest,
    snapshot: RwLock<JobSnapshot>,
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
}

pub struct JobManager {
    next_id: AtomicUsize,
    jobs: RwLock<Vec<Arc<JobEntry>>>,
}

impl JobManager {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            next_id: AtomicUsize::new(1),
            jobs: RwLock::new(Vec::new()),
        })
    }

    pub fn enqueue(self: &Arc<Self>, mut req: JobRequest) -> JobSnapshot {
        if req.video.requires_straight_alpha() {
            req.transparent = true;
            req.video.transparent = true;
            req.premultiplied = false;
        }
        let id = if let Some(ref rid) = req.resume_job_id {
            rid.clone()
        } else {
            let num = self.next_id.fetch_add(1, Ordering::SeqCst);
            format!("job_{:03}", num)
        };
        let frame_list = compute_frame_indices(&req);
        let frames_total = frame_list.len().max(1);
        let tiled = req.tiled || req.width > 2560 || req.height > 2560;
        let snap = JobSnapshot {
            id: id.clone(),
            label: req.label.clone(),
            workflow: req.workflow.clone(),
            status: "running".to_string(),
            format: req.video.format.clone(),
            codec: req.video.codec.clone(),
            render_mode: req.render_mode.as_str().to_string(),
            width: req.width,
            height: req.height,
            fps: req.fps,
            target_spp: req.spp,
            current_spp: 0,
            frames_total,
            frames_done: 0,
            failed_frames: Vec::new(),
            progress: 0.0,
            elapsed_ms: 0.0,
            eta_sec: None,
            output_files: Vec::new(),
            video_file: None,
            encoder_used: None,
            probe_info: None,
            error: None,
            preview_png_b64: None,
            tiled,
            transparent: req.transparent,
            motion_blur_samples: req.motion_blur_samples.max(1),
        };
        let entry = Arc::new(JobEntry {
            req,
            snapshot: RwLock::new(snap.clone()),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
        });

        if let Ok(mut list) = self.jobs.write() {
            list.retain(|e| e.snapshot.read().map(|s| s.id != id).unwrap_or(true));
            list.push(Arc::clone(&entry));
            if list.len() > 48 {
                list.remove(0);
            }
        }

        let worker_entry = Arc::clone(&entry);
        std::thread::spawn(move || run_job(worker_entry));
        snap
    }

    pub fn list(&self, include_preview: bool) -> Json {
        let list = self.jobs.read().map(|g| g.clone()).unwrap_or_default();
        let arr: Vec<Json> = list
            .iter()
            .rev()
            .filter_map(|e| e.snapshot.read().ok().map(|s| s.to_json(include_preview)))
            .collect();
        let mut o = Json::obj();
        o.insert("ok", true.into());
        o.insert("jobs", Json::arr(arr));
        o
    }

    pub fn get(&self, id: &str, include_preview: bool) -> Option<Json> {
        let list = self.jobs.read().ok()?;
        let entry = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false))?;
        entry.snapshot.read().ok().map(|s| s.to_json(include_preview))
    }

    pub fn primary_output_path(&self, id: &str) -> Option<PathBuf> {
        let list = self.jobs.read().ok()?;
        let entry = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false))?;
        let s = entry.snapshot.read().ok()?;
        if let Some(ref vf) = s.video_file {
            return Some(PathBuf::from(vf));
        }
        s.output_files.last().map(PathBuf::from)
    }

    pub fn cancel(&self, id: &str) -> bool {
        if let Ok(list) = self.jobs.read() {
            if let Some(entry) = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false)) {
                entry.cancel_flag.store(true, Ordering::SeqCst);
                entry.pause_flag.store(false, Ordering::SeqCst);
                if let Ok(mut s) = entry.snapshot.write() {
                    if matches!(s.status.as_str(), "running" | "paused" | "queued" | "encoding") {
                        s.status = "cancelled".into();
                    }
                }
                return true;
            }
        }
        false
    }

    pub fn pause(&self, id: &str) -> bool {
        if let Ok(list) = self.jobs.read() {
            if let Some(entry) = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false)) {
                entry.pause_flag.store(true, Ordering::SeqCst);
                if let Ok(mut s) = entry.snapshot.write() {
                    if s.status == "running" {
                        s.status = "paused".into();
                    }
                }
                return true;
            }
        }
        false
    }

    pub fn resume(&self, id: &str) -> bool {
        if let Ok(list) = self.jobs.read() {
            if let Some(entry) = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false)) {
                entry.pause_flag.store(false, Ordering::SeqCst);
                if let Ok(mut s) = entry.snapshot.write() {
                    if s.status == "paused" {
                        s.status = "running".into();
                    }
                }
                return true;
            }
        }
        false
    }

    /// Resume an interrupted/cancelled job without re-rendering frames already saved on disk.
    pub fn resume_from_disk(self: &Arc<Self>, id: &str) -> Option<JobSnapshot> {
        let req_clone = {
            let list = self.jobs.read().ok()?;
            let entry = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false))?;
            let mut r = entry.req.clone();
            r.skip_existing = true;
            r.resume_job_id = Some(id.to_string());
            r
        };
        Some(self.enqueue(req_clone))
    }

    /// Retry only failed frames of a job, then re-encode the video if applicable.
    pub fn retry_failed(self: &Arc<Self>, id: &str) -> Option<JobSnapshot> {
        let req_clone = {
            let list = self.jobs.read().ok()?;
            let entry = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false))?;
            let failed = entry.snapshot.read().ok()?.failed_frames.clone();
            let mut r = entry.req.clone();
            r.skip_existing = true;
            r.resume_job_id = Some(id.to_string());
            if !failed.is_empty() {
                r.only_frames = Some(failed);
            }
            r
        };
        Some(self.enqueue(req_clone))
    }

    pub fn rerender_frame(self: &Arc<Self>, id: &str, frame_idx: usize) -> Option<JobSnapshot> {
        let req_clone = {
            let list = self.jobs.read().ok()?;
            let entry = list.iter().find(|e| e.snapshot.read().map(|s| s.id == id).unwrap_or(false))?;
            let mut r = entry.req.clone();
            r.single_frame = Some(frame_idx);
            r.skip_existing = false;
            r.video.format = if r.video.format == "exr_seq" || r.video.format == "exr" { "exr".into() } else { "png".into() };
            r.label = format!("{} (Frame {:04})", r.label, frame_idx);
            r
        };
        Some(self.enqueue(req_clone))
    }
}

fn compute_frame_indices(req: &JobRequest) -> Vec<usize> {
    if let Some(ref only) = req.only_frames {
        return only.clone();
    }
    if let Some(sf) = req.single_frame {
        return vec![sf];
    }
    let total = req.frames.max(1);
    let start = req.start_frame.min(total.saturating_sub(1));
    let end = req.end_frame.unwrap_or(total).min(total).max(start + 1);
    let step = req.frame_step.max(1);
    (start..end).step_by(step).collect()
}

/// Render a single frame (with optional shutter-angle temporal motion blur across N sub-frames).
fn render_frame_with_motion_blur(
    req: &JobRequest,
    frame_num: usize,
    total_frames: usize,
    cancel: &AtomicBool,
    pause: &AtomicBool,
    mut on_progress: impl FnMut(usize, f64, Option<Image>),
) -> Result<Option<(Image, Option<Vec<crate::math::Vec3>>)>, String> {
    let mb_samples = req.motion_blur_samples.clamp(1, 9);
    let dt_frame = 1.0 / (total_frames.max(1) as f64);
    let shutter_frac = (req.shutter_angle.clamp(0.0, 360.0) / 360.0) * dt_frame;
    let speed = req.playback_speed.max(0.01);
    let eff_speed = if req.seamless { speed.round().max(1.0) } else { speed };

    let eval_at = |sub_t: f64, f_idx: usize| -> Result<crate::scene::Scene, String> {
        let t_norm = if req.seamless {
            (sub_t * eff_speed).rem_euclid(1.0)
        } else {
            (sub_t * eff_speed).clamp(0.0, 1.0)
        };
        let time_sec = (f_idx as f64) / req.fps.max(1.0);
        let mut sc = eval_script_with_overrides(
            &req.script,
            req.base_dir.as_deref(),
            t_norm,
            f_idx,
            time_sec,
            &req.overrides,
        )
        .map_err(|e| e.message)?;
        sc.capture_rest_pose();
        if let Some(ref rv) = req.rotation_variation {
            apply_rotation_variation(&mut sc, req.target_part.as_deref(), rv, t_norm);
        }
        if let Some(ref gs) = req.gear_system {
            apply_gear_system(&mut sc, gs, t_norm);
        }
        if let Some(ref pr) = req.precision_rotation {
            apply_precision_rotation(&mut sc, pr, t_norm);
        }
        if let Some(ref tfx) = req.tri_fx {
            apply_tri_fx_to_scene(&mut sc, tfx, t_norm);
        }
        if let Some(ref fx) = req.fx_stack {
            crate::fx::apply_fx_stack_with_delay_and_pulse(
                &mut sc,
                fx,
                req.delay_system.as_ref(),
                req.beat_pulse.as_ref(),
                t_norm,
            );
        } else if let Some(ref bp) = req.beat_pulse {
            if bp.enabled {
                crate::beat_pulse::apply_beat_pulse_to_scene(
                    &mut sc,
                    bp,
                    req.delay_system.as_ref(),
                    t_norm,
                );
            }
        }
        if let Some(ref dm) = req.dynamic_material {
            crate::material_dyn::apply_dynamic_material_displacement(&mut sc, dm, t_norm);
        }
        if let Some(ref liq) = req.liquid_sim {
            crate::liquid::apply_liquid_and_morph_to_scene(&mut sc, liq, t_norm);
        }
        Ok(sc)
    };

    let base_t = if total_frames > 1 {
        frame_num as f64 / total_frames as f64
    } else {
        req.t
    };

    if mb_samples <= 1 || total_frames <= 1 {
        let scene = eval_at(base_t, frame_num)?;
        let mut opts = RenderOptions::from_scene(&scene);
        opts.width = req.width;
        opts.height = req.height;
        opts.spp = req.spp;
        opts.max_bounces = req.bounces;
        opts.denoise = req.denoise;
        opts.transparent = req.transparent;
        opts.premultiplied = req.premultiplied;
        opts.render_mode = req.render_mode;
        opts.style = req.style.clone();
        if opts.style.beat_pulse.is_none() {
            opts.style.beat_pulse = req.beat_pulse.clone();
        }
        if req.seamless {
            opts.style.anim_speed = opts.style.anim_speed.round().max(1.0);
        }
        opts.anim_t = if req.seamless { (base_t * eff_speed).rem_euclid(1.0) } else { base_t * eff_speed };
        opts.dynamic_material = req.dynamic_material.clone();
        opts.delay_system = req.delay_system.clone();
        opts.dynamic_lighting = req.dynamic_lighting.clone();
        opts.camera_override = req.camera_override.clone();
        opts.camera_name = req.camera_name.clone();
        opts.tiled = req.tiled || req.width > 2560 || req.height > 2560;
        opts.tile_size = req.tile_size.max(64);

        let res = render_scene_progressive(&scene, &opts, cancel, pause, on_progress);
        return Ok(res.map(|(img, hdr, _)| (img, hdr)));
    }

    // Temporal Motion Blur: accumulate `mb_samples` sub-frames across shutter interval
    let w = req.width;
    let h = req.height;
    let mut acc_r = vec![0.0f64; w * h];
    let mut acc_g = vec![0.0f64; w * h];
    let mut acc_b = vec![0.0f64; w * h];
    let mut acc_a = vec![0.0f64; w * h];
    let sub_spp = (req.spp / mb_samples).max(2);

    for s in 0..mb_samples {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let u = (s as f64 + 0.5) / (mb_samples as f64) - 0.5; // [-0.5, +0.5]
        let sub_t = base_t + u * shutter_frac;
        let scene = eval_at(sub_t, frame_num)?;
        let mut opts = RenderOptions::from_scene(&scene);
        opts.width = w;
        opts.height = h;
        opts.spp = sub_spp;
        opts.max_bounces = req.bounces;
        opts.denoise = req.denoise;
        opts.transparent = req.transparent;
        opts.premultiplied = req.premultiplied;
        opts.render_mode = req.render_mode;
        opts.style = req.style.clone();
        if opts.style.beat_pulse.is_none() {
            opts.style.beat_pulse = req.beat_pulse.clone();
        }
        if req.seamless {
            opts.style.anim_speed = opts.style.anim_speed.round().max(1.0);
        }
        opts.anim_t = (sub_t * eff_speed).rem_euclid(1.0);
        opts.dynamic_material = req.dynamic_material.clone();
        opts.delay_system = req.delay_system.clone();
        opts.dynamic_lighting = req.dynamic_lighting.clone();
        opts.camera_override = req.camera_override.clone();
        opts.camera_name = req.camera_name.clone();
        opts.tiled = req.tiled || w > 2560 || h > 2560;
        opts.tile_size = req.tile_size.max(64);

        let Some((sub_img, _, _)) = render_scene_progressive(&scene, &opts, cancel, pause, |_, _, _| {}) else {
            return Ok(None);
        };
        for i in 0..(w * h) {
            let a = sub_img.alpha.as_ref().map(|al| al[i] as f64 / 255.0).unwrap_or(1.0);
            let r = (sub_img.data[i * 3] as f64 / 255.0).powf(2.2);
            let g = (sub_img.data[i * 3 + 1] as f64 / 255.0).powf(2.2);
            let b = (sub_img.data[i * 3 + 2] as f64 / 255.0).powf(2.2);
            if req.transparent {
                acc_r[i] += r * a;
                acc_g[i] += g * a;
                acc_b[i] += b * a;
            } else {
                acc_r[i] += r;
                acc_g[i] += g;
                acc_b[i] += b;
            }
            acc_a[i] += a;
        }
        on_progress((s + 1) * sub_spp, (s + 1) as f64 / mb_samples as f64, None);
    }

    let inv = 1.0 / mb_samples as f64;
    let mut out = if req.transparent { Image::new_rgba(w, h) } else { Image::new(w, h) };
    let to_u8 = |lin: f64| -> u8 {
        let c = lin.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    };
    for i in 0..(w * h) {
        let ma = (acc_a[i] * inv).clamp(0.0, 1.0);
        let (r, g, b) = if req.transparent {
            if acc_a[i] > 1e-5 {
                (acc_r[i] / acc_a[i], acc_g[i] / acc_a[i], acc_b[i] / acc_a[i])
            } else {
                (0.0, 0.0, 0.0)
            }
        } else {
            (acc_r[i] * inv, acc_g[i] * inv, acc_b[i] * inv)
        };
        out.data[i * 3] = to_u8(r);
        out.data[i * 3 + 1] = to_u8(g);
        out.data[i * 3 + 2] = to_u8(b);
        if let Some(ref mut al) = out.alpha {
            al[i] = (ma * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
    }
    on_progress(req.spp, 1.0, Some(out.clone()));
    Ok(Some((out, None)))
}

fn persist_job_meta(out_dir: &PathBuf, snap: &JobSnapshot) {
    let meta_path = out_dir.join("job_meta.json");
    let _ = std::fs::write(meta_path, snap.to_json(false).to_string_pretty());
}

fn run_job(entry: Arc<JobEntry>) {
    let t0 = Instant::now();
    let req = &entry.req;
    let job_id = entry.snapshot.read().map(|s| s.id.clone()).unwrap_or_else(|_| "job".into());
    let out_dir = req.output_dir.join(&job_id);
    let frames_dir = out_dir.join("frames");
    if let Err(e) = std::fs::create_dir_all(&frames_dir) {
        if let Ok(mut s) = entry.snapshot.write() {
            s.status = "failed".into();
            s.error = Some(format!("create dir failed: {}", e));
        }
        return;
    }

    let total_frames = req.frames.max(1);
    let frame_indices = compute_frame_indices(req);
    let n_frames = frame_indices.len().max(1);
    let is_video = req.video.is_video_container();
    let is_exr = req.video.format == "exr" || req.video.format == "exr_seq";
    let frame_ext = if is_exr { "exr" } else { "png" };

    // Remove stale frames from previous runs sharing the same job ID when starting a fresh job
    // (protects against mismatched resolutions/frame counts & macOS exFAT `._*` AppleDouble files).
    if !req.skip_existing && req.only_frames.is_none() && req.single_frame.is_none() {
        if let Ok(rd) = std::fs::read_dir(&frames_dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with("frame_") || name.starts_with("._frame_") {
                    let _ = std::fs::remove_file(ent.path());
                }
            }
        }
    }

    // Progress reserves 92% for frame rendering and 8% for FFmpeg video encoding when exporting video
    let render_weight = if is_video { 92.0 } else { 100.0 };
    let mut rendered_count = 0usize;
    let mut render_time_sum_s = 0.0f64;

    for (seq_idx, &frame_num) in frame_indices.iter().enumerate() {
        if entry.cancel_flag.load(Ordering::SeqCst) {
            if let Ok(mut s) = entry.snapshot.write() {
                s.status = "cancelled".into();
                s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                persist_job_meta(&out_dir, &s);
            }
            return;
        }
        while entry.pause_flag.load(Ordering::SeqCst) && !entry.cancel_flag.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(80));
        }

        // Sequential numbering inside frames/ ensures clean FFmpeg `frame_%04d.png` assembly
        // even with start_frame/step subsets, and avoids duplicated endpoint frames on seamless loops!
        let fpath = if is_video || total_frames > 1 || req.single_frame.is_some() {
            let idx_name = if is_video { seq_idx } else { frame_num };
            frames_dir.join(format!("frame_{:04}.{}", idx_name, frame_ext))
        } else {
            out_dir.join(format!("render.{}", frame_ext))
        };

        // Smart resume: skip frames already rendered on disk!
        if req.skip_existing && fpath.exists() && std::fs::metadata(&fpath).map(|m| m.len() > 64).unwrap_or(false) {
            if let Ok(mut s) = entry.snapshot.write() {
                s.frames_done = seq_idx + 1;
                s.progress = ((seq_idx + 1) as f64 / n_frames as f64) * render_weight;
                s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                let fp_str = fpath.display().to_string();
                if !s.output_files.contains(&fp_str) {
                    s.output_files.push(fp_str);
                }
            }
            continue;
        }

        let ft0 = Instant::now();
        let entry_cb = Arc::clone(&entry);
        let res = render_frame_with_motion_blur(
            req,
            frame_num,
            total_frames,
            &entry.cancel_flag,
            &entry.pause_flag,
            |cur_spp, pct_frame, preview_img| {
                let overall = ((seq_idx as f64) + pct_frame) / (n_frames as f64) * render_weight;
                let preview_b64 = preview_img.map(|im| encode_preview_b64(&im));
                if let Ok(mut s) = entry_cb.snapshot.write() {
                    s.current_spp = cur_spp;
                    s.progress = overall.clamp(0.0, 99.5);
                    s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    if let Some(b64) = preview_b64 {
                        s.preview_png_b64 = Some(b64);
                    }
                }
            },
        );

        let (img, hdr_opt) = match res {
            Ok(Some(pair)) => pair,
            Ok(None) => {
                if let Ok(mut s) = entry.snapshot.write() {
                    s.status = "cancelled".into();
                    s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    persist_job_meta(&out_dir, &s);
                }
                return;
            }
            Err(e) => {
                if let Ok(mut s) = entry.snapshot.write() {
                    s.failed_frames.push(frame_num);
                    s.error = Some(format!("frame {}: {}", frame_num, e));
                    persist_job_meta(&out_dir, &s);
                }
                continue;
            }
        };

        let save_res = if is_exr {
            if let Some(hdr) = hdr_opt {
                save_exr(&hdr, img.width, img.height, &fpath)
            } else {
                let mut lin = Vec::with_capacity(img.width * img.height);
                for i in 0..(img.width * img.height) {
                    lin.push(crate::math::Vec3::new(
                        (img.data[i * 3] as f64 / 255.0).powf(2.2),
                        (img.data[i * 3 + 1] as f64 / 255.0).powf(2.2),
                        (img.data[i * 3 + 2] as f64 / 255.0).powf(2.2),
                    ));
                }
                save_exr(&lin, img.width, img.height, &fpath)
            }
        } else {
            img.save_png(&fpath)
        };

        if let Err(e) = save_res {
            if let Ok(mut s) = entry.snapshot.write() {
                s.failed_frames.push(frame_num);
                s.error = Some(e);
                persist_job_meta(&out_dir, &s);
            }
            continue;
        }

        rendered_count += 1;
        render_time_sum_s += ft0.elapsed().as_secs_f64();
        let avg_s = render_time_sum_s / rendered_count as f64;
        let rem_frames = n_frames.saturating_sub(seq_idx + 1);
        let eta = Some(avg_s * rem_frames as f64 + if is_video { 2.0 } else { 0.0 });
        let preview_b64 = encode_preview_b64(&img);

        if let Ok(mut s) = entry.snapshot.write() {
            s.frames_done = seq_idx + 1;
            s.current_spp = req.spp;
            s.progress = ((seq_idx + 1) as f64 / n_frames as f64) * render_weight;
            s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            s.eta_sec = eta;
            s.output_files.push(fpath.display().to_string());
            s.preview_png_b64 = Some(preview_b64);
            persist_job_meta(&out_dir, &s);
        }
    }

    // Assemble & Encode final MOV / MP4 / WebM video directly from rendered frames!
    if is_video && !entry.cancel_flag.load(Ordering::SeqCst) {
        if let Ok(mut s) = entry.snapshot.write() {
            s.status = "encoding".into();
            s.progress = 95.0;
            s.eta_sec = Some(2.0);
        }
        let video_fname = if req.video.format == "dxv" {
            "animation_dxv3.mov".to_string()
        } else {
            format!("animation.{}", req.video.file_extension())
        };
        let video_path = out_dir.join(video_fname);
        match encode_video_from_frames(&frames_dir, &video_path, &req.video) {
            Ok(enc) => {
                if let Ok(mut s) = entry.snapshot.write() {
                    s.video_file = Some(enc.output_path.clone());
                    s.encoder_used = Some(format!("{} ({})", enc.encoder_used, enc.pix_fmt));
                    s.probe_info = enc.probe_info;
                    s.output_files.push(enc.output_path);
                    s.status = if s.failed_frames.is_empty() { "completed".into() } else { "failed".into() };
                    s.progress = 100.0;
                    s.eta_sec = Some(0.0);
                    s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    persist_job_meta(&out_dir, &s);
                }
                return;
            }
            Err(e) => {
                if let Ok(mut s) = entry.snapshot.write() {
                    s.status = "failed".into();
                    s.error = Some(e);
                    s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    persist_job_meta(&out_dir, &s);
                }
                return;
            }
        }
    }

    if let Ok(mut s) = entry.snapshot.write() {
        if !entry.cancel_flag.load(Ordering::SeqCst) {
            s.status = if s.failed_frames.is_empty() { "completed".into() } else { "failed".into() };
            s.progress = 100.0;
            s.eta_sec = Some(0.0);
            s.elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            persist_job_meta(&out_dir, &s);
        }
    }
}

/// Downscale large 4K/5K/8K images to <= 512px max edge for fast progressive UI preview streaming.
fn encode_preview_b64(img: &Image) -> String {
    let max_dim = 512usize;
    let small = if img.width <= max_dim && img.height <= max_dim {
        img.clone()
    } else {
        let scale = max_dim as f64 / img.width.max(img.height) as f64;
        let nw = ((img.width as f64 * scale).round() as usize).max(1);
        let nh = ((img.height as f64 * scale).round() as usize).max(1);
        let mut out = if img.alpha.is_some() {
            Image::new_rgba(nw, nh)
        } else {
            Image::new(nw, nh)
        };
        for y in 0..nh {
            let sy = (y * img.height / nh).min(img.height - 1);
            for x in 0..nw {
                let sx = (x * img.width / nw).min(img.width - 1);
                let si = sy * img.width + sx;
                let di = y * nw + x;
                out.data[di * 3] = img.data[si * 3];
                out.data[di * 3 + 1] = img.data[si * 3 + 1];
                out.data[di * 3 + 2] = img.data[si * 3 + 2];
                if let (Some(ref sa), Some(ref mut da)) = (&img.alpha, &mut out.alpha) {
                    da[di] = sa[si];
                }
            }
        }
        out
    };
    crate::json::base64_encode(&small.encode_png())
}
