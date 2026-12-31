//! Bit-exact copies of the two resizes NDLOCR-Lite's Python code uses on 8-bit RGB pixels.
use image::RgbImage;

/// PIL Image.resize(BICUBIC) (Resample.c): separable, support widened by the scale when shrinking, the
/// coefficients normalised and put in 22-bit fixed point; the horizontal pass first, then the vertical one.
fn pil_coeffs(insize: usize, outsize: usize) -> Vec<(usize, Vec<i32>)> {
    let cubic = |x: f64| {
        let (a, x) = (-0.5f64, x.abs());
        if x < 1.0 {
            ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0
        } else if x < 2.0 {
            (((x - 5.0) * x + 8.0) * x - 4.0) * a
        } else {
            0.0
        }
    };
    let scale = insize as f64 / outsize as f64;
    let fs = scale.max(1.0);
    let support = 2.0 * fs;
    let one = (1i64 << 22) as f64;
    (0..outsize)
        .map(|xx| {
            let center = (xx as f64 + 0.5) * scale;
            let xmin = ((center - support + 0.5) as i64).max(0) as usize;
            let xmax = (((center + support + 0.5) as i64).min(insize as i64) as usize) - xmin;
            let mut w: Vec<f64> = (0..xmax).map(|x| cubic((x as f64 + xmin as f64 - center + 0.5) / fs)).collect();
            let ww: f64 = w.iter().sum();
            if ww != 0.0 {
                w.iter_mut().for_each(|v| *v /= ww)
            }
            (xmin, w.iter().map(|&v| if v < 0.0 { (-0.5 + v * one) as i32 } else { (0.5 + v * one) as i32 }).collect())
        })
        .collect()
}

pub fn pil_bicubic(img: &RgbImage, ow: u32, oh: u32) -> RgbImage {
    let (w, h, ow) = (img.width() as usize, img.height() as usize, ow as usize);
    let clip = |v: i64| (v >> 22).clamp(0, 255) as u8;
    let kx = pil_coeffs(w, ow);
    let ky = pil_coeffs(h, oh as usize);
    let src = img.as_raw();
    let mut tmp = vec![0u8; h * ow * 3];
    for y in 0..h {
        for (xx, (x0, k)) in kx.iter().enumerate() {
            for c in 0..3 {
                let mut ss: i64 = 1 << 21;
                for (i, &kk) in k.iter().enumerate() {
                    ss += src[(y * w + x0 + i) * 3 + c] as i64 * kk as i64;
                }
                tmp[(y * ow + xx) * 3 + c] = clip(ss);
            }
        }
    }
    let mut out = RgbImage::new(ow as u32, oh);
    let o: &mut [u8] = &mut out;
    for (yy, (y0, k)) in ky.iter().enumerate() {
        for x in 0..ow {
            for c in 0..3 {
                let mut ss: i64 = 1 << 21;
                for (i, &kk) in k.iter().enumerate() {
                    ss += tmp[((y0 + i) * ow + x) * 3 + c] as i64 * kk as i64;
                }
                o[(yy * ow + x) * 3 + c] = clip(ss);
            }
        }
    }
    out
}

/// OpenCV 4.x cv2.resize(INTER_LINEAR) on 8-bit 3-channel images: 11-bit fixed-point coefficients
/// (each rounded on its own), the horizontal pass in int, the vertical pass as the SIMD code does it:
/// (((s0 >> 4) * b0 >> 16) + ((s1 >> 4) * b1 >> 16) + 2) >> 2. Every row here is a multiple of 32 bytes
/// wide (256, 384 or 768 pixels x 3), so the vector path covers all of it.
pub fn cv_linear(img: &RgbImage, ow: usize, oh: usize) -> Vec<u8> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let src = img.as_raw();
    let round = |v: f32| (v * 2048.0).round_ties_even() as i32;
    let sx = w as f64 / ow as f64;
    let sy = h as f64 / oh as f64;
    let mut xofs = Vec::with_capacity(ow);
    for dx in 0..ow {
        let mut fx = ((dx as f64 + 0.5) * sx - 0.5) as f32;
        let mut x = fx.floor() as i64;
        fx -= x as f32;
        if x < 0 {
            fx = 0.0;
            x = 0;
        }
        let last = x + 1 >= w as i64;
        if x >= w as i64 - 1 {
            fx = 0.0;
            x = w as i64 - 1;
        }
        xofs.push((x as usize, round(1.0 - fx), round(fx), last));
    }
    let hrow = |y: usize| -> Vec<i32> {
        let r = &src[y * w * 3..(y + 1) * w * 3];
        let mut out = vec![0i32; ow * 3];
        for (dx, &(x, a0, a1, last)) in xofs.iter().enumerate() {
            for c in 0..3 {
                out[dx * 3 + c] = if last { r[x * 3 + c] as i32 * a0 } else { r[x * 3 + c] as i32 * a0 + r[(x + 1) * 3 + c] as i32 * a1 };
            }
        }
        out
    };
    let mut out = vec![0u8; oh * ow * 3];
    for dy in 0..oh {
        let mut fy = ((dy as f64 + 0.5) * sy - 0.5) as f32;
        let y = fy.floor() as i64;
        fy -= y as f32;
        let (b0, b1) = (round(1.0 - fy) as i16 as i32, round(fy) as i16 as i32);
        let r0 = hrow(y.clamp(0, h as i64 - 1) as usize);
        let r1 = hrow((y + 1).clamp(0, h as i64 - 1) as usize);
        for i in 0..ow * 3 {
            let s0 = (r0[i] >> 4).clamp(-32768, 32767);
            let s1 = (r1[i] >> 4).clamp(-32768, 32767);
            let v = ((s0 * b0) >> 16) as i16 as i32 + ((s1 * b1) >> 16) as i16 as i32;
            out[dy * ow * 3 + i] = ((v + 2) >> 2).clamp(0, 255) as u8;
        }
    }
    out
}
