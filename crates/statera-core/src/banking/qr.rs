//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, ECC Level M, Versions 1..=12).
//! Zero unsafe code, zero external crate dependencies.

use std::fmt::Write as _;

struct QrVersionSpec {
    version: usize,
    total_cw: usize,
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data: usize,
    g2_blocks: usize,
    g2_data: usize,
    byte_cap: usize,
    align: &'static [usize],
}

const QR_SPECS_M: [QrVersionSpec; 12] = [
    QrVersionSpec { version: 1, total_cw: 26, ec_per_block: 10, g1_blocks: 1, g1_data: 16, g2_blocks: 0, g2_data: 0, byte_cap: 14, align: &[] },
    QrVersionSpec { version: 2, total_cw: 44, ec_per_block: 16, g1_blocks: 1, g1_data: 28, g2_blocks: 0, g2_data: 0, byte_cap: 26, align: &[6, 18] },
    QrVersionSpec { version: 3, total_cw: 70, ec_per_block: 26, g1_blocks: 1, g1_data: 44, g2_blocks: 0, g2_data: 0, byte_cap: 42, align: &[6, 22] },
    QrVersionSpec { version: 4, total_cw: 100, ec_per_block: 18, g1_blocks: 2, g1_data: 32, g2_blocks: 0, g2_data: 0, byte_cap: 62, align: &[6, 26] },
    QrVersionSpec { version: 5, total_cw: 134, ec_per_block: 24, g1_blocks: 2, g1_data: 43, g2_blocks: 0, g2_data: 0, byte_cap: 84, align: &[6, 30] },
    QrVersionSpec { version: 6, total_cw: 172, ec_per_block: 16, g1_blocks: 4, g1_data: 27, g2_blocks: 0, g2_data: 0, byte_cap: 106, align: &[6, 34] },
    QrVersionSpec { version: 7, total_cw: 196, ec_per_block: 18, g1_blocks: 4, g1_data: 31, g2_blocks: 0, g2_data: 0, byte_cap: 122, align: &[6, 22, 38] },
    QrVersionSpec { version: 8, total_cw: 242, ec_per_block: 22, g1_blocks: 2, g1_data: 38, g2_blocks: 2, g2_data: 39, byte_cap: 152, align: &[6, 24, 42] },
    QrVersionSpec { version: 9, total_cw: 292, ec_per_block: 22, g1_blocks: 3, g1_data: 36, g2_blocks: 2, g2_data: 37, byte_cap: 180, align: &[6, 26, 46] },
    QrVersionSpec { version: 10, total_cw: 346, ec_per_block: 26, g1_blocks: 4, g1_data: 43, g2_blocks: 1, g2_data: 44, byte_cap: 213, align: &[6, 28, 50] },
    QrVersionSpec { version: 11, total_cw: 404, ec_per_block: 30, g1_blocks: 1, g1_data: 50, g2_blocks: 4, g2_data: 51, byte_cap: 251, align: &[6, 30, 54] },
    QrVersionSpec { version: 12, total_cw: 466, ec_per_block: 22, g1_blocks: 6, g1_data: 36, g2_blocks: 2, g2_data: 37, byte_cap: 287, align: &[6, 32, 58] },
];

fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut acc: u8 = 0;
    for _ in 0..8 {
        if (b & 1) != 0 {
            acc ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    acc
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    if degree == 0 {
        return poly;
    }
    poly[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            let scaled = gf_mul(poly[j], root);
            poly[j] = if j + 1 < degree {
                scaled ^ poly[j + 1]
            } else {
                scaled
            };
        }
        root = gf_mul(root, 0x02);
    }
    poly
}

