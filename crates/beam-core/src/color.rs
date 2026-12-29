use crate::sidecar::ToneCurvePoint;
use serde::{Deserialize, Serialize};

/// Standard 3x3 matrix multiplication: `result = M * v`.
#[inline]
pub fn mat3_mul_vec3(m: &[f32; 9], v: [f32; 3]) -> [f32; 3] {
    [
        m[0] * v[0] + m[1] * v[1] + m[2] * v[2],
        m[3] * v[0] + m[4] * v[1] + m[5] * v[2],
        m[6] * v[0] + m[7] * v[1] + m[8] * v[2],
    ]
}

/// Multiply two 3x3 matrices in row-major order: `C = A * B`.
pub fn mat3_mul(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 3 + col] =
                a[row * 3] * b[col] + a[row * 3 + 1] * b[3 + col] + a[row * 3 + 2] * b[6 + col];
        }
    }
    out
}

/// Linear Rec.2020 to CIE XYZ (D65 illuminant).
pub const REC2020_TO_XYZ_D65: [f32; 9] = [
    0.636958, 0.144617, 0.168881, 0.262700, 0.677998, 0.059302, 0.000000, 0.028073, 1.060985,
];

/// CIE XYZ to Linear Rec.2020 (D65 illuminant).
pub const XYZ_TO_REC2020_D65: [f32; 9] = [
    1.716651, -0.355671, -0.253366, -0.666684, 1.616481, 0.015769, 0.017640, -0.042771, 0.942103,
];

#[allow(clippy::excessive_precision)]
/// Linear sRGB to CIE XYZ (D65 illuminant).
pub const SRGB_TO_XYZ_D65: [f32; 9] = [
    0.4124564, 0.3575761, 0.1804375, 0.2126729, 0.7151522, 0.0721750, 0.0193339, 0.1191920,
    0.9503041,
];

#[allow(clippy::excessive_precision)]
/// CIE XYZ to Linear sRGB (D65 illuminant).
pub const XYZ_TO_SRGB_D65: [f32; 9] = [
    3.2404542, -1.5371385, -0.4985314, -0.9692660, 1.8760108, 0.0415560, 0.0556434, -0.2040259,
    1.0572252,
];

#[allow(clippy::excessive_precision)]
/// Direct transformation matrix: Linear Rec.2020 -> Linear sRGB (D65).
pub const REC2020_TO_SRGB: [f32; 9] = [
    1.6604910, -0.5876411, -0.0728499, -0.1245505, 1.1328999, -0.0083494, -0.0181508, -0.1005789,
    1.1187297,
];

/// Direct transformation matrix: Linear sRGB -> Linear Rec.2020 (D65).
pub const SRGB_TO_REC2020: [f32; 9] = [
    0.6274041, 0.3292821, 0.0433138, 0.0690972, 0.9195411, 0.0113617, 0.0163914, 0.0880133,
    0.8955953,
];

#[allow(clippy::excessive_precision)]
/// Direct transformation matrix: Linear Rec.2020 -> Linear Display P3 (D65).
pub const REC2020_TO_DISPLAY_P3: [f32; 9] = [
    1.3435783, -0.2821797, -0.0613986, -0.0652975, 1.0757879, -0.0104905, 0.0028218, -0.0195985,
    1.0167767,
];

#[allow(clippy::excessive_precision)]
/// Direct transformation matrix: Linear Rec.2020 -> Linear Adobe RGB (1998) (D65).
pub const REC2020_TO_ADOBE_RGB: [f32; 9] = [
    1.1519784, -0.0975031, -0.0544753, -0.1245505, 1.1328999, -0.0083494, -0.0225304, -0.0498065,
    1.0723369,
];

/// Supported export color spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExportColorSpace {
    #[default]
    Srgb,
    DisplayP3,
    AdobeRgb,
}

impl ExportColorSpace {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Srgb => "sRGB",
            Self::DisplayP3 => "Display P3",
            Self::AdobeRgb => "Adobe RGB",
        }
    }

    pub fn translation_key(&self) -> &'static str {
        match self {
            Self::Srgb => "export_colorspace_srgb",
            Self::DisplayP3 => "export_colorspace_display_p3",
            Self::AdobeRgb => "export_colorspace_adobe_rgb",
        }
    }
}

