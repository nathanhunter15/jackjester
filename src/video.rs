use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use crate::json::Json;

#[derive(Debug, Clone)]
pub struct VideoCapabilities {
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
    pub dxv3_native: bool,
    pub dxv_decoder: bool,
    pub h264_videotoolbox: bool,
    pub hevc_videotoolbox: bool,
    pub prores_videotoolbox: bool,
    pub prores_ks: bool,
    pub libx264: bool,
    pub libx265: bool,
    pub libvpx_vp9: bool,
    pub libsvtav1: bool,
    pub libaom_av1: bool,
}

impl VideoCapabilities {
    pub fn to_json(&self) -> Json {
        let mut o = Json::obj();
        o.insert("ffmpeg_available", self.ffmpeg_available.into());
        o.insert("ffprobe_available", self.ffprobe_available.into());
        o.insert("dxv3_native", self.dxv3_native.into());
        o.insert("dxv_decoder", self.dxv_decoder.into());
        o.insert(
            "dxv3_codecs",
            Json::arr(vec![
                "dxv_hq_alpha".into(),
                "dxv_hq".into(),
                "dxv_normal_alpha".into(),
                "dxv_normal".into(),
            ]),
        );
        o.insert("apple_silicon_videotoolbox", (self.h264_videotoolbox || self.hevc_videotoolbox || self.prores_videotoolbox).into());
        o.insert("h264_videotoolbox", self.h264_videotoolbox.into());
        o.insert("hevc_videotoolbox", self.hevc_videotoolbox.into());
        o.insert("prores_videotoolbox", self.prores_videotoolbox.into());
        o.insert("prores_ks", self.prores_ks.into());
        o.insert("libx264", self.libx264.into());
        o.insert("libx265", self.libx265.into());
        o.insert("libvpx_vp9", self.libvpx_vp9.into());
        o.insert("libsvtav1", self.libsvtav1.into());
        o.insert("libaom_av1", self.libaom_av1.into());
        o
    }
}

static CAPS_CACHE: OnceLock<VideoCapabilities> = OnceLock::new();

pub fn detect_video_capabilities() -> &'static VideoCapabilities {
    CAPS_CACHE.get_or_init(|| {
        let out = Command::new("ffmpeg")
            .args(["-hide_banner", "-encoders"])
            .output();
        let dec_out = Command::new("ffmpeg")
            .args(["-hide_banner", "-decoders"])
            .output();
        let dxv_decoder = dec_out
            .map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains(" dxv "))
            .unwrap_or(false);
        let ffprobe_ok = Command::new("ffprobe")
            .arg("-version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout);
                VideoCapabilities {
                    ffmpeg_available: true,
                    ffprobe_available: ffprobe_ok,
                    dxv3_native: true,
                    dxv_decoder,
                    h264_videotoolbox: s.contains("h264_videotoolbox"),
                    hevc_videotoolbox: s.contains("hevc_videotoolbox"),
                    prores_videotoolbox: s.contains("prores_videotoolbox"),
                    prores_ks: s.contains("prores_ks"),
                    libx264: s.contains("libx264"),
                    libx265: s.contains("libx265"),
                    libvpx_vp9: s.contains("libvpx-vp9"),
                    libsvtav1: s.contains("libsvtav1"),
                    libaom_av1: s.contains("libaom-av1"),
                }
            }
            _ => VideoCapabilities {
                ffmpeg_available: false,
                ffprobe_available: ffprobe_ok,
                dxv3_native: true,
                dxv_decoder,
                h264_videotoolbox: false,
                hevc_videotoolbox: false,
                prores_videotoolbox: false,
                prores_ks: false,
                libx264: false,
                libx265: false,
                libvpx_vp9: false,
                libsvtav1: false,
                libaom_av1: false,
            },
        }
    })
}

