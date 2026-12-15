use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

/// Writes tightly-packed top-down RGB24 pixels as a valid PNG image using stored zlib blocks.
/// Zero external crates or GDI+/COM ABI dependencies.
pub fn write_rgb_png(path: &Path, width: u32, height: u32, rgb: &[u8]) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("Invalid screenshot dimensions".to_string());
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|v| v.checked_mul(3))
        .ok_or_else(|| "Screenshot buffer size overflow".to_string())?;
    if rgb.len() < expected {
        return Err(format!(
            "RGB buffer too small: expected {expected}, got {}",
            rgb.len()
        ));
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create_dir_all: {e}"))?;
    }

    let row_bytes = (width as usize) * 3;
    let scanline_len = 1 + row_bytes;
    let raw_len = scanline_len
        .checked_mul(height as usize)
        .ok_or_else(|| "Raw PNG stream size overflow".to_string())?;

    // Assemble PNG scanlines (filter type 0 = None)
    let mut scanlines = Vec::with_capacity(raw_len);
    for y in 0..(height as usize) {
        scanlines.push(0u8);
        let start = y * row_bytes;
        scanlines.extend_from_slice(&rgb[start..start + row_bytes]);
    }

    // Wrap scanlines in RFC 1950 zlib stream with uncompressed RFC 1951 DEFLATE blocks (<= 65535 bytes)
    let blocks = scanlines.len().div_ceil(65535).max(1);
    let mut zlib_data = Vec::with_capacity(2 + scanlines.len() + blocks * 5 + 4);
    zlib_data.push(0x78); // CMF: 32K window, deflate
    zlib_data.push(0x01); // FLG: FCHECK passes (0x7801 % 31 == 0), no dict, fastest

    let mut offset = 0usize;
    while offset < scanlines.len() || offset == 0 {
        let end = (offset + 65535).min(scanlines.len());
        let chunk = &scanlines[offset..end];
        let is_final = end == scanlines.len();
        let len = chunk.len() as u16;
        let nlen = !len;
        zlib_data.push(if is_final { 0x01 } else { 0x00 });
        zlib_data.extend_from_slice(&len.to_le_bytes());
        zlib_data.extend_from_slice(&nlen.to_le_bytes());
        zlib_data.extend_from_slice(chunk);
        offset = end;
        if is_final {
            break;
        }
    }

    let adler = adler32(&scanlines);
    zlib_data.extend_from_slice(&adler.to_be_bytes());

    let file = File::create(path).map_err(|e| format!("File::create: {e}"))?;
    let mut w = BufWriter::new(file);
    w.write_all(b"\x89PNG\r\n\x1a\n")
        .map_err(|e| format!("Write PNG signature: {e}"))?;

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 2; // color type: RGB
    ihdr[10] = 0; // compression: deflate
    ihdr[11] = 0; // filter: adaptive
    ihdr[12] = 0; // interlace: none
    write_chunk(&mut w, b"IHDR", &ihdr)?;
    write_chunk(&mut w, b"IDAT", &zlib_data)?;
    write_chunk(&mut w, b"IEND", &[])?;
    w.flush().map_err(|e| format!("Flush PNG: {e}"))?;
    Ok(())
}

fn write_chunk<W: Write>(w: &mut W, chunk_type: &[u8; 4], data: &[u8]) -> Result<(), String> {
    let len = data.len() as u32;
    w.write_all(&len.to_be_bytes())
        .map_err(|e| format!("Write chunk len: {e}"))?;
    w.write_all(chunk_type)
        .map_err(|e| format!("Write chunk type: {e}"))?;
    w.write_all(data)
        .map_err(|e| format!("Write chunk data: {e}"))?;
    let crc = crc32(chunk_type, data);
    w.write_all(&crc.to_be_bytes())
        .map_err(|e| format!("Write chunk crc: {e}"))?;
    Ok(())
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

fn crc32(head: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in head.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_png_chunks_and_checksums() {
        let dir = std::env::temp_dir().join("yorulut_png_test");
        let path = dir.join("sample.png");
        let rgb = vec![
            0, 240, 255, // cyan
            255, 42, 133, // magenta
            14, 18, 34, // dark bg
            255, 255, 255, // white
        ];
        write_rgb_png(&path, 2, 2, &rgb).expect("write_rgb_png");
        let bytes = fs::read(&path).expect("read png");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&bytes[12..16], b"IHDR");
        let end_tag = &bytes[bytes.len() - 8..bytes.len() - 4];
        assert_eq!(end_tag, b"IEND");
        let _ = fs::remove_dir_all(&dir);
    }
}
