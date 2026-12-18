use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::fmt;
use std::sync::Arc;

use crate::span::TexforgeError;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelValue {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl PixelValue {
    pub fn new(r: f64, g: f64, b: f64, a: f64) -> Self {
        Self { r, g, b, a }
    }

    pub fn rgb(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b, a: 1.0 }
    }

    pub fn gray(v: f64) -> Self {
        Self {
            r: v,
            g: v,
            b: v,
            a: 1.0,
        }
    }

    pub fn luminance(&self) -> f64 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    pub fn lerp(self, other: Self, t: f64) -> Self {
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }
}

pub trait GrayShader {
    fn eval(&self, u: f64, v: f64) -> Result<f64, TexforgeError>;
}

pub trait PixelShader {
    fn eval(&self, u: f64, v: f64) -> Result<PixelValue, TexforgeError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoronoiMode {
    F1,
    F2,
    Edge,
    Cell,
}

impl VoronoiMode {
    pub fn from_str(s: &str) -> Result<Self, TexforgeError> {
        match s.to_lowercase().as_str() {
            "f1" | "distance" => Ok(Self::F1),
            "f2" => Ok(Self::F2),
            "edge" | "distance_to_edge" | "border" => Ok(Self::Edge),
            "cell" | "id" | "random" => Ok(Self::Cell),
            other => Err(TexforgeError::runtime(
                format!("Unknown voronoi mode '{}'", other),
                None,
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendMode {
    Normal,
    Add,
    Subtract,
    LinearBurn,
    Multiply,
    Screen,
    Overlay,
    Difference,
    ColorBurn,
    ColorDodge,
    Min,
    Max,
    Divide,
    SoftLight,
    HardLight,
    LinearLight,
    VividLight,
    PinLight,
    HardMix,
    Exclusion,
}

impl BlendMode {
    pub fn from_str(s: &str) -> Result<Self, TexforgeError> {
        match s.to_lowercase().as_str() {
            "normal" | "copy" | "mix" => Ok(Self::Normal),
            "add" | "linear_dodge" => Ok(Self::Add),
            "subtract" | "sub" => Ok(Self::Subtract),
            "linear_burn" => Ok(Self::LinearBurn),
            "multiply" | "mul" => Ok(Self::Multiply),
            "screen" => Ok(Self::Screen),
            "overlay" => Ok(Self::Overlay),
            "difference" => Ok(Self::Difference),
            "color_burn" | "color burn" => Ok(Self::ColorBurn),
            "color_dodge" | "color dodge" => Ok(Self::ColorDodge),
            "min" | "darken" => Ok(Self::Min),
            "max" | "lighten" => Ok(Self::Max),
            "divide" | "div" => Ok(Self::Divide),
            "soft_light" | "soft light" | "softlight" => Ok(Self::SoftLight),
            "hard_light" | "hard light" | "hardlight" => Ok(Self::HardLight),
            "linear_light" | "linear light" | "linearlight" => Ok(Self::LinearLight),
            "vivid_light" | "vivid light" | "vividlight" => Ok(Self::VividLight),
            "pin_light" | "pin light" | "pinlight" => Ok(Self::PinLight),
            "hard_mix" | "hard mix" | "hardmix" => Ok(Self::HardMix),
            "exclusion" => Ok(Self::Exclusion),
            other => Err(TexforgeError::runtime(
                format!("Unknown blend mode '{}'", other),
                None,
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlopeMode {
    Blur,
    Min,
    Max,
}

impl SlopeMode {
    pub fn from_str(s: &str) -> Result<Self, TexforgeError> {
        match s.to_lowercase().as_str() {
            "blur" | "both" => Ok(Self::Blur),
            "min" => Ok(Self::Min),
            "max" => Ok(Self::Max),
            other => Err(TexforgeError::runtime(
                format!("Unknown slopeBlur mode '{}'", other),
                None,
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexUnaryOp {
    Neg,
    Invert,
    Abs,
    Sin,
    Cos,
    Sqrt,
    Floor,
    Ceil,
    Fract,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TexBinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Min,
    Max,
    Pow,
}

pub type GrayTex = Arc<GrayNode>;
pub type RgbTex = Arc<RgbNode>;
pub type RgbaTex = Arc<RgbaNode>;

pub enum GrayNode {
    Uniform(f64),
    Perlin {
        scale: f64,
        octaves: u32,
        persistence: f64,
        lacunarity: f64,
        seed: u32,
    },
    Voronoi {
        scale: f64,
        jitter: f64,
        mode: VoronoiMode,
        seed: u32,
    },
    Brick {
        cols: f64,
        rows: f64,
        mortar_x: f64,
        mortar_y: f64,
        bevel: f64,
        offset: f64,
        seed: u32,
    },
    Checker {
        cols: f64,
        rows: f64,
    },
    GradientLinear {
        angle_deg: f64,
    },
    GradientRadial {
        cx: f64,
        cy: f64,
        radius: f64,
    },
    WhiteNoise {
        seed: u32,
    },
    Shader(Arc<dyn GrayShader>),
    TileSampler {
        pattern: GrayTex,
        columns: u32,
        rows: u32,
        seed: u32,
        size_random: f64,
        rotation_random: f64,
        position_random: f64,
        scale: f64,
        value_min: f64,
        value_max: f64,
    },
    FloodFill {
        src: GrayTex,
        threshold: f64,
        wrap: bool,
    },
    FloodFillRandom {
        labels: GrayTex,
        seed: u32,
        min: f64,
        max: f64,
    },
    FloodFillPosition {
        labels: GrayTex,
        axis: usize,
    },
    FloodFillBBoxSize {
        labels: GrayTex,
    },
    FloodFillGradient {
        labels: GrayTex,
        angle_deg: f64,
        angle_variation: f64,
        seed: u32,
    },
    DistanceField {
        src: GrayTex,
        threshold: f64,
        wrap: bool,
    },
    BevelSmooth {
        src: GrayTex,
        threshold: f64,
        distance: f64,
        direction: String,
        smoothness: f64,
        wrap: bool,
    },
    ChannelOfRgb {
        src: RgbTex,
        channel: usize,
    },
    ChannelOfRgba {
        src: RgbaTex,
        channel: usize,
    },
    RgbToGray(RgbTex),
    RgbaToGray(RgbaTex),
    Unary {
        op: TexUnaryOp,
        src: GrayTex,
    },
    Binary {
        op: TexBinaryOp,
        left: GrayTex,
        right: GrayTex,
    },
    Clamp {
        src: GrayTex,
        min: f64,
        max: f64,
    },
    Levels {
        src: GrayTex,
        in_min: f64,
        in_max: f64,
        gamma: f64,
        out_min: f64,
        out_max: f64,
    },
    Smoothstep {
        src: GrayTex,
        edge0: f64,
        edge1: f64,
    },
    HistogramScan {
        src: GrayTex,
        position: f64,
        contrast: f64,
    },
    HistogramScanNonUniform {
        src: GrayTex,
        position_map: GrayTex,
        contrast_map: GrayTex,
        position: f64,
        contrast: f64,
        position_influence: f64,
        contrast_influence: f64,
    },
    ColorToMask {
        src: RgbTex,
        target: RgbTex,
        threshold: f64,
        fade: f64,
    },
    AutoLevels {
        src: GrayTex,
    },
    Contrast {
        src: GrayTex,
        factor: f64,
        pivot: f64,
    },
    Quantize {
        src: GrayTex,
        levels: u32,
    },
    Threshold {
        src: GrayTex,
        threshold: f64,
        mode: String,
    },
    HistogramRange {
        src: GrayTex,
        range: f64,
        position: f64,
    },
    HistogramShift {
        src: GrayTex,
        shift: f64,
    },
    HistogramSelect {
        src: GrayTex,
        position: f64,
        range: f64,
        contrast: f64,
    },
    Blend {
        base: GrayTex,
        top: GrayTex,
        mask: GrayTex,
        mode: BlendMode,
    },
    Blur {
        src: GrayTex,
        radius: f64,
    },
    DirectionalBlur {
        src: GrayTex,
        angle_deg: f64,
        distance: f64,
    },
    Warp {
        src: GrayTex,
        intensity_map: GrayTex,
        strength: f64,
    },
    DirectionalWarp {
        src: GrayTex,
        intensity_map: GrayTex,
        angle_deg: f64,
        strength: f64,
    },
    VectorWarp {
        src: GrayTex,
        vector_map: RgbTex,
        strength: f64,
    },
    SlopeBlur {
        src: GrayTex,
        slope_map: GrayTex,
        samples: u32,
        intensity: f64,
        mode: SlopeMode,
    },
    Transform2D {
        src: GrayTex,
        scale_x: f64,
        scale_y: f64,
        offset_x: f64,
        offset_y: f64,
        rotation_deg: f64,
    },
    AoFromHeight {
        height: GrayTex,
        radius: f64,
        intensity: f64,
    },
    Curvature {
        height: GrayTex,
        intensity: f64,
    },
    EdgeDetect {
        src: GrayTex,
        threshold: f64,
    },
    Sharpen {
        src: GrayTex,
        amount: f64,
    },
}

impl fmt::Debug for GrayNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GrayNode(..)")
    }
}

pub enum RgbNode {
    Uniform(PixelValue),
    FloodFillRandomColor {
        labels: GrayTex,
        seed: u32,
    },
    FromGray(GrayTex),
    Combine {
        r: GrayTex,
        g: GrayTex,
        b: GrayTex,
    },
    FromRgba(RgbaTex),
    Shader(Arc<dyn PixelShader>),
    Unary {
        op: TexUnaryOp,
        src: RgbTex,
    },
    Binary {
        op: TexBinaryOp,
        left: RgbTex,
        right: RgbTex,
    },
    Levels {
        src: RgbTex,
        in_min: f64,
        in_max: f64,
        gamma: f64,
        out_min: f64,
        out_max: f64,
    },
    ChannelMixer {
        src: RgbTex,
        red: [f64; 3],
        green: [f64; 3],
        blue: [f64; 3],
        monochrome: bool,
    },
    QuantizeColor {
        src: RgbTex,
        red_steps: usize,
        green_steps: usize,
        blue_steps: usize,
    },
    Blend {
        base: RgbTex,
        top: RgbTex,
        mask: GrayTex,
        mode: BlendMode,
    },
    Blur {
        src: RgbTex,
        radius: f64,
    },
    DirectionalBlur {
        src: RgbTex,
        angle_deg: f64,
        distance: f64,
    },
    Warp {
        src: RgbTex,
        intensity_map: GrayTex,
        strength: f64,
    },
    DirectionalWarp {
        src: RgbTex,
        intensity_map: GrayTex,
        angle_deg: f64,
        strength: f64,
    },
    VectorWarp {
        src: RgbTex,
        vector_map: RgbTex,
        strength: f64,
    },
    SlopeBlur {
        src: RgbTex,
        slope_map: GrayTex,
        samples: u32,
        intensity: f64,
        mode: SlopeMode,
    },
    Transform2D {
        src: RgbTex,
        scale_x: f64,
        scale_y: f64,
        offset_x: f64,
        offset_y: f64,
        rotation_deg: f64,
    },
    NormalFromHeight {
        height: GrayTex,
        strength: f64,
    },
    Sharpen {
        src: RgbTex,
        amount: f64,
    },
    Hsl {
        src: RgbTex,
        hue_shift: f64,
        saturation: f64,
        lightness: f64,
    },
}

impl fmt::Debug for RgbNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RgbNode(..)")
    }
}

pub enum RgbaNode {
    Uniform(PixelValue),
    FromGray {
        src: GrayTex,
        alpha: GrayTex,
    },
    FromRgb {
        src: RgbTex,
        alpha: GrayTex,
    },
    Combine {
        r: GrayTex,
        g: GrayTex,
        b: GrayTex,
        a: GrayTex,
    },
    Shader(Arc<dyn PixelShader>),
    GradientMap {
        src: GrayTex,
        stops: Vec<(f64, PixelValue)>,
    },
    Unary {
        op: TexUnaryOp,
        src: RgbaTex,
    },
    Binary {
        op: TexBinaryOp,
        left: RgbaTex,
        right: RgbaTex,
    },
    Blend {
        base: RgbaTex,
        top: RgbaTex,
        mask: GrayTex,
        mode: BlendMode,
    },
    Blur {
        src: RgbaTex,
        radius: f64,
    },
    DirectionalBlur {
        src: RgbaTex,
        angle_deg: f64,
        distance: f64,
    },
    Warp {
        src: RgbaTex,
        intensity_map: GrayTex,
        strength: f64,
    },
    DirectionalWarp {
        src: RgbaTex,
        intensity_map: GrayTex,
        angle_deg: f64,
        strength: f64,
    },
    VectorWarp {
        src: RgbaTex,
        vector_map: RgbTex,
        strength: f64,
    },
    Transform2D {
        src: RgbaTex,
        scale_x: f64,
        scale_y: f64,
        offset_x: f64,
        offset_y: f64,
        rotation_deg: f64,
    },
    Hsl {
        src: RgbaTex,
        hue_shift: f64,
        saturation: f64,
        lightness: f64,
    },
}

impl fmt::Debug for RgbaNode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RgbaNode(..)")
    }
}

#[derive(Debug, Clone)]
pub enum MaterialColor {
    Rgb(RgbTex),
    Rgba(RgbaTex),
    Pixel(PixelValue),
}

#[derive(Debug, Clone)]
pub enum MaterialExtraLayer {
    Gray(GrayTex),
    Rgb(RgbTex),
    Rgba(RgbaTex),
    Pixel(PixelValue),
}

/// PBR Material where every layer is optional.
#[derive(Debug, Clone, Default)]
pub struct MaterialValue {
    pub base_color: Option<MaterialColor>,
    pub normal: Option<RgbTex>,
    pub roughness: Option<GrayTex>,
    pub metallic: Option<GrayTex>,
    pub height: Option<GrayTex>,
    pub ambient_occlusion: Option<GrayTex>,
    pub emissive: Option<MaterialColor>,
    pub opacity: Option<GrayTex>,
    pub extra: Vec<(String, MaterialExtraLayer)>,
}

// ---- Rasterized Buffers & Evaluator ----

#[derive(Debug, Clone)]
pub struct GrayBuffer {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f64>,
}

impl GrayBuffer {
    pub fn sample_bilinear(&self, u: f64, v: f64) -> f64 {
        let w = self.width as f64;
        let h = self.height as f64;
        let x = u.rem_euclid(1.0) * w - 0.5;
        let y = v.rem_euclid(1.0) * h - 0.5;
        let x0 = x.floor() as isize;
        let y0 = y.floor() as isize;
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let ix0 = x0.rem_euclid(self.width as isize) as usize;
        let iy0 = y0.rem_euclid(self.height as isize) as usize;
        let ix1 = (ix0 + 1) % self.width;
        let iy1 = (iy0 + 1) % self.height;

        let c00 = self.data[iy0 * self.width + ix0];
        let c10 = self.data[iy0 * self.width + ix1];
        let c01 = self.data[iy1 * self.width + ix0];
        let c11 = self.data[iy1 * self.width + ix1];

        let top = c00 + (c10 - c00) * fx;
        let bot = c01 + (c11 - c01) * fx;
        top + (bot - top) * fy
    }

    pub fn at(&self, x: isize, y: isize) -> f64 {
        let ix = x.rem_euclid(self.width as isize) as usize;
        let iy = y.rem_euclid(self.height as isize) as usize;
        self.data[iy * self.width + ix]
    }
}

#[derive(Clone)]
struct RegionStats {
    key: u64,
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
}

fn flood_fill_labels(input: &GrayBuffer, threshold: f64, wrap: bool) -> GrayBuffer {
    let w = input.width;
    let h = input.height;
    let mut labels = vec![0usize; w * h];
    let mut visited = vec![false; w * h];
    let mut queue = VecDeque::new();
    let mut component_count = 0usize;

    for start in 0..w * h {
        if visited[start] || input.data[start] < threshold {
            continue;
        }
        component_count += 1;
        visited[start] = true;
        labels[start] = component_count;
        queue.push_back(start);
        while let Some(index) = queue.pop_front() {
            let x = index % w;
            let y = index / w;
            let neighbors = [
                (x as isize - 1, y as isize),
                (x as isize + 1, y as isize),
                (x as isize, y as isize - 1),
                (x as isize, y as isize + 1),
            ];
            for (nx, ny) in neighbors {
                let (nx, ny) = if wrap {
                    (
                        nx.rem_euclid(w as isize) as usize,
                        ny.rem_euclid(h as isize) as usize,
                    )
                } else if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                } else {
                    (nx as usize, ny as usize)
                };
                let next = ny * w + nx;
                if !visited[next] && input.data[next] >= threshold {
                    visited[next] = true;
                    labels[next] = component_count;
                    queue.push_back(next);
                }
            }
        }
    }

    let divisor = (component_count + 1) as f64;
    let data = labels
        .into_iter()
        .map(|label| label as f64 / divisor)
        .collect();
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn region_stats(labels: &GrayBuffer) -> Vec<RegionStats> {
    let mut by_label: HashMap<u64, usize> = HashMap::new();
    let mut regions: Vec<RegionStats> = Vec::new();
    for (i, &label) in labels.data.iter().enumerate() {
        if label == 0.0 {
            continue;
        }
        let key = label.to_bits();
        let x = i % labels.width;
        let y = i / labels.width;
        if let Some(&region_index) = by_label.get(&key) {
            let region = &mut regions[region_index];
            region.min_x = region.min_x.min(x);
            region.min_y = region.min_y.min(y);
            region.max_x = region.max_x.max(x);
            region.max_y = region.max_y.max(y);
        } else {
            by_label.insert(key, regions.len());
            regions.push(RegionStats {
                key,
                min_x: x,
                min_y: y,
                max_x: x,
                max_y: y,
            });
        }
    }
    regions
}

fn distance_to_class(
    mask: &[bool],
    width: usize,
    height: usize,
    target: bool,
    wrap: bool,
) -> Vec<u32> {
    let mut distances = vec![u32::MAX / 4; width * height];
    let mut heap = BinaryHeap::new();
    for i in 0..mask.len() {
        if mask[i] == target {
            distances[i] = 0;
            heap.push(Reverse((0u32, i)));
        } else if !wrap {
            let x = i % width;
            let y = i / width;
            if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                distances[i] = 1000;
                heap.push(Reverse((1000u32, i)));
            }
        }
    }
    while let Some(Reverse((distance, index))) = heap.pop() {
        if distance != distances[index] {
            continue;
        }
        let x = index % width;
        let y = index / width;
        for dy in -1isize..=1 {
            for dx in -1isize..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as isize + dx;
                let ny = y as isize + dy;
                let (nx, ny) = if wrap {
                    (
                        nx.rem_euclid(width as isize) as usize,
                        ny.rem_euclid(height as isize) as usize,
                    )
                } else if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                    continue;
                } else {
                    (nx as usize, ny as usize)
                };
                let next = ny * width + nx;
                let step = if dx == 0 || dy == 0 { 1000 } else { 1414 };
                let candidate = distance.saturating_add(step);
                if candidate < distances[next] {
                    distances[next] = candidate;
                    heap.push(Reverse((candidate, next)));
                }
            }
        }
    }
    distances
}

fn signed_distance_values(input: &GrayBuffer, threshold: f64, wrap: bool) -> Vec<f64> {
    let mask: Vec<bool> = input.data.iter().map(|value| *value >= threshold).collect();
    let to_black = distance_to_class(&mask, input.width, input.height, false, wrap);
    let to_white = distance_to_class(&mask, input.width, input.height, true, wrap);
    mask.iter()
        .enumerate()
        .map(|(i, inside)| {
            if *inside {
                to_black[i] as f64 / 1000.0
            } else {
                -(to_white[i] as f64 / 1000.0)
            }
        })
        .collect()
}

fn signed_distance_field(input: &GrayBuffer, threshold: f64, wrap: bool) -> GrayBuffer {
    let radius = input.width.min(input.height).max(1) as f64 * 0.5;
    let data = signed_distance_values(input, threshold, wrap)
        .into_iter()
        .map(|distance| (0.5 + distance / (2.0 * radius)).clamp(0.0, 1.0))
        .collect();
    GrayBuffer {
        width: input.width,
        height: input.height,
        data,
    }
}

fn bevel_smooth(
    input: &GrayBuffer,
    threshold: f64,
    distance: f64,
    direction: &str,
    smoothness: f64,
    wrap: bool,
) -> GrayBuffer {
    let radius = (distance.abs() * input.width.min(input.height) as f64).max(1.0);
    let exponent = (1.0 / (0.5 + smoothness.clamp(0.0, 1.0) * 1.5)).clamp(0.4, 2.0);
    let signed = signed_distance_values(input, threshold, wrap);
    let data = signed
        .into_iter()
        .map(|d| {
            let ramp = (d.abs() / radius).clamp(0.0, 1.0).powf(exponent);
            match direction.to_lowercase().as_str() {
                "in" | "inside" => {
                    if d >= 0.0 {
                        ramp
                    } else {
                        0.0
                    }
                }
                "out" | "outside" => {
                    if d < 0.0 {
                        1.0 - ramp
                    } else {
                        0.0
                    }
                }
                _ => (0.5 + d.signum() * ramp * 0.5).clamp(0.0, 1.0),
            }
        })
        .collect();
    GrayBuffer {
        width: input.width,
        height: input.height,
        data,
    }
}

#[derive(Debug, Clone)]
pub struct RgbaBuffer {
    pub width: usize,
    pub height: usize,
    pub data: Vec<PixelValue>,
}

impl RgbaBuffer {
    pub fn sample_bilinear(&self, u: f64, v: f64) -> PixelValue {
        let w = self.width as f64;
        let h = self.height as f64;
        let x = u.rem_euclid(1.0) * w - 0.5;
        let y = v.rem_euclid(1.0) * h - 0.5;
        let x0 = x.floor() as isize;
        let y0 = y.floor() as isize;
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let ix0 = x0.rem_euclid(self.width as isize) as usize;
        let iy0 = y0.rem_euclid(self.height as isize) as usize;
        let ix1 = (ix0 + 1) % self.width;
        let iy1 = (iy0 + 1) % self.height;

        let c00 = self.data[iy0 * self.width + ix0];
        let c10 = self.data[iy0 * self.width + ix1];
        let c01 = self.data[iy1 * self.width + ix0];
        let c11 = self.data[iy1 * self.width + ix1];

        c00.lerp(c10, fx).lerp(c01.lerp(c11, fx), fy)
    }

    pub fn at(&self, x: isize, y: isize) -> PixelValue {
        let ix = x.rem_euclid(self.width as isize) as usize;
        let iy = y.rem_euclid(self.height as isize) as usize;
        self.data[iy * self.width + ix]
    }
}

pub struct EvalContext {
    pub width: usize,
    pub height: usize,
    gray_cache: HashMap<usize, Arc<GrayBuffer>>,
    rgb_cache: HashMap<usize, Arc<RgbaBuffer>>,
    rgba_cache: HashMap<usize, Arc<RgbaBuffer>>,
}

impl EvalContext {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            gray_cache: HashMap::new(),
            rgb_cache: HashMap::new(),
            rgba_cache: HashMap::new(),
        }
    }

    pub fn eval_gray(&mut self, node: &GrayTex) -> Result<Arc<GrayBuffer>, TexforgeError> {
        let key = Arc::as_ptr(node) as usize;
        if let Some(cached) = self.gray_cache.get(&key) {
            return Ok(cached.clone());
        }
        let w = self.width;
        let h = self.height;
        let buf = match node.as_ref() {
            GrayNode::Uniform(v) => GrayBuffer {
                width: w,
                height: h,
                data: vec![*v; w * h],
            },
            GrayNode::Perlin {
                scale,
                octaves,
                persistence,
                lacunarity,
                seed,
            } => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        data.push(fbm_periodic(
                            u,
                            v,
                            *scale,
                            *octaves,
                            *persistence,
                            *lacunarity,
                            *seed,
                        ));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Voronoi {
                scale,
                jitter,
                mode,
                seed,
            } => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        data.push(voronoi_periodic(u, v, *scale, *jitter, *mode, *seed));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Brick {
                cols,
                rows,
                mortar_x,
                mortar_y,
                bevel,
                offset,
                seed,
            } => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        data.push(brick_pattern(
                            u, v, *cols, *rows, *mortar_x, *mortar_y, *bevel, *offset, *seed,
                        ));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Checker { cols, rows } => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    let cy = (v * rows).floor() as i64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        let cx = (u * cols).floor() as i64;
                        data.push(if (cx + cy).rem_euclid(2) == 0 {
                            1.0
                        } else {
                            0.0
                        });
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::GradientLinear { angle_deg } => {
                let rad = angle_deg.to_radians();
                let dx = rad.cos();
                let dy = rad.sin();
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64 - 0.5;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64 - 0.5;
                        let proj = u * dx + v * dy + 0.5;
                        data.push(proj.clamp(0.0, 1.0));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::GradientRadial { cx, cy, radius } => {
                let rad = radius.max(1e-6);
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        let d = ((u - cx).powi(2) + (v - cy).powi(2)).sqrt() / rad;
                        data.push((1.0 - d).clamp(0.0, 1.0));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::WhiteNoise { seed } => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    for x in 0..w {
                        data.push(hash2d(x as i64, y as i64, *seed));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Shader(shader) => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        data.push(shader.eval(u, v)?);
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::TileSampler {
                pattern,
                columns,
                rows,
                seed,
                size_random,
                rotation_random,
                position_random,
                scale,
                value_min,
                value_max,
            } => {
                let pattern = self.eval_gray(pattern)?;
                let columns = (*columns).max(1) as i64;
                let rows = (*rows).max(1) as i64;
                let size_random = size_random.clamp(0.0, 1.0);
                let rotation_random = rotation_random.clamp(0.0, 1.0);
                let position_random = position_random.clamp(0.0, 1.0);
                let scale = scale.clamp(0.1, 2.0);
                let value_min = value_min.clamp(0.0, 1.0);
                let value_max = value_max.clamp(value_min, 1.0);
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    let cell_y = (v * rows as f64).floor() as i64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        let cell_x = (u * columns as f64).floor() as i64;
                        let mut coverage: f64 = 0.0;
                        for oy in -2..=2 {
                            for ox in -2..=2 {
                                let instance_x = cell_x + ox;
                                let instance_y = cell_y + oy;
                                let wrapped_x = instance_x.rem_euclid(columns);
                                let wrapped_y = instance_y.rem_euclid(rows);
                                let random_scale = hash2d(wrapped_x, wrapped_y, *seed);
                                let random_rotation =
                                    hash2d(wrapped_x, wrapped_y, seed.wrapping_add(7919));
                                let random_x =
                                    hash2d(wrapped_x, wrapped_y, seed.wrapping_add(104729));
                                let random_y =
                                    hash2d(wrapped_x, wrapped_y, seed.wrapping_add(130363));
                                let instance_scale =
                                    scale * (1.0 + (random_scale - 0.5) * size_random * 0.6);
                                let angle =
                                    random_rotation * std::f64::consts::TAU * rotation_random;
                                let center_u =
                                    (instance_x as f64 + 0.5 + (random_x - 0.5) * position_random)
                                        / columns as f64;
                                let center_v =
                                    (instance_y as f64 + 0.5 + (random_y - 0.5) * position_random)
                                        / rows as f64;
                                let local_x = (u - center_u) * columns as f64;
                                let local_y = (v - center_v) * rows as f64;
                                let cos_a = angle.cos();
                                let sin_a = angle.sin();
                                let pattern_u =
                                    0.5 + (local_x * cos_a + local_y * sin_a) / instance_scale;
                                let pattern_v =
                                    0.5 + (-local_x * sin_a + local_y * cos_a) / instance_scale;
                                if (0.0..=1.0).contains(&pattern_u)
                                    && (0.0..=1.0).contains(&pattern_v)
                                {
                                    let instance_value = value_min
                                        + hash2d(wrapped_x, wrapped_y, seed.wrapping_add(65413))
                                            * (value_max - value_min);
                                    coverage = coverage.max(
                                        pattern.sample_bilinear(pattern_u, pattern_v)
                                            * instance_value,
                                    );
                                }
                            }
                        }
                        data.push(coverage);
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::FloodFill {
                src,
                threshold,
                wrap,
            } => {
                let input = self.eval_gray(src)?;
                flood_fill_labels(&input, *threshold, *wrap)
            }
            GrayNode::FloodFillRandom {
                labels,
                seed,
                min,
                max,
            } => {
                let input = self.eval_gray(labels)?;
                let regions = region_stats(&input);
                let values: HashMap<u64, f64> = regions
                    .iter()
                    .map(|region| {
                        let random = hash2d(region.key as i64, 0, *seed);
                        (region.key, min + random * (max - min))
                    })
                    .collect();
                let data = input
                    .data
                    .iter()
                    .map(|label| {
                        if *label == 0.0 {
                            0.0
                        } else {
                            values.get(&label.to_bits()).copied().unwrap_or(0.0)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::FloodFillPosition { labels, axis } => {
                let input = self.eval_gray(labels)?;
                let regions = region_stats(&input);
                let values: HashMap<u64, f64> = regions
                    .iter()
                    .map(|region| {
                        let center = if *axis == 0 {
                            (region.min_x + region.max_x + 1) as f64 / (2.0 * w as f64)
                        } else {
                            (region.min_y + region.max_y + 1) as f64 / (2.0 * h as f64)
                        };
                        (region.key, center)
                    })
                    .collect();
                let data = input
                    .data
                    .iter()
                    .map(|label| {
                        if *label == 0.0 {
                            0.0
                        } else {
                            values.get(&label.to_bits()).copied().unwrap_or(0.0)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::FloodFillBBoxSize { labels } => {
                let input = self.eval_gray(labels)?;
                let regions = region_stats(&input);
                let values: HashMap<u64, f64> = regions
                    .iter()
                    .map(|region| {
                        let bw = (region.max_x - region.min_x + 1) as f64 / w as f64;
                        let bh = (region.max_y - region.min_y + 1) as f64 / h as f64;
                        (region.key, bw.max(bh))
                    })
                    .collect();
                let data = input
                    .data
                    .iter()
                    .map(|label| {
                        if *label == 0.0 {
                            0.0
                        } else {
                            values.get(&label.to_bits()).copied().unwrap_or(0.0)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::FloodFillGradient {
                labels,
                angle_deg,
                angle_variation,
                seed,
            } => {
                let input = self.eval_gray(labels)?;
                let regions = region_stats(&input);
                let values: HashMap<u64, RegionStats> =
                    regions.into_iter().map(|r| (r.key, r)).collect();
                let data = (0..w * h)
                    .map(|i| {
                        let label = input.data[i];
                        if label == 0.0 {
                            return 0.0;
                        }
                        let Some(region) = values.get(&label.to_bits()) else {
                            return 0.0;
                        };
                        let random = hash2d(region.key as i64, 1, *seed);
                        let angle = (angle_deg + (random - 0.5) * angle_variation).to_radians();
                        let local_x = (i % w) as f64 - region.min_x as f64;
                        let local_y = (i / w) as f64 - region.min_y as f64;
                        let bw = (region.max_x - region.min_x + 1).max(1) as f64;
                        let bh = (region.max_y - region.min_y + 1).max(1) as f64;
                        let x = local_x / bw - 0.5;
                        let y = local_y / bh - 0.5;
                        (0.5 + (x * angle.cos() + y * angle.sin()) / std::f64::consts::SQRT_2)
                            .clamp(0.0, 1.0)
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::DistanceField {
                src,
                threshold,
                wrap,
            } => {
                let input = self.eval_gray(src)?;
                signed_distance_field(&input, *threshold, *wrap)
            }
            GrayNode::BevelSmooth {
                src,
                threshold,
                distance,
                direction,
                smoothness,
                wrap,
            } => {
                let input = self.eval_gray(src)?;
                bevel_smooth(&input, *threshold, *distance, direction, *smoothness, *wrap)
            }
            GrayNode::ChannelOfRgb { src, channel } => {
                let b = self.eval_rgb(src)?;
                let data = b
                    .data
                    .iter()
                    .map(|p| match channel {
                        0 => p.r,
                        1 => p.g,
                        _ => p.b,
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::ChannelOfRgba { src, channel } => {
                let b = self.eval_rgba(src)?;
                let data = b
                    .data
                    .iter()
                    .map(|p| match channel {
                        0 => p.r,
                        1 => p.g,
                        2 => p.b,
                        _ => p.a,
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::RgbToGray(src) => {
                let b = self.eval_rgb(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b.data.iter().map(|p| p.luminance()).collect(),
                }
            }
            GrayNode::RgbaToGray(src) => {
                let b = self.eval_rgba(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b.data.iter().map(|p| p.luminance()).collect(),
                }
            }
            GrayNode::Unary { op, src } => {
                let b = self.eval_gray(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b.data.iter().map(|&x| apply_unary(*op, x)).collect(),
                }
            }
            GrayNode::Binary { op, left, right } => {
                let l = self.eval_gray(left)?;
                let r = self.eval_gray(right)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: l
                        .data
                        .iter()
                        .zip(r.data.iter())
                        .map(|(&a, &b)| apply_binary(*op, a, b))
                        .collect(),
                }
            }
            GrayNode::Clamp { src, min, max } => {
                let b = self.eval_gray(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b.data.iter().map(|&v| v.clamp(*min, *max)).collect(),
                }
            }
            GrayNode::Levels {
                src,
                in_min,
                in_max,
                gamma,
                out_min,
                out_max,
            } => {
                let b = self.eval_gray(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|&v| apply_levels(v, *in_min, *in_max, *gamma, *out_min, *out_max))
                        .collect(),
                }
            }
            GrayNode::Smoothstep { src, edge0, edge1 } => {
                let b = self.eval_gray(src)?;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|&v| smoothstep(*edge0, *edge1, v))
                        .collect(),
                }
            }
            GrayNode::HistogramScan {
                src,
                position,
                contrast,
            } => {
                let b = self.eval_gray(src)?;
                let c = contrast.clamp(0.0, 0.9999);
                let half = (1.0 - c) * 0.5;
                let low = position - half;
                let high = position + half;
                GrayBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|&v| {
                            if (high - low).abs() < 1e-6 {
                                if v >= *position { 1.0 } else { 0.0 }
                            } else {
                                ((v - low) / (high - low)).clamp(0.0, 1.0)
                            }
                        })
                        .collect(),
                }
            }
            GrayNode::HistogramScanNonUniform {
                src,
                position_map,
                contrast_map,
                position,
                contrast,
                position_influence,
                contrast_influence,
            } => {
                let input = self.eval_gray(src)?;
                let positions = self.eval_gray(position_map)?;
                let contrasts = self.eval_gray(contrast_map)?;
                let data = (0..w * h)
                    .map(|i| {
                        let p = (position + (positions.data[i] - 0.5) * position_influence)
                            .clamp(0.0, 1.0);
                        let c = (contrast + (contrasts.data[i] - 0.5) * contrast_influence)
                            .clamp(0.0, 1.0);
                        let half = (1.0 - c) * 0.5;
                        let low = p - half;
                        let high = p + half;
                        if high - low < 1e-6 {
                            if input.data[i] >= p { 1.0 } else { 0.0 }
                        } else {
                            ((input.data[i] - low) / (high - low)).clamp(0.0, 1.0)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::ColorToMask {
                src,
                target,
                threshold,
                fade,
            } => {
                let input = self.eval_rgb(src)?;
                let targets = self.eval_rgb(target)?;
                let data = (0..w * h)
                    .map(|i| {
                        let a = input.data[i];
                        let b = targets.data[i];
                        let distance =
                            ((a.r - b.r).powi(2) + (a.g - b.g).powi(2) + (a.b - b.b).powi(2))
                                .sqrt();
                        if *fade <= 1e-9 {
                            if distance <= *threshold { 1.0 } else { 0.0 }
                        } else {
                            1.0 - smoothstep(*threshold, *threshold + *fade, distance)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::AutoLevels { src } => {
                let b = self.eval_gray(src)?;
                let min = b.data.iter().copied().fold(f64::INFINITY, f64::min);
                let max = b.data.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let range = max - min;
                let data = if range <= f64::EPSILON {
                    b.data.clone()
                } else {
                    b.data.iter().map(|v| (v - min) / range).collect()
                };
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Contrast { src, factor, pivot } => {
                let b = self.eval_gray(src)?;
                let data = b
                    .data
                    .iter()
                    .map(|v| ((v - pivot) * factor + pivot).clamp(0.0, 1.0))
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Quantize { src, levels } => {
                let b = self.eval_gray(src)?;
                let steps = levels.saturating_sub(1).max(1) as f64;
                let data = b
                    .data
                    .iter()
                    .map(|v| (v.clamp(0.0, 1.0) * steps).round() / steps)
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Threshold {
                src,
                threshold,
                mode,
            } => {
                let b = self.eval_gray(src)?;
                let data = b
                    .data
                    .iter()
                    .map(|v| {
                        let selected = match mode.as_str() {
                            "greater" | ">" => v > threshold,
                            "lower" | "<" => v < threshold,
                            "lowerOrEqual" | "<=" => v <= threshold,
                            _ => v >= threshold,
                        };
                        if selected { 1.0 } else { 0.0 }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::HistogramRange {
                src,
                range,
                position,
            } => {
                let b = self.eval_gray(src)?;
                let width = range.clamp(0.0, 1.0);
                let data = b
                    .data
                    .iter()
                    .map(|v| (position + (v - 0.5) * width).clamp(0.0, 1.0))
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::HistogramShift { src, shift } => {
                let b = self.eval_gray(src)?;
                let data = b.data.iter().map(|v| (v + shift).rem_euclid(1.0)).collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::HistogramSelect {
                src,
                position,
                range,
                contrast,
            } => {
                let b = self.eval_gray(src)?;
                let half_range = range.clamp(0.0, 1.0) * 0.5;
                let feather = (1.0 - contrast.clamp(0.0, 1.0)) * 0.25;
                let data = b
                    .data
                    .iter()
                    .map(|v| {
                        let distance = (v - position).abs();
                        if feather <= f64::EPSILON {
                            if distance <= half_range { 1.0 } else { 0.0 }
                        } else {
                            1.0 - smoothstep(half_range, half_range + feather, distance)
                        }
                    })
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Blend {
                base,
                top,
                mask,
                mode,
            } => {
                let b = self.eval_gray(base)?;
                let t = self.eval_gray(top)?;
                let m = self.eval_gray(mask)?;
                let data = (0..w * h)
                    .map(|i| apply_blend(*mode, b.data[i], t.data[i], m.data[i]))
                    .collect();
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::Blur { src, radius } => {
                let b = self.eval_gray(src)?;
                blur_gray(&b, *radius)
            }
            GrayNode::DirectionalBlur {
                src,
                angle_deg,
                distance,
            } => {
                let b = self.eval_gray(src)?;
                directional_blur_gray(&b, *angle_deg, *distance)
            }
            GrayNode::Warp {
                src,
                intensity_map,
                strength,
            } => {
                let s = self.eval_gray(src)?;
                let imap = self.eval_gray(intensity_map)?;
                warp_gray(&s, &imap, *strength)
            }
            GrayNode::DirectionalWarp {
                src,
                intensity_map,
                angle_deg,
                strength,
            } => {
                let s = self.eval_gray(src)?;
                let imap = self.eval_gray(intensity_map)?;
                directional_warp_gray(&s, &imap, *angle_deg, *strength)
            }
            GrayNode::VectorWarp {
                src,
                vector_map,
                strength,
            } => {
                let source = self.eval_gray(src)?;
                let vectors = self.eval_rgb(vector_map)?;
                vector_warp_gray(&source, &vectors, *strength)
            }
            GrayNode::SlopeBlur {
                src,
                slope_map,
                samples,
                intensity,
                mode,
            } => {
                let s = self.eval_gray(src)?;
                let slope = self.eval_gray(slope_map)?;
                slope_blur_gray(&s, &slope, *samples, *intensity, *mode)
            }
            GrayNode::Transform2D {
                src,
                scale_x,
                scale_y,
                offset_x,
                offset_y,
                rotation_deg,
            } => {
                let s = self.eval_gray(src)?;
                let rad = rotation_deg.to_radians();
                let (sin_r, cos_r) = rad.sin_cos();
                let sx = if scale_x.abs() < 1e-6 { 1.0 } else { *scale_x };
                let sy = if scale_y.abs() < 1e-6 { 1.0 } else { *scale_y };
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64 - 0.5;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64 - 0.5;
                        let ru = (u * cos_r + v * sin_r) * sx + 0.5 - offset_x;
                        let rv = (-u * sin_r + v * cos_r) * sy + 0.5 - offset_y;
                        data.push(s.sample_bilinear(ru, rv));
                    }
                }
                GrayBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            GrayNode::AoFromHeight {
                height,
                radius,
                intensity,
            } => {
                let hb = self.eval_gray(height)?;
                ao_from_height(&hb, *radius, *intensity)
            }
            GrayNode::Curvature { height, intensity } => {
                let hb = self.eval_gray(height)?;
                curvature_from_height(&hb, *intensity)
            }
            GrayNode::EdgeDetect { src, threshold } => {
                let sb = self.eval_gray(src)?;
                edge_detect_gray(&sb, *threshold)
            }
            GrayNode::Sharpen { src, amount } => {
                let sb = self.eval_gray(src)?;
                sharpen_gray(&sb, *amount)
            }
        };

        let arc = Arc::new(buf);
        self.gray_cache.insert(key, arc.clone());
        Ok(arc)
    }

    pub fn eval_rgb(&mut self, node: &RgbTex) -> Result<Arc<RgbaBuffer>, TexforgeError> {
        let key = Arc::as_ptr(node) as usize;
        if let Some(cached) = self.rgb_cache.get(&key) {
            return Ok(cached.clone());
        }
        let w = self.width;
        let h = self.height;
        let buf = match node.as_ref() {
            RgbNode::Uniform(px) => RgbaBuffer {
                width: w,
                height: h,
                data: vec![PixelValue::rgb(px.r, px.g, px.b); w * h],
            },
            RgbNode::FloodFillRandomColor { labels, seed } => {
                let labels = self.eval_gray(labels)?;
                let colors: HashMap<u64, PixelValue> = region_stats(&labels)
                    .iter()
                    .map(|region| {
                        let x = region.key as i64;
                        (
                            region.key,
                            PixelValue::rgb(
                                hash2d(x, 0, *seed),
                                hash2d(x, 1, seed.wrapping_add(7919)),
                                hash2d(x, 2, seed.wrapping_add(104729)),
                            ),
                        )
                    })
                    .collect();
                let data = labels
                    .data
                    .iter()
                    .map(|label| {
                        if *label == 0.0 {
                            PixelValue::rgb(0.0, 0.0, 0.0)
                        } else {
                            colors
                                .get(&label.to_bits())
                                .copied()
                                .unwrap_or(PixelValue::rgb(0.0, 0.0, 0.0))
                        }
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::FromGray(src) => {
                let g = self.eval_gray(src)?;
                RgbaBuffer {
                    width: w,
                    height: h,
                    data: g.data.iter().map(|&v| PixelValue::gray(v)).collect(),
                }
            }
            RgbNode::Combine { r, g, b } => {
                let rb = self.eval_gray(r)?;
                let gb = self.eval_gray(g)?;
                let bb = self.eval_gray(b)?;
                let data = (0..w * h)
                    .map(|i| PixelValue::rgb(rb.data[i], gb.data[i], bb.data[i]))
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::FromRgba(src) => {
                let b = self.eval_rgba(src)?;
                RgbaBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|p| PixelValue::rgb(p.r, p.g, p.b))
                        .collect(),
                }
            }
            RgbNode::Shader(shader) => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        let p = shader.eval(u, v)?;
                        data.push(PixelValue::rgb(p.r, p.g, p.b));
                    }
                }
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::Unary { op, src } => {
                let b = self.eval_rgb(src)?;
                RgbaBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|p| {
                            PixelValue::rgb(
                                apply_unary(*op, p.r),
                                apply_unary(*op, p.g),
                                apply_unary(*op, p.b),
                            )
                        })
                        .collect(),
                }
            }
            RgbNode::Binary { op, left, right } => {
                let l = self.eval_rgb(left)?;
                let r = self.eval_rgb(right)?;
                let data = l
                    .data
                    .iter()
                    .zip(r.data.iter())
                    .map(|(a, b)| {
                        PixelValue::rgb(
                            apply_binary(*op, a.r, b.r),
                            apply_binary(*op, a.g, b.g),
                            apply_binary(*op, a.b, b.b),
                        )
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::Levels {
                src,
                in_min,
                in_max,
                gamma,
                out_min,
                out_max,
            } => {
                let b = self.eval_rgb(src)?;
                RgbaBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|p| {
                            PixelValue::rgb(
                                apply_levels(p.r, *in_min, *in_max, *gamma, *out_min, *out_max),
                                apply_levels(p.g, *in_min, *in_max, *gamma, *out_min, *out_max),
                                apply_levels(p.b, *in_min, *in_max, *gamma, *out_min, *out_max),
                            )
                        })
                        .collect(),
                }
            }
            RgbNode::ChannelMixer {
                src,
                red,
                green,
                blue,
                monochrome,
            } => {
                let input = self.eval_rgb(src)?;
                let data = input
                    .data
                    .iter()
                    .map(|p| {
                        let mixed_r = p.r * red[0] + p.g * red[1] + p.b * red[2];
                        if *monochrome {
                            PixelValue::rgb(mixed_r, mixed_r, mixed_r)
                        } else {
                            PixelValue::rgb(
                                mixed_r,
                                p.r * green[0] + p.g * green[1] + p.b * green[2],
                                p.r * blue[0] + p.g * blue[1] + p.b * blue[2],
                            )
                        }
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::QuantizeColor {
                src,
                red_steps,
                green_steps,
                blue_steps,
            } => {
                let input = self.eval_rgb(src)?;
                let quantize = |value: f64, steps: usize| {
                    let steps = steps.max(2) as f64;
                    (value.clamp(0.0, 1.0) * (steps - 1.0)).round() / (steps - 1.0)
                };
                let data = input
                    .data
                    .iter()
                    .map(|p| {
                        PixelValue::rgb(
                            quantize(p.r, *red_steps),
                            quantize(p.g, *green_steps),
                            quantize(p.b, *blue_steps),
                        )
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::Blend {
                base,
                top,
                mask,
                mode,
            } => {
                let b = self.eval_rgb(base)?;
                let t = self.eval_rgb(top)?;
                let m = self.eval_gray(mask)?;
                let data = (0..w * h)
                    .map(|i| {
                        let bp = b.data[i];
                        let tp = t.data[i];
                        let mv = m.data[i];
                        PixelValue::rgb(
                            apply_blend(*mode, bp.r, tp.r, mv),
                            apply_blend(*mode, bp.g, tp.g, mv),
                            apply_blend(*mode, bp.b, tp.b, mv),
                        )
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbNode::Blur { src, radius } => {
                let b = self.eval_rgb(src)?;
                blur_rgba(&b, *radius, false)
            }
            RgbNode::DirectionalBlur {
                src,
                angle_deg,
                distance,
            } => {
                let b = self.eval_rgb(src)?;
                directional_blur_rgba(&b, *angle_deg, *distance, false)
            }
            RgbNode::Warp {
                src,
                intensity_map,
                strength,
            } => {
                let s = self.eval_rgb(src)?;
                let imap = self.eval_gray(intensity_map)?;
                warp_rgba(&s, &imap, *strength)
            }
            RgbNode::DirectionalWarp {
                src,
                intensity_map,
                angle_deg,
                strength,
            } => {
                let s = self.eval_rgb(src)?;
                let imap = self.eval_gray(intensity_map)?;
                directional_warp_rgba(&s, &imap, *angle_deg, *strength)
            }
            RgbNode::VectorWarp {
                src,
                vector_map,
                strength,
            } => {
                let source = self.eval_rgb(src)?;
                let vectors = self.eval_rgb(vector_map)?;
                vector_warp_rgba(&source, &vectors, *strength)
            }
            RgbNode::SlopeBlur {
                src,
                slope_map,
                samples,
                intensity,
                mode,
            } => {
                let s = self.eval_rgb(src)?;
                let slope = self.eval_gray(slope_map)?;
                slope_blur_rgba(&s, &slope, *samples, *intensity, *mode)
            }
            RgbNode::Transform2D {
                src,
                scale_x,
                scale_y,
                offset_x,
                offset_y,
                rotation_deg,
            } => {
                let s = self.eval_rgb(src)?;
                transform2d_rgba(&s, *scale_x, *scale_y, *offset_x, *offset_y, *rotation_deg)
            }
            RgbNode::NormalFromHeight { height, strength } => {
                let hb = self.eval_gray(height)?;
                normal_from_height(&hb, *strength)
            }
            RgbNode::Sharpen { src, amount } => {
                let sb = self.eval_rgb(src)?;
                sharpen_rgba(&sb, *amount)
            }
            RgbNode::Hsl {
                src,
                hue_shift,
                saturation,
                lightness,
            } => {
                let sb = self.eval_rgb(src)?;
                hsl_rgba(&sb, *hue_shift, *saturation, *lightness, false)
            }
        };

        let arc = Arc::new(buf);
        self.rgb_cache.insert(key, arc.clone());
        Ok(arc)
    }

    pub fn eval_rgba(&mut self, node: &RgbaTex) -> Result<Arc<RgbaBuffer>, TexforgeError> {
        let key = Arc::as_ptr(node) as usize;
        if let Some(cached) = self.rgba_cache.get(&key) {
            return Ok(cached.clone());
        }
        let w = self.width;
        let h = self.height;
        let buf = match node.as_ref() {
            RgbaNode::Uniform(px) => RgbaBuffer {
                width: w,
                height: h,
                data: vec![*px; w * h],
            },
            RgbaNode::FromGray { src, alpha } => {
                let g = self.eval_gray(src)?;
                let a = self.eval_gray(alpha)?;
                let data = g
                    .data
                    .iter()
                    .zip(a.data.iter())
                    .map(|(&v, &av)| PixelValue::new(v, v, v, av))
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::FromRgb { src, alpha } => {
                let c = self.eval_rgb(src)?;
                let a = self.eval_gray(alpha)?;
                let data = c
                    .data
                    .iter()
                    .zip(a.data.iter())
                    .map(|(p, &av)| PixelValue::new(p.r, p.g, p.b, av))
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::Combine { r, g, b, a } => {
                let rb = self.eval_gray(r)?;
                let gb = self.eval_gray(g)?;
                let bb = self.eval_gray(b)?;
                let ab = self.eval_gray(a)?;
                let data = (0..w * h)
                    .map(|i| PixelValue::new(rb.data[i], gb.data[i], bb.data[i], ab.data[i]))
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::Shader(shader) => {
                let mut data = Vec::with_capacity(w * h);
                for y in 0..h {
                    let v = (y as f64 + 0.5) / h as f64;
                    for x in 0..w {
                        let u = (x as f64 + 0.5) / w as f64;
                        data.push(shader.eval(u, v)?);
                    }
                }
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::GradientMap { src, stops } => {
                let g = self.eval_gray(src)?;
                let mut sorted = stops.clone();
                sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                let data = g
                    .data
                    .iter()
                    .map(|&v| sample_gradient(&sorted, v))
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::Unary { op, src } => {
                let b = self.eval_rgba(src)?;
                RgbaBuffer {
                    width: w,
                    height: h,
                    data: b
                        .data
                        .iter()
                        .map(|p| {
                            PixelValue::new(
                                apply_unary(*op, p.r),
                                apply_unary(*op, p.g),
                                apply_unary(*op, p.b),
                                p.a,
                            )
                        })
                        .collect(),
                }
            }
            RgbaNode::Binary { op, left, right } => {
                let l = self.eval_rgba(left)?;
                let r = self.eval_rgba(right)?;
                let data = l
                    .data
                    .iter()
                    .zip(r.data.iter())
                    .map(|(a, b)| {
                        PixelValue::new(
                            apply_binary(*op, a.r, b.r),
                            apply_binary(*op, a.g, b.g),
                            apply_binary(*op, a.b, b.b),
                            apply_binary(*op, a.a, b.a),
                        )
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::Blend {
                base,
                top,
                mask,
                mode,
            } => {
                let b = self.eval_rgba(base)?;
                let t = self.eval_rgba(top)?;
                let m = self.eval_gray(mask)?;
                let data = (0..w * h)
                    .map(|i| {
                        let bp = b.data[i];
                        let tp = t.data[i];
                        let mv = (m.data[i] * tp.a).clamp(0.0, 1.0);
                        PixelValue::new(
                            apply_blend(*mode, bp.r, tp.r, mv),
                            apply_blend(*mode, bp.g, tp.g, mv),
                            apply_blend(*mode, bp.b, tp.b, mv),
                            (bp.a + tp.a * m.data[i] * (1.0 - bp.a)).clamp(0.0, 1.0),
                        )
                    })
                    .collect();
                RgbaBuffer {
                    width: w,
                    height: h,
                    data,
                }
            }
            RgbaNode::Blur { src, radius } => {
                let b = self.eval_rgba(src)?;
                blur_rgba(&b, *radius, true)
            }
            RgbaNode::DirectionalBlur {
                src,
                angle_deg,
                distance,
            } => {
                let b = self.eval_rgba(src)?;
                directional_blur_rgba(&b, *angle_deg, *distance, true)
            }
            RgbaNode::Warp {
                src,
                intensity_map,
                strength,
            } => {
                let s = self.eval_rgba(src)?;
                let imap = self.eval_gray(intensity_map)?;
                warp_rgba(&s, &imap, *strength)
            }
            RgbaNode::DirectionalWarp {
                src,
                intensity_map,
                angle_deg,
                strength,
            } => {
                let s = self.eval_rgba(src)?;
                let imap = self.eval_gray(intensity_map)?;
                directional_warp_rgba(&s, &imap, *angle_deg, *strength)
            }
            RgbaNode::VectorWarp {
                src,
                vector_map,
                strength,
            } => {
                let source = self.eval_rgba(src)?;
                let vectors = self.eval_rgb(vector_map)?;
                vector_warp_rgba(&source, &vectors, *strength)
            }
            RgbaNode::Transform2D {
                src,
                scale_x,
                scale_y,
                offset_x,
                offset_y,
                rotation_deg,
            } => {
                let s = self.eval_rgba(src)?;
                transform2d_rgba(&s, *scale_x, *scale_y, *offset_x, *offset_y, *rotation_deg)
            }
            RgbaNode::Hsl {
                src,
                hue_shift,
                saturation,
                lightness,
            } => {
                let sb = self.eval_rgba(src)?;
                hsl_rgba(&sb, *hue_shift, *saturation, *lightness, true)
            }
        };

        let arc = Arc::new(buf);
        self.rgba_cache.insert(key, arc.clone());
        Ok(arc)
    }
}

// ---- Math & Procedural Implementations ----

fn apply_unary(op: TexUnaryOp, x: f64) -> f64 {
    match op {
        TexUnaryOp::Neg => -x,
        TexUnaryOp::Invert => 1.0 - x,
        TexUnaryOp::Abs => x.abs(),
        TexUnaryOp::Sin => x.sin(),
        TexUnaryOp::Cos => x.cos(),
        TexUnaryOp::Sqrt => x.max(0.0).sqrt(),
        TexUnaryOp::Floor => x.floor(),
        TexUnaryOp::Ceil => x.ceil(),
        TexUnaryOp::Fract => x.rem_euclid(1.0),
    }
}

fn apply_binary(op: TexBinaryOp, a: f64, b: f64) -> f64 {
    match op {
        TexBinaryOp::Add => a + b,
        TexBinaryOp::Sub => a - b,
        TexBinaryOp::Mul => a * b,
        TexBinaryOp::Div => {
            if b.abs() < 1e-9 {
                0.0
            } else {
                a / b
            }
        }
        TexBinaryOp::Mod => {
            if b.abs() < 1e-9 {
                0.0
            } else {
                a.rem_euclid(b)
            }
        }
        TexBinaryOp::Min => a.min(b),
        TexBinaryOp::Max => a.max(b),
        TexBinaryOp::Pow => a.max(0.0).powf(b),
    }
}

fn apply_levels(v: f64, in_min: f64, in_max: f64, gamma: f64, out_min: f64, out_max: f64) -> f64 {
    let span = (in_max - in_min).max(1e-6);
    let t = ((v - in_min) / span).clamp(0.0, 1.0);
    let g = if gamma > 1e-6 { t.powf(1.0 / gamma) } else { t };
    out_min + (out_max - out_min) * g
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn apply_blend(mode: BlendMode, base: f64, top: f64, mask: f64) -> f64 {
    let m = mask.clamp(0.0, 1.0);
    let blended = match mode {
        BlendMode::Normal => top,
        BlendMode::Add => base + top,
        BlendMode::Subtract => base - top,
        BlendMode::LinearBurn => base + top - 1.0,
        BlendMode::Multiply => base * top,
        BlendMode::Screen => 1.0 - (1.0 - base) * (1.0 - top),
        BlendMode::Overlay => {
            if base < 0.5 {
                2.0 * base * top
            } else {
                1.0 - 2.0 * (1.0 - base) * (1.0 - top)
            }
        }
        BlendMode::Difference => (base - top).abs(),
        BlendMode::ColorBurn => {
            if top <= 1e-6 {
                0.0
            } else {
                1.0 - (1.0 - base) / top
            }
        }
        BlendMode::ColorDodge => {
            if top >= 1.0 - 1e-6 {
                1.0
            } else {
                base / (1.0 - top)
            }
        }
        BlendMode::Min => base.min(top),
        BlendMode::Max => base.max(top),
        BlendMode::Divide => {
            if top.abs() < 1e-6 {
                1.0
            } else {
                base / top
            }
        }
        BlendMode::SoftLight => {
            if top <= 0.5 {
                base - (1.0 - 2.0 * top) * base * (1.0 - base)
            } else {
                let d = if base <= 0.25 {
                    ((16.0 * base - 12.0) * base + 4.0) * base
                } else {
                    base.sqrt()
                };
                base + (2.0 * top - 1.0) * (d - base)
            }
        }
        BlendMode::HardLight => {
            if top <= 0.5 {
                2.0 * base * top
            } else {
                1.0 - 2.0 * (1.0 - base) * (1.0 - top)
            }
        }
        BlendMode::LinearLight => base + 2.0 * top - 1.0,
        BlendMode::VividLight => {
            if top <= 0.5 {
                if top <= 1e-6 {
                    0.0
                } else {
                    1.0 - (1.0 - base) / (2.0 * top)
                }
            } else if top >= 1.0 - 1e-6 {
                1.0
            } else {
                base / (2.0 * (1.0 - top))
            }
        }
        BlendMode::PinLight => {
            if top < 0.5 {
                base.min(2.0 * top)
            } else {
                base.max(2.0 * (top - 0.5))
            }
        }
        BlendMode::HardMix => {
            if base + top >= 1.0 {
                1.0
            } else {
                0.0
            }
        }
        BlendMode::Exclusion => base + top - 2.0 * base * top,
    };
    base + (blended - base) * m
}

fn sample_gradient(stops: &[(f64, PixelValue)], v: f64) -> PixelValue {
    if stops.is_empty() {
        return PixelValue::gray(v);
    }
    let t = v.clamp(0.0, 1.0);
    if t <= stops[0].0 {
        return stops[0].1;
    }
    for win in stops.windows(2) {
        let (p0, c0) = win[0];
        let (p1, c1) = win[1];
        if t <= p1 {
            let local = ((t - p0) / (p1 - p0).max(1e-6)).clamp(0.0, 1.0);
            return c0.lerp(c1, local);
        }
    }
    stops.last().unwrap().1
}

fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

fn hash2d(x: i64, y: i64, seed: u32) -> f64 {
    let hx = (x as u32).wrapping_mul(374_761_393);
    let hy = (y as u32).wrapping_mul(668_265_263);
    let h = hash_u32(hx ^ hy ^ seed.wrapping_mul(2_246_822_519));
    (h as f64) / (u32::MAX as f64)
}

fn hash2d_vec(x: i64, y: i64, seed: u32) -> (f64, f64) {
    let h = hash_u32(
        (x as u32).wrapping_mul(1_597_334_677)
            ^ (y as u32).wrapping_mul(3_812_015_801)
            ^ seed.wrapping_mul(2_654_435_761),
    );
    let angle = ((h as f64) / (u32::MAX as f64)) * std::f64::consts::TAU;
    (angle.cos(), angle.sin())
}

fn fade(t: f64) -> f64 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

fn perlin_periodic(u: f64, v: f64, period: i64, seed: u32) -> f64 {
    let p = period.max(1);
    let x = u * p as f64;
    let y = v * p as f64;
    let xi = x.floor() as i64;
    let yi = y.floor() as i64;
    let xf = x - xi as f64;
    let yf = y - yi as f64;

    let x0 = xi.rem_euclid(p);
    let y0 = yi.rem_euclid(p);
    let x1 = (x0 + 1).rem_euclid(p);
    let y1 = (y0 + 1).rem_euclid(p);

    let g00 = hash2d_vec(x0, y0, seed);
    let g10 = hash2d_vec(x1, y0, seed);
    let g01 = hash2d_vec(x0, y1, seed);
    let g11 = hash2d_vec(x1, y1, seed);

    let d00 = g00.0 * xf + g00.1 * yf;
    let d10 = g10.0 * (xf - 1.0) + g10.1 * yf;
    let d01 = g01.0 * xf + g01.1 * (yf - 1.0);
    let d11 = g11.0 * (xf - 1.0) + g11.1 * (yf - 1.0);

    let fx = fade(xf);
    let fy = fade(yf);
    let nx0 = d00 + (d10 - d00) * fx;
    let nx1 = d01 + (d11 - d01) * fx;
    let val = nx0 + (nx1 - nx0) * fy;
    (val * std::f64::consts::FRAC_1_SQRT_2 + 0.5).clamp(0.0, 1.0)
}

fn fbm_periodic(
    u: f64,
    v: f64,
    scale: f64,
    octaves: u32,
    persistence: f64,
    lacunarity: f64,
    seed: u32,
) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut freq = scale.max(1.0);
    for oct in 0..octaves.max(1) {
        let period = freq.round().max(1.0) as i64;
        sum += perlin_periodic(u, v, period, seed.wrapping_add(oct * 1013)) * amp;
        norm += amp;
        amp *= persistence;
        freq *= lacunarity;
    }
    (sum / norm).clamp(0.0, 1.0)
}

fn voronoi_periodic(u: f64, v: f64, scale: f64, jitter: f64, mode: VoronoiMode, seed: u32) -> f64 {
    let period = scale.round().max(1.0) as i64;
    let x = u * period as f64;
    let y = v * period as f64;
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let fx = x - ix as f64;
    let fy = y - iy as f64;

    let mut d1 = f64::MAX;
    let mut d2 = f64::MAX;
    let mut cell_id = 0.0;

    for dy in -1..=1 {
        for dx in -1..=1 {
            let cx = (ix + dx).rem_euclid(period);
            let cy = (iy + dy).rem_euclid(period);
            let rx = hash2d(cx, cy, seed);
            let ry = hash2d(cx, cy, seed.wrapping_add(7919));
            let px = dx as f64 + 0.5 + (rx - 0.5) * jitter;
            let py = dy as f64 + 0.5 + (ry - 0.5) * jitter;
            let dist = ((px - fx).powi(2) + (py - fy).powi(2)).sqrt();
            if dist < d1 {
                d2 = d1;
                d1 = dist;
                cell_id = hash2d(cx, cy, seed.wrapping_add(31337));
            } else if dist < d2 {
                d2 = dist;
            }
        }
    }

    match mode {
        VoronoiMode::F1 => d1.clamp(0.0, 1.0),
        VoronoiMode::F2 => (d2 * std::f64::consts::FRAC_1_SQRT_2).clamp(0.0, 1.0),
        VoronoiMode::Edge => (d2 - d1).clamp(0.0, 1.0),
        VoronoiMode::Cell => cell_id,
    }
}

fn brick_pattern(
    u: f64,
    v: f64,
    cols: f64,
    rows: f64,
    mortar_x: f64,
    mortar_y: f64,
    bevel: f64,
    offset: f64,
    seed: u32,
) -> f64 {
    let cols_i = cols.round().max(1.0) as i64;
    let rows_i = rows.round().max(1.0) as i64;
    let y = v * rows_i as f64;
    let row = y.floor() as i64;
    let fy = y - row as f64;

    let row_shift = if row.rem_euclid(2) == 1 { offset } else { 0.0 };
    let x = u * cols_i as f64 + row_shift;
    let col = x.floor() as i64;
    let fx = x - col as f64;

    let mx = mortar_x.clamp(0.0, 0.45);
    let my = mortar_y.clamp(0.0, 0.45);
    let dx = (fx.min(1.0 - fx) - mx * 0.5).max(0.0);
    let dy = (fy.min(1.0 - fy) - my * 0.5).max(0.0);
    if dx <= 0.0 || dy <= 0.0 {
        return 0.0;
    }

    let edge_dist = dx.min(dy);
    let bev = bevel.max(1e-4);
    let mask = (edge_dist / bev).clamp(0.0, 1.0);
    let brick_var = 0.75 + 0.25 * hash2d(col.rem_euclid(cols_i), row.rem_euclid(rows_i), seed);
    (mask * brick_var).clamp(0.0, 1.0)
}

fn gaussian_weights(radius: f64) -> (isize, Vec<f64>) {
    let r = radius.max(0.0).ceil() as isize;
    if r == 0 {
        return (0, vec![1.0]);
    }
    let sigma = (radius / 2.0).max(0.5);
    let mut weights = Vec::with_capacity((2 * r + 1) as usize);
    let mut sum = 0.0;
    for i in -r..=r {
        let w = (-((i * i) as f64) / (2.0 * sigma * sigma)).exp();
        weights.push(w);
        sum += w;
    }
    for w in &mut weights {
        *w /= sum;
    }
    (r, weights)
}

fn blur_gray(buf: &GrayBuffer, radius: f64) -> GrayBuffer {
    if radius <= 0.05 {
        return buf.clone();
    }
    let (r, weights) = gaussian_weights(radius);
    let w = buf.width;
    let h = buf.height;
    let mut horiz = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (k, &wt) in weights.iter().enumerate() {
                let dx = k as isize - r;
                acc += buf.at(x as isize + dx, y as isize) * wt;
            }
            horiz[y * w + x] = acc;
        }
    }
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0;
            for (k, &wt) in weights.iter().enumerate() {
                let dy = k as isize - r;
                let iy = (y as isize + dy).rem_euclid(h as isize) as usize;
                acc += horiz[iy * w + x] * wt;
            }
            out[y * w + x] = acc;
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data: out,
    }
}

fn blur_rgba(buf: &RgbaBuffer, radius: f64, preserve_alpha: bool) -> RgbaBuffer {
    if radius <= 0.05 {
        return buf.clone();
    }
    let (r, weights) = gaussian_weights(radius);
    let w = buf.width;
    let h = buf.height;
    let mut horiz = vec![PixelValue::gray(0.0); w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut sr, mut sg, mut sb, mut sa) = (0.0, 0.0, 0.0, 0.0);
            for (k, &wt) in weights.iter().enumerate() {
                let dx = k as isize - r;
                let p = buf.at(x as isize + dx, y as isize);
                sr += p.r * wt;
                sg += p.g * wt;
                sb += p.b * wt;
                if preserve_alpha {
                    sa += p.a * wt;
                }
            }
            horiz[y * w + x] = PixelValue::new(sr, sg, sb, if preserve_alpha { sa } else { 1.0 });
        }
    }
    let mut out = vec![PixelValue::gray(0.0); w * h];
    for y in 0..h {
        for x in 0..w {
            let (mut sr, mut sg, mut sb, mut sa) = (0.0, 0.0, 0.0, 0.0);
            for (k, &wt) in weights.iter().enumerate() {
                let dy = k as isize - r;
                let iy = (y as isize + dy).rem_euclid(h as isize) as usize;
                let p = horiz[iy * w + x];
                sr += p.r * wt;
                sg += p.g * wt;
                sb += p.b * wt;
                if preserve_alpha {
                    sa += p.a * wt;
                }
            }
            out[y * w + x] = PixelValue::new(sr, sg, sb, if preserve_alpha { sa } else { 1.0 });
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data: out,
    }
}

fn directional_blur_gray(buf: &GrayBuffer, angle_deg: f64, distance: f64) -> GrayBuffer {
    let steps = (distance.ceil() as i32).clamp(1, 64);
    let rad = angle_deg.to_radians();
    let dx = rad.cos() / buf.width as f64;
    let dy = rad.sin() / buf.height as f64;
    let mut data = Vec::with_capacity(buf.width * buf.height);
    for y in 0..buf.height {
        let v = (y as f64 + 0.5) / buf.height as f64;
        for x in 0..buf.width {
            let u = (x as f64 + 0.5) / buf.width as f64;
            let mut acc = 0.0;
            for i in -steps..=steps {
                let t = (i as f64 / steps as f64) * distance;
                acc += buf.sample_bilinear(u + dx * t, v + dy * t);
            }
            data.push(acc / (2 * steps + 1) as f64);
        }
    }
    GrayBuffer {
        width: buf.width,
        height: buf.height,
        data,
    }
}

fn directional_blur_rgba(
    buf: &RgbaBuffer,
    angle_deg: f64,
    distance: f64,
    preserve_alpha: bool,
) -> RgbaBuffer {
    let steps = (distance.ceil() as i32).clamp(1, 64);
    let rad = angle_deg.to_radians();
    let dx = rad.cos() / buf.width as f64;
    let dy = rad.sin() / buf.height as f64;
    let count = (2 * steps + 1) as f64;
    let mut data = Vec::with_capacity(buf.width * buf.height);
    for y in 0..buf.height {
        let v = (y as f64 + 0.5) / buf.height as f64;
        for x in 0..buf.width {
            let u = (x as f64 + 0.5) / buf.width as f64;
            let (mut sr, mut sg, mut sb, mut sa) = (0.0, 0.0, 0.0, 0.0);
            for i in -steps..=steps {
                let t = (i as f64 / steps as f64) * distance;
                let p = buf.sample_bilinear(u + dx * t, v + dy * t);
                sr += p.r;
                sg += p.g;
                sb += p.b;
                sa += p.a;
            }
            data.push(PixelValue::new(
                sr / count,
                sg / count,
                sb / count,
                if preserve_alpha { sa / count } else { 1.0 },
            ));
        }
    }
    RgbaBuffer {
        width: buf.width,
        height: buf.height,
        data,
    }
}

fn warp_gray(src: &GrayBuffer, imap: &GrayBuffer, strength: f64) -> GrayBuffer {
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let gx =
                (imap.at(x as isize + 1, y as isize) - imap.at(x as isize - 1, y as isize)) * 0.5;
            let gy =
                (imap.at(x as isize, y as isize + 1) - imap.at(x as isize, y as isize - 1)) * 0.5;
            data.push(src.sample_bilinear(u + gx * strength, v + gy * strength));
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn warp_rgba(src: &RgbaBuffer, imap: &GrayBuffer, strength: f64) -> RgbaBuffer {
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let gx =
                (imap.at(x as isize + 1, y as isize) - imap.at(x as isize - 1, y as isize)) * 0.5;
            let gy =
                (imap.at(x as isize, y as isize + 1) - imap.at(x as isize, y as isize - 1)) * 0.5;
            data.push(src.sample_bilinear(u + gx * strength, v + gy * strength));
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn directional_warp_gray(
    src: &GrayBuffer,
    imap: &GrayBuffer,
    angle_deg: f64,
    strength: f64,
) -> GrayBuffer {
    let rad = angle_deg.to_radians();
    let dx = rad.cos();
    let dy = rad.sin();
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let m = imap.data[y * w + x] - 0.5;
            data.push(src.sample_bilinear(u + dx * m * strength, v + dy * m * strength));
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn directional_warp_rgba(
    src: &RgbaBuffer,
    imap: &GrayBuffer,
    angle_deg: f64,
    strength: f64,
) -> RgbaBuffer {
    let rad = angle_deg.to_radians();
    let dx = rad.cos();
    let dy = rad.sin();
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let m = imap.data[y * w + x] - 0.5;
            data.push(src.sample_bilinear(u + dx * m * strength, v + dy * m * strength));
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn vector_warp_gray(src: &GrayBuffer, vectors: &RgbaBuffer, strength: f64) -> GrayBuffer {
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let vector = vectors.data[y * w + x];
            data.push(src.sample_bilinear(
                u + (vector.r - 0.5) * strength,
                v + (vector.g - 0.5) * strength,
            ));
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn vector_warp_rgba(src: &RgbaBuffer, vectors: &RgbaBuffer, strength: f64) -> RgbaBuffer {
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64;
            let vector = vectors.data[y * w + x];
            data.push(src.sample_bilinear(
                u + (vector.r - 0.5) * strength,
                v + (vector.g - 0.5) * strength,
            ));
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn slope_blur_gray(
    src: &GrayBuffer,
    slope: &GrayBuffer,
    samples: u32,
    intensity: f64,
    mode: SlopeMode,
) -> GrayBuffer {
    let w = src.width;
    let h = src.height;
    let n = samples.clamp(1, 32);
    let step_uv = intensity / n as f64;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v0 = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u0 = (x as f64 + 0.5) / w as f64;
            let mut u = u0;
            let mut v = v0;
            let mut acc = src.sample_bilinear(u, v);
            for _ in 0..n {
                let ix = (u.rem_euclid(1.0) * w as f64) as isize;
                let iy = (v.rem_euclid(1.0) * h as f64) as isize;
                let gx = slope.at(ix + 1, iy) - slope.at(ix - 1, iy);
                let gy = slope.at(ix, iy + 1) - slope.at(ix, iy - 1);
                u += gx * step_uv;
                v += gy * step_uv;
                let s = src.sample_bilinear(u, v);
                acc = match mode {
                    SlopeMode::Blur => acc + s,
                    SlopeMode::Min => acc.min(s),
                    SlopeMode::Max => acc.max(s),
                };
            }
            if mode == SlopeMode::Blur {
                acc /= (n + 1) as f64;
            }
            data.push(acc);
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn slope_blur_rgba(
    src: &RgbaBuffer,
    slope: &GrayBuffer,
    samples: u32,
    intensity: f64,
    mode: SlopeMode,
) -> RgbaBuffer {
    let w = src.width;
    let h = src.height;
    let n = samples.clamp(1, 32);
    let step_uv = intensity / n as f64;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v0 = (y as f64 + 0.5) / h as f64;
        for x in 0..w {
            let u0 = (x as f64 + 0.5) / w as f64;
            let mut u = u0;
            let mut v = v0;
            let mut acc = src.sample_bilinear(u, v);
            for _ in 0..n {
                let ix = (u.rem_euclid(1.0) * w as f64) as isize;
                let iy = (v.rem_euclid(1.0) * h as f64) as isize;
                let gx = slope.at(ix + 1, iy) - slope.at(ix - 1, iy);
                let gy = slope.at(ix, iy + 1) - slope.at(ix, iy - 1);
                u += gx * step_uv;
                v += gy * step_uv;
                let s = src.sample_bilinear(u, v);
                acc = match mode {
                    SlopeMode::Blur => PixelValue::rgb(acc.r + s.r, acc.g + s.g, acc.b + s.b),
                    SlopeMode::Min => {
                        PixelValue::rgb(acc.r.min(s.r), acc.g.min(s.g), acc.b.min(s.b))
                    }
                    SlopeMode::Max => {
                        PixelValue::rgb(acc.r.max(s.r), acc.g.max(s.g), acc.b.max(s.b))
                    }
                };
            }
            if mode == SlopeMode::Blur {
                let d = (n + 1) as f64;
                acc = PixelValue::rgb(acc.r / d, acc.g / d, acc.b / d);
            }
            data.push(acc);
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn transform2d_rgba(
    src: &RgbaBuffer,
    scale_x: f64,
    scale_y: f64,
    offset_x: f64,
    offset_y: f64,
    rotation_deg: f64,
) -> RgbaBuffer {
    let w = src.width;
    let h = src.height;
    let rad = rotation_deg.to_radians();
    let (sin_r, cos_r) = rad.sin_cos();
    let sx = if scale_x.abs() < 1e-6 { 1.0 } else { scale_x };
    let sy = if scale_y.abs() < 1e-6 { 1.0 } else { scale_y };
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let v = (y as f64 + 0.5) / h as f64 - 0.5;
        for x in 0..w {
            let u = (x as f64 + 0.5) / w as f64 - 0.5;
            let ru = (u * cos_r + v * sin_r) * sx + 0.5 - offset_x;
            let rv = (-u * sin_r + v * cos_r) * sy + 0.5 - offset_y;
            data.push(src.sample_bilinear(ru, rv));
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn normal_from_height(height: &GrayBuffer, strength: f64) -> RgbaBuffer {
    let w = height.width;
    let h = height.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let iy = y as isize;
        for x in 0..w {
            let ix = x as isize;
            // Sobel kernel for clean tangent-space normal map
            let tl = height.at(ix - 1, iy - 1);
            let t = height.at(ix, iy - 1);
            let tr = height.at(ix + 1, iy - 1);
            let l = height.at(ix - 1, iy);
            let r = height.at(ix + 1, iy);
            let bl = height.at(ix - 1, iy + 1);
            let b = height.at(ix, iy + 1);
            let br = height.at(ix + 1, iy + 1);

            let dx = (tr + 2.0 * r + br) - (tl + 2.0 * l + bl);
            let dy = (bl + 2.0 * b + br) - (tl + 2.0 * t + tr);
            let nx = -dx * strength;
            let ny = -dy * strength;
            let nz = 1.0;
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            data.push(PixelValue::rgb(
                (nx / len) * 0.5 + 0.5,
                (ny / len) * 0.5 + 0.5,
                (nz / len) * 0.5 + 0.5,
            ));
        }
    }
    RgbaBuffer {
        width: w,
        height: h,
        data,
    }
}

fn ao_from_height(height: &GrayBuffer, radius: f64, intensity: f64) -> GrayBuffer {
    let blurred = blur_gray(height, radius.max(1.0));
    let w = height.width;
    let h = height.height;
    let data = height
        .data
        .iter()
        .zip(blurred.data.iter())
        .map(|(&cur, &avg)| {
            // Concavity / crevice occlusion where local height is lower than neighborhood average
            let occ = (avg - cur).max(0.0) * intensity * 4.0;
            (1.0 - occ).clamp(0.0, 1.0)
        })
        .collect();
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn curvature_from_height(height: &GrayBuffer, intensity: f64) -> GrayBuffer {
    let w = height.width;
    let h = height.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let iy = y as isize;
        for x in 0..w {
            let ix = x as isize;
            let c = height.at(ix, iy);
            let lap = height.at(ix - 1, iy)
                + height.at(ix + 1, iy)
                + height.at(ix, iy - 1)
                + height.at(ix, iy + 1)
                - 4.0 * c;
            // Convex peaks > 0.5, concave valleys < 0.5
            let curv = 0.5 - lap * intensity * 2.0;
            data.push(curv.clamp(0.0, 1.0));
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn edge_detect_gray(src: &GrayBuffer, threshold: f64) -> GrayBuffer {
    let w = src.width;
    let h = src.height;
    let mut data = Vec::with_capacity(w * h);
    for y in 0..h {
        let iy = y as isize;
        for x in 0..w {
            let ix = x as isize;
            let dx = src.at(ix + 1, iy) - src.at(ix - 1, iy);
            let dy = src.at(ix, iy + 1) - src.at(ix, iy - 1);
            let mag = (dx * dx + dy * dy).sqrt();
            data.push(
                if mag >= threshold {
                    1.0
                } else {
                    mag / threshold.max(1e-6)
                }
                .clamp(0.0, 1.0),
            );
        }
    }
    GrayBuffer {
        width: w,
        height: h,
        data,
    }
}

fn sharpen_gray(src: &GrayBuffer, amount: f64) -> GrayBuffer {
    let blurred = blur_gray(src, 1.5);
    let data = src
        .data
        .iter()
        .zip(blurred.data.iter())
        .map(|(&s, &b)| (s + (s - b) * amount).clamp(0.0, 1.0))
        .collect();
    GrayBuffer {
        width: src.width,
        height: src.height,
        data,
    }
}

fn sharpen_rgba(src: &RgbaBuffer, amount: f64) -> RgbaBuffer {
    let blurred = blur_rgba(src, 1.5, false);
    let data = src
        .data
        .iter()
        .zip(blurred.data.iter())
        .map(|(s, b)| {
            PixelValue::rgb(
                (s.r + (s.r - b.r) * amount).clamp(0.0, 1.0),
                (s.g + (s.g - b.g) * amount).clamp(0.0, 1.0),
                (s.b + (s.b - b.b) * amount).clamp(0.0, 1.0),
            )
        })
        .collect();
    RgbaBuffer {
        width: src.width,
        height: src.height,
        data,
    }
}

fn hsl_rgba(
    src: &RgbaBuffer,
    hue_shift: f64,
    saturation: f64,
    lightness: f64,
    preserve_alpha: bool,
) -> RgbaBuffer {
    let data = src
        .data
        .iter()
        .map(|p| {
            let (mut h, mut s, mut l) = rgb_to_hsl(p.r, p.g, p.b);
            h = (h + hue_shift).rem_euclid(1.0);
            s = (s * saturation).clamp(0.0, 1.0);
            l = (l + lightness).clamp(0.0, 1.0);
            let (r, g, b) = hsl_to_rgb(h, s, l);
            PixelValue::new(r, g, b, if preserve_alpha { p.a } else { 1.0 })
        })
        .collect();
    RgbaBuffer {
        width: src.width,
        height: src.height,
        data,
    }
}

fn rgb_to_hsl(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, s, l)
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    if s <= 1e-6 {
        return (l, l, l);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let hue_to_rgb = |mut t: f64| {
        t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (
        hue_to_rgb(h + 1.0 / 3.0),
        hue_to_rgb(h),
        hue_to_rgb(h - 1.0 / 3.0),
    )
}