/// Converts a linear scalar channel [0.0, 1.0] to sRGB gamma-encoded scalar.
#[inline]
pub fn linear_to_srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        x * 12.92
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

/// Converts an sRGB gamma-encoded scalar [0.0, 1.0] to linear scalar.
#[inline]
pub fn srgb_to_linear(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Converts a linear scalar channel [0.0, 1.0] to Adobe RGB (1998) pure-gamma 2.19921875 scalar.
#[inline]
pub fn linear_to_adobe_rgb(x: f32) -> f32 {
    x.clamp(0.0, 1.0).powf(256.0 / 563.0)
}

/// Soft highlight rolloff above 0.85 matching GPU display/export shaders.
#[inline]
pub fn soft_highlight_rolloff(rgb: [f32; 3]) -> [f32; 3] {
    let c = [rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0)];
    let peak = c[0].max(c[1].max(c[2]));
    if peak <= 0.85 {
        return c;
    }
    let excess = peak - 0.85;
    let compressed = 0.85 + (0.15 * excess) / (excess + 0.15);
    let scale = compressed / peak;
    [c[0] * scale, c[1] * scale, c[2] * scale]
}

/// Converts a linear Rec.2020 RGB triplet to gamma-encoded sRGB.
pub fn rec2020_linear_to_srgb_display(rec2020: [f32; 3]) -> [f32; 3] {
    let linear_srgb = mat3_mul_vec3(&REC2020_TO_SRGB, rec2020);
    [
        linear_to_srgb(linear_srgb[0].clamp(0.0, 1.0)),
        linear_to_srgb(linear_srgb[1].clamp(0.0, 1.0)),
        linear_to_srgb(linear_srgb[2].clamp(0.0, 1.0)),
    ]
}

/// Converts a linear Rec.2020 RGB triplet to gamma-encoded Display P3.
pub fn rec2020_linear_to_display_p3(rec2020: [f32; 3]) -> [f32; 3] {
    let lin_p3 = mat3_mul_vec3(&REC2020_TO_DISPLAY_P3, rec2020);
    [
        linear_to_srgb(lin_p3[0].clamp(0.0, 1.0)),
        linear_to_srgb(lin_p3[1].clamp(0.0, 1.0)),
        linear_to_srgb(lin_p3[2].clamp(0.0, 1.0)),
    ]
}

/// Converts a linear Rec.2020 RGB triplet to gamma-encoded Adobe RGB (1998).
pub fn rec2020_linear_to_adobe_rgb(rec2020: [f32; 3]) -> [f32; 3] {
    let lin_adobe = mat3_mul_vec3(&REC2020_TO_ADOBE_RGB, rec2020);
    [
        linear_to_adobe_rgb(lin_adobe[0]),
        linear_to_adobe_rgb(lin_adobe[1]),
        linear_to_adobe_rgb(lin_adobe[2]),
    ]
}

/// Converts a linear Rec.2020 RGB triplet to the requested export color space.
pub fn rec2020_linear_to_color_space(rec2020: [f32; 3], cs: ExportColorSpace) -> [f32; 3] {
    match cs {
        ExportColorSpace::Srgb => rec2020_linear_to_srgb_display(rec2020),
        ExportColorSpace::DisplayP3 => rec2020_linear_to_display_p3(rec2020),
        ExportColorSpace::AdobeRgb => rec2020_linear_to_adobe_rgb(rec2020),
    }
}

#[allow(clippy::excessive_precision)]
/// Bradford cone response matrix (CIE XYZ -> LMS).
const M_BRADFORD: [f32; 9] = [
    0.8951000, 0.2664000, -0.1614000, -0.7502000, 1.7135000, 0.0367000, 0.0389000, -0.0685000,
    1.0296000,
];

#[allow(clippy::excessive_precision)]
/// Inverse Bradford cone response matrix (LMS -> CIE XYZ).
const M_BRADFORD_INV: [f32; 9] = [
    0.9869929, -0.1470543, 0.1599627, 0.4323053, 0.5183603, 0.0492912, -0.0085287, 0.0400428,
    0.9684867,
];

