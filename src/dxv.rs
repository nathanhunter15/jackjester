use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DxvProfile {
    /// DXV 3 Normal Quality (`1TXD` / DXT1, opaque, fast bounding-box endpoint fit)
    Normal,
    /// DXV 3 Normal Quality with Alpha (`5TXD` / DXT5, full 8-bit straight RGBA)
    NormalAlpha,
    /// DXV 3 High Quality (`1TXD` / DXT1, opaque, PCA + iterative least-squares fit)
    HighQuality,
    /// DXV 3 High Quality with Alpha (`5TXD` / DXT5, full 8-bit straight RGBA, alpha-weighted PCA + least-squares fit)
    HighQualityAlpha,
}

impl DxvProfile {
    pub fn from_codec_str(s: &str, transparent_hint: bool) -> Self {
        match s.trim().to_lowercase().as_str() {
            "dxv_normal" | "dxv3_normal" | "normal" | "dxt1" => Self::Normal,
            "dxv_normal_alpha" | "dxv3_normal_alpha" | "normal_alpha" | "dxt5" => Self::NormalAlpha,
            "dxv_hq" | "dxv3_hq" | "hq" | "high_quality" | "ycg6" => Self::HighQuality,
            "dxv_hq_alpha" | "dxv3_hq_alpha" | "hq_alpha" | "high_quality_alpha" | "yg10" => Self::HighQualityAlpha,
            _ => {
                if transparent_hint {
                    Self::HighQualityAlpha
                } else {
                    Self::HighQuality
                }
            }
        }
    }

    pub fn has_alpha(self) -> bool {
        matches!(self, Self::NormalAlpha | Self::HighQualityAlpha)
    }

    pub fn is_hq(self) -> bool {
        matches!(self, Self::HighQuality | Self::HighQualityAlpha)
    }

    pub fn tag(self) -> &'static [u8; 4] {
        if self.has_alpha() {
            b"5TXD" // DXV 3 DXT5 (BC3) little-endian tag
        } else {
            b"1TXD" // DXV 3 DXT1 (BC1) little-endian tag
        }
    }

    pub fn bytes_per_block(self) -> usize {
        if self.has_alpha() { 16 } else { 8 }
    }

    pub fn depth_bits(self) -> u16 {
        if self.has_alpha() { 32 } else { 24 }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "dxv3_normal (DXD3/1TXD)",
            Self::NormalAlpha => "dxv3_normal_alpha (DXD3/5TXD)",
            Self::HighQuality => "dxv3_hq (DXD3/1TXD)",
            Self::HighQualityAlpha => "dxv3_hq_alpha (DXD3/5TXD)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DxvEncodeConfig {
    pub profile: DxvProfile,
    pub fps: f64,
    pub loop_count: usize,
    pub audio_path: Option<String>,
}

