//! Color. Los bloques guardan RGBA con alfa premultiplicado.

pub type Rgba = [u8; 4];

#[inline]
pub fn mul255(a: u32, b: u32) -> u32 {
    let t = a * b + 128;
    (t + (t >> 8)) >> 8
}

/// `src` encima de `dst`, ambos premultiplicados.
#[inline]
pub fn over(dst: Rgba, src: Rgba) -> Rgba {
    let k = 255 - src[3] as u32;
    std::array::from_fn(|i| (src[i] as u32 + mul255(dst[i] as u32, k)).min(255) as u8)
}

pub fn unpremultiply(p: Rgba) -> Rgba {
    let a = p[3] as u32;
    if a == 0 {
        return [0; 4];
    }
    let f = |c: u8| ((c as u32 * 255 + a / 2) / a).min(255) as u8;
    [f(p[0]), f(p[1]), f(p[2]), p[3]]
}

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let f = |n: f32| {
        let k = (n + h / 60.0) % 6.0;
        (255.0 * (v - v * s * k.min(4.0 - k).clamp(0.0, 1.0))).round() as u8
    };
    [f(5.0), f(3.0), f(1.0)]
}

pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, if max == 0.0 { 0.0 } else { d / max }, max)
}