fn rs_remainder(data: &[u8], poly: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; poly.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        if let Some(last) = rem.last_mut() {
            *last = 0;
        }
        for (r, &g) in rem.iter_mut().zip(poly.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

fn push_bits(bits: &mut Vec<bool>, val: u32, width: u32) {
    for shift in (0..width).rev() {
        bits.push(((val >> shift) & 1) != 0);
    }
}

fn encode_qr_codewords(payload: &[u8], spec: &QrVersionSpec) -> Vec<u8> {
    let total_data_cw = spec.g1_blocks * spec.g1_data + spec.g2_blocks * spec.g2_data;
    let mut bits = Vec::with_capacity(total_data_cw * 8);
    push_bits(&mut bits, 0b0100, 4);
    let count_bits = if spec.version <= 9 { 8 } else { 16 };
    let payload_len = u32::try_from(payload.len()).unwrap_or(0);
    push_bits(&mut bits, payload_len, count_bits);
    for &b in payload {
        push_bits(&mut bits, u32::from(b), 8);
    }
    let cap_bits = total_data_cw * 8;
    let term = (cap_bits.saturating_sub(bits.len())).min(4);
    bits.extend(std::iter::repeat_n(false, term));
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data_cw = Vec::with_capacity(total_data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        data_cw.push(byte);
    }
    let pad_bytes = [0xec_u8, 0x11_u8];
    let mut pad_idx = 0usize;
    while data_cw.len() < total_data_cw {
        data_cw.push(pad_bytes[pad_idx % 2]);
        pad_idx += 1;
    }

    let poly = rs_generator(spec.ec_per_block);
    let mut data_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.g1_blocks + spec.g2_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(spec.g1_blocks + spec.g2_blocks);
    let mut offset = 0usize;
    for _ in 0..spec.g1_blocks {
        let slice = &data_cw[offset..offset + spec.g1_data];
        offset += spec.g1_data;
        ec_blocks.push(rs_remainder(slice, &poly));
        data_blocks.push(slice.to_vec());
    }
    for _ in 0..spec.g2_blocks {
        let slice = &data_cw[offset..offset + spec.g2_data];
        offset += spec.g2_data;
        ec_blocks.push(rs_remainder(slice, &poly));
        data_blocks.push(slice.to_vec());
    }

    let mut out = Vec::with_capacity(spec.total_cw);
    let max_data_len = spec.g1_data.max(spec.g2_data);
    for i in 0..max_data_len {
        for blk in &data_blocks {
            if let Some(&b) = blk.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for blk in &ec_blocks {
            if let Some(&b) = blk.get(i) {
                out.push(b);
            }
        }
    }
    out
}

fn bch_format_bits(ec_level_bits: u32, mask: u32) -> u32 {
    let data = (ec_level_bits << 3) | (mask & 0b111);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    ((data << 10) | rem) ^ 0x5412
}

fn bch_version_bits(version: usize) -> u32 {
    let v = u32::try_from(version).unwrap_or(0);
    let mut rem = v;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1f25);
    }
    (v << 12) | rem
}

fn mask_condition(mask: usize, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => ((r / 2) + (c / 3)).is_multiple_of(2),
        5 => ((r * c) % 2) + ((r * c) % 3) == 0,
        6 => (((r * c) % 2) + ((r * c) % 3)).is_multiple_of(2),
        _ => (((r + c) % 2) + ((r * c) % 3)).is_multiple_of(2),
    }
}

fn place_finder(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], top: isize, left: isize) {
    let n = isize::try_from(modules.len()).unwrap_or(0);
    for dr in -1isize..=7 {
        for dc in -1isize..=7 {
            let r = top + dr;
            let c = left + dc;
            if r < 0 || c < 0 || r >= n || c >= n {
                continue;
            }
            let ru = usize::try_from(r).unwrap_or(0);
            let cu = usize::try_from(c).unwrap_or(0);
            let dark = (0..=6).contains(&dr)
                && (0..=6).contains(&dc)
                && (dr == 0
                    || dr == 6
                    || dc == 0
                    || dc == 6
                    || ((2..=4).contains(&dr) && (2..=4).contains(&dc)));
            modules[ru][cu] = dark;
            is_fn[ru][cu] = true;
        }
    }
}

fn place_alignment(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], cr: usize, cc: usize) {
    for dr in 0..5usize {
        for dc in 0..5usize {
            let r = cr + dr - 2;
            let c = cc + dc - 2;
            let dark = dr == 0 || dr == 4 || dc == 0 || dc == 4 || (dr == 2 && dc == 2);
            modules[r][c] = dark;
            is_fn[r][c] = true;
        }
    }
}

fn write_format_bits(modules: &mut [Vec<bool>], is_fn: &mut [Vec<bool>], mask: usize) {
    let n = modules.len();
    let bits = bch_format_bits(0b00, u32::try_from(mask).unwrap_or(0));
    let bit_at = |i: u32| ((bits >> i) & 1) != 0;

    for i in 0..=5usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[i][8] = b;
        is_fn[i][8] = true;
    }
    modules[7][8] = bit_at(6);
    is_fn[7][8] = true;
    modules[8][8] = bit_at(7);
    is_fn[8][8] = true;
    modules[8][7] = bit_at(8);
    is_fn[8][7] = true;
    for i in 9..15usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[8][14 - i] = b;
        is_fn[8][14 - i] = true;
    }

    for i in 0..8usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[8][n - 1 - i] = b;
        is_fn[8][n - 1 - i] = true;
    }
    for i in 8..15usize {
        let b = bit_at(u32::try_from(i).unwrap_or(0));
        modules[n - 15 + i][8] = b;
        is_fn[n - 15 + i][8] = true;
    }
    modules[n - 8][8] = true;
    is_fn[n - 8][8] = true;
}

fn qr_penalty(modules: &[Vec<bool>]) -> usize {
    let n = modules.len();
    let mut pen = 0usize;
    for row in modules {
        let mut run = 1usize;
        for c in 1..n {
            if row[c] == row[c - 1] {
                run += 1;
                if run == 5 {
                    pen += 3;
                } else if run > 5 {
                    pen += 1;
                }
            } else {
                run = 1;
            }
        }
    }
    for c in 0..n {
        let mut run = 1usize;
        for pair in modules.windows(2) {
            if pair[1][c] == pair[0][c] {
                run += 1;
                if run == 5 {
                    pen += 3;
                } else if run > 5 {
                    pen += 1;
                }
            } else {
                run = 1;
            }
        }
    }
    for r in 0..n - 1 {
        for c in 0..n - 1 {
            let v = modules[r][c];
            if modules[r][c + 1] == v && modules[r + 1][c] == v && modules[r + 1][c + 1] == v {
                pen += 3;
            }
        }
    }
    pen
}

