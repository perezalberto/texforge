use std::fs;
use std::path::Path;

use crate::span::TexforgeError;
use crate::texture::{GrayBuffer, RgbaBuffer};

pub fn write_gray_png(path: &Path, buf: &GrayBuffer) -> Result<(), TexforgeError> {
    let mut raw = Vec::with_capacity(buf.height * (1 + buf.width));
    for y in 0..buf.height {
        raw.push(0); // filter type None
        for x in 0..buf.width {
            let v = (buf.data[y * buf.width + x].clamp(0.0, 1.0) * 255.0).round() as u8;
            raw.push(v);
        }
    }
    encode_png_file(path, buf.width as u32, buf.height as u32, 0, &raw)
}

pub fn write_rgb_png(path: &Path, buf: &RgbaBuffer) -> Result<(), TexforgeError> {
    let mut raw = Vec::with_capacity(buf.height * (1 + buf.width * 3));
    for y in 0..buf.height {
        raw.push(0);
        for x in 0..buf.width {
            let p = buf.data[y * buf.width + x];
            raw.push((p.r.clamp(0.0, 1.0) * 255.0).round() as u8);
            raw.push((p.g.clamp(0.0, 1.0) * 255.0).round() as u8);
            raw.push((p.b.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    encode_png_file(path, buf.width as u32, buf.height as u32, 2, &raw)
}

pub fn write_rgba_png(path: &Path, buf: &RgbaBuffer) -> Result<(), TexforgeError> {
    let mut raw = Vec::with_capacity(buf.height * (1 + buf.width * 4));
    for y in 0..buf.height {
        raw.push(0);
        for x in 0..buf.width {
            let p = buf.data[y * buf.width + x];
            raw.push((p.r.clamp(0.0, 1.0) * 255.0).round() as u8);
            raw.push((p.g.clamp(0.0, 1.0) * 255.0).round() as u8);
            raw.push((p.b.clamp(0.0, 1.0) * 255.0).round() as u8);
            raw.push((p.a.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    }
    encode_png_file(path, buf.width as u32, buf.height as u32, 6, &raw)
}

fn encode_png_file(
    path: &Path,
    width: u32,
    height: u32,
    color_type: u8,
    raw_scanlines: &[u8],
) -> Result<(), TexforgeError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            TexforgeError::runtime(
                format!(
                    "Failed to create output directory '{}': {}",
                    parent.display(),
                    e
                ),
                None,
            )
        })?;
    }
    let bytes = encode_png_bytes(width, height, color_type, raw_scanlines);
    fs::write(path, bytes).map_err(|e| {
        TexforgeError::runtime(
            format!("Failed to write PNG '{}': {}", path.display(), e),
            None,
        )
    })
}

pub fn encode_png_bytes(width: u32, height: u32, color_type: u8, raw_scanlines: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw_scanlines.len() + 128);
    // PNG signature
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(color_type);
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_chunk(&mut out, b"IHDR", &ihdr);

    // IDAT (zlib stored deflate blocks)
    let zlib_data = zlib_stored(raw_scanlines);
    write_chunk(&mut out, b"IDAT", &zlib_data);

    // IEND
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xffff_ffff, chunk_type);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(crc ^ 0xffff_ffff).to_be_bytes());
}

fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let max_block = 65535usize;
    let num_blocks = if data.is_empty() {
        1
    } else {
        data.len().div_ceil(max_block)
    };
    let mut out = Vec::with_capacity(2 + data.len() + num_blocks * 5 + 4);
    // CMF=0x78 (deflate, 32K window), FLG=0x01 (no dict, fastest check bits: (0x78*256 + 0x01) % 31 == 0)
    out.push(0x78);
    out.push(0x01);

    if data.is_empty() {
        out.push(0x01); // BFINAL=1, BTYPE=00
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xffffu16.to_le_bytes());
    } else {
        let mut offset = 0;
        while offset < data.len() {
            let end = (offset + max_block).min(data.len());
            let block = &data[offset..end];
            let is_final = end == data.len();
            out.push(if is_final { 0x01 } else { 0x00 });
            let len = block.len() as u16;
            let nlen = !len;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&nlen.to_le_bytes());
            out.extend_from_slice(block);
            offset = end;
        }
    }

    let adler = adler32(data);
    out.extend_from_slice(&adler.to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    crc
}