impl Default for DxvEncodeConfig {
    fn default() -> Self {
        Self {
            profile: DxvProfile::HighQualityAlpha,
            fps: 30.0,
            loop_count: 1,
            audio_path: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DxvEncodeStats {
    pub width: usize,
    pub height: usize,
    pub coded_width: usize,
    pub coded_height: usize,
    pub total_frames: usize,
    pub file_bytes: u64,
    pub profile: DxvProfile,
}

#[inline]
fn coded_dim(d: usize) -> usize {
    (d + 3) & !3
}

#[inline]
fn frame_packet_size(coded_w: usize, coded_h: usize, profile: DxvProfile) -> usize {
    12 + (coded_w / 4) * (coded_h / 4) * profile.bytes_per_block()
}

/// Convert straight RGB `Image` (or RGBA `Image` with `alpha: Some`) into tightly packed RGBA8 bytes.
fn image_to_rgba(img: &Image, force_opaque: bool) -> Vec<u8> {
    let n = img.width * img.height;
    let mut out = vec![0u8; n * 4];
    for i in 0..n {
        out[i * 4] = img.data[i * 3];
        out[i * 4 + 1] = img.data[i * 3 + 1];
        out[i * 4 + 2] = img.data[i * 3 + 2];
        out[i * 4 + 3] = if force_opaque {
            255
        } else {
            img.alpha.as_ref().map(|a| a[i]).unwrap_or(255)
        };
    }
    out
}

/// Encode a single straight-RGBA frame buffer (`w * h * 4` bytes) into a DXV 3 packet
/// (`12-byte header + raw 4x4 BC1/BC3 texture blocks`, multi-threaded across M1 cores).
pub fn encode_dxv3_frame(rgba: &[u8], w: usize, h: usize, profile: DxvProfile) -> Vec<u8> {
    let cw = coded_dim(w);
    let ch = coded_dim(h);
    let bx = cw / 4;
    let by = ch / 4;
    let bsz = profile.bytes_per_block();
    let payload_len = bx * by * bsz;
    let mut pkt = vec![0u8; 12 + payload_len];

    // 12-byte DXV 3 raw texture header (verified against Resolume DXD3 + FFmpeg dxv decoder)
    pkt[0..4].copy_from_slice(profile.tag());
    pkt[4] = 4; // version_major = DXV 3
    pkt[5] = 0; // version_minor = 0
    pkt[6] = 0x01; // raw GPU texture blocks (zero decoding artifact, instant GPU upload)
    pkt[7] = 0;
    pkt[8..12].copy_from_slice(&(payload_len as u32).to_le_bytes());

    let n_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(by.max(1))
        .max(1);
    let rows_per_thread = (by + n_threads - 1) / n_threads;
    let row_bytes = bx * bsz;
    let has_alpha = profile.has_alpha();
    let is_hq = profile.is_hq();

    let payload = &mut pkt[12..];
    std::thread::scope(|scope| {
        for (ti, chunk) in payload.chunks_mut(rows_per_thread * row_bytes).enumerate() {
            let y_blk_start = ti * rows_per_thread;
            let y_blk_count = chunk.len() / row_bytes;
            scope.spawn(move || {
                let mut block_rgba = [[0u8; 4]; 16];
                for local_by in 0..y_blk_count {
                    let gy = y_blk_start + local_by;
                    let py0 = gy * 4;
                    for gx in 0..bx {
                        let px0 = gx * 4;
                        for dy in 0..4 {
                            let sy = (py0 + dy).min(h - 1);
                            let y_oob = (py0 + dy) >= h;
                            for dx in 0..4 {
                                let sx = (px0 + dx).min(w - 1);
                                let x_oob = (px0 + dx) >= w;
                                let idx = (sy * w + sx) * 4;
                                if (x_oob || y_oob) && has_alpha {
                                    // Pad non-multiple-of-4 edges with transparent pixels
                                    block_rgba[dy * 4 + dx] = [rgba[idx], rgba[idx + 1], rgba[idx + 2], 0];
                                } else {
                                    block_rgba[dy * 4 + dx] = [
                                        rgba[idx],
                                        rgba[idx + 1],
                                        rgba[idx + 2],
                                        if has_alpha { rgba[idx + 3] } else { 255 },
                                    ];
                                }
                            }
                        }
                        let off = local_by * row_bytes + gx * bsz;
                        if has_alpha {
                            encode_dxt5_block(&block_rgba, is_hq, &mut chunk[off..off + 16]);
                        } else {
                            encode_dxt1_block(&block_rgba, is_hq, &mut chunk[off..off + 8]);
                        }
                    }
                }
            });
        }
    });

    pkt
}

#[inline]
fn rgb8_to_565(r: f32, g: f32, b: f32) -> u16 {
    let r5 = ((r.clamp(0.0, 255.0) * (31.0 / 255.0)).round() as u16).min(31);
    let g6 = ((g.clamp(0.0, 255.0) * (63.0 / 255.0)).round() as u16).min(63);
    let b5 = ((b.clamp(0.0, 255.0) * (31.0 / 255.0)).round() as u16).min(31);
    (r5 << 11) | (g6 << 5) | b5
}

#[inline]
fn rgb565_to_rgb8(c: u16) -> [f32; 3] {
    let r5 = ((c >> 11) & 31) as u8;
    let g6 = ((c >> 5) & 63) as u8;
    let b5 = (c & 31) as u8;
    [
        ((r5 << 3) | (r5 >> 2)) as f32,
        ((g6 << 2) | (g6 >> 4)) as f32,
        ((b5 << 3) | (b5 >> 2)) as f32,
    ]
}

/// Alpha-aware DXT5/BC3 block compressor:
/// 1) Encodes 8-bit alpha with optimal 8-level smooth OR 6-level+0/255 BC4 block.
/// 2) Fits RGB endpoints **exclusively** over pixels with `alpha > 0` (alpha-weighted),
///    so fully transparent `(0, 0, 0, 0)` pixels never create black edge halos!
fn encode_dxt5_block(px: &[[u8; 4]; 16], hq: bool, out: &mut [u8]) {
    let mut alphas = [0u8; 16];
    for i in 0..16 {
        alphas[i] = px[i][3];
    }
    encode_bc4_alpha_block(&alphas, &mut out[0..8]);
    encode_color_block_weighted(px, true, hq, &mut out[8..16]);
}

/// Opaque DXT1/BC1 block compressor (4-color mode guaranteed with `c0 > c1`).
fn encode_dxt1_block(px: &[[u8; 4]; 16], hq: bool, out: &mut [u8]) {
    encode_color_block_weighted(px, false, hq, &mut out[0..8]);
}

/// Dual-mode BC4 alpha block compressor: evaluates both 8-level interpolated mode (`a0 > a1`)
/// and 6-level + exact 0/255 mode (`a0 <= a1`), picking the lower squared error.
fn encode_bc4_alpha_block(a: &[u8; 16], out: &mut [u8]) {
    let mut mn = 255u8;
    let mut mx = 0u8;
    let mut mn_inner = 255u8;
    let mut mx_inner = 0u8;
    let mut has_inner = false;

    for &v in a {
        mn = mn.min(v);
        mx = mx.max(v);
        if v > 0 && v < 255 {
            mn_inner = mn_inner.min(v);
            mx_inner = mx_inner.max(v);
            has_inner = true;
        }
    }

    if mn == mx {
        // Uniform alpha block (common on solid interiors & empty backgrounds)
        out[0] = mx;
        out[1] = mn;
        out[2..8].fill(0);
        return;
    }

    // Mode A: 8-level smooth interpolation (a0 > a1)
    let (err_a, idx_a) = eval_bc4_mode8(mx, mn, a);

    // Mode B: 6-level interpolation + exact 0 and 255 (a0 <= a1)
    let (a0_b, a1_b) = if has_inner {
        (mn_inner, mx_inner)
    } else {
        (mn, mx)
    };
    let (err_b, idx_b) = if a0_b <= a1_b {
        eval_bc4_mode6(a0_b, a1_b, a)
    } else {
        (u64::MAX, [0u8; 16])
    };

    let (best0, best1, best_idx) = if err_b < err_a {
        (a0_b, a1_b, idx_b)
    } else {
        (mx, mn, idx_a)
    };

    out[0] = best0;
    out[1] = best1;
    let mut bits = 0u64;
    for i in 0..16 {
        bits |= (best_idx[i] as u64 & 7) << (i * 3);
    }
    let bytes = bits.to_le_bytes();
    out[2..8].copy_from_slice(&bytes[0..6]);
}

fn eval_bc4_mode8(a0: u8, a1: u8, a: &[u8; 16]) -> (u64, [u8; 16]) {
    let p = [
        a0,
        a1,
        ((6 * a0 as u32 + 1 * a1 as u32 + 3) / 7) as u8,
        ((5 * a0 as u32 + 2 * a1 as u32 + 3) / 7) as u8,
        ((4 * a0 as u32 + 3 * a1 as u32 + 3) / 7) as u8,
        ((3 * a0 as u32 + 4 * a1 as u32 + 3) / 7) as u8,
        ((2 * a0 as u32 + 5 * a1 as u32 + 3) / 7) as u8,
        ((1 * a0 as u32 + 6 * a1 as u32 + 3) / 7) as u8,
    ];
    let mut err = 0u64;
    let mut idxs = [0u8; 16];
    for i in 0..16 {
        let v = a[i] as i32;
        let mut best_k = 0u8;
        let mut best_d = i32::MAX;
        for (k, &pv) in p.iter().enumerate() {
            let d = (v - pv as i32).abs();
            if d < best_d {
                best_d = d;
                best_k = k as u8;
            }
        }
        idxs[i] = best_k;
        err += (best_d as u64) * (best_d as u64);
    }
    (err, idxs)
}

fn eval_bc4_mode6(a0: u8, a1: u8, a: &[u8; 16]) -> (u64, [u8; 16]) {
    let p = [
        a0,
        a1,
        ((4 * a0 as u32 + 1 * a1 as u32 + 2) / 5) as u8,
        ((3 * a0 as u32 + 2 * a1 as u32 + 2) / 5) as u8,
        ((2 * a0 as u32 + 3 * a1 as u32 + 2) / 5) as u8,
        ((1 * a0 as u32 + 4 * a1 as u32 + 2) / 5) as u8,
        0u8,
        255u8,
    ];
    let mut err = 0u64;
    let mut idxs = [0u8; 16];
    for i in 0..16 {
        let v = a[i] as i32;
        let mut best_k = 0u8;
        let mut best_d = i32::MAX;
        for (k, &pv) in p.iter().enumerate() {
            let d = (v - pv as i32).abs();
            if d < best_d {
                best_d = d;
                best_k = k as u8;
            }
        }
        idxs[i] = best_k;
        err += (best_d as u64) * (best_d as u64);
    }
    (err, idxs)
}

/// Alpha-aware DXT color block compressor.
/// When `alpha_aware` is true, **fully transparent pixels (`a == 0`) are ignored** when
/// computing RGB endpoints so background `(0, 0, 0, 0)` never bleeds dark halos onto edges!
fn encode_color_block_weighted(px: &[[u8; 4]; 16], alpha_aware: bool, hq: bool, out: &mut [u8]) {
    let mut w_sum = 0.0f32;
    let mut active_count = 0usize;
    let mut weights = [0.0f32; 16];
    let mut mn = [255.0f32; 3];
    let mut mx = [0.0f32; 3];
    let mut mean = [0.0f32; 3];

    for i in 0..16 {
        let a = px[i][3];
        let w = if alpha_aware {
            if a == 0 {
                0.0
            } else {
                (a as f32 / 255.0).max(0.15)
            }
        } else {
            1.0
        };
        weights[i] = w;
        if w > 0.0 {
            active_count += 1;
            w_sum += w;
            for c in 0..3 {
                let v = px[i][c] as f32;
                mn[c] = mn[c].min(v);
                mx[c] = mx[c].max(v);
                mean[c] += v * w;
            }
        }
    }

    if active_count == 0 {
        // Fully transparent block: emit clean zeros (alpha block already encodes 0 everywhere).
        out[0..8].fill(0);
        return;
    }

    for c in 0..3 {
        mean[c] /= w_sum;
    }

    // Uniform color block (all visible pixels identical)
    if (mx[0] - mn[0]) < 0.5 && (mx[1] - mn[1]) < 0.5 && (mx[2] - mn[2]) < 0.5 {
        let c0 = rgb8_to_565(mean[0], mean[1], mean[2]);
        out[0..2].copy_from_slice(&c0.to_le_bytes());
        out[2..4].copy_from_slice(&c0.to_le_bytes());
        out[4..8].fill(0);
        return;
    }

    let (mut e0, mut e1) = if hq {
        // Weighted covariance PCA principal axis (power iteration)
        let mut cov = [[0.0f32; 3]; 3];
        for i in 0..16 {
            let w = weights[i];
            if w <= 0.0 { continue; }
            let d = [
                px[i][0] as f32 - mean[0],
                px[i][1] as f32 - mean[1],
                px[i][2] as f32 - mean[2],
            ];
            for r in 0..3 {
                for c in 0..3 {
                    cov[r][c] += w * d[r] * d[c];
                }
            }
        }
        // Start with bounding-box diagonal axis
        let mut axis = [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]];
        let alen = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt().max(1e-4);
        axis = [axis[0] / alen, axis[1] / alen, axis[2] / alen];
        for _ in 0..6 {
            let nx = cov[0][0] * axis[0] + cov[0][1] * axis[1] + cov[0][2] * axis[2];
            let ny = cov[1][0] * axis[0] + cov[1][1] * axis[1] + cov[1][2] * axis[2];
            let nz = cov[2][0] * axis[0] + cov[2][1] * axis[1] + cov[2][2] * axis[2];
            let nlen = (nx * nx + ny * ny + nz * nz).sqrt();
            if nlen > 1e-5 {
                axis = [nx / nlen, ny / nlen, nz / nlen];
            }
        }
        let mut min_p = f32::MAX;
        let mut max_p = f32::MIN;
        let mut p_min = mean;
        let mut p_max = mean;
        for i in 0..16 {
            if weights[i] <= 0.0 { continue; }
            let d = [
                px[i][0] as f32 - mean[0],
                px[i][1] as f32 - mean[1],
                px[i][2] as f32 - mean[2],
            ];
            let proj = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
            if proj < min_p {
                min_p = proj;
                p_min = [px[i][0] as f32, px[i][1] as f32, px[i][2] as f32];
            }
            if proj > max_p {
                max_p = proj;
                p_max = [px[i][0] as f32, px[i][1] as f32, px[i][2] as f32];
            }
        }
        (p_max, p_min)
    } else {
        // Fast Normal mode: inset bounding box
        let inset = [(mx[0] - mn[0]) / 16.0, (mx[1] - mn[1]) / 16.0, (mx[2] - mn[2]) / 16.0];
        (
            [mx[0] - inset[0], mx[1] - inset[1], mx[2] - inset[2]],
            [mn[0] + inset[0], mn[1] + inset[1], mn[2] + inset[2]],
        )
    };

    // 2-pass weighted least-squares endpoint refinement in HQ mode
    if hq && active_count >= 2 {
        let idx_to_t = [0.0f32, 1.0, 1.0 / 3.0, 2.0 / 3.0];
        for _ in 0..2 {
            let p0 = rgb565_to_rgb8(rgb8_to_565(e0[0], e0[1], e0[2]));
            let p1 = rgb565_to_rgb8(rgb8_to_565(e1[0], e1[1], e1[2]));
            let pal = [
                p0,
                p1,
                [(2.0 * p0[0] + p1[0]) / 3.0, (2.0 * p0[1] + p1[1]) / 3.0, (2.0 * p0[2] + p1[2]) / 3.0],
                [(p0[0] + 2.0 * p1[0]) / 3.0, (p0[1] + 2.0 * p1[1]) / 3.0, (p0[2] + 2.0 * p1[2]) / 3.0],
            ];
            let mut aa = 0.0f32;
            let mut ab = 0.0f32;
            let mut bb = 0.0f32;
            let mut ax = [0.0f32; 3];
            let mut bx = [0.0f32; 3];
            for i in 0..16 {
                let w = weights[i];
                if w <= 0.0 { continue; }
                let best_k = nearest_color_idx(px[i], &pal);
                let t = idx_to_t[best_k];
                let s = 1.0 - t;
                aa += w * s * s;
                ab += w * s * t;
                bb += w * t * t;
                for c in 0..3 {
                    let v = px[i][c] as f32;
                    ax[c] += w * s * v;
                    bx[c] += w * t * v;
                }
            }
            let det = aa * bb - ab * ab;
            if det.abs() > 1e-4 {
                for c in 0..3 {
                    e0[c] = ((bb * ax[c] - ab * bx[c]) / det).clamp(0.0, 255.0);
                    e1[c] = ((aa * bx[c] - ab * ax[c]) / det).clamp(0.0, 255.0);
                }
            }
        }
    }

    let mut c0 = rgb8_to_565(e0[0], e0[1], e0[2]);
    let mut c1 = rgb8_to_565(e1[0], e1[1], e1[2]);
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    if c0 == c1 {
        // Ensure 4-color mode when not uniform (DXT1 treats c0 <= c1 as 3-color + transparent)
        if c0 < 0xFFFF {
            c0 += 1;
        } else if c1 > 0 {
            c1 -= 1;
        }
    }

    let p0 = rgb565_to_rgb8(c0);
    let p1 = rgb565_to_rgb8(c1);
    let pal = [
        p0,
        p1,
        [(2.0 * p0[0] + p1[0]) / 3.0, (2.0 * p0[1] + p1[1]) / 3.0, (2.0 * p0[2] + p1[2]) / 3.0],
        [(p0[0] + 2.0 * p1[0]) / 3.0, (p0[1] + 2.0 * p1[1]) / 3.0, (p0[2] + 2.0 * p1[2]) / 3.0],
    ];

    let mut bits = 0u32;
    for i in 0..16 {
        let idx = if alpha_aware && px[i][3] == 0 {
            0u32 // color value irrelevant where alpha == 0
        } else {
            nearest_color_idx(px[i], &pal) as u32
        };
        bits |= idx << (i * 2);
    }

    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    out[4..8].copy_from_slice(&bits.to_le_bytes());
}

#[inline]
fn nearest_color_idx(p: [u8; 4], pal: &[[f32; 3]; 4]) -> usize {
    let r = p[0] as f32;
    let g = p[1] as f32;
    let b = p[2] as f32;
    let mut best_k = 0usize;
    let mut best_d = f32::MAX;
    for k in 0..4 {
        let dr = r - pal[k][0];
        let dg = g - pal[k][1];
        let db = b - pal[k][2];
        // Slight green perceptual weighting (matches human sensitivity & Resolume GPU output)
        let d = dr * dr * 0.299 + dg * dg * 0.587 + db * db * 0.114;
        if d < best_d {
            best_d = d;
            best_k = k;
        }
    }
    best_k
}

// ==================== QUICKTIME .MOV (DXD3) MUXER ====================

fn qt_atom(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 8);
    out.extend_from_slice(&((payload.len() as u32) + 8).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    out
}

fn build_dxv3_moov(
    display_w: usize,
    display_h: usize,
    fps: f64,
    frame_count: usize,
    pkt_size: usize,
    profile: DxvProfile,
    data_offset: u64,
) -> Vec<u8> {
    let timescale = (fps.max(1.0) * 1000.0).round() as u32;
    let sample_dur = 1000u32;
    let total_dur = (frame_count as u64 * sample_dur as u64).min(u32::MAX as u64) as u32;
    let mvhd_timescale = 1000u32;
    let mvhd_dur = ((frame_count as f64 / fps.max(1.0)) * mvhd_timescale as f64).round() as u32;

    // mvhd
    let mut mvhd_p = Vec::with_capacity(100);
    mvhd_p.extend_from_slice(&0u32.to_be_bytes()); // version + flags
    mvhd_p.extend_from_slice(&0u32.to_be_bytes()); // creation
    mvhd_p.extend_from_slice(&0u32.to_be_bytes()); // mod
    mvhd_p.extend_from_slice(&mvhd_timescale.to_be_bytes());
    mvhd_p.extend_from_slice(&mvhd_dur.to_be_bytes());
    mvhd_p.extend_from_slice(&0x0001_0000u32.to_be_bytes()); // rate 1.0
    mvhd_p.extend_from_slice(&0x0100u16.to_be_bytes()); // volume 1.0
    mvhd_p.extend_from_slice(&[0u8; 10]); // reserved
    for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        mvhd_p.extend_from_slice(&v.to_be_bytes());
    }
    mvhd_p.extend_from_slice(&[0u8; 24]); // pre_defined
    mvhd_p.extend_from_slice(&2u32.to_be_bytes()); // next_track_ID
    let mvhd = qt_atom(b"mvhd", &mvhd_p);

    // tkhd
    let mut tkhd_p = Vec::with_capacity(84);
    tkhd_p.extend_from_slice(&0x0000_000Fu32.to_be_bytes()); // enabled | in_movie | in_preview | in_poster
    tkhd_p.extend_from_slice(&0u32.to_be_bytes()); // creation
    tkhd_p.extend_from_slice(&0u32.to_be_bytes()); // mod
    tkhd_p.extend_from_slice(&1u32.to_be_bytes()); // track_ID
    tkhd_p.extend_from_slice(&0u32.to_be_bytes()); // reserved
    tkhd_p.extend_from_slice(&mvhd_dur.to_be_bytes());
    tkhd_p.extend_from_slice(&[0u8; 8]); // reserved
    tkhd_p.extend_from_slice(&[0u8; 8]); // layer, alt_group, volume, reserved
    for v in [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000] {
        tkhd_p.extend_from_slice(&v.to_be_bytes());
    }
    tkhd_p.extend_from_slice(&((display_w as u32) << 16).to_be_bytes());
    tkhd_p.extend_from_slice(&((display_h as u32) << 16).to_be_bytes());
    let tkhd = qt_atom(b"tkhd", &tkhd_p);

    // mdhd
    let mut mdhd_p = Vec::with_capacity(24);
    mdhd_p.extend_from_slice(&0u32.to_be_bytes());
    mdhd_p.extend_from_slice(&0u32.to_be_bytes());
    mdhd_p.extend_from_slice(&0u32.to_be_bytes());
    mdhd_p.extend_from_slice(&timescale.to_be_bytes());
    mdhd_p.extend_from_slice(&total_dur.to_be_bytes());
    mdhd_p.extend_from_slice(&0u16.to_be_bytes()); // language
    mdhd_p.extend_from_slice(&0u16.to_be_bytes()); // quality
    let mdhd = qt_atom(b"mdhd", &mdhd_p);

    // hdlr
    let mut hdlr_p = Vec::with_capacity(37);
    hdlr_p.extend_from_slice(&0u32.to_be_bytes());
    hdlr_p.extend_from_slice(b"mhlrvide");
    hdlr_p.extend_from_slice(&[0u8; 12]);
    hdlr_p.push(12);
    hdlr_p.extend_from_slice(b"VideoHandler");
    let hdlr = qt_atom(b"hdlr", &hdlr_p);

    // vmhd
    let mut vmhd_p = Vec::with_capacity(12);
    vmhd_p.extend_from_slice(&1u32.to_be_bytes());
    vmhd_p.extend_from_slice(&[0u8; 8]);
    let vmhd = qt_atom(b"vmhd", &vmhd_p);

    // dinf / dref
    let alis = qt_atom(b"alis", &1u32.to_be_bytes());
    let mut dref_p = Vec::with_capacity(8 + alis.len());
    dref_p.extend_from_slice(&0u32.to_be_bytes());
    dref_p.extend_from_slice(&1u32.to_be_bytes());
    dref_p.extend_from_slice(&alis);
    let dinf = qt_atom(b"dinf", &qt_atom(b"dref", &dref_p));

    // colr (Rec.709 nclc)
    let mut colr_p = Vec::with_capacity(10);
    colr_p.extend_from_slice(b"nclc");
    colr_p.extend_from_slice(&1u16.to_be_bytes()); // BT.709 primaries
    colr_p.extend_from_slice(&1u16.to_be_bytes()); // BT.709 transfer
    colr_p.extend_from_slice(&1u16.to_be_bytes()); // BT.709 matrix
    let colr = qt_atom(b"colr", &colr_p);

    // DXD3 video sample entry (matches Resolume Arena's native DXV 3 QuickTime sample description)
    let mut dxd3_p = Vec::with_capacity(78 + colr.len());
    dxd3_p.extend_from_slice(&[0u8; 6]); // reserved
    dxd3_p.extend_from_slice(&1u16.to_be_bytes()); // data_reference_index
    dxd3_p.extend_from_slice(&0u16.to_be_bytes()); // version
    dxd3_p.extend_from_slice(&0u16.to_be_bytes()); // revision
    dxd3_p.extend_from_slice(b"RESO"); // vendor = Resolume
    dxd3_p.extend_from_slice(&0u32.to_be_bytes()); // temporal_quality
    dxd3_p.extend_from_slice(&0u32.to_be_bytes()); // spatial_quality
    dxd3_p.extend_from_slice(&(display_w as u16).to_be_bytes());
    dxd3_p.extend_from_slice(&(display_h as u16).to_be_bytes());
    dxd3_p.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72 dpi X
    dxd3_p.extend_from_slice(&0x0048_0000u32.to_be_bytes()); // 72 dpi Y
    dxd3_p.extend_from_slice(&0u32.to_be_bytes()); // data_size
    dxd3_p.extend_from_slice(&1u16.to_be_bytes()); // frame_count
    dxd3_p.push(4);
    dxd3_p.extend_from_slice(b"DXV3");
    dxd3_p.extend_from_slice(&[0u8; 27]); // pad compressorname to 32 bytes
    dxd3_p.extend_from_slice(&profile.depth_bits().to_be_bytes()); // 32 = alpha, 24 = opaque
    dxd3_p.extend_from_slice(&(-1i16).to_be_bytes()); // default color table
    dxd3_p.extend_from_slice(&colr);
    let dxd3 = qt_atom(b"DXD3", &dxd3_p);

    let mut stsd_p = Vec::with_capacity(8 + dxd3.len());
    stsd_p.extend_from_slice(&0u32.to_be_bytes());
    stsd_p.extend_from_slice(&1u32.to_be_bytes());
    stsd_p.extend_from_slice(&dxd3);
    let stsd = qt_atom(b"stsd", &stsd_p);

    // stts (constant FPS)
    let mut stts_p = Vec::with_capacity(16);
    stts_p.extend_from_slice(&0u32.to_be_bytes());
    stts_p.extend_from_slice(&1u32.to_be_bytes());
    stts_p.extend_from_slice(&(frame_count as u32).to_be_bytes());
    stts_p.extend_from_slice(&sample_dur.to_be_bytes());
    let stts = qt_atom(b"stts", &stts_p);

    // stsc (1 sample per chunk)
    let mut stsc_p = Vec::with_capacity(20);
    stsc_p.extend_from_slice(&0u32.to_be_bytes());
    stsc_p.extend_from_slice(&1u32.to_be_bytes());
    stsc_p.extend_from_slice(&1u32.to_be_bytes());
    stsc_p.extend_from_slice(&1u32.to_be_bytes());
    stsc_p.extend_from_slice(&1u32.to_be_bytes());
    let stsc = qt_atom(b"stsc", &stsc_p);

    // stsz (constant sample size for raw DXV 3 blocks!)
    let mut stsz_p = Vec::with_capacity(12);
    stsz_p.extend_from_slice(&0u32.to_be_bytes());
    stsz_p.extend_from_slice(&(pkt_size as u32).to_be_bytes());
    stsz_p.extend_from_slice(&(frame_count as u32).to_be_bytes());
    let stsz = qt_atom(b"stsz", &stsz_p);

    // stss (every frame is an intra keyframe — essential for Resolume VJ scrubbing!)
    let mut stss_p = Vec::with_capacity(8 + frame_count * 4);
    stss_p.extend_from_slice(&0u32.to_be_bytes());
    stss_p.extend_from_slice(&(frame_count as u32).to_be_bytes());
    for i in 1..=frame_count {
        stss_p.extend_from_slice(&(i as u32).to_be_bytes());
    }
    let stss = qt_atom(b"stss", &stss_p);

    // co64 (64-bit chunk offsets — handles >4 GiB 4K/8K DXV 3 renders cleanly!)
    let mut co64_p = Vec::with_capacity(8 + frame_count * 8);
    co64_p.extend_from_slice(&0u32.to_be_bytes());
    co64_p.extend_from_slice(&(frame_count as u32).to_be_bytes());
    for i in 0..frame_count {
        let off = data_offset + (i as u64) * (pkt_size as u64);
        co64_p.extend_from_slice(&off.to_be_bytes());
    }
    let co64 = qt_atom(b"co64", &co64_p);

    let mut stbl_p = Vec::new();
    stbl_p.extend_from_slice(&stsd);
    stbl_p.extend_from_slice(&stts);
    stbl_p.extend_from_slice(&stsc);
    stbl_p.extend_from_slice(&stsz);
    stbl_p.extend_from_slice(&stss);
    stbl_p.extend_from_slice(&co64);
    let stbl = qt_atom(b"stbl", &stbl_p);

    let mut minf_p = Vec::new();
    minf_p.extend_from_slice(&vmhd);
    minf_p.extend_from_slice(&dinf);
    minf_p.extend_from_slice(&stbl);
    let minf = qt_atom(b"minf", &minf_p);

    let mut mdia_p = Vec::new();
    mdia_p.extend_from_slice(&mdhd);
    mdia_p.extend_from_slice(&hdlr);
    mdia_p.extend_from_slice(&minf);
    let mdia = qt_atom(b"mdia", &mdia_p);

    let mut trak_p = Vec::new();
    trak_p.extend_from_slice(&tkhd);
    trak_p.extend_from_slice(&mdia);
    let trak = qt_atom(b"trak", &trak_p);

    let mut moov_p = Vec::new();
    moov_p.extend_from_slice(&mvhd);
    moov_p.extend_from_slice(&trak);
    qt_atom(b"moov", &moov_p)
}

fn build_ftyp() -> Vec<u8> {
    let mut p = Vec::with_capacity(12);
    p.extend_from_slice(b"qt  ");
    p.extend_from_slice(&512u32.to_be_bytes());
    p.extend_from_slice(b"qt  ");
    qt_atom(b"ftyp", &p)
}

fn write_dxv3_mov_streaming<F>(
    display_w: usize,
    display_h: usize,
    base_frame_count: usize,
    out_path: &Path,
    cfg: &DxvEncodeConfig,
    mut load_rgba: F,
) -> Result<DxvEncodeStats, String>
where
    F: FnMut(usize) -> Result<Vec<u8>, String>,
{
    if base_frame_count == 0 {
        return Err("cannot encode DXV 3 movie with 0 frames".into());
    }
    if display_w == 0 || display_h == 0 {
        return Err("invalid DXV 3 frame dimensions".into());
    }

    let loops = cfg.loop_count.max(1);
    let total_frames = base_frame_count * loops;
    let cw = coded_dim(display_w);
    let ch = coded_dim(display_h);
    let pkt_size = frame_packet_size(cw, ch, cfg.profile);
    let total_payload = (total_frames as u64) * (pkt_size as u64);
    let use_64bit_mdat = total_payload + 8 > u32::MAX as u64;
    let mdat_hdr_size = if use_64bit_mdat { 16u64 } else { 8u64 };

    let ftyp = build_ftyp();
    let moov_probe = build_dxv3_moov(display_w, display_h, cfg.fps, total_frames, pkt_size, cfg.profile, 0);
    let data_offset = (ftyp.len() as u64) + (moov_probe.len() as u64) + mdat_hdr_size;
    let moov = build_dxv3_moov(
        display_w,
        display_h,
        cfg.fps,
        total_frames,
        pkt_size,
        cfg.profile,
        data_offset,
    );
    debug_assert_eq!(moov.len(), moov_probe.len());

    let has_audio = cfg
        .audio_path
        .as_ref()
        .map(|p| Path::new(p).exists())
        .unwrap_or(false);
    let target_video_path: PathBuf = if has_audio {
        out_path.with_extension("dxv_tmp.mov")
    } else {
        out_path.to_path_buf()
    };

    if let Some(parent) = target_video_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }

