// Portage du décodage des images de kitty/graphics.c et kitty/png-reader.c
// — Copyright (C) 2017-2026 Kovid Goyal <kovid at kovidgoyal.net>, GPLv3.

//! Décompression zlib et PNG, à taille bornée.

use super::MAX_IMAGE_DIMENSION;

/// Décompresse un flux zlib qui doit donner exactement `size` octets.
pub(super) fn inflate_zlib(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    use flate2::{Decompress, FlushDecompress, Status};
    const FAILED: &str = "EINVAL:Failed to inflate image data with error: Z_DATA_ERROR";
    let mut z = Decompress::new(true);
    let mut out: Vec<u8> = Vec::new();
    loop {
        if out.len() == out.capacity() {
            // Grandit avec les données, jamais au-delà de la taille annoncée
            // (un octet de plus pour voir les flux trop longs).
            let room = (size + 1 - out.len()).min(out.len().max(64 * 1024));
            out.try_reserve_exact(room)
                .map_err(|_| "ENOMEM:Out of memory".to_owned())?;
        }
        let (in_before, out_before) = (z.total_in(), out.len());
        let input = usize::try_from(in_before)
            .ok()
            .and_then(|n| data.get(n..))
            .unwrap_or(&[]);
        let status = z
            .decompress_vec(input, &mut out, FlushDecompress::None)
            .map_err(|_| FAILED.to_owned())?;
        if out.len() > size {
            return Err("EINVAL:Failed to inflate image data with error: Z_BUF_ERROR".to_owned());
        }
        if status == Status::StreamEnd {
            break;
        }
        if z.total_in() == in_before && out.len() == out_before && out.len() < out.capacity() {
            // Plus d'entrée : flux tronqué.
            return Err("EINVAL:Failed to inflate image data with error: Z_BUF_ERROR".to_owned());
        }
    }
    if out.len() != size {
        return Err(
            "EINVAL:Image data size post inflation does not match expected size".to_owned(),
        );
    }
    Ok(out)
}

/// Une image décodée, en RVBA.
pub(super) struct Decoded {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Décode un PNG en RVBA.
pub(super) fn decode_png(data: &[u8]) -> Result<Decoded, String> {
    let bad = |e: png::DecodingError| format!("EBADPNG:{e}");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(bad)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err("ENOMEM:PNG image is too large".to_owned());
    }
    let gamma = match (info.srgb, info.gama_chunk) {
        (None, Some(g)) => f64::from(g.into_value()),
        _ => 0.0,
    };
    let oom = || "ENOMEM:Out of memory allocating decompression buffer for PNG".to_owned();
    let size = reader.output_buffer_size().ok_or_else(oom)?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(size).map_err(|_| oom())?;
    buf.resize(size, 0);
    let out = reader.next_frame(&mut buf).map_err(bad)?;
    if (out.width, out.height) != (width, height) {
        return Err("EBADPNG:unexpected frame size".to_owned());
    }
    buf.truncate(out.buffer_size());
    let rgba = match out.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => rgb_to_rgba(&buf),
        png::ColorType::Grayscale => buf.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        png::ColorType::Indexed => return Err("EBADPNG:unexpected color type".to_owned()),
    };
    let mut ans = Decoded {
        rgba,
        width,
        height,
    };
    if gamma > 0.0 && (gamma - 1.0 / 2.2).abs() > 0.0001 {
        apply_gamma(&mut ans.rgba, gamma);
    }
    Ok(ans)
}

/// Passe du gamma du fichier (`gAMA`) à celui de l'écran (2,2), comme
/// `png_set_gamma`.
fn apply_gamma(rgba: &mut [u8], file_gamma: f64) {
    let exponent = 1.0 / (file_gamma * 2.2);
    let table: [u8; 256] =
        std::array::from_fn(|i| ((i as f64 / 255.0).powf(exponent) * 255.0).round() as u8);
    for px in rgba.as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c = table[*c as usize];
        }
    }
}

/// RVB → RVBA opaque.
pub(super) fn rgb_to_rgba(rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
    for &[r, g, b] in rgb.as_chunks::<3>().0 {
        out.extend_from_slice(&[r, g, b, 255]);
    }
    out
}
