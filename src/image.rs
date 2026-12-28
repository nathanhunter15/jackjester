use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;

use crate::math::Vec3;
use crate::scene::HdriImage;

#[derive(Debug, Clone)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,       // RGB8 row-major
    pub alpha: Option<Vec<u8>>, // Optional A8 for transparent PNG output
}

impl Image {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; width * height * 3],
            alpha: None,
        }
    }

    pub fn new_rgba(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; width * height * 3],
            alpha: Some(vec![255u8; width * height]),
        }
    }

    pub fn save_ppm(&self, path: &Path) -> Result<(), String> {
        let mut f = File::create(path).map_err(|e| format!("failed to create {}: {}", path.display(), e))?;
        write!(f, "P6\n{} {}\n255\n", self.width, self.height).map_err(|e| e.to_string())?;
        f.write_all(&self.data).map_err(|e| e.to_string())
    }

    pub fn save_png(&self, path: &Path) -> Result<(), String> {
        let bytes = self.encode_png();
        std::fs::write(path, &bytes)
            .map_err(|e| format!("failed to write {}: {}", path.display(), e))
    }

    /// Pure-Rust PNG encoder with Sub row filter + fixed-Huffman LZ77 DEFLATE (RGB8 or RGBA8).
    pub fn encode_png(&self) -> Vec<u8> {
        let has_alpha = self.alpha.is_some();
        let bpp = if has_alpha { 4 } else { 3 };
        let row_bytes = self.width * bpp;
        let mut raw = Vec::with_capacity(self.height * (1 + row_bytes));
        let mut row_tmp = vec![0u8; row_bytes];

        for y in 0..self.height {
            raw.push(1u8); // Sub filter
            if let Some(ref alpha) = self.alpha {
                for x in 0..self.width {
                    let s = (y * self.width + x) * 3;
                    row_tmp[x * 4] = self.data[s];
                    row_tmp[x * 4 + 1] = self.data[s + 1];
                    row_tmp[x * 4 + 2] = self.data[s + 2];
                    row_tmp[x * 4 + 3] = alpha[y * self.width + x];
                }
            } else {
                let s = y * self.width * 3;
                row_tmp.copy_from_slice(&self.data[s..s + row_bytes]);
            }
            for x in 0..row_bytes {
                let left = if x >= bpp { row_tmp[x - bpp] } else { 0 };
                raw.push(row_tmp[x].wrapping_sub(left));
            }
        }

        let compressed = zlib_compress(&raw);

        let mut out = Vec::with_capacity(compressed.len() + 64);
        out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&(self.width as u32).to_be_bytes());
        ihdr.extend_from_slice(&(self.height as u32).to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(if has_alpha { 6 } else { 2 }); // 6=RGBA, 2=RGB
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        write_png_chunk(&mut out, b"IHDR", &ihdr);
        write_png_chunk(&mut out, b"IDAT", &compressed);
        write_png_chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xFFFF_FFFF, tag);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