    {
        let file = File::create(&target_video_path)
            .map_err(|e| format!("failed to create {}: {}", target_video_path.display(), e))?;
        let mut w = BufWriter::with_capacity(4 * 1024 * 1024, file);
        w.write_all(&ftyp).map_err(|e| e.to_string())?;
        w.write_all(&moov).map_err(|e| e.to_string())?;
        if use_64bit_mdat {
            w.write_all(&1u32.to_be_bytes()).map_err(|e| e.to_string())?;
            w.write_all(b"mdat").map_err(|e| e.to_string())?;
            w.write_all(&(total_payload + 16).to_be_bytes()).map_err(|e| e.to_string())?;
        } else {
            w.write_all(&((total_payload + 8) as u32).to_be_bytes()).map_err(|e| e.to_string())?;
            w.write_all(b"mdat").map_err(|e| e.to_string())?;
        }

        // Cache encoded packets only if repeating a small loop; otherwise stream O(1) RAM!
        let cache_loop = loops > 1 && total_payload <= 256 * 1024 * 1024;
        if cache_loop {
            let mut cached = Vec::with_capacity(base_frame_count);
            for i in 0..base_frame_count {
                let rgba = load_rgba(i)?;
                let pkt = encode_dxv3_frame(&rgba, display_w, display_h, cfg.profile);
                w.write_all(&pkt).map_err(|e| e.to_string())?;
                cached.push(pkt);
            }
            for _ in 1..loops {
                for pkt in &cached {
                    w.write_all(pkt).map_err(|e| e.to_string())?;
                }
            }
        } else {
            for _ in 0..loops {
                for i in 0..base_frame_count {
                    let rgba = load_rgba(i)?;
                    let pkt = encode_dxv3_frame(&rgba, display_w, display_h, cfg.profile);
                    w.write_all(&pkt).map_err(|e| e.to_string())?;
                }
            }
        }
        w.flush().map_err(|e| e.to_string())?;
    }

