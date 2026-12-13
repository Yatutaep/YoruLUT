use crate::config::{Config, GradeSettings};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    Custom,
    Builtin,
    CubeFile,
}

#[derive(Debug, Clone)]
pub struct LutPresetInfo {
    pub id: String,
    pub display_name: String,
    pub kind: PresetKind,
}

pub const BUILTIN_PRESETS: &[(&str, &str)] = &[
    ("cyberpunk_edgerunners", "Edgerunners"),
    ("night_city_2077", "Night City"),
    ("miku_twilight_neon", "Miku Neon"),
    ("blade_runner_2049", "Blade Runner"),
    ("synthwave_outrun", "Synthwave"),
    ("kiroshi_optic", "Kiroshi CRT"),
];

#[derive(Debug, Clone)]
pub struct Lut3D {
    pub name: String,
    pub size: usize,
    /// Packed RGBA32F texels in D3D11 3D texture order (R fastest, then G, then B).
    pub rgba32f: Vec<f32>,
}

pub fn luts_directory() -> PathBuf {
    if Path::new("Cargo.toml").exists() {
        return PathBuf::from("luts");
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("luts");
            if candidate.exists() {
                return candidate;
            }
            if let Some(p2) = dir.parent().and_then(|p| p.parent()) {
                let repo_luts = p2.join("luts");
                if repo_luts.exists() || p2.join("Cargo.toml").exists() {
                    return repo_luts;
                }
            }
            return candidate;
        }
    }
    PathBuf::from("luts")
}

pub fn ensure_builtin_cube_files(dir: &Path) {
    let _ = fs::create_dir_all(dir);
    for &(id, title) in BUILTIN_PRESETS {
        let path = dir.join(format!("{id}.cube"));
        if !path.exists() {
            let lut = generate_builtin_lut(id);
            let cube_text = export_cube_str(&lut, title);
            let _ = fs::write(path, cube_text);
        }
    }
}

pub fn list_available_presets(dir: &Path, cfg: &Config) -> Vec<LutPresetInfo> {
    let mut out = Vec::new();

    // User-created custom presets first so they're immediately reachable
    for cp in &cfg.custom_presets {
        out.push(LutPresetInfo {
            id: cp.id.clone(),
            display_name: cp.name.clone(),
            kind: PresetKind::Custom,
        });
    }

    for &(id, name) in BUILTIN_PRESETS {
        out.push(LutPresetInfo {
            id: id.to_string(),
            display_name: name.to_string(),
            kind: PresetKind::Builtin,
        });
    }

    out.extend(scan_custom_cube_files(dir));
    out
}

pub fn list_base_luts(dir: &Path) -> Vec<LutPresetInfo> {
    let mut out = vec![LutPresetInfo {
        id: "none".to_string(),
        display_name: "None (Pure Custom)".to_string(),
        kind: PresetKind::Builtin,
    }];
    for &(id, name) in BUILTIN_PRESETS {
        out.push(LutPresetInfo {
            id: id.to_string(),
            display_name: name.to_string(),
            kind: PresetKind::Builtin,
        });
    }
    out.extend(scan_custom_cube_files(dir));
    out
}

fn scan_custom_cube_files(dir: &Path) -> Vec<LutPresetInfo> {
    let mut custom = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("cube"))
                .unwrap_or(false)
            {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    let is_builtin = BUILTIN_PRESETS.iter().any(|&(id, _)| id == stem);
                    if !is_builtin {
                        if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                            custom.push(LutPresetInfo {
                                id: format!("file:{fname}"),
                                display_name: stem.to_string(),
                                kind: PresetKind::CubeFile,
                            });
                        }
                    }
                }
            }
        }
        custom.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    }
    custom
}

pub fn resolve_lut(base_lut_id: &str, luts_dir: &Path) -> Lut3D {
    if base_lut_id == "none" {
        return generate_identity_lut(33);
    }
    if let Some(fname) = base_lut_id.strip_prefix("file:") {
        let path = luts_dir.join(fname);
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(lut) = parse_cube_str(&text, fname) {
                return lut;
            }
        }
    }
    let candidate = luts_dir.join(format!("{base_lut_id}.cube"));
    if candidate.exists() {
        if let Ok(text) = fs::read_to_string(&candidate) {
            if let Ok(lut) = parse_cube_str(&text, base_lut_id) {
                return lut;
            }
        }
    }
    generate_builtin_lut(base_lut_id)
}