#[derive(Debug, Clone)]
pub struct VideoEncodeConfig {
    pub format: String,       // "mov" | "mp4" | "webm" | "png_seq" | "exr_seq" | "png" | "exr" | "gif"
    pub codec: String,        // "prores_422" | "prores_4444" | "prores_4444_xq" | "h264" | "h265" | "vp9" | "av1"
    pub fps: f64,             // 24, 25, 30, 50, 60, custom
    pub transparent: bool,
    pub bitrate_mbps: f64,    // target Mbps (e.g. 25.0)
    pub bitrate_mode: String, // "vbr" | "cbr"
    pub crf: u32,             // 0..51 (lower = higher quality, default 18)
    pub bit_depth: u8,        // 8 | 10 | 12
    pub hw_accel: bool,       // prefer Apple Silicon VideoToolbox when compatible
    pub loop_count: usize,    // 1 = single cycle, >1 = repeat seamless loop cleanly
    pub audio_path: Option<String>,
    pub bg_hex: String,       // background color for opaque MP4 compositing (default "#111216")
}

impl Default for VideoEncodeConfig {
    fn default() -> Self {
        Self {
            format: "mp4".to_string(),
            codec: "h264".to_string(),
            fps: 30.0,
            transparent: false,
            bitrate_mbps: 24.0,
            bitrate_mode: "vbr".to_string(),
            crf: 18,
            bit_depth: 8,
            hw_accel: true,
            loop_count: 1,
            audio_path: None,
            bg_hex: "#111216".to_string(),
        }
    }
}

impl VideoEncodeConfig {
    pub fn from_json(j: &Json) -> Self {
        let mut c = Self::default();
        if let Some(f) = j.get("format").and_then(|v| v.as_str()) {
            c.format = f.to_lowercase();
        }
        if let Some(cd) = j.get("codec").and_then(|v| v.as_str()) {
            c.codec = cd.to_lowercase();
        } else {
            // Pick optimal default codec for chosen container
            c.codec = match c.format.as_str() {
                "dxv" | "dxv3" => {
                    c.format = "dxv".to_string();
                    if j.get("transparent").and_then(|v| v.as_bool()).unwrap_or(true) {
                        "dxv_hq_alpha".to_string()
                    } else {
                        "dxv_hq".to_string()
                    }
                }
                "mov" => {
                    if j.get("transparent").and_then(|v| v.as_bool()).unwrap_or(false) {
                        "prores_4444".to_string()
                    } else {
                        "prores_422".to_string()
                    }
                }
                "webm" => "vp9".to_string(),
                _ => "h264".to_string(),
            };
        }
        if c.format == "dxv3" {
            c.format = "dxv".to_string();
        }
        if let Some(f) = j.get("fps").and_then(|v| v.as_f64()) {
            c.fps = f.clamp(1.0, 240.0);
        }
        if let Some(tr) = j.get("transparent").and_then(|v| v.as_bool()) {
            c.transparent = tr;
        } else if c.is_dxv() {
            // Default transparent ON for DXV alpha codecs, OFF for opaque DXV codecs
            c.transparent = matches!(
                c.codec.as_str(),
                "dxv_hq_alpha" | "dxv3_hq_alpha" | "dxv_normal_alpha" | "dxv3_normal_alpha" | "dxt5" | "yg10"
            );
        }
        if let Some(b) = j.get("bitrate_mbps").or_else(|| j.get("bitrate")).and_then(|v| v.as_f64()) {
            c.bitrate_mbps = b.clamp(1.0, 800.0);
        }
        if let Some(bm) = j.get("bitrate_mode").and_then(|v| v.as_str()) {
            c.bitrate_mode = bm.to_lowercase();
        }
        if let Some(q) = j.get("crf").or_else(|| j.get("quality")).and_then(|v| v.as_u64()) {
            c.crf = (q as u32).clamp(0, 51);
        }
        if let Some(bd) = j.get("bit_depth").and_then(|v| v.as_u64()) {
            c.bit_depth = match bd {
                12 => 12,
                10 => 10,
                _ => 8,
            };
        }
        if let Some(hw) = j.get("hw_accel").and_then(|v| v.as_bool()) {
            c.hw_accel = hw;
        }
        if let Some(lc) = j.get("loop_count").or_else(|| j.get("loops")).and_then(|v| v.as_u64()) {
            c.loop_count = (lc as usize).clamp(1, 32);
        }
        if let Some(ap) = j.get("audio_path").or_else(|| j.get("audio")).and_then(|v| v.as_str()) {
            if !ap.trim().is_empty() {
                c.audio_path = Some(ap.trim().to_string());
            }
        }
        if let Some(bg) = j.get("bg_color").and_then(|v| v.as_str()) {
            if !bg.trim().is_empty() {
                c.bg_hex = bg.trim().to_string();
            }
        }
        c
    }