    if has_audio {
        let ap = cfg.audio_path.as_ref().unwrap();
        let status = Command::new("ffmpeg")
            .args([
                "-y",
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                target_video_path.to_str().unwrap_or(""),
                "-i",
                ap,
                "-c:v",
                "copy",
                "-c:a",
                "pcm_s24le",
                "-shortest",
                "-movflags",
                "+faststart",
                out_path.to_str().unwrap_or(""),
            ])
            .status();
        let _ = fs::remove_file(&target_video_path);
        match status {
            Ok(s) if s.success() => {}
            _ => return Err("failed to mux audio into DXV 3 MOV via ffmpeg".into()),
        }
    }

    let file_bytes = fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    Ok(DxvEncodeStats {
        width: display_w,
        height: display_h,
        coded_width: cw,
        coded_height: ch,
        total_frames,
        file_bytes,
        profile: cfg.profile,
    })
}

/// Encode in-memory straight-RGBA `Image` frames directly into a Resolume DXV 3 `.mov` (`DXD3`).
#[allow(dead_code)]
pub fn encode_dxv3_mov_from_images(
    frames: &[Image],
    out_path: &Path,
    cfg: &DxvEncodeConfig,
) -> Result<DxvEncodeStats, String> {
    if frames.is_empty() {
        return Err("no frames supplied for DXV 3 encoding".into());
    }
    let w = frames[0].width;
    let h = frames[0].height;
    let force_opaque = !cfg.profile.has_alpha();
    write_dxv3_mov_streaming(w, h, frames.len(), out_path, cfg, |idx| {
        Ok(image_to_rgba(&frames[idx], force_opaque))
    })
}