/// Converts temperature and tint slider offsets [-100.0, +100.0] into linear RGB gains.
pub fn white_balance_gains(temp_offset: f32, tint_offset: f32) -> [f32; 3] {
    let t = (temp_offset.clamp(-100.0, 100.0) / 100.0) * 0.5;
    let tint = (tint_offset.clamp(-100.0, 100.0) / 100.0) * 0.5;

    let r_gain = 2.0f32.powf(t);
    let g_gain = 2.0f32.powf(tint);
    let b_gain = 2.0f32.powf(-t);

    [r_gain, g_gain, b_gain]
}

/// Computes a 3x3 Bradford chromatic adaptation matrix in Linear Rec.2020 space
/// for temperature and tint slider offsets [-100.0, +100.0].
pub fn white_balance_bradford_matrix(temp_offset: f32, tint_offset: f32) -> [f32; 9] {
    if temp_offset.abs() < 1e-6 && tint_offset.abs() < 1e-6 {
        return [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    }

    let gains = white_balance_gains(temp_offset, tint_offset);
    let raw_src = [1.0 / gains[0], 1.0 / gains[1], 1.0 / gains[2]];
    let src_lum = (0.2627 * raw_src[0] + 0.6780 * raw_src[1] + 0.0593 * raw_src[2]).max(1e-6);
    let src_rec2020 = [
        raw_src[0] / src_lum,
        raw_src[1] / src_lum,
        raw_src[2] / src_lum,
    ];

    let src_xyz = mat3_mul_vec3(&REC2020_TO_XYZ_D65, src_rec2020);
    let dst_xyz = mat3_mul_vec3(&REC2020_TO_XYZ_D65, [1.0, 1.0, 1.0]);

    let src_lms = mat3_mul_vec3(&M_BRADFORD, src_xyz);
    let dst_lms = mat3_mul_vec3(&M_BRADFORD, dst_xyz);

    let scale_mat = [
        dst_lms[0] / src_lms[0].max(1e-6),
        0.0,
        0.0,
        0.0,
        dst_lms[1] / src_lms[1].max(1e-6),
        0.0,
        0.0,
        0.0,
        dst_lms[2] / src_lms[2].max(1e-6),
    ];

    let cat_xyz = mat3_mul(&M_BRADFORD_INV, &mat3_mul(&scale_mat, &M_BRADFORD));
    mat3_mul(
        &XYZ_TO_REC2020_D65,
        &mat3_mul(&cat_xyz, &REC2020_TO_XYZ_D65),
    )
}

/// Computes (temperature, tint) slider offsets [-100.0, +100.0] that neutralize a sampled linear RGB pixel.
pub fn compute_wb_from_neutral_rgb(rgb: [f32; 3]) -> (f32, f32) {
    let r = rgb[0].max(1e-5);
    let g = rgb[1].max(1e-5);
    let b = rgb[2].max(1e-5);

    let temp = (100.0 * (b / r).log2()).clamp(-100.0, 100.0);
    let target_g = (r * b).sqrt();
    let tint = (200.0 * (target_g / g).log2()).clamp(-100.0, 100.0);
    (temp, tint)
}

/// Converts a contrast slider value [-100.0, +100.0] into an exponential slope factor.
pub fn contrast_slope(contrast: f32) -> f32 {
    let c = contrast.clamp(-100.0, 100.0);
    2.0f32.powf(c / 100.0)
}

// ----------------------------------------------------------------------------
// Tone Curve Spline Interpolation (Monotone Cubic / Fritsch-Carlson)
// ----------------------------------------------------------------------------

/// Evaluates a 256-sample lookup table from a list of ToneCurvePoints using monotone cubic spline interpolation
/// with linear [0, 1] indexing.
pub fn generate_tone_curve_lut(points: &[ToneCurvePoint]) -> [f32; 256] {
    generate_tone_curve_lut_with_shaper(points, 1.0)
}

/// Evaluates a 256-sample lookup table with a perceptual power shaper (x = (i/255)^2.2)
/// to preserve shadow precision in linear working space.
pub fn generate_shaper_tone_curve_lut(points: &[ToneCurvePoint]) -> [f32; 256] {
    generate_tone_curve_lut_with_shaper(points, 2.2)
}

fn generate_tone_curve_lut_with_shaper(points: &[ToneCurvePoint], shaper_gamma: f32) -> [f32; 256] {
    let sample_x = |i: usize| -> f32 {
        let u = i as f32 / 255.0;
        if (shaper_gamma - 1.0).abs() < 1e-6 {
            u
        } else {
            u.powf(shaper_gamma)
        }
    };

    // Filter non-finite points and clamp coordinates
    let mut pts: Vec<ToneCurvePoint> = points
        .iter()
        .copied()
        .filter(|p| p.x.is_finite() && p.y.is_finite())
        .map(|mut p| {
            p.x = p.x.clamp(0.0, 1.0);
            p.y = p.y.clamp(0.0, 1.0);
            p
        })
        .collect();

    if pts.is_empty() {
        let mut lut = [0.0f32; 256];
        for (i, item) in lut.iter_mut().enumerate() {
            *item = sample_x(i);
        }
        return lut;
    }

    // Sort and deduplicate control points by x coordinate
    pts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    pts.dedup_by(|a, b| (a.x - b.x).abs() < 1e-4);

    // Ensure boundary points at x=0 and x=1 exist
    if pts[0].x > 0.0 {
        let first_y = pts[0].y;
        pts.insert(0, ToneCurvePoint { x: 0.0, y: first_y });
    }
    if pts.last().map(|p| p.x < 1.0).unwrap_or(false) {
        let last_y = pts.last().map(|p| p.y).unwrap_or(1.0);
        pts.push(ToneCurvePoint { x: 1.0, y: last_y });
    }

    let n = pts.len();
    if n == 2 {
        let mut lut = [0.0f32; 256];
        let p0 = pts[0];
        let p1 = pts[1];
        let dx = (p1.x - p0.x).max(1e-5);
        for (i, item) in lut.iter_mut().enumerate() {
            let x = sample_x(i);
            let t = ((x - p0.x) / dx).clamp(0.0, 1.0);
            *item = (p0.y + t * (p1.y - p0.y)).clamp(0.0, 1.0);
        }
        return lut;
    }

    // Compute segment slopes delta_k
    let mut deltas = Vec::with_capacity(n - 1);
    let mut h = Vec::with_capacity(n - 1);
    for i in 0..(n - 1) {
        let dx = (pts[i + 1].x - pts[i].x).max(1e-5);
        let dy = pts[i + 1].y - pts[i].y;
        deltas.push(dy / dx);
        h.push(dx);
    }

    // Tangents m_k (Fritsch-Carlson initialization)
    let mut m = vec![0.0f32; n];
    m[0] = deltas[0];
    m[n - 1] = deltas[n - 2];
    for i in 1..(n - 1) {
        m[i] = (deltas[i - 1] + deltas[i]) * 0.5;
    }

    // Monotonicity enforcement
    for i in 0..(n - 1) {
        if deltas[i].abs() < 1e-6 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let alpha = m[i] / deltas[i];
            let beta = m[i + 1] / deltas[i];
            let dist = alpha * alpha + beta * beta;
            if dist > 9.0 {
                let tau = 3.0 / dist.sqrt();
                m[i] = tau * alpha * deltas[i];
                m[i + 1] = tau * beta * deltas[i];
            }
        }
    }

    // Sample into 256 LUT entries using cubic Hermite basis
    let mut lut = [0.0f32; 256];
    let mut seg = 0;
    for (i, item) in lut.iter_mut().enumerate() {
        let x = sample_x(i);

        while seg < n - 2 && x > pts[seg + 1].x {
            seg += 1;
        }

        let x0 = pts[seg].x;
        let x1 = pts[seg + 1].x;
        let y0 = pts[seg].y;
        let y1 = pts[seg + 1].y;
        let dx = (x1 - x0).max(1e-5);
        let t = ((x - x0) / dx).clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;

        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;

        let y = h00 * y0 + h10 * dx * m[seg] + h01 * y1 + h11 * dx * m[seg + 1];
        *item = y.clamp(0.0, 1.0);
    }

    lut
}

