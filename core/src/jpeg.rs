//! Minimal baseline JPEG decoder (OwlTrainer 0.4 preview photos).
//!
//! No WebP/JPEG decoder crate is available to the offline build, and the
//! archived GTADB/GTA Wiki preview thumbs are WebP, so
//! tools/owl04_assets.py converts them to baseline JPEG (4:2:0, no restart
//! markers) and this module decodes them. Supports SOF0, 1 or 3 components,
//! sampling up to 2x2, restart intervals, standard or custom Huffman and
//! quantization tables. Anything else returns None and the caller falls
//! back to the drawn diagram. No game natives are involved.

pub(crate) struct Image {
    pub width: usize,
    pub height: usize,
    /// 0xRRGGBB per pixel, row-major.
    pub pixels: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Huff {
    // Canonical codes: counts per length, symbols in order, and the
    // first code / symbol index for each length.
    counts: [u16; 16],
    symbols: [u8; 256],
    min_code: [i32; 16],
    val_ptr: [i32; 16],
    present: bool,
}

impl Default for Huff {
    fn default() -> Self {
        Huff { counts: [0; 16], symbols: [0; 256], min_code: [0; 16], val_ptr: [0; 16], present: false }
    }
}

impl Huff {
    fn build(counts: [u8; 16], symbols: &[u8]) -> Option<Self> {
        let mut h = Huff { present: true, ..Default::default() };
        let mut total = 0usize;
        for i in 0..16 {
            h.counts[i] = counts[i] as u16;
            total += counts[i] as usize;
        }
        if total == 0 || total > 256 || symbols.len() < total {
            return None;
        }
        h.symbols[..total].copy_from_slice(&symbols[..total]);
        let mut code: i32 = 0;
        let mut idx: i32 = 0;
        for i in 0..16 {
            if h.counts[i] > 0 {
                h.val_ptr[i] = idx;
                h.min_code[i] = code;
                idx += h.counts[i] as i32;
            } else {
                h.min_code[i] = -1;
            }
            code = (code + h.counts[i] as i32) << 1;
        }
        Some(h)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    nbits: u32,
    // Set when a marker (restart/EOI) was hit while refilling; the scan
    // loop consumes it between MCUs.
    marker: Option<u8>,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8], pos: usize) -> Self {
        Bits { data, pos, acc: 0, nbits: 0, marker: None }
    }

    fn fill(&mut self) {
        while self.nbits <= 24 {
            if self.pos >= self.data.len() {
                // Pad with ones, as decoders do at end of scan.
                self.acc = (self.acc << 8) | 0xff;
                self.nbits += 8;
                continue;
            }
            let b = self.data[self.pos];
            if b == 0xff {
                let next = self.data.get(self.pos + 1).copied().unwrap_or(0xd9);
                if next == 0x00 {
                    self.pos += 2;
                    self.acc = (self.acc << 8) | 0xff;
                    self.nbits += 8;
                } else if next == 0xff {
                    self.pos += 1; // fill byte
                } else {
                    self.marker = Some(next);
                    self.acc = (self.acc << 8) | 0xff;
                    self.nbits += 8;
                }
            } else {
                self.pos += 1;
                self.acc = (self.acc << 8) | b as u32;
                self.nbits += 8;
            }
        }
    }

    fn bit(&mut self) -> i32 {
        if self.nbits == 0 {
            self.fill();
        }
        self.nbits -= 1;
        ((self.acc >> self.nbits) & 1) as i32
    }

    fn bits(&mut self, n: u32) -> i32 {
        if n == 0 {
            return 0;
        }
        if self.nbits < n {
            self.fill();
        }
        self.nbits -= n;
        ((self.acc >> self.nbits) & ((1u32 << n) - 1)) as i32
    }

    fn decode(&mut self, h: &Huff) -> Option<u8> {
        if !h.present {
            return None;
        }
        let mut code = self.bit();
        for len in 0..16 {
            if h.counts[len] > 0 {
                let idx = code - h.min_code[len];
                if idx >= 0 && idx < h.counts[len] as i32 {
                    return Some(h.symbols[(h.val_ptr[len] + idx) as usize]);
                }
            }
            code = (code << 1) | self.bit();
        }
        None
    }

    fn receive_extend(&mut self, n: u32) -> i32 {
        if n == 0 {
            return 0;
        }
        let v = self.bits(n);
        if v < (1 << (n - 1)) {
            v - ((1 << n) - 1)
        } else {
            v
        }
    }