pub fn generate_identity_lut(n: usize) -> Lut3D {
    let mut rgba32f = Vec::with_capacity(n * n * n * 4);
    for bi in 0..n {
        let b = bi as f32 / (n - 1) as f32;
        for gi in 0..n {
            let g = gi as f32 / (n - 1) as f32;
            for ri in 0..n {
                let r = ri as f32 / (n - 1) as f32;
                rgba32f.extend_from_slice(&[r, g, b, 1.0]);
            }
        }
    }
    Lut3D {
        name: "Identity".to_string(),
        size: n,
        rgba32f,
    }
}

pub fn sample_lut_trilinear(lut: &Lut3D, r: f32, g: f32, b: f32) -> [f32; 3] {
    let n = lut.size;
    let max_idx = (n - 1) as f32;
    let rf = (r.clamp(0.0, 1.0) * max_idx).min(max_idx);
    let gf = (g.clamp(0.0, 1.0) * max_idx).min(max_idx);
    let bf = (b.clamp(0.0, 1.0) * max_idx).min(max_idx);

    let r0 = (rf.floor() as usize).min(n - 1);
    let g0 = (gf.floor() as usize).min(n - 1);
    let b0 = (bf.floor() as usize).min(n - 1);
    let r1 = (r0 + 1).min(n - 1);
    let g1 = (g0 + 1).min(n - 1);
    let b1 = (b0 + 1).min(n - 1);

    let tr = rf - r0 as f32;
    let tg = gf - g0 as f32;
    let tb = bf - b0 as f32;

    let at = |ri: usize, gi: usize, bi: usize| -> [f32; 3] {
        let idx = (ri + gi * n + bi * n * n) * 4;
        [lut.rgba32f[idx], lut.rgba32f[idx + 1], lut.rgba32f[idx + 2]]
    };

    let c00 = mix3(at(r0, g0, b0), at(r1, g0, b0), tr);
    let c10 = mix3(at(r0, g1, b0), at(r1, g1, b0), tr);
    let c01 = mix3(at(r0, g0, b1), at(r1, g0, b1), tr);
    let c11 = mix3(at(r0, g1, b1), at(r1, g1, b1), tr);
    let c0 = mix3(c00, c10, tg);
    let c1 = mix3(c01, c11, tg);
    mix3(c0, c1, tb)
}

