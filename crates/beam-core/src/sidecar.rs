//! Non-destructive sidecar file format for beaM.
//!
//! Stores the full edit stack in a human-readable RON file (`photo.ARW.beam`, legacy `photo.ARW.beam.ron`).

use crate::error::{BeamError, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const CURRENT_FORMAT_VERSION: u32 = 1;
pub const SIDECAR_EXTENSION: &str = "beam";
pub const LEGACY_SIDECAR_EXTENSION: &str = "beam.ron";
pub const MAX_SIDECAR_FILE_SIZE: u64 = 5 * 1024 * 1024;

/// Alias representing a standalone beaM project file.
pub type BeamProject = Sidecar;
/// Alias representing a standalone beaM project file.
pub type Project = Sidecar;

#[inline]
fn sanitize_float(val: &mut f32, min: f32, max: f32, default: f32) {
    if !val.is_finite() {
        *val = default;
    } else {
        *val = val.clamp(min, max);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiteBalanceAdjustment {
    pub enabled: bool,
    /// Temperature offset in Kelvins (-100.0 to +100.0, default 0.0)
    pub temperature: f32,
    /// Tint offset (-100.0 to +100.0, default 0.0)
    pub tint: f32,
}

impl Default for WhiteBalanceAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            temperature: 0.0,
            tint: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExposureAdjustment {
    pub enabled: bool,
    /// Exposure value in EV stops (-5.0 to +5.0, default 0.0)
    pub ev: f32,
}

impl Default for ExposureAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            ev: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastAdjustment {
    pub enabled: bool,
    /// Contrast adjustment factor (-100.0 to +100.0, default 0.0)
    pub contrast: f32,
}

impl Default for ContrastAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            contrast: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HighlightsShadowsAdjustment {
    pub enabled: bool,
    /// Highlights adjustment (-100.0 to +100.0, default 0.0)
    pub highlights: f32,
    /// Shadows adjustment (-100.0 to +100.0, default 0.0)
    pub shadows: f32,
    /// Whites point adjustment (-100.0 to +100.0, default 0.0)
    #[serde(default)]
    pub whites: f32,
    /// Blacks point adjustment (-100.0 to +100.0, default 0.0)
    #[serde(default)]
    pub blacks: f32,
}

impl Default for HighlightsShadowsAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VibranceSaturationAdjustment {
    pub enabled: bool,
    /// Selective vibrance adjustment (-100.0 to +100.0, default 0.0)
    pub vibrance: f32,
    /// Global saturation adjustment (-100.0 to +100.0, default 0.0)
    pub saturation: f32,
}

impl Default for VibranceSaturationAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            vibrance: 0.0,
            saturation: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VignetteGrainAdjustment {
    pub enabled: bool,
    /// Vignette strength (-100.0 to +100.0, default 0.0)
    pub vignette_amount: f32,
    /// Vignette midpoint (0.0 to 100.0, default 50.0)
    pub vignette_midpoint: f32,
    /// Vignette feathering (0.0 to 100.0, default 50.0)
    pub vignette_feather: f32,
    /// Film grain intensity (0.0 to 100.0, default 0.0)
    pub grain_amount: f32,
    /// Film grain particle size (1.0 to 5.0, default 1.5)
    pub grain_size: f32,
}

impl Default for VignetteGrainAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            vignette_amount: 0.0,
            vignette_midpoint: 50.0,
            vignette_feather: 50.0,
            grain_amount: 0.0,
            grain_size: 1.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToneCurvePoint {
    pub x: f32,
    pub y: f32,
}

pub fn default_identity_curve_points() -> Vec<ToneCurvePoint> {
    vec![
        ToneCurvePoint { x: 0.0, y: 0.0 },
        ToneCurvePoint { x: 0.25, y: 0.25 },
        ToneCurvePoint { x: 0.5, y: 0.5 },
        ToneCurvePoint { x: 0.75, y: 0.75 },
        ToneCurvePoint { x: 1.0, y: 1.0 },
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToneCurveAdjustment {
    pub enabled: bool,
    pub points: Vec<ToneCurvePoint>,
    #[serde(default = "default_identity_curve_points")]
    pub red_points: Vec<ToneCurvePoint>,
    #[serde(default = "default_identity_curve_points")]
    pub green_points: Vec<ToneCurvePoint>,
    #[serde(default = "default_identity_curve_points")]
    pub blue_points: Vec<ToneCurvePoint>,
}

impl Default for ToneCurveAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            points: default_identity_curve_points(),
            red_points: default_identity_curve_points(),
            green_points: default_identity_curve_points(),
            blue_points: default_identity_curve_points(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ColorWheelGrade {
    /// Hue in degrees (0.0 to 360.0)
    pub hue: f32,
    /// Saturation strength (0.0 to 1.0)
    pub saturation: f32,
    /// Luminance offset (-1.0 to +1.0)
    pub luminance: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorGradingAdjustment {
    pub enabled: bool,
    pub shadows: ColorWheelGrade,
    pub midtones: ColorWheelGrade,
    pub highlights: ColorWheelGrade,
    /// Balance shift between shadows and highlights (-1.0 to +1.0, default 0.0)
    pub balance: f32,
    /// Tonal transition blending (0.0 to 1.0, default 0.5)
    pub blending: f32,
}

impl Default for ColorGradingAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            shadows: ColorWheelGrade::default(),
            midtones: ColorWheelGrade::default(),
            highlights: ColorWheelGrade::default(),
            balance: 0.0,
            blending: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailAdjustment {
    pub enabled: bool,
    /// Local midtone contrast (-1.0 to +1.0)
    pub clarity: f32,
    /// Atmospheric haze removal (-1.0 to +1.0)
    pub dehaze: f32,
    /// Edge sharpening (0.0 to 1.0)
    pub sharpening: f32,
    /// Luminance noise reduction (0.0 to 1.0)
    pub noise_reduction_luma: f32,
    /// Chroma/color noise reduction (0.0 to 1.0)
    pub noise_reduction_color: f32,
    /// Local edge-preserving AI/bilateral denoise (0.0 to 1.0)
    #[serde(default)]
    pub ai_denoise: f32,
}

impl Default for DetailAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            clarity: 0.0,
            dehaze: 0.0,
            sharpening: 0.0,
            noise_reduction_luma: 0.0,
            noise_reduction_color: 0.0,
            ai_denoise: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LutAdjustment {
    pub enabled: bool,
    /// Path to a `.cube` 3D LUT file
    pub path: Option<String>,
    /// Blend intensity (0.0 to 1.0, default 1.0)
    pub intensity: f32,
}

impl Default for LutAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            path: None,
            intensity: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct HslBand {
    /// Hue shift (-100.0 to +100.0, default 0.0)
    pub hue: f32,
    /// Saturation factor (-100.0 to +100.0, default 0.0)
    pub saturation: f32,
    /// Luminance factor (-100.0 to +100.0, default 0.0)
    pub luminance: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HslAdjustment {
    pub enabled: bool,
    /// 8 bands: [Red, Orange, Yellow, Green, Aqua, Blue, Purple, Magenta]
    pub bands: [HslBand; 8],
}

impl Default for HslAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            bands: [HslBand::default(); 8],
        }
    }
}

/// Presets for crop aspect ratios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CropAspectPreset {
    #[default]
    Original,
    Square,    // 1:1
    Ratio4x5,  // 4:5
    Ratio3x2,  // 3:2
    Ratio16x9, // 16:9
    Free,      // Unconstrained
}

impl CropAspectPreset {
    /// Return the target width / height aspect ratio, or None if Free.
    pub fn ratio(&self, original_aspect: f32) -> Option<f32> {
        match self {
            Self::Original => Some(original_aspect.max(0.001)),
            Self::Square => Some(1.0),
            Self::Ratio4x5 => {
                if original_aspect >= 1.0 {
                    Some(5.0 / 4.0)
                } else {
                    Some(4.0 / 5.0)
                }
            }
            Self::Ratio3x2 => {
                if original_aspect >= 1.0 {
                    Some(3.0 / 2.0)
                } else {
                    Some(2.0 / 3.0)
                }
            }
            Self::Ratio16x9 => {
                if original_aspect >= 1.0 {
                    Some(16.0 / 9.0)
                } else {
                    Some(9.0 / 16.0)
                }
            }
            Self::Free => None,
        }
    }
}

/// Non-destructive crop, rotate, flip, and straighten adjustments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CropAdjustment {
    pub enabled: bool,
    /// Left offset in normalized [0.0, 1.0] image space
    pub x: f32,
    /// Top offset in normalized [0.0, 1.0] image space
    pub y: f32,
    /// Width in normalized [0.0, 1.0] image space
    pub width: f32,
    /// Height in normalized [0.0, 1.0] image space
    pub height: f32,
    /// Active aspect ratio preset
    pub preset: CropAspectPreset,
    /// Clockwise rotation in degrees: 0, 90, 180, 270
    pub rotation: u32,
    /// Horizontal flip (mirror across Y axis)
    pub flip_h: bool,
    /// Vertical flip (mirror across X axis)
    pub flip_v: bool,
    /// Straighten angle in degrees: -45.0..=45.0
    pub straighten: f32,
}

impl Default for CropAdjustment {
    fn default() -> Self {
        Self {
            enabled: false,
            x: 0.0,
            y: 0.0,
            width: 1.0,
            height: 1.0,
            preset: CropAspectPreset::Original,
            rotation: 0,
            flip_h: false,
            flip_v: false,
            straighten: 0.0,
        }
    }
}

impl CropAdjustment {
    /// Returns true if any geometric transformation (crop, rotation, flip, or straighten) is applied.
    pub fn is_active(&self) -> bool {
        self.enabled
            || self.rotation != 0
            || self.flip_h
            || self.flip_v
            || self.straighten.abs() > 0.001
            || (self.x > 0.0001 || self.y > 0.0001 || self.width < 0.9999 || self.height < 0.9999)
    }

    /// Reset crop rectangle to full bounds (0, 0, 1, 1).
    pub fn reset_crop_rect(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
        self.width = 1.0;
        self.height = 1.0;
        self.enabled = false;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MaskShape {
    LinearGradient {
        start: [f32; 2],
        end: [f32; 2],
    },
    RadialGradient {
        center: [f32; 2],
        radius: [f32; 2],
        feather: f32,
        invert: bool,
    },
    Brush {
        strokes: Vec<[f32; 2]>,
        radius: f32,
        feather: f32,
        invert: bool,
    },
}

fn default_one() -> f32 {
    1.0
}

fn default_luma_smooth() -> f32 {
    0.15
}

fn default_color_tol() -> f32 {
    35.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskLayer {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub shape: MaskShape,
    #[serde(default)]
    pub exposure: f32,
    #[serde(default)]
    pub contrast: f32,
    #[serde(default)]
    pub highlights: f32,
    #[serde(default)]
    pub shadows: f32,
    #[serde(default)]
    pub temperature: f32,
    #[serde(default)]
    pub tint: f32,
    #[serde(default)]
    pub saturation: f32,
    #[serde(default)]
    pub luma_min: f32,
    #[serde(default = "default_one")]
    pub luma_max: f32,
    #[serde(default = "default_luma_smooth")]
    pub luma_smoothness: f32,
    #[serde(default)]
    pub color_range_enabled: bool,
    #[serde(default)]
    pub color_range_hue: f32,
    #[serde(default = "default_color_tol")]
    pub color_range_tolerance: f32,
}

impl MaskLayer {
    pub fn new_linear(id: u64, name: String) -> Self {
        Self {
            id,
            name,
            enabled: true,
            shape: MaskShape::LinearGradient {
                start: [0.5, 0.15],
                end: [0.5, 0.75],
            },
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            luma_min: 0.0,
            luma_max: 1.0,
            luma_smoothness: 0.15,
            color_range_enabled: false,
            color_range_hue: 0.0,
            color_range_tolerance: 35.0,
        }
    }

    pub fn new_radial(id: u64, name: String) -> Self {
        Self {
            id,
            name,
            enabled: true,
            shape: MaskShape::RadialGradient {
                center: [0.5, 0.5],
                radius: [0.3, 0.3],
                feather: 0.5,
                invert: false,
            },
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            luma_min: 0.0,
            luma_max: 1.0,
            luma_smoothness: 0.15,
            color_range_enabled: false,
            color_range_hue: 0.0,
            color_range_tolerance: 35.0,
        }
    }

    pub fn new_brush(id: u64, name: String) -> Self {
        Self {
            id,
            name,
            enabled: true,
            shape: MaskShape::Brush {
                strokes: Vec::new(),
                radius: 0.06,
                feather: 0.5,
                invert: false,
            },
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            temperature: 0.0,
            tint: 0.0,
            saturation: 0.0,
            luma_min: 0.0,
            luma_max: 1.0,
            luma_smoothness: 0.15,
            color_range_enabled: false,
            color_range_hue: 0.0,
            color_range_tolerance: 35.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LensAdjustment {
    pub enabled: bool,
    /// Barrel/pincushion distortion correction (-100.0 to +100.0)
    pub distortion: f32,
    /// Red/Cyan lateral chromatic aberration (-100.0 to +100.0)
    pub ca_red_cyan: f32,
    /// Blue/Yellow lateral chromatic aberration (-100.0 to +100.0)
    pub ca_blue_yellow: f32,
    /// Optical lens vignette correction (-100.0 to +100.0)
    pub vignette: f32,
    /// Vertical perspective / keystone correction (-100.0 to +100.0)
    #[serde(default)]
    pub perspective_v: f32,
    /// Horizontal perspective / keystone correction (-100.0 to +100.0)
    #[serde(default)]
    pub perspective_h: f32,
}

impl Default for LensAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            distortion: 0.0,
            ca_red_cyan: 0.0,
            ca_blue_yellow: 0.0,
            vignette: 0.0,
            perspective_v: 0.0,
            perspective_h: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraProfile {
    #[default]
    Standard,
    Neutral,
    Vivid,
    Portrait,
    Landscape,
    Monochrome,
}

impl CameraProfile {
    pub fn to_gpu_id(self) -> u32 {
        match self {
            Self::Standard => 0,
            Self::Neutral => 1,
            Self::Vivid => 2,
            Self::Portrait => 3,
            Self::Landscape => 4,
            Self::Monochrome => 5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Neutral => "Neutral",
            Self::Vivid => "Vivid",
            Self::Portrait => "Portrait",
            Self::Landscape => "Landscape",
            Self::Monochrome => "Monochrome",
        }
    }

    pub const ALL: [Self; 6] = [
        Self::Standard,
        Self::Neutral,
        Self::Vivid,
        Self::Portrait,
        Self::Landscape,
        Self::Monochrome,
    ];
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct EditStack {
    pub white_balance: WhiteBalanceAdjustment,
    pub exposure: ExposureAdjustment,
    pub highlights_shadows: HighlightsShadowsAdjustment,
    pub contrast: ContrastAdjustment,
    pub tone_curve: ToneCurveAdjustment,
    pub hsl: HslAdjustment,
    #[serde(default)]
    pub vibrance_saturation: VibranceSaturationAdjustment,
    #[serde(default)]
    pub vignette_grain: VignetteGrainAdjustment,
    #[serde(default)]
    pub color_grading: ColorGradingAdjustment,
    #[serde(default)]
    pub detail: DetailAdjustment,
    #[serde(default)]
    pub lut: LutAdjustment,
    #[serde(default)]
    pub masks: Vec<MaskLayer>,
    #[serde(default)]
    pub crop: CropAdjustment,
    #[serde(default)]
    pub lens: LensAdjustment,
    #[serde(default)]
    pub camera_profile: CameraProfile,
    #[serde(default)]
    pub spots: Vec<SpotRemoval>,
    #[serde(default)]
    pub calibration: ColorCalibrationAdjustment,
}

impl EditStack {
    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub fn reset_white_balance(&mut self) {
        self.white_balance = WhiteBalanceAdjustment::default();
    }

    pub fn reset_exposure(&mut self) {
        self.exposure = ExposureAdjustment::default();
    }

    pub fn reset_highlights_shadows(&mut self) {
        self.highlights_shadows = HighlightsShadowsAdjustment::default();
    }

    pub fn reset_contrast(&mut self) {
        self.contrast = ContrastAdjustment::default();
    }

    pub fn reset_tone_curve(&mut self) {
        self.tone_curve = ToneCurveAdjustment::default();
    }

    pub fn reset_hsl(&mut self) {
        self.hsl = HslAdjustment::default();
    }

    pub fn reset_vibrance_saturation(&mut self) {
        self.vibrance_saturation = VibranceSaturationAdjustment::default();
    }

    pub fn reset_vignette_grain(&mut self) {
        self.vignette_grain = VignetteGrainAdjustment::default();
    }

    pub fn reset_color_grading(&mut self) {
        self.color_grading = ColorGradingAdjustment::default();
    }

    pub fn reset_detail(&mut self) {
        self.detail = DetailAdjustment::default();
    }

    pub fn reset_lut(&mut self) {
        self.lut = LutAdjustment::default();
    }

    pub fn reset_masks(&mut self) {
        self.masks.clear();
    }

    pub fn reset_crop(&mut self) {
        self.crop = CropAdjustment::default();
    }

    pub fn reset_spots(&mut self) {
        self.spots.clear();
    }

    pub fn reset_calibration(&mut self) {
        self.calibration = ColorCalibrationAdjustment::default();
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Validates and sanitizes all numerical and geometric values in the edit stack.
    /// Clamps or replaces non-finite (NaN, +/-Inf) values and enforces valid geometric boundaries.
    pub fn validate_and_sanitize(&mut self) {
        // 1. White balance
        sanitize_float(&mut self.white_balance.temperature, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.white_balance.tint, -100.0, 100.0, 0.0);

        // 2. Exposure
        sanitize_float(&mut self.exposure.ev, -5.0, 5.0, 0.0);

        // 3. Highlights, Shadows, Whites & Blacks
        sanitize_float(&mut self.highlights_shadows.highlights, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.highlights_shadows.shadows, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.highlights_shadows.whites, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.highlights_shadows.blacks, -100.0, 100.0, 0.0);

        // 4. Contrast
        sanitize_float(&mut self.contrast.contrast, -100.0, 100.0, 0.0);

        // 5. Tone curves (Master + R, G, B)
        for pts in [
            &mut self.tone_curve.points,
            &mut self.tone_curve.red_points,
            &mut self.tone_curve.green_points,
            &mut self.tone_curve.blue_points,
        ] {
            pts.retain(|p| p.x.is_finite() && p.y.is_finite());
            for p in pts.iter_mut() {
                p.x = p.x.clamp(0.0, 1.0);
                p.y = p.y.clamp(0.0, 1.0);
            }
            pts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
            if pts.len() > 64 {
                pts.truncate(64);
            }
            if pts.len() < 2 {
                *pts = default_identity_curve_points();
            }
        }

        // 6. HSL bands
        for band in &mut self.hsl.bands {
            sanitize_float(&mut band.hue, -100.0, 100.0, 0.0);
            sanitize_float(&mut band.saturation, -100.0, 100.0, 0.0);
            sanitize_float(&mut band.luminance, -100.0, 100.0, 0.0);
        }

        // 7. Vibrance & Saturation
        sanitize_float(&mut self.vibrance_saturation.vibrance, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.vibrance_saturation.saturation, -100.0, 100.0, 0.0);

        // 8. Vignette & Grain
        sanitize_float(&mut self.vignette_grain.vignette_amount, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.vignette_grain.vignette_midpoint, 0.0, 100.0, 50.0);
        sanitize_float(&mut self.vignette_grain.vignette_feather, 0.0, 100.0, 50.0);
        sanitize_float(&mut self.vignette_grain.grain_amount, 0.0, 100.0, 0.0);
        sanitize_float(&mut self.vignette_grain.grain_size, 1.0, 5.0, 1.5);

        // 9. Color Grading
        for wheel in [
            &mut self.color_grading.shadows,
            &mut self.color_grading.midtones,
            &mut self.color_grading.highlights,
        ] {
            sanitize_float(&mut wheel.hue, 0.0, 360.0, 0.0);
            sanitize_float(&mut wheel.saturation, 0.0, 1.0, 0.0);
            sanitize_float(&mut wheel.luminance, -1.0, 1.0, 0.0);
        }
        sanitize_float(&mut self.color_grading.balance, -1.0, 1.0, 0.0);
        sanitize_float(&mut self.color_grading.blending, 0.0, 1.0, 0.5);

        // 10. Detail
        sanitize_float(&mut self.detail.clarity, -1.0, 1.0, 0.0);
        sanitize_float(&mut self.detail.dehaze, -1.0, 1.0, 0.0);
        sanitize_float(&mut self.detail.sharpening, 0.0, 1.0, 0.0);
        sanitize_float(&mut self.detail.noise_reduction_luma, 0.0, 1.0, 0.0);
        sanitize_float(&mut self.detail.noise_reduction_color, 0.0, 1.0, 0.0);
        sanitize_float(&mut self.detail.ai_denoise, 0.0, 1.0, 0.0);

        // 11. 3D LUT
        sanitize_float(&mut self.lut.intensity, 0.0, 1.0, 1.0);
        if let Some(ref p) = self.lut.path {
            let trimmed = p.trim();
            let has_traversal = std::path::Path::new(trimmed)
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir));
            let is_unc = trimmed.starts_with("\\\\") || trimmed.starts_with("//");
            let has_bad_chars = trimmed.chars().any(|c| c.is_control() || c == '\0');
            let is_cube = std::path::Path::new(trimmed)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("cube"))
                .unwrap_or(false);
            if trimmed.is_empty() || has_traversal || is_unc || has_bad_chars || !is_cube {
                self.lut.path = None;
                self.lut.enabled = false;
            }
        }

        // 12. Parametric Masks (cap at 8 layers)
        self.masks.truncate(8);
        for mask in &mut self.masks {
            match &mut mask.shape {
                MaskShape::LinearGradient { start, end } => {
                    sanitize_float(&mut start[0], -1.0, 2.0, 0.5);
                    sanitize_float(&mut start[1], -1.0, 2.0, 0.15);
                    sanitize_float(&mut end[0], -1.0, 2.0, 0.5);
                    sanitize_float(&mut end[1], -1.0, 2.0, 0.75);
                }
                MaskShape::RadialGradient {
                    center,
                    radius,
                    feather,
                    ..
                } => {
                    sanitize_float(&mut center[0], -1.0, 2.0, 0.5);
                    sanitize_float(&mut center[1], -1.0, 2.0, 0.5);
                    sanitize_float(&mut radius[0], 0.02, 2.0, 0.3);
                    sanitize_float(&mut radius[1], 0.02, 2.0, 0.3);
                    sanitize_float(feather, 0.0, 1.0, 0.5);
                }
                MaskShape::Brush {
                    strokes,
                    radius,
                    feather,
                    ..
                } => {
                    strokes.truncate(128);
                    for pt in strokes.iter_mut() {
                        sanitize_float(&mut pt[0], -0.5, 1.5, 0.5);
                        sanitize_float(&mut pt[1], -0.5, 1.5, 0.5);
                    }
                    sanitize_float(radius, 0.005, 0.5, 0.06);
                    sanitize_float(feather, 0.0, 1.0, 0.5);
                }
            }
            sanitize_float(&mut mask.exposure, -5.0, 5.0, 0.0);
            sanitize_float(&mut mask.contrast, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.highlights, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.shadows, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.temperature, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.tint, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.saturation, -100.0, 100.0, 0.0);
            sanitize_float(&mut mask.luma_min, 0.0, 1.0, 0.0);
            sanitize_float(&mut mask.luma_max, 0.0, 1.0, 1.0);
            if mask.luma_max < mask.luma_min {
                mask.luma_max = mask.luma_min;
            }
            sanitize_float(&mut mask.luma_smoothness, 0.01, 1.0, 0.15);
            sanitize_float(&mut mask.color_range_hue, 0.0, 360.0, 0.0);
            sanitize_float(&mut mask.color_range_tolerance, 5.0, 180.0, 35.0);
        }

        // 13. Crop & Geometry
        sanitize_float(&mut self.crop.width, 0.001, 1.0, 1.0);
        sanitize_float(&mut self.crop.height, 0.001, 1.0, 1.0);
        sanitize_float(&mut self.crop.x, 0.0, 1.0 - self.crop.width, 0.0);
        sanitize_float(&mut self.crop.y, 0.0, 1.0 - self.crop.height, 0.0);
        self.crop.rotation = ((self.crop.rotation % 360) / 90) * 90;
        sanitize_float(&mut self.crop.straighten, -45.0, 45.0, 0.0);

        // 14. Lens Correction
        sanitize_float(&mut self.lens.distortion, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.lens.ca_red_cyan, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.lens.ca_blue_yellow, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.lens.vignette, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.lens.perspective_v, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.lens.perspective_h, -100.0, 100.0, 0.0);

        // 15. Spot Removal (cap at MAX_SPOTS)
        if self.spots.len() > MAX_SPOTS {
            self.spots.truncate(MAX_SPOTS);
        }
        for spot in &mut self.spots {
            sanitize_float(&mut spot.target[0], 0.0, 1.0, 0.5);
            sanitize_float(&mut spot.target[1], 0.0, 1.0, 0.5);
            sanitize_float(&mut spot.source[0], 0.0, 1.0, 0.5);
            sanitize_float(&mut spot.source[1], 0.0, 1.0, 0.5);
            sanitize_float(&mut spot.radius, 0.002, 0.25, 0.025);
            sanitize_float(&mut spot.feather, 0.0, 1.0, 0.55);
            sanitize_float(&mut spot.opacity, 0.0, 1.0, 1.0);
        }

        // 16. Color Calibration
        sanitize_float(&mut self.calibration.shadow_tint, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.red_hue, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.red_sat, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.green_hue, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.green_sat, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.blue_hue, -100.0, 100.0, 0.0);
        sanitize_float(&mut self.calibration.blue_sat, -100.0, 100.0, 0.0);
    }
}

fn default_true() -> bool {
    true
}

/// Camera Color Calibration (RGB Primaries Hue/Saturation & Shadow Tint).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColorCalibrationAdjustment {
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Green (`-100.0`) to Magenta (`+100.0`) tint in deep shadows.
    #[serde(default)]
    pub shadow_tint: f32,
    #[serde(default)]
    pub red_hue: f32,
    #[serde(default)]
    pub red_sat: f32,
    #[serde(default)]
    pub green_hue: f32,
    #[serde(default)]
    pub green_sat: f32,
    #[serde(default)]
    pub blue_hue: f32,
    #[serde(default)]
    pub blue_sat: f32,
}

impl Default for ColorCalibrationAdjustment {
    fn default() -> Self {
        Self {
            enabled: true,
            shadow_tint: 0.0,
            red_hue: 0.0,
            red_sat: 0.0,
            green_hue: 0.0,
            green_sat: 0.0,
            blue_hue: 0.0,
            blue_sat: 0.0,
        }
    }
}

/// Maximum number of non-destructive spot removal patches supported per image.
pub const MAX_SPOTS: usize = 32;

/// Blending mode for a non-destructive spot removal patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SpotMode {
    /// Seamless heal blending target boundary luminance/color with source texture.
    #[default]
    Heal,
    /// Direct feathered copy from source region to target region.
    Clone,
}

/// A single circular spot removal / healing patch in normalized image coordinates `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpotRemoval {
    #[serde(default)]
    pub id: u64,
    pub target: [f32; 2],
    pub source: [f32; 2],
    /// Normalized radius relative to image height (`0.002..=0.25`).
    pub radius: f32,
    /// Softness ratio (`0.0` hard edge to `1.0` fully feathered).
    #[serde(default = "default_spot_feather")]
    pub feather: f32,
    /// Patch opacity (`0.0..=1.0`).
    #[serde(default = "default_spot_opacity")]
    pub opacity: f32,
    #[serde(default)]
    pub mode: SpotMode,
}

fn default_spot_feather() -> f32 {
    0.55
}

fn default_spot_opacity() -> f32 {
    1.0
}

impl Default for SpotRemoval {
    fn default() -> Self {
        Self {
            id: 0,
            target: [0.5, 0.5],
            source: [0.56, 0.5],
            radius: 0.025,
            feather: default_spot_feather(),
            opacity: default_spot_opacity(),
            mode: SpotMode::Heal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorLabel {
    #[default]
    None,
    Red,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ColorLabel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Red => "red",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
        }
    }

    pub fn translation_key(&self) -> &'static str {
        match self {
            Self::None => "library_color_none",
            Self::Red => "library_color_red",
            Self::Yellow => "library_color_yellow",
            Self::Green => "library_color_green",
            Self::Blue => "library_color_blue",
            Self::Purple => "library_color_purple",
        }
    }

    pub fn from_str_name(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "red" => Self::Red,
            "yellow" => Self::Yellow,
            "green" => Self::Green,
            "blue" => Self::Blue,
            "purple" => Self::Purple,
            _ => Self::None,
        }
    }
}

pub const MAX_HISTORY_STEPS: usize = 50;

/// A single recorded snapshot in the non-destructive edit history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryStep {
    pub name: String,
    pub stack: EditStack,
    #[serde(default)]
    pub timestamp: u64,
}

impl HistoryStep {
    pub fn new(name: impl Into<String>, stack: EditStack) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self {
            name: name.into(),
            stack,
            timestamp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sidecar {
    pub format_version: u32,
    pub source_filename: String,
    #[serde(default)]
    pub rating: u8,
    #[serde(default)]
    pub color_label: ColorLabel,
    pub edit_stack: EditStack,
    #[serde(default)]
    pub history: Vec<HistoryStep>,
    #[serde(default)]
    pub history_index: usize,
    #[serde(default)]
    pub snapshots: Vec<HistoryStep>,
}

impl Sidecar {
    pub fn new(source_filename: impl Into<String>) -> Self {
        let default_stack = EditStack::default();
        Self {
            format_version: CURRENT_FORMAT_VERSION,
            source_filename: source_filename.into(),
            rating: 0,
            color_label: ColorLabel::None,
            edit_stack: default_stack.clone(),
            history: vec![HistoryStep::new("Initial", default_stack)],
            history_index: 0,
            snapshots: Vec::new(),
        }
    }

    pub fn set_rating(&mut self, rating: u8) {
        self.rating = rating.min(5);
    }

    pub fn set_color_label(&mut self, label: ColorLabel) {
        self.color_label = label;
    }

    /// Push a new edit step into the history stack.
    /// If user previously undid steps, prunes any forward redo entries.
    /// Caps the history at `MAX_HISTORY_STEPS` while retaining the Initial state at index 0.
    pub fn push_history_step(&mut self, name: impl Into<String>, stack: EditStack) {
        if self.history.is_empty() {
            self.history
                .push(HistoryStep::new("Initial", stack.clone()));
            self.history_index = 0;
            self.edit_stack = stack;
            return;
        }

        // Branching: prune redo history if not at the head
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }

        self.history.push(HistoryStep::new(name, stack.clone()));
        self.history_index = self.history.len() - 1;
        self.edit_stack = stack;

        // Cap size while preserving initial baseline at index 0
        if self.history.len() > MAX_HISTORY_STEPS {
            self.history.remove(1);
            self.history_index = self.history.len() - 1;
        }
    }

    /// Undo to previous history step if available.
    pub fn undo(&mut self) -> Option<&EditStack> {
        if self.history_index > 0 && !self.history.is_empty() {
            self.history_index -= 1;
            let stack = self.history[self.history_index].stack.clone();
            self.edit_stack = stack;
            Some(&self.edit_stack)
        } else {
            None
        }
    }

    /// Redo to next history step if available.
    pub fn redo(&mut self) -> Option<&EditStack> {
        if self.history_index + 1 < self.history.len() {
            self.history_index += 1;
            let stack = self.history[self.history_index].stack.clone();
            self.edit_stack = stack;
            Some(&self.edit_stack)
        } else {
            None
        }
    }

    /// Jump directly to a step by index.
    pub fn jump_to_history_step(&mut self, index: usize) -> Option<&EditStack> {
        if index < self.history.len() {
            self.history_index = index;
            let stack = self.history[index].stack.clone();
            self.edit_stack = stack;
            Some(&self.edit_stack)
        } else {
            None
        }
    }

    /// Compute primary sidecar path next to the target image (e.g. `image.ARW.beam`).
    pub fn path_for(image_path: &Path) -> PathBuf {
        let filename = image_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("image");
        let sidecar_name = format!("{filename}.{SIDECAR_EXTENSION}");
        match image_path.parent() {
            Some(parent) => parent.join(sidecar_name),
            None => PathBuf::from(sidecar_name),
        }
    }

    /// Search for an existing sidecar file on disk, checking `.beam` first,
    /// then legacy `.beam.ron`.
    pub fn find_sidecar_for(image_path: &Path) -> Option<PathBuf> {
        let parent = image_path.parent();
        let filename = image_path.file_name()?.to_str()?;

        // 1. Primary: filename.beam (e.g. DSC00123.ARW.beam)
        let p1 = match parent {
            Some(dir) => dir.join(format!("{filename}.{SIDECAR_EXTENSION}")),
            None => PathBuf::from(format!("{filename}.{SIDECAR_EXTENSION}")),
        };
        if p1.is_file() {
            return Some(p1);
        }

        // 2. Alternative: stem.beam (e.g. DSC00123.beam)
        if let Some(stem) = image_path.file_stem().and_then(|s| s.to_str()) {
            let p2 = match parent {
                Some(dir) => dir.join(format!("{stem}.{SIDECAR_EXTENSION}")),
                None => PathBuf::from(format!("{stem}.{SIDECAR_EXTENSION}")),
            };
            if p2.is_file() {
                return Some(p2);
            }
        }

        // 3. Legacy: filename.beam.ron (e.g. DSC00123.ARW.beam.ron)
        let p3 = match parent {
            Some(dir) => dir.join(format!("{filename}.{LEGACY_SIDECAR_EXTENSION}")),
            None => PathBuf::from(format!("{filename}.{LEGACY_SIDECAR_EXTENSION}")),
        };
        if p3.is_file() {
            return Some(p3);
        }

        // 4. Legacy alternative: stem.beam.ron (e.g. DSC00123.beam.ron)
        if let Some(stem) = image_path.file_stem().and_then(|s| s.to_str()) {
            let p4 = match parent {
                Some(dir) => dir.join(format!("{stem}.{LEGACY_SIDECAR_EXTENSION}")),
                None => PathBuf::from(format!("{stem}.{LEGACY_SIDECAR_EXTENSION}")),
            };
            if p4.is_file() {
                return Some(p4);
            }
        }

        None
    }

    /// Serialize this sidecar to pretty RON string.
    pub fn to_ron_string(&self) -> Result<String> {
        let pretty_config = ron::ser::PrettyConfig::new()
            .depth_limit(5)
            .separate_tuple_members(true)
            .enumerate_arrays(true);
        ron::ser::to_string_pretty(self, pretty_config).map_err(BeamError::from)
    }

    /// Validates and sanitizes sidecar data, bounding history length and clamping all parameters.
    pub fn validate_and_sanitize(&mut self) {
        let trimmed_src = self.source_filename.trim();
        let mut components = Path::new(trimmed_src).components();
        let is_safe_filename = !trimmed_src.is_empty()
            && !trimmed_src.starts_with("\\\\")
            && !trimmed_src.starts_with("//")
            && !trimmed_src.chars().any(|c| c.is_control() || c == '\0')
            && matches!(components.next(), Some(std::path::Component::Normal(_)))
            && components.next().is_none();
        if !is_safe_filename {
            self.source_filename.clear();
        }

        self.rating = self.rating.min(5);
        self.edit_stack.validate_and_sanitize();

        if self.history.is_empty() {
            self.history
                .push(HistoryStep::new("Initial", self.edit_stack.clone()));
            self.history_index = 0;
        } else {
            if self.history.len() > MAX_HISTORY_STEPS {
                let excess = self.history.len() - MAX_HISTORY_STEPS;
                // Preserve initial step at 0, drain excess from index 1
                self.history.drain(1..=excess);
            }
            for step in &mut self.history {
                step.stack.validate_and_sanitize();
            }
            if self.history_index >= self.history.len() {
                self.history_index = self.history.len() - 1;
            }
        }

        self.snapshots.truncate(50);
        for snap in &mut self.snapshots {
            snap.stack.validate_and_sanitize();
        }
    }

    /// Parse sidecar from RON string and automatically run migrations if necessary.
    pub fn from_ron_str(content: &str) -> Result<Self> {
        if content.len() > MAX_SIDECAR_FILE_SIZE as usize {
            return Err(BeamError::Sidecar(format!(
                "Sidecar content length ({} bytes) exceeds limit of {MAX_SIDECAR_FILE_SIZE} bytes",
                content.len()
            )));
        }
        let mut sidecar: Sidecar = ron::Options::default()
            .with_recursion_limit(32)
            .from_str(content)
            .map_err(BeamError::from)?;
        if sidecar.history.is_empty() {
            let initial = sidecar.edit_stack.clone();
            sidecar.history.push(HistoryStep::new("Initial", initial));
            sidecar.history_index = 0;
        }
        sidecar.migrate_if_needed()?;
        sidecar.validate_and_sanitize();
        Ok(sidecar)
    }

    /// Save sidecar to disk next to the given image path or explicit sidecar path atomically.
    pub fn save_to_file(&self, path: &Path) -> Result<()> {
        let ron_str = self.to_ron_string()?;
        crate::fs_util::atomic_write(path, ron_str.as_bytes())?;
        Ok(())
    }

    /// Load sidecar from disk with safety bounds on file size.
    pub fn load_from_file(path: &Path) -> Result<Self> {
        let metadata = fs::metadata(path)?;
        if metadata.len() > MAX_SIDECAR_FILE_SIZE {
            return Err(BeamError::Sidecar(format!(
                "Sidecar file {} exceeds maximum allowed size of {MAX_SIDECAR_FILE_SIZE} bytes",
                path.display()
            )));
        }
        let content = fs::read_to_string(path)?;
        Self::from_ron_str(&content)
    }

    /// Schema migration handler for backward compatibility.
    pub fn migrate_if_needed(&mut self) -> Result<()> {
        if self.format_version > CURRENT_FORMAT_VERSION {
            return Err(BeamError::SidecarMigration(format!(
                "Sidecar version {} is newer than supported version {}",
                self.format_version, CURRENT_FORMAT_VERSION
            )));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sidecar_path_generation() {
        let img = Path::new("/photos/landscape/DSC00123.ARW");
        let sidecar_path = Sidecar::path_for(img);
        assert_eq!(
            sidecar_path,
            PathBuf::from("/photos/landscape/DSC00123.ARW.beam")
        );
    }

    #[test]
    fn test_find_sidecar_backward_compatibility() {
        let temp_dir = std::env::temp_dir().join("beam_test_sidecar_find");
        let _ = std::fs::create_dir_all(&temp_dir);

        let img_path = temp_dir.join("photo.arw");
        let _ = std::fs::write(&img_path, b"test image content");

        // 1. When no sidecar exists
        assert_eq!(Sidecar::find_sidecar_for(&img_path), None);

        // 2. When legacy .beam.ron exists
        let legacy_p = temp_dir.join("photo.arw.beam.ron");
        let _ = std::fs::write(&legacy_p, b"legacy sidecar");
        assert_eq!(Sidecar::find_sidecar_for(&img_path), Some(legacy_p.clone()));

        // 3. When new .beam exists, it takes precedence over legacy
        let modern_p = temp_dir.join("photo.arw.beam");
        let _ = std::fs::write(&modern_p, b"modern sidecar");
        assert_eq!(Sidecar::find_sidecar_for(&img_path), Some(modern_p.clone()));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_beam_project_standalone_save_and_load() {
        let temp_dir = std::env::temp_dir().join("beam_test_project_save");
        let _ = std::fs::create_dir_all(&temp_dir);

        let project_path = temp_dir.join("custom_landscape.beam");
        let mut project = BeamProject::new("mountain.ARW");
        project.set_rating(5);
        project.set_color_label(ColorLabel::Purple);
        project.edit_stack.exposure.ev = 2.0;
        project.edit_stack.contrast.contrast = 35.0;
        project.push_history_step("Boost exposure", project.edit_stack.clone());

        project
            .save_to_file(&project_path)
            .expect("Failed to save .beam project");
        assert!(project_path.exists());

        let loaded =
            BeamProject::load_from_file(&project_path).expect("Failed to load .beam project");
        assert_eq!(loaded.source_filename, "mountain.ARW");
        assert_eq!(loaded.rating, 5);
        assert_eq!(loaded.color_label, ColorLabel::Purple);
        assert_eq!(loaded.edit_stack.exposure.ev, 2.0);
        assert_eq!(loaded.edit_stack.contrast.contrast, 35.0);
        assert_eq!(loaded.history.len(), 2);
        assert_eq!(loaded.history[1].name, "Boost exposure");

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_sidecar_roundtrip_ron() {
        let mut original = Sidecar::new("DSC00123.ARW");
        original.edit_stack.exposure.ev = 1.35;
        original.edit_stack.white_balance.temperature = 12.0;
        original.edit_stack.contrast.contrast = 25.0;
        original.edit_stack.highlights_shadows.highlights = -30.0;
        original.edit_stack.highlights_shadows.shadows = 40.0;
        original.edit_stack.hsl.bands[5].saturation = 20.0; // Boost blue saturation

        let ron_str = original.to_ron_string().expect("Serialization failed");
        assert!(ron_str.contains("format_version: 1"));
        assert!(ron_str.contains("highlights: -30"));

        let loaded = Sidecar::from_ron_str(&ron_str).expect("Deserialization failed");
        assert_eq!(original, loaded);
    }

    #[test]
    fn test_reject_future_version() {
        let future_ron = r#"(
            format_version: 999,
            source_filename: "photo.ARW",
            edit_stack: (
                white_balance: (enabled: true, temperature: 0.0, tint: 0.0),
                exposure: (enabled: true, ev: 0.0),
                highlights_shadows: (enabled: true, highlights: 0.0, shadows: 0.0),
                contrast: (enabled: true, contrast: 0.0),
                tone_curve: (enabled: true, points: []),
                hsl: (enabled: true, bands: [
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                    (hue: 0.0, saturation: 0.0, luminance: 0.0),
                ]),
            )
        )"#;

        let err = Sidecar::from_ron_str(future_ron);
        assert!(err.is_err());
    }

    #[test]
    fn test_sidecar_rating_and_color_label() {
        let mut sidecar = Sidecar::new("photo.jpg");
        sidecar.set_rating(4);
        sidecar.set_color_label(ColorLabel::Yellow);

        let ron_str = sidecar.to_ron_string().expect("Serialization failed");
        assert!(ron_str.contains("rating: 4"));
        assert!(ron_str.contains("color_label: yellow"));

        let loaded = Sidecar::from_ron_str(&ron_str).expect("Deserialization failed");
        assert_eq!(loaded.rating, 4);
        assert_eq!(loaded.color_label, ColorLabel::Yellow);
    }

    #[test]
    fn test_sidecar_backwards_compatibility_without_rating() {
        let sidecar = Sidecar::new("legacy.ARW");
        let ron_str = sidecar.to_ron_string().unwrap();
        // Strip out rating and color_label lines to simulate older sidecar files
        let legacy_ron = ron_str
            .lines()
            .filter(|line| !line.contains("rating:") && !line.contains("color_label:"))
            .collect::<Vec<_>>()
            .join("\n");

        let loaded = Sidecar::from_ron_str(&legacy_ron).expect("Should parse legacy sidecar");
        assert_eq!(loaded.rating, 0);
        assert_eq!(loaded.color_label, ColorLabel::None);
    }

    #[test]
    fn test_history_push_undo_redo_jump() {
        let mut sidecar = Sidecar::new("sample.ARW");
        assert_eq!(sidecar.history.len(), 1);
        assert_eq!(sidecar.history_index, 0);
        assert_eq!(sidecar.history[0].name, "Initial");

        // Push step 1: Exposure
        let mut stack1 = sidecar.edit_stack.clone();
        stack1.exposure.ev = 1.0;
        sidecar.push_history_step("Exposure: +1.00 EV", stack1);
        assert_eq!(sidecar.history.len(), 2);
        assert_eq!(sidecar.history_index, 1);
        assert_eq!(sidecar.edit_stack.exposure.ev, 1.0);

        // Push step 2: Contrast
        let mut stack2 = sidecar.edit_stack.clone();
        stack2.contrast.contrast = 20.0;
        sidecar.push_history_step("Contrast: +20", stack2);
        assert_eq!(sidecar.history.len(), 3);
        assert_eq!(sidecar.history_index, 2);

        // Undo 1: Back to Exposure
        assert!(sidecar.undo().is_some());
        assert_eq!(sidecar.history_index, 1);
        assert_eq!(sidecar.edit_stack.exposure.ev, 1.0);
        assert_eq!(sidecar.edit_stack.contrast.contrast, 0.0);

        // Undo 2: Back to Initial
        assert!(sidecar.undo().is_some());
        assert_eq!(sidecar.history_index, 0);
        assert_eq!(sidecar.edit_stack.exposure.ev, 0.0);

        // Undo 3: No-op at index 0
        assert!(sidecar.undo().is_none());
        assert_eq!(sidecar.history_index, 0);

        // Redo 1: Back to Exposure
        assert!(sidecar.redo().is_some());
        assert_eq!(sidecar.history_index, 1);
        assert_eq!(sidecar.edit_stack.exposure.ev, 1.0);

        // Branching: While at index 1, push a new edit (White Balance)
        let mut stack3 = sidecar.edit_stack.clone();
        stack3.white_balance.temperature = 15.0;
        sidecar.push_history_step("WB Temp: +15", stack3);
        assert_eq!(sidecar.history.len(), 3);
        assert_eq!(sidecar.history_index, 2);
        assert_eq!(sidecar.history[2].name, "WB Temp: +15");
        // Contrast step should have been pruned by branching
        assert!(sidecar.redo().is_none());

        // Jump to Initial (index 0)
        assert!(sidecar.jump_to_history_step(0).is_some());
        assert_eq!(sidecar.history_index, 0);
        assert_eq!(sidecar.edit_stack.exposure.ev, 0.0);
        assert_eq!(sidecar.edit_stack.white_balance.temperature, 0.0);

        // Jump to Step 2
        assert!(sidecar.jump_to_history_step(2).is_some());
        assert_eq!(sidecar.history_index, 2);
        assert_eq!(sidecar.edit_stack.white_balance.temperature, 15.0);

        // Roundtrip to RON preserves history
        let ron_str = sidecar.to_ron_string().expect("Serialization failed");
        assert!(ron_str.contains("WB Temp: +15"));
        let loaded = Sidecar::from_ron_str(&ron_str).expect("Deserialization failed");
        assert_eq!(loaded.history.len(), 3);
        assert_eq!(loaded.history_index, 2);
        assert_eq!(loaded.edit_stack.white_balance.temperature, 15.0);
    }

    #[test]
    fn test_history_capping_at_max() {
        let mut sidecar = Sidecar::new("sample.ARW");
        for i in 1..=60 {
            let mut stack = sidecar.edit_stack.clone();
            stack.exposure.ev = i as f32;
            sidecar.push_history_step(format!("Step {i}"), stack);
        }

        assert_eq!(sidecar.history.len(), MAX_HISTORY_STEPS);
        assert_eq!(sidecar.history[0].name, "Initial");
        assert_eq!(sidecar.history_index, MAX_HISTORY_STEPS - 1);
        assert_eq!(sidecar.history.last().unwrap().name, "Step 60");
    }

    #[test]
    fn test_crop_sidecar_roundtrip_and_backward_compatibility() {
        let mut sidecar = Sidecar::new("crop_test.ARW");
        sidecar.edit_stack.crop.enabled = true;
        sidecar.edit_stack.crop.x = 0.1;
        sidecar.edit_stack.crop.y = 0.2;
        sidecar.edit_stack.crop.width = 0.7;
        sidecar.edit_stack.crop.height = 0.6;
        sidecar.edit_stack.crop.rotation = 90;
        sidecar.edit_stack.crop.flip_h = true;
        sidecar.edit_stack.crop.straighten = 2.5;
        sidecar.edit_stack.crop.preset = CropAspectPreset::Square;

        let ron_str = sidecar.to_ron_string().expect("Serialization failed");
        assert!(ron_str.contains("rotation: 90"));
        assert!(ron_str.contains("flip_h: true"));

        let loaded = Sidecar::from_ron_str(&ron_str).expect("Deserialization failed");
        assert!(loaded.edit_stack.crop.enabled);
        assert_eq!(loaded.edit_stack.crop.rotation, 90);
        assert!(loaded.edit_stack.crop.flip_h);
        assert!(!loaded.edit_stack.crop.flip_v);
        assert_eq!(loaded.edit_stack.crop.straighten, 2.5);
        assert_eq!(loaded.edit_stack.crop.preset, CropAspectPreset::Square);

        // Backward compatibility: sidecar without `crop`
        let base_sidecar = Sidecar::new("legacy.ARW");
        let base_ron = base_sidecar.to_ron_string().unwrap();
        let mut in_crop = false;
        let mut legacy_lines = Vec::new();
        for line in base_ron.lines() {
            if line.trim_start().starts_with("crop:") {
                in_crop = true;
                continue;
            }
            if in_crop {
                if line.trim() == ")," {
                    in_crop = false;
                }
                continue;
            }
            legacy_lines.push(line);
        }
        let legacy_ron = legacy_lines.join("\n");
        let legacy_loaded =
            Sidecar::from_ron_str(&legacy_ron).expect("Legacy deserialization failed");
        assert_eq!(legacy_loaded.edit_stack.crop, CropAdjustment::default());
        assert!(!legacy_loaded.edit_stack.crop.enabled);
    }

    #[test]
    fn test_edit_stack_equality_for_unsaved_changes_detection() {
        let saved = EditStack::default();
        let mut current = EditStack::default();
        assert_eq!(saved, current);

        // Modify exposure
        current.exposure.ev = 0.5;
        assert_ne!(saved, current);

        // Reset back to saved value
        current.exposure.ev = 0.0;
        assert_eq!(saved, current);

        // Modify crop
        current.crop.rotation = 90;
        assert_ne!(saved, current);

        // Reset all
        current.reset_all();
        assert_eq!(saved, current);
    }

    #[test]
    fn test_sidecar_nan_inf_sanitization() {
        let mut stack = EditStack {
            exposure: ExposureAdjustment {
                enabled: true,
                ev: f32::NAN,
            },
            white_balance: WhiteBalanceAdjustment {
                enabled: true,
                temperature: f32::INFINITY,
                tint: f32::NEG_INFINITY,
            },
            crop: CropAdjustment {
                enabled: true,
                x: -1.0,
                y: 2.0,
                width: 5.0,
                height: 0.0,
                rotation: 100,
                straighten: 999.0,
                ..Default::default()
            },
            ..Default::default()
        };

        stack.validate_and_sanitize();

        assert_eq!(stack.exposure.ev, 0.0, "NaN EV must reset to 0.0");
        assert_eq!(
            stack.white_balance.temperature, 0.0,
            "Inf temp must reset to 0.0"
        );
        assert_eq!(stack.white_balance.tint, 0.0, "-Inf tint must reset to 0.0");
        assert_eq!(stack.crop.x, 0.0);
        assert!((stack.crop.y + stack.crop.height - 1.0).abs() < 1e-4);
        assert!(stack.crop.width <= 1.0);
        assert!(stack.crop.height >= 0.001);
        assert_eq!(
            stack.crop.rotation, 90,
            "Rotation must normalize to multiples of 90"
        );
        assert_eq!(stack.crop.straighten, 45.0, "Straighten must clamp to 45.0");
    }

    #[test]
    fn test_sidecar_oversized_file_rejection() {
        let oversized = " ".repeat((MAX_SIDECAR_FILE_SIZE + 100) as usize);
        let res = Sidecar::from_ron_str(&oversized);
        assert!(res.is_err(), "Must reject oversized sidecar content");
    }

    #[test]
    fn test_atomic_sidecar_save() {
        let temp_dir = std::env::temp_dir().join("beam_atomic_sidecar_test");
        let _ = fs::remove_dir_all(&temp_dir);
        let _ = fs::create_dir_all(&temp_dir);
        let sidecar_p = temp_dir.join("photo.beam");

        let sidecar = Sidecar::new("photo.jpg");
        sidecar
            .save_to_file(&sidecar_p)
            .expect("Must save atomically");

        assert!(sidecar_p.is_file());
        let loaded = Sidecar::load_from_file(&sidecar_p).expect("Must load cleanly");
        assert_eq!(loaded.source_filename, "photo.jpg");

        // Verify no orphaned .tmp files in temp_dir
        for entry in fs::read_dir(&temp_dir).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            assert!(
                !name.ends_with(".tmp"),
                "No temporary files should linger: {name}"
            );
        }

        let _ = fs::remove_dir_all(temp_dir);
    }

    proptest::proptest! {
        #[test]
        fn prop_crop_geometry_always_valid(
            x in proptest::num::f32::ANY,
            y in proptest::num::f32::ANY,
            w in proptest::num::f32::ANY,
            h in proptest::num::f32::ANY,
            rotation in proptest::num::u32::ANY,
            straighten in proptest::num::f32::ANY,
        ) {
            let mut stack = EditStack {
                crop: CropAdjustment {
                    enabled: true,
                    x,
                    y,
                    width: w,
                    height: h,
                    rotation,
                    straighten,
                    ..Default::default()
                },
                ..Default::default()
            };

            stack.validate_and_sanitize();

            proptest::prop_assert!(stack.crop.x.is_finite() && (0.0..=1.0).contains(&stack.crop.x));
            proptest::prop_assert!(stack.crop.y.is_finite() && (0.0..=1.0).contains(&stack.crop.y));
            proptest::prop_assert!(stack.crop.width.is_finite() && (0.001..=1.0).contains(&stack.crop.width));
            proptest::prop_assert!(stack.crop.height.is_finite() && (0.001..=1.0).contains(&stack.crop.height));
            proptest::prop_assert!(stack.crop.x + stack.crop.width <= 1.0001);
            proptest::prop_assert!(stack.crop.y + stack.crop.height <= 1.0001);
            proptest::prop_assert!(stack.crop.rotation.is_multiple_of(90));
            proptest::prop_assert!(stack.crop.straighten.is_finite() && (-45.0..=45.0).contains(&stack.crop.straighten));
        }
    }

    #[test]
    fn test_lut_path_and_snapshots_sanitization() {
        for bad_path in [
            "\\\\attacker\\share\\evil.cube",
            "//attacker/share/evil.cube",
            "../../../etc/passwd.cube",
            "/tmp/not_a_lut.txt",
        ] {
            let mut stack = EditStack::default();
            stack.lut.enabled = true;
            stack.lut.path = Some(bad_path.to_string());
            stack.validate_and_sanitize();
            assert!(
                stack.lut.path.is_none() && !stack.lut.enabled,
                "Malicious/invalid LUT path should be cleared: {bad_path}"
            );
        }

        let mut sc = Sidecar::new("test.dng");
        for i in 0..75 {
            let mut s = EditStack::default();
            s.exposure.ev = 999.0;
            sc.snapshots.push(HistoryStep::new(format!("s{i}"), s));
        }
        sc.validate_and_sanitize();
        assert_eq!(sc.snapshots.len(), 50);
        assert_eq!(sc.snapshots[0].stack.exposure.ev, 5.0);
    }

    #[test]
    fn test_source_filename_path_traversal_sanitization() {
        for bad_name in [
            "../../../etc/passwd",
            "/etc/passwd",
            "subdir/photo.arw",
            "\\\\attacker\\share\\photo.arw",
            "photo\0.arw",
        ] {
            let mut sc = Sidecar::new(bad_name);
            sc.validate_and_sanitize();
            assert!(
                sc.source_filename.is_empty(),
                "Unsafe source_filename should be cleared: {bad_name}"
            );
        }

        let mut valid = Sidecar::new("mountain.ARW");
        valid.validate_and_sanitize();
        assert_eq!(valid.source_filename, "mountain.ARW");
    }

    #[test]
    fn test_spot_removal_roundtrip_and_sanitization() {
        let mut sc = Sidecar::new("sky.dng");
        sc.edit_stack.spots.push(SpotRemoval {
            id: 1,
            target: [0.25, 0.3],
            source: [0.32, 0.31],
            radius: 0.04,
            feather: 0.6,
            opacity: 0.9,
            mode: SpotMode::Heal,
        });
        let ron = sc.to_ron_string().expect("serialize");
        let loaded = Sidecar::from_ron_str(&ron).expect("deserialize");
        assert_eq!(loaded.edit_stack.spots.len(), 1);
        assert_eq!(loaded.edit_stack.spots[0].mode, SpotMode::Heal);
        assert!((loaded.edit_stack.spots[0].radius - 0.04).abs() < 1e-6);

        let mut dirty = Sidecar::new("dirty.dng");
        for i in 0..50 {
            dirty.edit_stack.spots.push(SpotRemoval {
                id: i,
                target: [f32::NAN, 5.0],
                source: [-2.0, f32::INFINITY],
                radius: 9.0,
                feather: -1.0,
                opacity: 2.0,
                mode: SpotMode::Clone,
            });
        }
        dirty.validate_and_sanitize();
        assert_eq!(dirty.edit_stack.spots.len(), MAX_SPOTS);
        let s = &dirty.edit_stack.spots[0];
        assert_eq!(s.target, [0.5, 1.0]);
        assert_eq!(s.source, [0.0, 0.5]);
        assert_eq!(s.radius, 0.25);
        assert_eq!(s.feather, 0.0);
        assert_eq!(s.opacity, 1.0);
    }
}