    /// Drop partial bits and consume a pending restart marker if present.
    fn restart(&mut self) {
        self.nbits = 0;
        self.acc = 0;
        if self.marker.take().is_some() {
            // pos sits on the 0xff of the marker.
            self.pos += 2;
        } else {
            // Marker may not have been seen yet if bits were buffered.
            while self.pos + 1 < self.data.len() {
                if self.data[self.pos] == 0xff && (0xd0..=0xd7).contains(&self.data[self.pos + 1]) {
                    self.pos += 2;
                    break;
                }
                break;
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Comp {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    dc_table: usize,
    ac_table: usize,
    dc_pred: i32,
    width: usize,  // samples
    height: usize, // samples
    plane: usize,  // index into planes
}

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10,
    17, 24, 32, 25, 18, 11, 4, 5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13, 6, 7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

fn idct(block: &mut [f32; 64]) {
    // Straightforward separable float IDCT; preview photos are small and
    // decoded once per card, so clarity beats speed here.
    let mut tmp = [0f32; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0f32;
            for u in 0..8 {
                let cu = if u == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
                sum += cu * block[y * 8 + u]
                    * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos();
            }
            tmp[y * 8 + x] = sum * 0.5;
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0f32;
            for v in 0..8 {
                let cv = if v == 0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
                sum += cv * tmp[v * 8 + x]
                    * ((2 * y + 1) as f32 * v as f32 * std::f32::consts::PI / 16.0).cos();
            }
            block[y * 8 + x] = sum * 0.5 + 128.0;
        }
    }
}

pub(crate) fn decode(data: &[u8]) -> Option<Image> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut quant = [[0u16; 64]; 4];
    let mut quant_ok = [false; 4];
    let mut dc_tables: [Huff; 4] = Default::default();
    let mut ac_tables: [Huff; 4] = Default::default();
    let mut comps: Vec<Comp> = Vec::new();
    let (mut width, mut height) = (0usize, 0usize);
    let mut restart_interval = 0usize;
    let mut pos = 2usize;

    let scan_pos = loop {
        // Find next marker.
        if pos + 1 >= data.len() {
            return None;
        }
        if data[pos] != 0xff {
            pos += 1;
            continue;
        }
        let marker = data[pos + 1];
        pos += 2;
        match marker {
            0xd8 | 0x01 | 0xd0..=0xd7 => continue,
            0xd9 => return None,
            0xda => break pos, // SOS: header follows, then entropy data
            _ => {}
        }
        if pos + 2 > data.len() {
            return None;
        }
        let len = ((data[pos] as usize) << 8) | data[pos + 1] as usize;
        if len < 2 || pos + len > data.len() {
            return None;
        }
        let seg = &data[pos + 2..pos + len];
        match marker {
            0xdb => {
                // DQT, possibly several tables; 8-bit only.
                let mut i = 0;
                while i < seg.len() {
                    let pq = seg[i] >> 4;
                    let tq = (seg[i] & 15) as usize;
                    i += 1;
                    if pq != 0 || tq > 3 || i + 64 > seg.len() {
                        return None;
                    }
                    for k in 0..64 {
                        quant[tq][ZIGZAG[k]] = seg[i + k] as u16;
                    }
                    quant_ok[tq] = true;
                    i += 64;
                }
            }
            0xc4 => {
                let mut i = 0;
                while i < seg.len() {
                    let class = seg[i] >> 4;
                    let id = (seg[i] & 15) as usize;
                    i += 1;
                    if id > 3 || i + 16 > seg.len() {
                        return None;
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[i..i + 16]);
                    i += 16;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    if i + total > seg.len() {
                        return None;
                    }
                    let table = Huff::build(counts, &seg[i..i + total])?;
                    if class == 0 {
                        dc_tables[id] = table;
                    } else {
                        ac_tables[id] = table;
                    }
                    i += total;
                }
            }
            0xc0 => {
                // SOF0 baseline only (0xc1/c2 progressive etc. rejected).
                if seg.len() < 6 || seg[0] != 8 {
                    return None;
                }
                height = ((seg[1] as usize) << 8) | seg[2] as usize;
                width = ((seg[3] as usize) << 8) | seg[4] as usize;
                let n = seg[5] as usize;
                if width == 0 || height == 0 || width > 4096 || height > 4096 || !(n == 1 || n == 3) {
                    return None;
                }
                if seg.len() < 6 + 3 * n {
                    return None;
                }
                comps.clear();
                for c in 0..n {
                    let (id, hv, tq) = (seg[6 + 3 * c], seg[7 + 3 * c], seg[8 + 3 * c] as usize);
                    let (h, v) = ((hv >> 4) as usize, (hv & 15) as usize);
                    if !(1..=2).contains(&h) || !(1..=2).contains(&v) || tq > 3 {
                        return None;
                    }
                    comps.push(Comp { id, h, v, tq, plane: c, ..Default::default() });
                }
            }
            0xdd => {
                if seg.len() >= 2 {
                    restart_interval = ((seg[0] as usize) << 8) | seg[1] as usize;
                }
            }
            0xc1..=0xcf if marker != 0xc4 && marker != 0xc8 && marker != 0xcc => return None,
            _ => {} // APPn, COM, DNL...: skip
        }
        pos += len;
    };

    if comps.is_empty() || width == 0 {
        return None;
    }
    // SOS header.
    if scan_pos + 2 > data.len() {
        return None;
    }
    let sos_len = ((data[scan_pos] as usize) << 8) | data[scan_pos + 1] as usize;
    if sos_len < 6 || scan_pos + sos_len > data.len() {
        return None;
    }
    let seg = &data[scan_pos + 2..scan_pos + sos_len];
    let ns = seg[0] as usize;
    if ns != comps.len() || seg.len() < 1 + 2 * ns {
        return None;
    }
    for c in 0..ns {
        let (id, tt) = (seg[1 + 2 * c], seg[2 + 2 * c]);
        let comp = comps.iter_mut().find(|k| k.id == id)?;
        comp.dc_table = (tt >> 4) as usize;
        comp.ac_table = (tt & 15) as usize;
        if comp.dc_table > 3 || comp.ac_table > 3 || !quant_ok[comp.tq] {
            return None;
        }
    }

    let hmax = comps.iter().map(|c| c.h).max().unwrap();
    let vmax = comps.iter().map(|c| c.v).max().unwrap();
    let mcus_x = width.div_ceil(8 * hmax);
    let mcus_y = height.div_ceil(8 * vmax);
    for c in &mut comps {
        c.width = mcus_x * c.h * 8;
        c.height = mcus_y * c.v * 8;
    }
    let mut planes: Vec<Vec<u8>> = comps.iter().map(|c| vec![0u8; c.width * c.height]).collect();

    let mut bits = Bits::new(data, scan_pos + sos_len);
    let mut mcu = 0usize;
    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0 && mcu > 0 && mcu % restart_interval == 0 {
                bits.restart();
                for c in &mut comps {
                    c.dc_pred = 0;
                }
            }
            mcu += 1;
            for ci in 0..comps.len() {
                let (ch, cv, tq, dct, act) = {
                    let c = &comps[ci];
                    (c.h, c.v, c.tq, c.dc_table, c.ac_table)
                };
                for by in 0..cv {
                    for bx in 0..ch {
                        let mut block = [0f32; 64];
                        let size = bits.decode(&dc_tables[dct])? as u32;
                        if size > 15 {
                            return None;
                        }
                        comps[ci].dc_pred += bits.receive_extend(size);
                        block[0] = (comps[ci].dc_pred * quant[tq][0] as i32) as f32;
                        let mut k = 1usize;
                        while k < 64 {
                            let rs = bits.decode(&ac_tables[act])?;
                            let (run, size) = ((rs >> 4) as usize, (rs & 15) as u32);
                            if size == 0 {
                                if run != 15 {
                                    break; // EOB
                                }
                                k += 16;
                                continue;
                            }
                            if size > 10 {
                                return None;
                            }
                            k += run;
                            if k >= 64 {
                                return None;
                            }
                            let v = bits.receive_extend(size);
                            block[ZIGZAG[k]] = (v * quant[tq][ZIGZAG[k]] as i32) as f32;
                            k += 1;
                        }
                        idct(&mut block);
                        let plane_w = comps[ci].width;
                        let ox = (mx * ch + bx) * 8;
                        let oy = (my * cv + by) * 8;
                        let plane = &mut planes[comps[ci].plane];
                        for y in 0..8 {
                            for x in 0..8 {
                                let v = block[y * 8 + x].round().clamp(0.0, 255.0) as u8;
                                plane[(oy + y) * plane_w + ox + x] = v;
                            }
                        }
                    }
                }
            }
        }
    }

    let sample = |ci: usize, x: usize, y: usize| -> f32 {
        let c = &comps[ci];
        let sx = (x * c.h / hmax).min(c.width - 1);
        let sy = (y * c.v / vmax).min(c.height - 1);
        planes[c.plane][sy * c.width + sx] as f32
    };
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let px = if comps.len() == 1 {
                let g = sample(0, x, y) as u32;
                (g << 16) | (g << 8) | g
            } else {
                let (yy, cb, cr) = (sample(0, x, y), sample(1, x, y) - 128.0, sample(2, x, y) - 128.0);
                let r = (yy + 1.402 * cr).round().clamp(0.0, 255.0) as u32;
                let g = (yy - 0.34414 * cb - 0.71414 * cr).round().clamp(0.0, 255.0) as u32;
                let b = (yy + 1.772 * cb).round().clamp(0.0, 255.0) as u32;
                (r << 16) | (g << 8) | b
            };
            pixels.push(px);
        }
    }
    Some(Image { width, height, pixels })
}