    pub fn is_dxv(&self) -> bool {
        matches!(self.format.as_str(), "dxv" | "dxv3")
            || self.codec.starts_with("dxv")
            || matches!(self.codec.as_str(), "dxt1" | "dxt5" | "ycg6" | "yg10")
    }

    pub fn file_extension(&self) -> &str {
        match self.format.as_str() {
            "dxv" | "dxv3" | "mov" => "mov",
            "webm" => "webm",
            "png_seq" | "png" => "png",
            "exr_seq" | "exr" => "exr",
            _ => "mp4",
        }
    }

    pub fn requires_straight_alpha(&self) -> bool {
        self.is_dxv() && self.supports_alpha()
    }

    pub fn is_video_container(&self) -> bool {
        matches!(self.format.as_str(), "mov" | "mp4" | "webm" | "dxv" | "dxv3")
    }

    pub fn supports_alpha(&self) -> bool {
        if self.is_dxv() {
            return !matches!(
                self.codec.as_str(),
                "dxv_normal" | "dxv3_normal" | "dxv_hq" | "dxv3_hq" | "dxt1" | "ycg6"
            );
        }
        match self.format.as_str() {
            "mov" => matches!(self.codec.as_str(), "prores_4444" | "prores_4444_xq"),
            "webm" => self.codec == "vp9",
            "png_seq" | "exr_seq" | "png" | "exr" => true,
            _ => false, // MP4/H.264 & H.265 treated as opaque-background output
        }
    }
}

#[derive(Debug, Clone)]
pub struct EncodeResult {
    pub output_path: String,
    pub encoder_used: String,
    pub pix_fmt: String,
    pub alpha_preserved: bool,
    pub file_bytes: u64,
    pub probe_info: Option<String>,
}