pub fn crc32(data: &[u8]) -> u32 {
    !crc32_update(0xFFFF_FFFF, data)
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

struct BitWriter {
    out: Vec<u8>,
    buf: u64,
    bits: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, count: u32) {
        self.buf |= (val as u64) << self.bits;
        self.bits += count;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    #[inline]
    fn write_bits_rev(&mut self, val: u32, count: u32) {
        let mut rev = 0u32;
        for i in 0..count {
            if (val & (1 << i)) != 0 {
                rev |= 1 << (count - 1 - i);
            }
        }
        self.write_bits(rev, count);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

#[inline]
fn write_fixed_litlen(bw: &mut BitWriter, sym: u32) {
    if sym <= 143 {
        bw.write_bits_rev(0b0011_0000 + sym, 8);
    } else if sym <= 255 {
        bw.write_bits_rev(0b1_1001_0000 + (sym - 144), 9);
    } else if sym <= 279 {
        bw.write_bits_rev(sym - 256, 7);
    } else {
        bw.write_bits_rev(0b1100_0000 + (sym - 280), 8);
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Fast pure-Rust zlib compressor using fixed-Huffman DEFLATE + hash-table LZ77.
fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new();
    // Single final fixed-Huffman block: BFINAL=1, BTYPE=01
    bw.write_bits(1, 1);
    bw.write_bits(1, 2);

    const HASH_BITS: usize = 15;
    const HASH_SIZE: usize = 1 << HASH_BITS;
    let mut head = vec![u32::MAX; HASH_SIZE];
    let n = data.len();
    let mut i = 0usize;

    let hash3 = |p: usize| -> usize {
        let v = ((data[p] as usize) << 16) | ((data[p + 1] as usize) << 8) | (data[p + 2] as usize);
        ((v.wrapping_mul(0x1E35_A7BD)) >> (32 - HASH_BITS)) & (HASH_SIZE - 1)
    };

    while i < n {
        let mut match_len = 0usize;
        let mut match_dist = 0usize;

        if i + 3 <= n {
            let h = hash3(i);
            let prev = head[h];
            head[h] = i as u32;
            if prev != u32::MAX {
                let p = prev as usize;
                let dist = i - p;
                if dist > 0 && dist <= 32768 {
                    let max_l = (n - i).min(258);
                    let mut l = 0;
                    while l < max_l && data[p + l] == data[i + l] {
                        l += 1;
                    }
                    if l >= 3 {
                        match_len = l;
                        match_dist = dist;
                    }
                }
            }
        }

        if match_len >= 3 {
            // Find length code
            let mut lcode = 0usize;
            while lcode + 1 < 29 && (LEN_BASE[lcode + 1] as usize) <= match_len {
                lcode += 1;
            }
            write_fixed_litlen(&mut bw, 257 + lcode as u32);
            if LEN_EXTRA[lcode] > 0 {
                bw.write_bits((match_len - LEN_BASE[lcode] as usize) as u32, LEN_EXTRA[lcode] as u32);
            }
            // Find distance code
            let mut dcode = 0usize;
            while dcode + 1 < 30 && (DIST_BASE[dcode + 1] as usize) <= match_dist {
                dcode += 1;
            }
            bw.write_bits_rev(dcode as u32, 5);
            if DIST_EXTRA[dcode] > 0 {
                bw.write_bits(
                    (match_dist - DIST_BASE[dcode] as usize) as u32,
                    DIST_EXTRA[dcode] as u32,
                );
            }
            // Populate hash for skipped bytes
            let end = (i + match_len).min(n.saturating_sub(2));
            for k in (i + 1)..end {
                head[hash3(k)] = k as u32;
            }
            i += match_len;
        } else {
            write_fixed_litlen(&mut bw, data[i] as u32);
            i += 1;
        }
    }

    // End of block (256)
    write_fixed_litlen(&mut bw, 256);
    let deflated = bw.finish();

    let mut z = Vec::with_capacity(deflated.len() + 6);
    z.push(0x78); // CMF: deflate, 32K window
    z.push(0x01); // FLG: fastest, valid check bits (0x7801 % 31 == 0)
    z.extend_from_slice(&deflated);
    z.extend_from_slice(&adler32(data).to_be_bytes());
    z
}

// ==================== PURE-RUST ANIMATED GIF89a ENCODER ====================

pub fn save_gif(frames: &[Image], fps: usize, path: &Path) -> Result<(), String> {
    let bytes = encode_gif(frames, fps)?;
    std::fs::write(path, &bytes).map_err(|e| format!("failed to write {}: {}", path.display(), e))
}

pub fn encode_gif(frames: &[Image], fps: usize) -> Result<Vec<u8>, String> {
    if frames.is_empty() {
        return Err("cannot encode GIF with 0 frames".into());
    }
    let w = frames[0].width as u16;
    let h = frames[0].height as u16;
    let delay_cs = (100usize / fps.max(1)).max(2) as u16; // centiseconds

    // Build a 256-color global palette: 6x6x6 RGB cube (216) + 40 neutral grayscale ramps
    let mut palette = [[0u8; 3]; 256];
    let mut idx = 0usize;
    for r in 0..6 {
        for g in 0..6 {
            for b in 0..6 {
                palette[idx] = [(r * 51) as u8, (g * 51) as u8, (b * 51) as u8];
                idx += 1;
            }
        }
    }
    for i in 0..40 {
        let v = ((i * 255 + 19) / 39) as u8;
        palette[idx] = [v, v, v];
        idx += 1;
    }

    let mut out = Vec::new();
    // Header
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&h.to_le_bytes());
    out.push(0xF7); // Global color table flag=1, color res=7, sort=0, size=7 (256 entries)
    out.push(0);    // Background color index
    out.push(0);    // Pixel aspect ratio
    for c in &palette {
        out.extend_from_slice(c);
    }

    // NETSCAPE2.0 looping extension (infinite loop)
    out.extend_from_slice(&[
        0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0', 0x03,
        0x01, 0x00, 0x00, 0x00,
    ]);

    for frame in frames {
        // Graphic Control Extension
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x04]);
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(0x00);
        out.push(0x00);

        // Image Descriptor
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(frame.width as u16).to_le_bytes());
        out.extend_from_slice(&(frame.height as u16).to_le_bytes());
        out.push(0x00); // no local color table

        // Quantize with Floyd-Steinberg dithering
        let indices = quantize_dither(frame, &palette);
        // LZW compress
        out.push(8); // min LZW code size = 8
        let lzw = lzw_encode_gif(&indices, 8);
        for chunk in lzw.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0x00); // block terminator
    }

    out.push(0x3B); // GIF trailer
    Ok(out)
}