pub fn hue_to_rgb(h: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let r = (h - 3.0).abs() - 1.0;
    let g = 2.0 - (h - 2.0).abs();
    let b = 2.0 - (h - 4.0).abs();
    [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
}

fn rotate_hue_rgb(c: [f32; 3], shift: f32) -> [f32; 3] {
    if shift.abs() < 1e-4 {
        return c;
    }
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let angle = shift * std::f32::consts::TAU;
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let dot_k = (c[0] + c[1] + c[2]) / 3.0;
    // Rodrigues rotation around (1,1,1)/sqrt(3)
    let u = [1.0 / 3.0_f32.sqrt(); 3];
    let cross = [
        u[1] * c[2] - u[2] * c[1],
        u[2] * c[0] - u[0] * c[2],
        u[0] * c[1] - u[1] * c[0],
    ];
    let _ = k;
    [
        (c[0] * cos_a + cross[0] * sin_a + dot_k * (1.0 - cos_a)).clamp(0.0, 1.0),
        (c[1] * cos_a + cross[1] * sin_a + dot_k * (1.0 - cos_a)).clamp(0.0, 1.0),
        (c[2] * cos_a + cross[2] * sin_a + dot_k * (1.0 - cos_a)).clamp(0.0, 1.0),
    ]
}

/// Applies the full color pipeline (Exposure + Gamma + Contrast + Vibrance + Base LUT + Color Lab)
/// to one RGB pixel. Matches `ps_composite` in HLSL.
pub fn grade_rgb_with_settings(
    base_lut: &Lut3D,
    grade: &GradeSettings,
    r_in: f32,
    g_in: f32,
    b_in: f32,
) -> [f32; 3] {
    let gain = 2.0_f32.powf(grade.exposure * 1.4);
    let inv_gamma = 1.0 / grade.gamma.clamp(0.75, 1.35);
    let mut col = [
        (r_in * gain).clamp(0.0, 1.0).powf(inv_gamma),
        (g_in * gain).clamp(0.0, 1.0).powf(inv_gamma),
        (b_in * gain).clamp(0.0, 1.0).powf(inv_gamma),
    ];

    col = [
        ((col[0] - 0.5) * grade.contrast + 0.5).clamp(0.0, 1.0),
        ((col[1] - 0.5) * grade.contrast + 0.5).clamp(0.0, 1.0),
        ((col[2] - 0.5) * grade.contrast + 0.5).clamp(0.0, 1.0),
    ];

    if grade.vibrance.abs() > 0.001 {
        let avg = (col[0] + col[1] + col[2]) / 3.0;
        let mx = col[0].max(col[1]).max(col[2]);
        let amt = (mx - avg) * (-grade.vibrance * 3.0);
        col = [
            (col[0] + (mx - col[0]) * amt).clamp(0.0, 1.0),
            (col[1] + (mx - col[1]) * amt).clamp(0.0, 1.0),
            (col[2] + (mx - col[2]) * amt).clamp(0.0, 1.0),
        ];
    }

    if grade.lut_intensity > 0.001 {
        let lut_c = sample_lut_trilinear(base_lut, col[0], col[1], col[2]);
        col = mix3(col, lut_c, grade.lut_intensity);
    }

    // Color Lab adjustments
    if grade.black_lift > 0.001 {
        let l = grade.black_lift;
        col = [
            col[0] * (1.0 - l) + l,
            col[1] * (1.0 - l) + l,
            col[2] * (1.0 - l) + l,
        ];
    }
    if grade.temperature.abs() > 0.001 {
        col[0] = (col[0] + grade.temperature * 0.12).clamp(0.0, 1.0);
        col[2] = (col[2] - grade.temperature * 0.12).clamp(0.0, 1.0);
    }
    if grade.tint.abs() > 0.001 {
        col[0] = (col[0] + grade.tint * 0.06).clamp(0.0, 1.0);
        col[1] = (col[1] - grade.tint * 0.10).clamp(0.0, 1.0);
        col[2] = (col[2] + grade.tint * 0.06).clamp(0.0, 1.0);
    }
    if grade.hue_shift.abs() > 0.001 {
        col = rotate_hue_rgb(col, grade.hue_shift);
    }

    let y = luma(col[0], col[1], col[2]).clamp(0.0, 1.0);
    if grade.shadow_amt > 0.001 {
        let st = hue_to_rgb(grade.shadow_hue);
        let w_sh = (1.0 - (y / 0.52).min(1.0)).powf(1.4) * (y * 5.0).min(1.0);
        let target = [
            (col[0] * (0.45 + st[0] * 0.95)).clamp(0.0, 1.0),
            (col[1] * (0.45 + st[1] * 0.95)).clamp(0.0, 1.0),
            (col[2] * (0.45 + st[2] * 0.95)).clamp(0.0, 1.0),
        ];
        col = mix3(col, target, w_sh * grade.shadow_amt);
    }
    if grade.high_amt > 0.001 {
        let ht = hue_to_rgb(grade.high_hue);
        let w_hi = ((y - 0.36) / 0.58).clamp(0.0, 1.0).powf(1.3) * ((1.0 - y) * 5.0).min(1.0);
        let target = [
            (col[0] * (0.55 + ht[0] * 0.75)).clamp(0.0, 1.0),
            (col[1] * (0.55 + ht[1] * 0.75)).clamp(0.0, 1.0),
            (col[2] * (0.55 + ht[2] * 0.75)).clamp(0.0, 1.0),
        ];
        col = mix3(col, target, w_hi * grade.high_amt);
    }

    col
}

pub fn bake_grade_to_lut(base_lut: &Lut3D, grade: &GradeSettings, title: &str) -> Lut3D {
    const N: usize = 33;
    let mut rgba32f = Vec::with_capacity(N * N * N * 4);
    for bi in 0..N {
        let b_in = bi as f32 / (N - 1) as f32;
        for gi in 0..N {
            let g_in = gi as f32 / (N - 1) as f32;
            for ri in 0..N {
                let r_in = ri as f32 / (N - 1) as f32;
                let [r, g, b] = grade_rgb_with_settings(base_lut, grade, r_in, g_in, b_in);
                rgba32f.extend_from_slice(&[r, g, b, 1.0]);
            }
        }
    }
    Lut3D {
        name: title.to_string(),
        size: N,
        rgba32f,
    }
}

pub fn export_custom_cube_to_dir(
    title: &str,
    base_lut: &Lut3D,
    grade: &GradeSettings,
    dir: &Path,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let safe_stem: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let stem = safe_stem.trim().replace(' ', "_");
    let fname = if stem.is_empty() {
        "custom_grade.cube".to_string()
    } else {
        format!("{stem}.cube")
    };
    let path = dir.join(fname);
    let baked = bake_grade_to_lut(base_lut, grade, title);
    let content = export_cube_str(&baked, title);
    fs::write(&path, content)?;
    Ok(path)
}

pub fn parse_cube_str(text: &str, fallback_name: &str) -> Result<Lut3D, String> {
    let mut name = fallback_name.to_string();
    let mut size: Option<usize> = None;
    let mut domain_min = [0.0_f32, 0.0, 0.0];
    let mut domain_max = [1.0_f32, 1.0, 1.0];
    let mut entries: Vec<[f32; 3]> = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("TITLE") {
            let cleaned = rest.trim().trim_matches('"').trim();
            if !cleaned.is_empty() {
                name = cleaned.to_string();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
            let n: usize = rest
                .trim()
                .parse()
                .map_err(|_| "Invalid LUT_3D_SIZE".to_string())?;
            if !(2..=65).contains(&n) {
                return Err(format!("Unsupported LUT_3D_SIZE {n}"));
            }
            size = Some(n);
            continue;
        }
        if let Some(rest) = line.strip_prefix("DOMAIN_MIN") {
            if let Some(v) = parse_triplet(rest) {
                domain_min = v;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("DOMAIN_MAX") {
            if let Some(v) = parse_triplet(rest) {
                domain_max = v;
            }
            continue;
        }
        if line.starts_with("LUT_1D_SIZE") {
            return Err("1D .cube LUTs are not supported; expected LUT_3D_SIZE".to_string());
        }
        if let Some(rgb) = parse_triplet(line) {
            entries.push(rgb);
        }
    }

    let n = size.ok_or_else(|| "Missing LUT_3D_SIZE in .cube".to_string())?;
    let expected = n * n * n;
    if entries.len() != expected {
        return Err(format!(
            "Expected {expected} RGB entries for size {n}, found {}",
            entries.len()
        ));
    }

    let mut rgba32f = Vec::with_capacity(expected * 4);
    for [r, g, b] in entries {
        rgba32f.push(normalize_domain(r, domain_min[0], domain_max[0]));
        rgba32f.push(normalize_domain(g, domain_min[1], domain_max[1]));
        rgba32f.push(normalize_domain(b, domain_min[2], domain_max[2]));
        rgba32f.push(1.0);
    }

    Ok(Lut3D {
        name,
        size: n,
        rgba32f,
    })
}

fn parse_triplet(s: &str) -> Option<[f32; 3]> {
    let mut parts = s.split_whitespace();
    let r: f32 = parts.next()?.parse().ok()?;
    let g: f32 = parts.next()?.parse().ok()?;
    let b: f32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([r, g, b])
}

fn normalize_domain(v: f32, d_min: f32, d_max: f32) -> f32 {
    let span = (d_max - d_min).abs();
    if span > 1e-5 {
        ((v - d_min) / (d_max - d_min)).clamp(0.0, 1.0)
    } else {
        v.clamp(0.0, 1.0)
    }
}

pub fn export_cube_str(lut: &Lut3D, title: &str) -> String {
    let mut out = String::with_capacity(lut.size * lut.size * lut.size * 26);
    out.push_str(&format!("TITLE \"{title}\"\n"));
    out.push_str(&format!("LUT_3D_SIZE {}\n", lut.size));
    out.push_str("DOMAIN_MIN 0.0 0.0 0.0\n");
    out.push_str("DOMAIN_MAX 1.0 1.0 1.0\n");
    for chunk in lut.rgba32f.chunks_exact(4) {
        out.push_str(&format!(
            "{:.6} {:.6} {:.6}\n",
            chunk[0], chunk[1], chunk[2]
        ));
    }
    out
}

pub fn generate_builtin_lut(preset_id: &str) -> Lut3D {
    const N: usize = 33;
    let mut rgba32f = Vec::with_capacity(N * N * N * 4);

    for bi in 0..N {
        let b_in = bi as f32 / (N - 1) as f32;
        for gi in 0..N {
            let g_in = gi as f32 / (N - 1) as f32;
            for ri in 0..N {
                let r_in = ri as f32 / (N - 1) as f32;
                let [r, g, b] = grade_pixel(preset_id, r_in, g_in, b_in);
                rgba32f.push(r.clamp(0.0, 1.0));
                rgba32f.push(g.clamp(0.0, 1.0));
                rgba32f.push(b.clamp(0.0, 1.0));
                rgba32f.push(1.0);
            }
        }
    }

    Lut3D {
        name: preset_id.to_string(),
        size: N,
        rgba32f,
    }
}

#[inline]
fn luma(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[inline]
fn s_curve(x: f32, strength: f32) -> f32 {
    let s = x * x * (3.0 - 2.0 * x);
    x + (s - x) * strength
}

#[inline]
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn split_tone(
    r: f32,
    g: f32,
    b: f32,
    shadow_tint: [f32; 3],
    mid_tint: [f32; 3],
    high_tint: [f32; 3],
    shadow_amt: f32,
    mid_amt: f32,
    high_amt: f32,
) -> [f32; 3] {
    let y = luma(r, g, b).clamp(0.0, 1.0);
    let w_shadow = (1.0 - (y / 0.48).min(1.0)).powf(1.5) * (y * 6.0).min(1.0);
    let w_high = ((y - 0.42) / 0.52).clamp(0.0, 1.0).powf(1.3) * ((1.0 - y) * 5.0).min(1.0);
    let w_mid = (1.0 - ((y - 0.5).abs() * 2.0)).clamp(0.0, 1.0);

    let mut out = [r, g, b];
    out = mix3(
        out,
        [
            out[0] * shadow_tint[0],
            out[1] * shadow_tint[1],
            out[2] * shadow_tint[2],
        ],
        w_shadow * shadow_amt,
    );
    out = mix3(
        out,
        [out[0] * mid_tint[0], out[1] * mid_tint[1], out[2] * mid_tint[2]],
        w_mid * mid_amt,
    );
    out = mix3(
        out,
        [
            out[0] * high_tint[0],
            out[1] * high_tint[1],
            out[2] * high_tint[2],
        ],
        w_high * high_amt,
    );
    out
}

fn push_cyber_hues(r: f32, g: f32, b: f32, cyan_pull: f32, magenta_pull: f32) -> [f32; 3] {
    let max_c = r.max(g).max(b);
    let min_c = r.min(g).min(b);
    let sat = if max_c > 1e-4 {
        (max_c - min_c) / max_c
    } else {
        0.0
    };
    if sat < 0.05 {
        return [r, g, b];
    }

    let cool_weight = ((b + g * 0.65) - r).clamp(0.0, 1.0);
    let warm_weight = (r - g.min(b)).clamp(0.0, 1.0);

    let mut nr = r;
    let mut ng = g;
    let mut nb = b;

    if cool_weight > 0.0 {
        nr = (nr - cool_weight * cyan_pull * 0.18).max(0.0);
        ng = (ng + cool_weight * cyan_pull * 0.16).min(1.0);
        nb = (nb + cool_weight * cyan_pull * 0.22).min(1.0);
    }
    if warm_weight > 0.0 {
        let red_dom = (r - g).clamp(0.0, 1.0);
        nr = (nr + red_dom * magenta_pull * 0.12).min(1.0);
        ng = (ng - red_dom * magenta_pull * 0.10).max(0.0);
        nb = (nb + red_dom * magenta_pull * 0.28).min(1.0);
    }
    [nr, ng, nb]
}

fn grade_pixel(preset_id: &str, r_in: f32, g_in: f32, b_in: f32) -> [f32; 3] {
    match preset_id {
        "night_city_2077" => {
            let r = s_curve(r_in, 0.34);
            let g = s_curve(g_in, 0.32);
            let b = s_curve(b_in, 0.30);
            let [r, g, b] = split_tone(
                r,
                g,
                b,
                [0.68, 1.10, 1.24],
                [0.96, 1.00, 1.06],
                [1.20, 0.98, 0.72],
                0.72,
                0.20,
                0.68,
            );
            push_cyber_hues(r, g, b, 0.35, 0.18)
        }
        "miku_twilight_neon" => {
            let r = s_curve(r_in, 0.24);
            let g = s_curve(g_in, 0.24);
            let b = s_curve(b_in, 0.24);
            let [r, g, b] = split_tone(
                r,
                g,
                b,
                [0.78, 0.94, 1.28],
                [0.95, 1.04, 1.12],
                [1.14, 0.96, 0.86],
                0.62,
                0.22,
                0.52,
            );
            push_cyber_hues(r, g, b, 0.42, 0.10)
        }
        "blade_runner_2049" => {
            let lift = 0.025;
            let r = lift + s_curve(r_in, 0.22) * (1.0 - lift);
            let g = lift + s_curve(g_in, 0.20) * (1.0 - lift);
            let b = lift * 1.15 + s_curve(b_in, 0.20) * (1.0 - lift);
            split_tone(
                r,
                g,
                b,
                [0.72, 1.06, 1.18],
                [1.06, 0.98, 0.88],
                [1.22, 0.98, 0.68],
                0.65,
                0.35,
                0.78,
            )
        }
        "synthwave_outrun" => {
            let r = s_curve(r_in, 0.36);
            let g = s_curve(g_in, 0.32);
            let b = s_curve(b_in, 0.36);
            let [r, g, b] = split_tone(
                r,
                g,
                b,
                [0.92, 0.70, 1.32],
                [1.16, 0.84, 1.18],
                [0.84, 1.14, 1.22],
                0.72,
                0.42,
                0.55,
            );
            push_cyber_hues(r, g, b, 0.32, 0.52)
        }
        "kiroshi_optic" => {
            let r = s_curve(r_in, 0.30);
            let g = s_curve(g_in, 0.34);
            let b = s_curve(b_in, 0.34);
            let [r, g, b] = split_tone(
                r,
                g,
                b,
                [0.64, 1.16, 1.24],
                [0.82, 1.08, 1.12],
                [0.94, 1.12, 1.10],
                0.78,
                0.42,
                0.36,
            );
            push_cyber_hues(r, g, b, 0.45, 0.08)
        }
        _ => {
            let r = s_curve(r_in, 0.32);
            let g = s_curve(g_in, 0.30);
            let b = s_curve(b_in, 0.32);
            let [r, g, b] = split_tone(
                r,
                g,
                b,
                [0.74, 0.88, 1.30],
                [0.98, 0.96, 1.08],
                [1.06, 1.04, 1.12],
                0.68,
                0.24,
                0.40,
            );
            push_cyber_hues(r, g, b, 0.48, 0.44)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_parses_cube_roundtrip() {
        let lut = generate_builtin_lut("cyberpunk_edgerunners");
        assert_eq!(lut.size, 33);
        let exported = export_cube_str(&lut, "Cyberpunk Edgerunners");
        let parsed = parse_cube_str(&exported, "fallback").expect("parse exported .cube");
        assert_eq!(parsed.name, "Cyberpunk Edgerunners");
        assert_eq!(parsed.size, 33);
    }

    #[test]
    fn bakes_color_lab_grade_into_valid_cube() {
        let id = generate_identity_lut(33);
        let mut grade = GradeSettings::for_builtin("none");
        grade.shadow_hue = 0.50;
        grade.shadow_amt = 0.80;
        grade.temperature = 0.35;
        grade.black_lift = 0.05;
        let baked = bake_grade_to_lut(&id, &grade, "Baked Test");
        assert_eq!(baked.size, 33);
        assert!(baked.rgba32f.iter().all(|v| (0.0..=1.0).contains(v)));
        // Black (0,0,0) should be lifted to >= 0.04
        assert!(baked.rgba32f[0] >= 0.04);
    }
}