fn discover_frame_pngs(frames_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(frames_dir)
        .map_err(|e| format!("failed to read frames dir {}: {}", frames_dir.display(), e))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("png"))
                .unwrap_or(false)
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| !n.starts_with('.') && n.starts_with("frame_"))
                    .unwrap_or(false)
        })
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("no frame_*.png files found in {}", frames_dir.display()));
    }
    Ok(files)
}

fn probe_png_dims(png_path: &Path) -> Result<(usize, usize), String> {
    let data = fs::read(png_path).map_err(|e| format!("failed to read {}: {}", png_path.display(), e))?;
    if data.len() < 24 || &data[0..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(format!("invalid PNG header in {}", png_path.display()));
    }
    let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]) as usize;
    let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]) as usize;
    Ok((w, h))
}

fn decode_png_to_straight_rgba(png_path: &Path, expected_len: usize) -> Result<Vec<u8>, String> {
    let out = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            png_path.to_str().unwrap_or(""),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .output()
        .map_err(|e| format!("failed to decode PNG {} via ffmpeg: {}", png_path.display(), e))?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg PNG decode failed for {}: {}",
            png_path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if out.stdout.len() != expected_len {
        return Err(format!(
            "unexpected RGBA buffer size for {}: got {}, expected {}",
            png_path.display(),
            out.stdout.len(),
            expected_len
        ));
    }
    Ok(out.stdout)
}