fn quantize_dither(img: &Image, palette: &[[u8; 3]; 256]) -> Vec<u8> {
    let w = img.width;
    let h = img.height;
    let mut err = vec![0.0f32; w * h * 3];
    for i in 0..img.data.len() {
        err[i] = img.data[i] as f32;
    }
    let mut out = vec![0u8; w * h];

    let nearest = |r: f32, g: f32, b: f32| -> usize {
        let rc = r.clamp(0.0, 255.0);
        let gc = g.clamp(0.0, 255.0);
        let bc = b.clamp(0.0, 255.0);
        // Fast check: 6x6x6 cube candidate
        let ri = ((rc / 51.0).round() as usize).min(5);
        let gi = ((gc / 51.0).round() as usize).min(5);
        let bi = ((bc / 51.0).round() as usize).min(5);
        let mut best = ri * 36 + gi * 6 + bi;
        let dr = rc - palette[best][0] as f32;
        let dg = gc - palette[best][1] as f32;
        let db = bc - palette[best][2] as f32;
        let mut best_d = dr * dr + dg * dg + db * db;

        // Also check closest grayscale entry (216..256)
        let lum = 0.299 * rc + 0.587 * gc + 0.114 * bc;
        let gi_gray = ((lum * 39.0 / 255.0).round() as usize).min(39);
        let gray_idx = 216 + gi_gray;
        let gdr = rc - palette[gray_idx][0] as f32;
        let gdg = gc - palette[gray_idx][1] as f32;
        let gdb = bc - palette[gray_idx][2] as f32;
        let gd = gdr * gdr + gdg * gdg + gdb * gdb;
        if gd < best_d {
            best = gray_idx;
            best_d = gd;
        }
        let _ = best_d;
        best
    };

    for y in 0..h {
        for x in 0..w {
            let p = (y * w + x) * 3;
            let r = err[p];
            let g = err[p + 1];
            let b = err[p + 2];
            let idx = nearest(r, g, b);
            out[y * w + x] = idx as u8;
            let er = r - palette[idx][0] as f32;
            let eg = g - palette[idx][1] as f32;
            let eb = b - palette[idx][2] as f32;

            let mut add = |nx: usize, ny: usize, factor: f32| {
                let np = (ny * w + nx) * 3;
                err[np] += er * factor;
                err[np + 1] += eg * factor;
                err[np + 2] += eb * factor;
            };
            if x + 1 < w {
                add(x + 1, y, 7.0 / 16.0);
            }
            if y + 1 < h {
                if x > 0 {
                    add(x - 1, y + 1, 3.0 / 16.0);
                }
                add(x, y + 1, 5.0 / 16.0);
                if x + 1 < w {
                    add(x + 1, y + 1, 1.0 / 16.0);
                }
            }
        }
    }
    out
}