/// Encode a directory of sequential PNG frames (`frame_0000.png`, `frame_0001.png`, ...)
/// into MOV (ProRes 422 / 4444 / 4444 XQ), MP4 (H.264 / H.265 with M1 VideoToolbox + software fallback),
/// or WebM (VP9 with Alpha / SVT-AV1), with Rec.709 color tagging, optional seamless loop repeat,
/// and optional audio muxing.
pub fn encode_video_from_frames(
    frames_dir: &Path,
    out_path: &Path,
    cfg: &VideoEncodeConfig,
) -> Result<EncodeResult, String> {
    let caps = detect_video_capabilities();

    // Native pure-Rust Resolume DXV 3 (.mov / DXD3) path — full straight RGBA alpha, zero black background!
    if cfg.is_dxv() {
        let profile = crate::dxv::DxvProfile::from_codec_str(&cfg.codec, cfg.transparent);
        let dxv_cfg = crate::dxv::DxvEncodeConfig {
            profile,
            fps: cfg.fps,
            loop_count: cfg.loop_count,
            audio_path: cfg.audio_path.clone(),
        };
        let stats = crate::dxv::encode_dxv3_mov_from_png_dir(frames_dir, out_path, &dxv_cfg)?;
        let probe_info = if caps.ffprobe_available {
            Command::new("ffprobe")
                .args([
                    "-v", "error",
                    "-select_streams", "v:0",
                    "-show_entries", "stream=codec_name,codec_tag_string,pix_fmt,width,height,r_frame_rate,nb_frames",
                    "-of", "default=noprint_wrappers=1:nokey=0",
                    out_path.to_str().unwrap_or(""),
                ])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().replace('\n', " | "))
        } else {
            None
        };
        return Ok(EncodeResult {
            output_path: out_path.display().to_string(),
            encoder_used: profile.label().to_string(),
            pix_fmt: if profile.has_alpha() {
                "rgba (straight)".to_string()
            } else {
                "rgb (dxt1)".to_string()
            },
            alpha_preserved: profile.has_alpha(),
            file_bytes: stats.file_bytes,
            probe_info,
        });
    }

    if !caps.ffmpeg_available {
        return Err("ffmpeg not found on PATH (install with `brew install ffmpeg`)".into());
    }

    let pattern = frames_dir.join("frame_%04d.png");
    let preserve_alpha = cfg.transparent && cfg.supports_alpha();
    let fps_str = if (cfg.fps - cfg.fps.round()).abs() < 1e-3 {
        format!("{}", cfg.fps.round() as u32)
    } else {
        format!("{:.3}", cfg.fps)
    };
    let br_str = format!("{}M", cfg.bitrate_mbps.round().max(1.0) as u32);
    let maxrate_str = format!("{}M", (cfg.bitrate_mbps * 1.35).round().max(2.0) as u32);
    let bufsize_str = format!("{}M", (cfg.bitrate_mbps * 2.0).round().max(4.0) as u32);

    // Choose encoder + pixel format with automatic Apple Silicon VideoToolbox & software fallbacks
    let (encoder, pix_fmt, codec_args) = select_encoder_args(
        &cfg.format,
        &cfg.codec,
        preserve_alpha,
        cfg.hw_accel,
        cfg.bit_depth,
        cfg.crf,
        &cfg.bitrate_mode,
        &br_str,
        &maxrate_str,
        &bufsize_str,
        caps,
    )?;

    let run_once = |enc: &str, pfmt: &str, extra: &[String]| -> Result<(), String> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"]);

        // Seamless loop repeat via FFmpeg input stream_loop (avoids duplicating endpoint frames!)
        if cfg.loop_count > 1 {
            cmd.args(["-stream_loop", &(cfg.loop_count - 1).to_string()]);
        }
        cmd.args([
            "-framerate",
            &fps_str,
            "-i",
            pattern.to_str().unwrap_or(""),
        ]);

        let has_audio = cfg.audio_path.as_ref().map(|p| Path::new(p).exists()).unwrap_or(false);
        if has_audio {
            if let Some(ref ap) = cfg.audio_path {
                cmd.args(["-i", ap]);
            }
        }

        // For opaque formats (MP4, ProRes 422) receiving RGBA PNGs, ensure clean even dimensions
        // and no alpha artifacts; for alpha formats preserve full straight RGBA!
        if !preserve_alpha {
            let bg = cfg.bg_hex.trim_start_matches('#');
            let vf = format!(
                "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=rgba,split[fg][bgsrc];[bgsrc]drawbox=x=0:y=0:w=iw:h=ih:color=0x{}@1:t=fill[bg];[bg][fg]overlay=shortest=1:format=auto",
                if bg.len() == 6 { bg } else { "111216" }
            );
            cmd.args(["-vf", &vf]);
        } else if cfg.format == "webm" {
            cmd.args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]);
        }

        cmd.args(["-c:v", enc]);
        for a in extra {
            cmd.arg(a);
        }
        cmd.args(["-pix_fmt", pfmt]);

        // Rec.709 color management metadata
        cmd.args([
            "-colorspace", "bt709",
            "-color_primaries", "bt709",
            "-color_trc", "bt709",
        ]);

        if cfg.format == "mp4" || cfg.format == "mov" {
            cmd.args(["-movflags", "+faststart"]);
        }

        if has_audio {
            if cfg.format == "mov" {
                cmd.args(["-c:a", "pcm_s24le", "-shortest"]);
            } else if cfg.format == "webm" {
                cmd.args(["-c:a", "libopus", "-b:a", "192k", "-shortest"]);
            } else {
                cmd.args(["-c:a", "aac", "-b:a", "192k", "-shortest"]);
            }
        }

        cmd.arg(out_path.to_str().unwrap_or(""));
        let output = cmd.output().map_err(|e| format!("failed to launch ffmpeg: {}", e))?;
        if !output.status.success() {
            return Err(format!(
                "ffmpeg ({}) failed: {}",
                enc,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    };

    let mut used_enc = encoder.clone();
    let mut used_pfmt = pix_fmt.clone();

    if let Err(first_err) = run_once(&encoder, &pix_fmt, &codec_args) {
        // Automatic software fallback if VideoToolbox fails (e.g. >4K H.264 hardware limit on M1!)
        if encoder.contains("videotoolbox") {
            let (fb_enc, fb_pfmt, fb_args) = select_encoder_args(
                &cfg.format,
                &cfg.codec,
                preserve_alpha,
                false, // force software fallback
                cfg.bit_depth,
                cfg.crf,
                &cfg.bitrate_mode,
                &br_str,
                &maxrate_str,
                &bufsize_str,
                caps,
            )?;
            run_once(&fb_enc, &fb_pfmt, &fb_args)
                .map_err(|fb_err| format!("HW encode failed ({}); SW fallback also failed ({})", first_err, fb_err))?;
            used_enc = fb_enc;
            used_pfmt = fb_pfmt;
        } else {
            return Err(first_err);
        }
    }

    let file_bytes = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    let probe_info = if caps.ffprobe_available {
        Command::new("ffprobe")
            .args([
                "-v", "error",
                "-select_streams", "v:0",
                "-show_entries", "stream=codec_name,profile,pix_fmt,width,height,r_frame_rate,nb_frames",
                "-of", "default=noprint_wrappers=1:nokey=0",
                out_path.to_str().unwrap_or(""),
            ])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().replace('\n', " | "))
    } else {
        None
    };

    Ok(EncodeResult {
        output_path: out_path.display().to_string(),
        encoder_used: used_enc,
        pix_fmt: used_pfmt,
        alpha_preserved: preserve_alpha,
        file_bytes,
        probe_info,
    })
}