/// Encode UTF-8 text (up to 287 bytes) into an ISO/IEC 18004 Level-M QR boolean matrix.
pub fn encode_qr_matrix(text: &str) -> Option<Vec<Vec<bool>>> {
    let payload = text.as_bytes();
    let spec = QR_SPECS_M.iter().find(|s| payload.len() <= s.byte_cap)?;
    let n = spec.version * 4 + 17;
    let mut base = vec![vec![false; n]; n];
    let mut is_fn = vec![vec![false; n]; n];

    for i in 0..n {
        let dark = i % 2 == 0;
        base[6][i] = dark;
        is_fn[6][i] = true;
        base[i][6] = dark;
        is_fn[i][6] = true;
    }

    let far = isize::try_from(n - 7).unwrap_or(0);
    place_finder(&mut base, &mut is_fn, 0, 0);
    place_finder(&mut base, &mut is_fn, 0, far);
    place_finder(&mut base, &mut is_fn, far, 0);

    for &r in spec.align {
        for &c in spec.align {
            if !is_fn[r][c] {
                place_alignment(&mut base, &mut is_fn, r, c);
            }
        }
    }

    write_format_bits(&mut base, &mut is_fn, 0);

    if spec.version >= 7 {
        let vbits = bch_version_bits(spec.version);
        for i in 0..18usize {
            let b = ((vbits >> u32::try_from(i).unwrap_or(0)) & 1) != 0;
            let a = n - 11 + (i % 3);
            let k = i / 3;
            base[k][a] = b;
            is_fn[k][a] = true;
            base[a][k] = b;
            is_fn[a][k] = true;
        }
    }

    let codewords = encode_qr_codewords(payload, spec);
    let mut bit_idx = 0usize;
    let total_bits = codewords.len() * 8;
    let mut upward = true;
    let mut col = n;
    while col >= 2 {
        let right = if col - 1 == 6 {
            col -= 1;
            col - 1
        } else {
            col - 1
        };
        for step in 0..n {
            let r = if upward { n - 1 - step } else { step };
            for offset in 0..2usize {
                let c = right - offset;
                if !is_fn[r][c] {
                    let dark = if bit_idx < total_bits {
                        let byte = codewords[bit_idx / 8];
                        let shift = 7 - (bit_idx % 8);
                        ((byte >> shift) & 1) != 0
                    } else {
                        false
                    };
                    base[r][c] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        col = col.saturating_sub(2);
    }

    let mut best_pen = usize::MAX;
    let mut best_mat = base.clone();
    for mask in 0..8usize {
        let mut candidate = base.clone();
        for r in 0..n {
            for c in 0..n {
                if !is_fn[r][c] && mask_condition(mask, r, c) {
                    candidate[r][c] = !candidate[r][c];
                }
            }
        }
        let mut dummy_fn = is_fn.clone();
        write_format_bits(&mut candidate, &mut dummy_fn, mask);
        let pen = qr_penalty(&candidate);
        if pen < best_pen {
            best_pen = pen;
            best_mat = candidate;
        }
    }
    Some(best_mat)
}

/// Render a crisp, high-contrast SVG QR code (`4`-module quiet zone) with custom `aria-label`.
pub fn render_qr_svg_with_label(text: &str, size_px: u32, aria_label: &str) -> Option<String> {
    let mat = encode_qr_matrix(text)?;
    let n = mat.len();
    let quiet = 4usize;
    let vb = n + quiet * 2;
    let mut path = String::with_capacity(n * n * 4);
    for (r, row) in mat.iter().enumerate() {
        for (c, &dark) in row.iter().enumerate() {
            if dark {
                let _ = write!(path, "M{},{}h1v1h-1z", c + quiet, r + quiet);
            }
        }
    }
    let mut safe_label = String::with_capacity(aria_label.len());
    for ch in aria_label.chars() {
        if ch.is_control() {
            continue;
        }
        match ch {
            '&' => safe_label.push_str("&amp;"),
            '"' => safe_label.push_str("&quot;"),
            '\'' => safe_label.push_str("&apos;"),
            '<' => safe_label.push_str("&lt;"),
            '>' => safe_label.push_str("&gt;"),
            _ => safe_label.push(ch),
        }
    }
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {vb} {vb}\" width=\"{size_px}\" height=\"{size_px}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"{safe_label}\"><title>{safe_label}</title><rect width=\"100%\" height=\"100%\" fill=\"#FFFFFF\"/><path d=\"{path}\" fill=\"#09090B\"/></svg>"
    ))
}

/// Render a crisp, high-contrast SVG QR code (`4`-module quiet zone).
pub fn render_qr_svg(text: &str, size_px: u32) -> Option<String> {
    render_qr_svg_with_label(text, size_px, "SEPA GiroCode QR")
}