fn lzw_encode_gif(indices: &[u8], min_code_size: u32) -> Vec<u8> {
    let clear_code = 1u32 << min_code_size;
    let eoi_code = clear_code + 1;
    let mut bw = BitWriter::new();

    // Flat trie / hash table for fast GIF LZW
    let mut table: std::collections::HashMap<(u16, u8), u16> = std::collections::HashMap::with_capacity(4096);
    let mut code_size = min_code_size + 1;
    let mut next_code = eoi_code + 1;

    bw.write_bits(clear_code, code_size);
    if indices.is_empty() {
        bw.write_bits(eoi_code, code_size);
        return bw.finish();
    }

    let mut prefix = indices[0] as u16;
    for &k in &indices[1..] {
        if let Some(&code) = table.get(&(prefix, k)) {
            prefix = code;
        } else {
            bw.write_bits(prefix as u32, code_size);
            if next_code < 4096 {
                table.insert((prefix, k), next_code as u16);
                next_code += 1;
                if next_code > (1u32 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            } else {
                bw.write_bits(clear_code, code_size);
                table.clear();
                code_size = min_code_size + 1;
                next_code = eoi_code + 1;
            }
            prefix = k as u16;
        }
    }
    bw.write_bits(prefix as u32, code_size);
    bw.write_bits(eoi_code, code_size);
    bw.finish()
}

// ==================== RADIANCE .HDR (RGBE) LOADER ====================

pub fn load_hdr(path: &Path) -> Result<HdriImage, String> {
    let f = File::open(path).map_err(|e| format!("failed to open HDRI {}: {}", path.display(), e))?;
    let mut r = BufReader::new(f);
    let mut line = String::new();
    // Read header until blank line
    loop {
        line.clear();
        let n = r.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("unexpected EOF in HDR header".into());
        }
        if line.trim().is_empty() {
            break;
        }
    }
    // Resolution line: `-Y <H> +X <W>`
    line.clear();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    let toks: Vec<&str> = line.split_whitespace().collect();
    if toks.len() < 4 {
        return Err(format!("invalid HDR resolution line: {}", line.trim()));
    }
    let height: usize = toks[1].parse().map_err(|_| "invalid HDR height")?;
    let width: usize = toks[3].parse().map_err(|_| "invalid HDR width")?;

    let mut pixels = vec![Vec3::ZERO; width * height];
    let mut scanline = vec![0u8; width * 4];

    for y in 0..height {
        let mut hdr4 = [0u8; 4];
        r.read_exact(&mut hdr4).map_err(|e| format!("HDR read error: {}", e))?;
        if hdr4[0] == 2 && hdr4[1] == 2 && (((hdr4[2] as usize) << 8) | hdr4[3] as usize) == width {
            // New-style RLE scanline
            for ch in 0..4 {
                let mut x = 0usize;
                while x < width {
                    let mut cnt = [0u8; 1];
                    r.read_exact(&mut cnt).map_err(|e| e.to_string())?;
                    let c = cnt[0] as usize;
                    if c > 128 {
                        let run = c - 128;
                        let mut val = [0u8; 1];
                        r.read_exact(&mut val).map_err(|e| e.to_string())?;
                        for _ in 0..run {
                            if x < width {
                                scanline[x * 4 + ch] = val[0];
                                x += 1;
                            }
                        }
                    } else {
                        for _ in 0..c {
                            let mut val = [0u8; 1];
                            r.read_exact(&mut val).map_err(|e| e.to_string())?;
                            if x < width {
                                scanline[x * 4 + ch] = val[0];
                                x += 1;
                            }
                        }
                    }
                }
            }
        } else {
            // Uncompressed scanline
            scanline[0..4].copy_from_slice(&hdr4);
            if width > 1 {
                r.read_exact(&mut scanline[4..]).map_err(|e| e.to_string())?;
            }
        }
        for x in 0..width {
            let r8 = scanline[x * 4];
            let g8 = scanline[x * 4 + 1];
            let b8 = scanline[x * 4 + 2];
            let e8 = scanline[x * 4 + 3];
            let col = if e8 == 0 {
                Vec3::ZERO
            } else {
                let scale = 2.0_f64.powi(e8 as i32 - 128 - 8);
                Vec3::new(
                    (r8 as f64 + 0.5) * scale,
                    (g8 as f64 + 0.5) * scale,
                    (b8 as f64 + 0.5) * scale,
                )
            };
            pixels[y * width + x] = col;
        }
    }

    Ok(HdriImage { width, height, pixels })
}

// ==================== PURE-RUST OPENEXR (.exr) 32-BIT FLOAT HDR WRITER ====================