#[allow(clippy::too_many_arguments)]
fn select_encoder_args(
    format: &str,
    codec: &str,
    preserve_alpha: bool,
    hw_accel: bool,
    bit_depth: u8,
    crf: u32,
    bitrate_mode: &str,
    br_str: &str,
    maxrate_str: &str,
    bufsize_str: &str,
    caps: &VideoCapabilities,
) -> Result<(String, String, Vec<String>), String> {
    let s = |v: &str| v.to_string();
    match format {
        "mov" => match codec {
            "prores_4444_xq" | "prores4444xq" | "4444xq" => {
                if !caps.prores_ks {
                    return Err("prores_ks encoder not available in ffmpeg".into());
                }
                let pfmt = if preserve_alpha { "yuva444p12le" } else { "yuv444p12le" };
                Ok((
                    s("prores_ks"),
                    s(pfmt),
                    vec![s("-profile:v"), s("5"), s("-vendor"), s("apl0"), s("-bits_per_mb"), s("8000")],
                ))
            }
            "prores_4444" | "prores4444" | "4444" => {
                if preserve_alpha {
                    // prores_ks provides guaranteed 10-bit RGBA alpha (yuva444p10le) across macOS / AE / Resolve
                    if !caps.prores_ks {
                        return Err("prores_ks encoder required for ProRes 4444 alpha".into());
                    }
                    Ok((
                        s("prores_ks"),
                        s("yuva444p10le"),
                        vec![s("-profile:v"), s("4"), s("-vendor"), s("apl0"), s("-alpha_bits"), s("16")],
                    ))
                } else if hw_accel && caps.prores_videotoolbox {
                    Ok((
                        s("prores_videotoolbox"),
                        s("p416le"),
                        vec![s("-profile:v"), s("4444")],
                    ))
                } else {
                    Ok((
                        s("prores_ks"),
                        s("yuv444p10le"),
                        vec![s("-profile:v"), s("4"), s("-vendor"), s("apl0")],
                    ))
                }
            }
            _ => {
                // ProRes 422 / 422 HQ
                if hw_accel && caps.prores_videotoolbox {
                    Ok((
                        s("prores_videotoolbox"),
                        s("p210le"),
                        vec![s("-profile:v"), s("hq")],
                    ))
                } else if caps.prores_ks {
                    Ok((
                        s("prores_ks"),
                        s("yuv422p10le"),
                        vec![s("-profile:v"), s("3"), s("-vendor"), s("apl0")],
                    ))
                } else {
                    Err("no ProRes encoder available".into())
                }
            }
        },
        "webm" => match codec {
            "av1" | "svtav1" => {
                if caps.libsvtav1 {
                    let pfmt = if bit_depth >= 10 { "yuv420p10le" } else { "yuv420p" };
                    Ok((
                        s("libsvtav1"),
                        s(pfmt),
                        vec![s("-crf"), crf.clamp(12, 48).to_string(), s("-preset"), s("6")],
                    ))
                } else if caps.libaom_av1 {
                    Ok((
                        s("libaom-av1"),
                        s("yuv420p"),
                        vec![s("-crf"), crf.clamp(12, 48).to_string(), s("-b:v"), s("0")],
                    ))
                } else {
                    Err("no AV1 encoder (libsvtav1/libaom-av1) available".into())
                }
            }
            _ => {
                // VP9 (supports native alpha via yuva420p!)
                if !caps.libvpx_vp9 {
                    return Err("libvpx-vp9 encoder not available".into());
                }
                let pfmt = if preserve_alpha {
                    "yuva420p"
                } else if bit_depth >= 10 {
                    "yuv420p10le"
                } else {
                    "yuv420p"
                };
                let mut args = vec![
                    s("-b:v"),
                    if bitrate_mode == "cbr" { s(br_str) } else { s("0") },
                    s("-crf"),
                    crf.clamp(8, 45).to_string(),
                    s("-row-mt"),
                    s("1"),
                    s("-deadline"),
                    s("good"),
                    s("-cpu-used"),
                    s("2"),
                ];
                if preserve_alpha {
                    args.push(s("-auto-alt-ref"));
                    args.push(s("0"));
                }
                Ok((s("libvpx-vp9"), s(pfmt), args))
            }
        },
        _ => {
            // MP4 (H.264 / H.265 HEVC) — always opaque Rec.709
            match codec {
                "h265" | "hevc" | "x265" => {
                    if hw_accel && caps.hevc_videotoolbox {
                        let pfmt = if bit_depth >= 10 { "p010le" } else { "yuv420p" };
                        Ok((
                            s("hevc_videotoolbox"),
                            s(pfmt),
                            vec![s("-b:v"), s(br_str), s("-tag:v"), s("hvc1")],
                        ))
                    } else if caps.libx265 {
                        let pfmt = if bit_depth >= 10 { "yuv420p10le" } else { "yuv420p" };
                        let mut args = vec![s("-preset"), s("medium"), s("-tag:v"), s("hvc1")];
                        if bitrate_mode == "cbr" {
                            args.extend([s("-b:v"), s(br_str), s("-maxrate"), s(br_str), s("-bufsize"), s(bufsize_str)]);
                        } else {
                            args.extend([s("-crf"), crf.clamp(10, 40).to_string()]);
                        }
                        Ok((s("libx265"), s(pfmt), args))
                    } else {
                        Err("no H.265/HEVC encoder available".into())
                    }
                }
                _ => {
                    // H.264 (M1 VideoToolbox or libx264)
                    if hw_accel && caps.h264_videotoolbox {
                        Ok((
                            s("h264_videotoolbox"),
                            s("yuv420p"),
                            vec![s("-b:v"), s(br_str), s("-maxrate"), s(maxrate_str)],
                        ))
                    } else if caps.libx264 {
                        let mut args = vec![s("-preset"), s("medium")];
                        if bitrate_mode == "cbr" {
                            args.extend([s("-b:v"), s(br_str), s("-minrate"), s(br_str), s("-maxrate"), s(br_str), s("-bufsize"), s(bufsize_str)]);
                        } else {
                            args.extend([s("-crf"), crf.clamp(10, 40).to_string()]);
                        }
                        Ok((s("libx264"), s("yuv420p"), args))
                    } else {
                        Err("no H.264 encoder available".into())
                    }
                }
            }
        }
    }
}