/// Encode sequential `frame_0000.png`, `frame_0001.png`, ... into a Resolume DXV 3 `.mov` (`DXD3`),
/// preserving full straight RGBA transparency with alpha-aware anti-halo block compression.
pub fn encode_dxv3_mov_from_png_dir(
    frames_dir: &Path,
    out_path: &Path,
    cfg: &DxvEncodeConfig,
) -> Result<DxvEncodeStats, String> {
    let pngs = discover_frame_pngs(frames_dir)?;
    let (w, h) = probe_png_dims(&pngs[0])?;
    let expected = w * h * 4;
    write_dxv3_mov_streaming(w, h, pngs.len(), out_path, cfg, |idx| {
        decode_png_to_straight_rgba(&pngs[idx], expected)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_alpha_test_frame(shift: usize) -> Image {
        let (w, h) = (64usize, 64usize);
        let mut img = Image::new_rgba(w, h);
        let alpha = img.alpha.as_mut().unwrap();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                // Default: fully transparent background (0, 0, 0, 0)
                let mut r = 0u8;
                let mut g = 0u8;
                let mut b = 0u8;
                let mut a = 0u8;

                // Opaque cyan box with shifting X
                let x0 = 12 + shift * 2;
                if x >= x0 && x < x0 + 20 && y >= 12 && y < 32 {
                    r = 10;
                    g = 225;
                    b = 250;
                    a = 255;
                }
                // Semi-transparent anti-aliased edge strip directly adjacent to transparent (0,0,0,0)
                if x == x0 - 1 && y >= 12 && y < 32 {
                    r = 0;
                    g = 220;
                    b = 255;
                    a = 128;
                }
                // Opaque magenta block
                if x >= 36 && x < 54 && y >= 34 && y < 52 {
                    r = 240;
                    g = 40;
                    b = 200;
                    a = 255;
                }
                img.data[i * 3] = r;
                img.data[i * 3 + 1] = g;
                img.data[i * 3 + 2] = b;
                alpha[i] = a;
            }
        }
        img
    }

    #[test]
    fn dxv3_alpha_and_hq_roundtrip_verified_by_ffprobe_and_ffmpeg() {
        let frames: Vec<Image> = (0..4).map(make_alpha_test_frame).collect();
        let tmp_dir = std::env::temp_dir().join(format!("bobby_dxv3_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp_dir);

        let profiles = [
            (DxvProfile::Normal, "normal.mov"),
            (DxvProfile::NormalAlpha, "normal_alpha.mov"),
            (DxvProfile::HighQuality, "hq.mov"),
            (DxvProfile::HighQualityAlpha, "hq_alpha.mov"),
        ];

        for (prof, fname) in profiles {
            let out = tmp_dir.join(fname);
            let cfg = DxvEncodeConfig {
                profile: prof,
                fps: 30.0,
                loop_count: 1,
                audio_path: None,
            };
            let stats = encode_dxv3_mov_from_images(&frames, &out, &cfg).expect("dxv encode failed");
            assert_eq!(stats.width, 64);
            assert_eq!(stats.height, 64);
            assert_eq!(stats.total_frames, 4);

            // Verify metadata via ffprobe
            let probe = Command::new("ffprobe")
                .args([
                    "-v", "error",
                    "-select_streams", "v:0",
                    "-show_entries", "stream=codec_name,codec_tag_string,pix_fmt,width,height,nb_frames",
                    "-of", "csv=p=0",
                    out.to_str().unwrap(),
                ])
                .output()
                .expect("ffprobe missing");
            assert!(probe.status.success(), "ffprobe failed on {}", fname);
            let pstr = String::from_utf8_lossy(&probe.stdout);
            assert!(pstr.contains("dxv"), "expected dxv codec in {}", pstr);
            assert!(pstr.contains("DXD3"), "expected DXD3 tag in {}", pstr);
            assert!(pstr.contains("rgba"), "expected rgba pix_fmt in {}", pstr);
            assert!(pstr.contains(",64,64,"), "expected 64x64 dims in {}", pstr);
            assert!(pstr.trim().ends_with(",4"), "expected 4 frames in {}", pstr);

            // Decode raw RGBA pixels via ffmpeg
            let dec = Command::new("ffmpeg")
                .args([
                    "-v", "error",
                    "-i", out.to_str().unwrap(),
                    "-f", "rawvideo",
                    "-pix_fmt", "rgba",
                    "-",
                ])
                .output()
                .expect("ffmpeg decode failed");
            assert!(dec.status.success(), "ffmpeg decode failed for {}", fname);
            assert_eq!(dec.stdout.len(), 64 * 64 * 4 * 4);

            let px = |f: usize, x: usize, y: usize| -> [u8; 4] {
                let off = (f * 64 * 64 + y * 64 + x) * 4;
                [dec.stdout[off], dec.stdout[off + 1], dec.stdout[off + 2], dec.stdout[off + 3]]
            };

            // Opaque cyan interior & magenta interior
            let cyan = px(0, 20, 20);
            assert!(cyan[1] > 200 && cyan[2] > 220 && cyan[3] == 255, "bad cyan {:?} in {}", cyan, fname);
            let mag = px(0, 44, 44);
            assert!(mag[0] > 210 && mag[2] > 180 && mag[3] == 255, "bad magenta {:?} in {}", mag, fname);

            if prof.has_alpha() {
                // Transparent background pixel MUST decode with alpha == 0
                let bg = px(0, 2, 2);
                assert_eq!(bg[3], 0, "expected alpha==0 on transparent bg {:?} in {}", bg, fname);

                // Semi-transparent anti-aliased edge pixel (0, 220, 255, 128) MUST keep accurate alpha AND bright cyan RGB (zero black halo!)
                let edge = px(0, 11, 20);
                assert!(
                    (edge[3] as i32 - 128).abs() <= 6,
                    "expected semi-transparent edge alpha ~128, got {:?} in {}", edge, fname
                );
                assert!(
                    edge[1] > 180 && edge[2] > 200,
                    "dark halo detected on transparent edge {:?} in {}", edge, fname
                );
            }
        }

        // Verify seamless loop_count = 2 produces 8 frames where frame 0 matches frame 4
        let loop_out = tmp_dir.join("loop2_hq_alpha.mov");
        let loop_cfg = DxvEncodeConfig {
            profile: DxvProfile::HighQualityAlpha,
            fps: 30.0,
            loop_count: 2,
            audio_path: None,
        };
        let loop_stats = encode_dxv3_mov_from_images(&frames, &loop_out, &loop_cfg).expect("loop encode failed");
        assert_eq!(loop_stats.total_frames, 8);
        let dec = Command::new("ffmpeg")
            .args(["-v", "error", "-i", loop_out.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .output()
            .expect("ffmpeg loop decode failed");
        assert_eq!(dec.stdout.len(), 64 * 64 * 4 * 8);
        let fsz = 64 * 64 * 4;
        assert_eq!(&dec.stdout[0..fsz], &dec.stdout[4 * fsz..5 * fsz], "loop cycle frame 0 != frame 4");

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