pub fn save_exr(hdr: &[Vec3], width: usize, height: usize, path: &Path) -> Result<(), String> {
    let bytes = encode_exr(hdr, width, height);
    std::fs::write(path, bytes).map_err(|e| format!("failed to write {}: {}", path.display(), e))
}

/// Uncompressed scanline OpenEXR 2.0 (32-bit float linear RGB: B, G, R channels).
pub fn encode_exr(hdr: &[Vec3], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 12 + 512);
    // Magic number + version 2 (single-part scanline)
    out.extend_from_slice(&[0x76, 0x2F, 0x31, 0x01]);
    out.extend_from_slice(&2u32.to_le_bytes());

    let write_attr = |buf: &mut Vec<u8>, name: &str, ty: &str, val: &[u8]| {
        buf.extend_from_slice(name.as_bytes());
        buf.push(0);
        buf.extend_from_slice(ty.as_bytes());
        buf.push(0);
        buf.extend_from_slice(&(val.len() as u32).to_le_bytes());
        buf.extend_from_slice(val);
    };

    // channels (must be alphabetical: B, G, R)
    let mut ch = Vec::new();
    for cname in ["B", "G", "R"] {
        ch.extend_from_slice(cname.as_bytes());
        ch.push(0);
        ch.extend_from_slice(&2i32.to_le_bytes()); // FLOAT (32-bit)
        ch.push(0); // pLinear
        ch.extend_from_slice(&[0, 0, 0]); // reserved
        ch.extend_from_slice(&1i32.to_le_bytes()); // xSampling
        ch.extend_from_slice(&1i32.to_le_bytes()); // ySampling
    }
    ch.push(0); // end of channel list
    write_attr(&mut out, "channels", "chlist", &ch);

    // compression = NO_COMPRESSION (0)
    write_attr(&mut out, "compression", "compression", &[0u8]);

    // dataWindow & displayWindow (box2i: xMin, yMin, xMax, yMax)
    let mut box2i = Vec::with_capacity(16);
    box2i.extend_from_slice(&0i32.to_le_bytes());
    box2i.extend_from_slice(&0i32.to_le_bytes());
    box2i.extend_from_slice(&(width as i32 - 1).to_le_bytes());
    box2i.extend_from_slice(&(height as i32 - 1).to_le_bytes());
    write_attr(&mut out, "dataWindow", "box2i", &box2i);
    write_attr(&mut out, "displayWindow", "box2i", &box2i);

    // lineOrder = INCREASING_Y (0)
    write_attr(&mut out, "lineOrder", "lineOrder", &[0u8]);
    // pixelAspectRatio = 1.0
    write_attr(&mut out, "pixelAspectRatio", "float", &1.0f32.to_le_bytes());
    // screenWindowCenter = (0, 0)
    let mut swc = Vec::with_capacity(8);
    swc.extend_from_slice(&0.0f32.to_le_bytes());
    swc.extend_from_slice(&0.0f32.to_le_bytes());
    write_attr(&mut out, "screenWindowCenter", "v2f", &swc);
    // screenWindowWidth = 1.0
    write_attr(&mut out, "screenWindowWidth", "float", &1.0f32.to_le_bytes());
    // End of header
    out.push(0);

    // Scanline offset table
    let table_start = out.len();
    let row_data_size = (width * 3 * 4) as u64;
    let first_scanline = (table_start + height * 8) as u64;
    for y in 0..height {
        let off = first_scanline + (y as u64) * (8 + row_data_size);
        out.extend_from_slice(&off.to_le_bytes());
    }

    // Scanline pixel blocks (B channel, then G, then R per scanline)
    for y in 0..height {
        out.extend_from_slice(&(y as i32).to_le_bytes());
        out.extend_from_slice(&(row_data_size as u32).to_le_bytes());
        let row_off = y * width;
        for x in 0..width {
            out.extend_from_slice(&(hdr[row_off + x].z as f32).to_le_bytes());
        }
        for x in 0..width {
            out.extend_from_slice(&(hdr[row_off + x].y as f32).to_le_bytes());
        }
        for x in 0..width {
            out.extend_from_slice(&(hdr[row_off + x].x as f32).to_le_bytes());
        }
    }
    out
}
