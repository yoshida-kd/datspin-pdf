// Non-local means on the GPU, as OpenCV's fastNlMeansDenoising does it on the processor (src/nlm.rs): the border mirrored, weights
// exp(-mean squared distance / h^2), those under 0.001 dropped. From Refolio's gpu.py. After a change: tools/shader.sh
// c: channels per pixel, 1 (grey, or the L of Lab) or 2 (the ab of Lab), stored as bytes one after the other
struct P { w: u32, h: u32, t: i32, s: i32, inv_h2: f32, y0: u32, rows: u32, stride: u32, c: u32 };   // stride: pixels per row, padded so that a row is whole words
var<immediate> p: P;
@group(0) @binding(0) var<storage, read> src: array<u32>;       // the whole image, 4 bytes to a word
@group(0) @binding(1) var<storage, read_write> dst: array<u32>;  // the strip's rows, 4 bytes to a word

const TS: i32 = 16;
const AP: i32 = 10;
const SW: i32 = TS + 2 * AP;
var<workgroup> tile: array<f32, 2592>;     // SW * SW * 2
var<workgroup> res: array<u32, 512>;       // TS * TS * 2
const RW: i32 = 22;                        // TS + template - 1 for templates up to 7
var<workgroup> ev: array<f32, 484>;        // RW * RW
var<workgroup> hv: array<f32, 352>;        // RW * TS

fn refl(i: i32, n: i32) -> i32 {           // reflect-101, as cv::BORDER_DEFAULT
    var j = i;
    if (j < 0) { j = -j; }
    if (j >= n) { j = 2 * n - 2 - j; }
    return clamp(j, 0, n - 1);
}
fn byte(i: u32) -> f32 {
    return f32((src[i >> 2u] >> ((i & 3u) * 8u)) & 255u);
}

@compute @workgroup_size(16, 16)
fn main(@builtin(local_invocation_id) lid: vec3<u32>, @builtin(workgroup_id) wid: vec3<u32>) {
    let c = i32(p.c);
    let ox = i32(wid.x) * TS - AP;
    let oy = i32(p.y0) + i32(wid.y) * TS - AP;
    let li = i32(lid.y) * TS + i32(lid.x);
    for (var k = li; k < SW * SW; k += TS * TS) {
        let x = refl(ox + k % SW, i32(p.w));
        let y = refl(oy + k / SW, i32(p.h));
        let i = (u32(y) * p.stride + u32(x)) * p.c;
        for (var ch = 0; ch < c; ch++) {
            tile[k * c + ch] = byte(i + u32(ch));
        }
    }
    workgroupBarrier();
    let tr = p.t / 2;
    let sr = p.s / 2;
    let rw = TS + 2 * tr;                    // the patch distances of the tile's pixels need these E values
    let n = f32(p.t * p.t * c);              // OpenCV: the distance is a mean over the patch and the channels
    let lx = i32(lid.x);
    let ly = i32(lid.y);
    var num0 = 0.0;
    var num1 = 0.0;
    var den = 0.0;
    for (var dy = -sr; dy <= sr; dy++) {
        for (var dx = -sr; dx <= sr; dx++) {
            // E: squared difference between the image and the image moved by (dx, dy), summed over the channels
            for (var k = li; k < rw * rw; k += TS * TS) {
                let ry = k / rw;
                let rx = k % rw;
                let q0 = ((AP - tr + ry) * SW + AP - tr + rx) * c;
                let q1 = ((AP - tr + ry + dy) * SW + AP - tr + rx + dx) * c;
                var e = 0.0;
                for (var ch = 0; ch < c; ch++) {
                    let a = tile[q0 + ch] - tile[q1 + ch];
                    e += a * a;
                }
                ev[ry * RW + rx] = e;
            }
            workgroupBarrier();
            // the patch sums, along the rows, then down the columns (whole numbers in f32: exact, so the same
            // distances as summing the patch pixel by pixel)
            for (var k = li; k < rw * TS; k += TS * TS) {
                let ry = k / TS;
                let rx = k % TS;
                var h = 0.0;
                for (var j = 0; j < p.t; j++) {
                    h += ev[ry * RW + rx + j];
                }
                hv[ry * TS + rx] = h;
            }
            workgroupBarrier();
            var d = 0.0;
            for (var j = 0; j < p.t; j++) {
                d += hv[(ly + j) * TS + lx];
            }
            var wt = exp(-d / n * p.inv_h2);
            if (wt < 0.001) { wt = 0.0; }
            let q = ((ly + AP + dy) * SW + lx + AP + dx) * c;
            num0 += wt * tile[q];
            if (c == 2) { num1 += wt * tile[q + 1]; }
            den += wt;
            workgroupBarrier();               // ev / hv are written again for the next offset
        }
    }
    res[li * c] = u32(clamp(round(num0 / den), 0.0, 255.0));
    if (c == 2) { res[li * c + 1] = u32(clamp(round(num1 / den), 0.0, 255.0)); }
    workgroupBarrier();
    // a word holds 4 / c neighbouring pixels of a row: written by the first of them (stride * c is whole words)
    let x = i32(wid.x) * TS + i32(lid.x);
    let y = i32(wid.y) * TS + i32(lid.y);
    let per = 4 / c;
    if (i32(lid.x) % per == 0 && x < i32(p.stride) && u32(y) < p.rows) {
        let b = li * c;
        let word = res[b] | (res[b + 1] << 8u) | (res[b + 2] << 16u) | (res[b + 3] << 24u);
        dst[((u32(y) * p.stride + u32(x)) * p.c) >> 2u] = word;
    }
}