// ----------------------------------------------------------------------------
// RGB ↔ HSL Conversion Math
// ----------------------------------------------------------------------------

/// Convert RGB [0.0, 1.0] to HSL (Hue in [0.0, 360.0], Saturation in [0.0, 1.0], Luminance in [0.0, 1.0]).
pub fn rgb_to_hsl(rgb: [f32; 3]) -> [f32; 3] {
    let r = rgb[0].clamp(0.0, 1.0);
    let g = rgb[1].clamp(0.0, 1.0);
    let b = rgb[2].clamp(0.0, 1.0);

    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let delta = max - min;
    let l = (max + min) * 0.5;

    if delta < 1e-5 {
        return [0.0, 0.0, l];
    }

    let s = if l < 0.5 {
        delta / (max + min)
    } else {
        delta / (2.0 - max - min)
    };

    let mut h = if (max - r).abs() < 1e-5 {
        ((g - b) / delta).rem_euclid(6.0)
    } else if (max - g).abs() < 1e-5 {
        ((b - r) / delta) + 2.0
    } else {
        ((r - g) / delta) + 4.0
    };
    h *= 60.0;
    if h < 0.0 {
        h += 360.0;
    }

    [h, s, l]
}

fn hue_to_rgb(p: f32, q: f32, mut t: f32) -> f32 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        return p + (q - p) * 6.0 * t;
    }
    if t < 1.0 / 2.0 {
        return q;
    }
    if t < 2.0 / 3.0 {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    p
}

