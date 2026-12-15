use crate::config::Config;
use crate::lut::{grade_rgb_with_settings, Lut3D};
use windows::Win32::UI::Magnification::{
    MagInitialize, MagSetFullscreenColorEffect, MagUninitialize, MAGCOLOREFFECT,
};

pub struct MatrixEngine {
    initialized: bool,
    active: bool,
}

impl MatrixEngine {
    pub fn new() -> Self {
        Self {
            initialized: false,
            active: false,
        }
    }

    pub fn apply(&mut self, cfg: &Config, base_lut: &Lut3D) {
        let should_apply = cfg.enabled && cfg.engine == "matrix";
        if !should_apply {
            if self.active {
                self.reset_identity();
                self.active = false;
            }
            if self.initialized {
                unsafe {
                    let _ = MagUninitialize();
                }
                self.initialized = false;
            }
            return;
        }

        if !self.initialized {
            self.initialized = unsafe { MagInitialize().as_bool() };
            if !self.initialized {
                return;
            }
        }

        let effect = compute_matrix_from_lut(base_lut, cfg);
        unsafe {
            let _ = MagSetFullscreenColorEffect(&effect);
        }
        self.active = true;
    }

    pub fn reset_identity(&self) {
        if !self.initialized {
            return;
        }
        let id = identity_matrix();
        unsafe {
            let _ = MagSetFullscreenColorEffect(&id);
        }
    }
}

impl Drop for MatrixEngine {
    fn drop(&mut self) {
        if self.initialized {
            if self.active {
                self.reset_identity();
            }
            unsafe {
                let _ = MagUninitialize();
            }
        }
    }
}

pub fn identity_matrix() -> MAGCOLOREFFECT {
    MAGCOLOREFFECT {
        transform: [
            1.0, 0.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 0.0, 1.0,
        ],
    }
}

/// Fits an affine RGB transform [R', G', B'] = [R, G, B, 1] * W from the active Base LUT + Color Lab
/// settings via 5x5x5 least-squares.
pub fn compute_matrix_from_lut(base_lut: &Lut3D, cfg: &Config) -> MAGCOLOREFFECT {
    let mut xtx = [[0.0_f64; 4]; 4];
    let mut xty = [[0.0_f64; 3]; 4];

    for bi in 0..5 {
        let b = bi as f32 / 4.0;
        for gi in 0..5 {
            let g = gi as f32 / 4.0;
            for ri in 0..5 {
                let r = ri as f32 / 4.0;
                let [tr, tg, tb] = grade_rgb_with_settings(base_lut, &cfg.grade, r, g, b);
                let x = [r as f64, g as f64, b as f64, 1.0];
                let y = [tr as f64, tg as f64, tb as f64];
                for i in 0..4 {
                    for j in 0..4 {
                        xtx[i][j] += x[i] * x[j];
                    }
                    for c in 0..3 {
                        xty[i][c] += x[i] * y[c];
                    }
                }
            }
        }
    }

    let w = solve_4x3(&xtx, &xty).unwrap_or([
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 0.0],
    ]);

    MAGCOLOREFFECT {
        transform: [
            w[0][0] as f32, w[0][1] as f32, w[0][2] as f32, 0.0, 0.0,
            w[1][0] as f32, w[1][1] as f32, w[1][2] as f32, 0.0, 0.0,
            w[2][0] as f32, w[2][1] as f32, w[2][2] as f32, 0.0, 0.0,
            0.0,            0.0,            0.0,            1.0, 0.0,
            w[3][0] as f32, w[3][1] as f32, w[3][2] as f32, 0.0, 1.0,
        ],
    }
}

fn solve_4x3(a: &[[f64; 4]; 4], b: &[[f64; 3]; 4]) -> Option<[[f64; 3]; 4]> {
    let mut mat = *a;
    let mut rhs = *b;

    for col in 0..4 {
        let mut pivot = col;
        let mut best = mat[col][col].abs();
        for r in (col + 1)..4 {
            if mat[r][col].abs() > best {
                best = mat[r][col].abs();
                pivot = r;
            }
        }
        if best < 1e-9 {
            return None;
        }
        mat.swap(col, pivot);
        rhs.swap(col, pivot);

        let inv = 1.0 / mat[col][col];
        for j in col..4 {
            mat[col][j] *= inv;
        }
        for c in 0..3 {
            rhs[col][c] *= inv;
        }

        for r in 0..4 {
            if r != col {
                let factor = mat[r][col];
                for j in col..4 {
                    mat[r][j] -= factor * mat[col][j];
                }
                for c in 0..3 {
                    rhs[r][c] -= factor * rhs[col][c];
                }
            }
        }
    }

    Some(rhs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GradeSettings;
    use crate::lut::generate_identity_lut;

    #[test]
    fn identity_lut_fits_identity_matrix() {
        let lut = generate_identity_lut(4);
        let mut cfg = Config::default();
        cfg.grade = GradeSettings::for_builtin("none");
        cfg.grade.contrast = 1.0;
        cfg.grade.vibrance = 0.0;
        let m = compute_matrix_from_lut(&lut, &cfg);
        assert!((m.transform[0] - 1.0).abs() < 1e-4);
        assert!((m.transform[6] - 1.0).abs() < 1e-4);
        assert!((m.transform[12] - 1.0).abs() < 1e-4);
        assert!(m.transform[20].abs() < 1e-4);
    }
}