/// Convert HSL (Hue in [0.0, 360.0], Saturation in [0.0, 1.0], Luminance in [0.0, 1.0]) to RGB [0.0, 1.0].
pub fn hsl_to_rgb(hsl: [f32; 3]) -> [f32; 3] {
    let h = (hsl[0].rem_euclid(360.0)) / 360.0;
    let s = hsl[1].clamp(0.0, 1.0);
    let l = hsl[2].clamp(0.0, 1.0);

    if s < 1e-5 {
        return [l, l, l];
    }

    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;

    [
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    ]
}

/// Computes a row-major 3×3 RGB primaries calibration matrix for Linear Rec.2020.
///
/// Each primary hue (`-100..=100`) gently shifts that primary toward its neighboring
/// primaries, while saturation (`-100..=100`) scales purity relative to neutral gray.
/// Every row is normalized to sum to `1.0` so pure neutral grays `(v, v, v)` remain neutral.
pub fn color_calibration_matrix(
    red_hue: f32,
    red_sat: f32,
    green_hue: f32,
    green_sat: f32,
    blue_hue: f32,
    blue_sat: f32,
) -> [f32; 9] {
    let rh = (red_hue / 100.0).clamp(-1.0, 1.0) * 0.25;
    let rs = (red_sat / 100.0).clamp(-1.0, 1.0) * 0.45;
    let gh = (green_hue / 100.0).clamp(-1.0, 1.0) * 0.25;
    let gs = (green_sat / 100.0).clamp(-1.0, 1.0) * 0.45;
    let bh = (blue_hue / 100.0).clamp(-1.0, 1.0) * 0.25;
    let bs = (blue_sat / 100.0).clamp(-1.0, 1.0) * 0.45;

    let mut m = [
        // Red primary row: hue shifts R toward G (+) or B (-)
        (1.0 + rs).max(0.1),
        rh.max(0.0) - rs * 0.5,
        (-rh).max(0.0) - rs * 0.5,
        // Green primary row: hue shifts G toward B (+) or R (-)
        (-gh).max(0.0) - gs * 0.5,
        (1.0 + gs).max(0.1),
        gh.max(0.0) - gs * 0.5,
        // Blue primary row: hue shifts B toward R (+) or G (-)
        bh.max(0.0) - bs * 0.5,
        (-bh).max(0.0) - bs * 0.5,
        (1.0 + bs).max(0.1),
    ];

    for row in 0..3 {
        let idx = row * 3;
        let sum = m[idx] + m[idx + 1] + m[idx + 2];
        if sum.abs() > 1e-5 {
            m[idx] /= sum;
            m[idx + 1] /= sum;
            m[idx + 2] /= sum;
        } else {
            m[idx] = if row == 0 { 1.0 } else { 0.0 };
            m[idx + 1] = if row == 1 { 1.0 } else { 0.0 };
            m[idx + 2] = if row == 2 { 1.0 } else { 0.0 };
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_srgb_gamma_roundtrip() {
        for i in 0..=100 {
            let val = i as f32 / 100.0;
            let encoded = linear_to_srgb(val);
            let decoded = srgb_to_linear(encoded);
            assert!(
                (val - decoded).abs() < 1e-4,
                "Failed roundtrip for {val}: got {decoded}"
            );
        }
    }

    #[test]
    fn test_rec2020_srgb_matrix_inverse() {
        let identity = mat3_mul(&REC2020_TO_SRGB, &SRGB_TO_REC2020);
        for row in 0..3 {
            for col in 0..3 {
                let expected = if row == col { 1.0 } else { 0.0 };
                let val = identity[row * 3 + col];
                assert!(
                    (val - expected).abs() < 2e-3,
                    "Mismatch at ({row}, {col}): expected {expected}, got {val}"
                );
            }
        }
    }

    #[test]
    fn test_white_point_neutrality() {
        let srgb = rec2020_linear_to_srgb_display([1.0, 1.0, 1.0]);
        for c in srgb {
            assert!((c - 1.0).abs() < 1e-3, "White point shifted: got {c}");
        }
    }

    #[test]
    fn test_tone_curve_identity() {
        let points = vec![
            ToneCurvePoint { x: 0.0, y: 0.0 },
            ToneCurvePoint { x: 0.5, y: 0.5 },
            ToneCurvePoint { x: 1.0, y: 1.0 },
        ];
        let lut = generate_tone_curve_lut(&points);
        assert!((lut[0] - 0.0).abs() < 1e-4);
        assert!((lut[128] - (128.0 / 255.0)).abs() < 1e-3);
        assert!((lut[255] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn test_tone_curve_monotonicity() {
        let points = vec![
            ToneCurvePoint { x: 0.0, y: 0.0 },
            ToneCurvePoint { x: 0.25, y: 0.15 },
            ToneCurvePoint { x: 0.75, y: 0.85 },
            ToneCurvePoint { x: 1.0, y: 1.0 },
        ];
        let lut = generate_tone_curve_lut(&points);
        for i in 1..256 {
            assert!(
                lut[i] >= lut[i - 1],
                "Monotonicity violated at {i}: {} < {}",
                lut[i],
                lut[i - 1]
            );
        }
    }

    #[test]
    fn test_rgb_hsl_roundtrip() {
        let colors = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.8, 0.4, 0.2],
            [0.2, 0.7, 0.9],
        ];

        for rgb in colors {
            let hsl = rgb_to_hsl(rgb);
            let roundtrip = hsl_to_rgb(hsl);
            for ch in 0..3 {
                assert!(
                    (rgb[ch] - roundtrip[ch]).abs() < 1e-3,
                    "Failed HSL roundtrip for {:?}: got {:?}",
                    rgb,
                    roundtrip
                );
            }
        }
    }

    proptest::proptest! {
        #[test]
        fn prop_tone_curve_arbitrary_points_finite_and_bounded(
            raw_pts in proptest::collection::vec((proptest::num::f32::ANY, proptest::num::f32::ANY), 0..20)
        ) {
            let pts: Vec<ToneCurvePoint> = raw_pts
                .into_iter()
                .map(|(x, y)| ToneCurvePoint { x, y })
                .collect();
            let lut = generate_tone_curve_lut(&pts);
            for (idx, val) in lut.iter().enumerate() {
                proptest::prop_assert!(val.is_finite(), "LUT[{}] is not finite: {}", idx, val);
                proptest::prop_assert!(*val >= 0.0 && *val <= 1.0, "LUT[{}] out of [0, 1]: {}", idx, val);
            }
        }

        #[test]
        fn prop_rgb_hsl_finite_and_bounded(
            r in 0.0f32..=1.0f32,
            g in 0.0f32..=1.0f32,
            b in 0.0f32..=1.0f32,
        ) {
            let [h, s, l] = rgb_to_hsl([r, g, b]);
            proptest::prop_assert!(h.is_finite() && (0.0..=360.0).contains(&h));
            proptest::prop_assert!(s.is_finite() && (0.0..=1.0).contains(&s));
            proptest::prop_assert!(l.is_finite() && (0.0..=1.0).contains(&l));

            let [r2, g2, b2] = hsl_to_rgb([h, s, l]);
            proptest::prop_assert!(r2.is_finite() && (0.0..=1.0).contains(&r2));
            proptest::prop_assert!(g2.is_finite() && (0.0..=1.0).contains(&g2));
            proptest::prop_assert!(b2.is_finite() && (0.0..=1.0).contains(&b2));
        }
    }

    #[allow(clippy::excessive_precision)]
    #[test]
    fn test_adobe_rgb_and_display_p3_matrix_consistency() {
        // Adobe RGB (1998) -> sRGB (D65)
        let adobe_to_srgb = [
            1.3983557, -0.3983557, 0.0, 0.0, 1.0, 0.0, 0.0, -0.0429290, 1.0429290,
        ];
        let composed_adobe = mat3_mul(&adobe_to_srgb, &REC2020_TO_ADOBE_RGB);
        for i in 0..9 {
            assert!(
                (composed_adobe[i] - REC2020_TO_SRGB[i]).abs() < 1e-4,
                "Adobe RGB composition mismatch at {i}: {} vs {}",
                composed_adobe[i],
                REC2020_TO_SRGB[i]
            );
        }

        // Display P3 -> sRGB (D65)
        let p3_to_srgb = [
            1.2249402, -0.2249402, 0.0, -0.0420570, 1.0420570, 0.0, -0.0196376, -0.0786360,
            1.0982736,
        ];
        let composed_p3 = mat3_mul(&p3_to_srgb, &REC2020_TO_DISPLAY_P3);
        for i in 0..9 {
            assert!(
                (composed_p3[i] - REC2020_TO_SRGB[i]).abs() < 1e-4,
                "Display P3 composition mismatch at {i}: {} vs {}",
                composed_p3[i],
                REC2020_TO_SRGB[i]
            );
        }
    }

    #[test]
    fn test_bradford_wb_identity_and_neutrality() {
        let id = white_balance_bradford_matrix(0.0, 0.0);
        for r in 0..3 {
            for c in 0..3 {
                let expected = if r == c { 1.0 } else { 0.0 };
                assert!((id[r * 3 + c] - expected).abs() < 1e-5);
            }
        }

        let mat = white_balance_bradford_matrix(35.0, -15.0);
        let gains = white_balance_gains(35.0, -15.0);
        let raw_src = [1.0 / gains[0], 1.0 / gains[1], 1.0 / gains[2]];
        let src_lum = 0.2627 * raw_src[0] + 0.6780 * raw_src[1] + 0.0593 * raw_src[2];
        let src = [
            raw_src[0] / src_lum,
            raw_src[1] / src_lum,
            raw_src[2] / src_lum,
        ];
        let adapted = mat3_mul_vec3(&mat, src);
        for ch in adapted {
            assert!(
                (ch - 1.0).abs() < 1e-4,
                "Bradford WB failed to neutralize source illuminant: {adapted:?}"
            );
        }
    }

    #[test]
    fn test_shaper_tone_curve_lifted_black() {
        let pts = vec![
            ToneCurvePoint { x: 0.0, y: 0.12 },
            ToneCurvePoint { x: 0.5, y: 0.5 },
            ToneCurvePoint { x: 1.0, y: 1.0 },
        ];
        let lut = generate_shaper_tone_curve_lut(&pts);
        assert!(
            (lut[0] - 0.12).abs() < 1e-4,
            "Lifted black point should evaluate to 0.12 at index 0, got {}",
            lut[0]
        );
    }
}

#[test]
fn test_color_calibration_identity_and_neutral_preservation() {
    let id = color_calibration_matrix(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let expected = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for (a, b) in id.iter().zip(expected.iter()) {
        assert!((a - b).abs() < 1e-6, "Expected identity matrix, got {id:?}");
    }

    let m = color_calibration_matrix(40.0, 50.0, -30.0, 20.0, 60.0, -15.0);
    for row in 0..3 {
        let sum = m[row * 3] + m[row * 3 + 1] + m[row * 3 + 2];
        assert!(
            (sum - 1.0).abs() < 1e-5,
            "Neutral gray row {row} must sum to 1.0, got {sum}"
        );
    }
}
