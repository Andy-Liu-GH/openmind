//! 应用图标：代码里画，不额外维护二进制资源。
//!
//! 同一份像素用于窗口/任务栏图标，并编码成 ICO 供文件关联的 DefaultIcon 使用。

pub const SIZE: u32 = 32;

const ROOT: [u8; 4] = [31, 97, 111, 255];
const BRANCH: [u8; 4] = [95, 166, 184, 255];
const LINK: [u8; 4] = [126, 156, 150, 255];

/// 32x32 RGBA，透明背景。
pub fn rgba() -> Vec<u8> {
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    // 三个连线先画，节点覆盖在端点上，避免线头露在节点外
    for y in [7.0, 16.0, 25.0] {
        line(&mut pixels, (12.0, 16.0), (18.0, y));
    }
    rect(&mut pixels, 3, 11, 13, 21, ROOT);
    rect(&mut pixels, 17, 3, 29, 11, BRANCH);
    rect(&mut pixels, 17, 12, 29, 20, BRANCH);
    rect(&mut pixels, 17, 21, 29, 29, BRANCH);
    pixels
}

/// 单张 32x32 的 ICO（BITMAPINFOHEADER + BGRA + AND 掩码）。
pub fn ico() -> Vec<u8> {
    let rgba = rgba();
    let size = SIZE as usize;
    let mut out = Vec::with_capacity(22 + 40 + size * size * 4 + size * 4);
    // ICONDIR
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    let payload = 40 + size * size * 4 + size * 4;
    out.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
    out.extend_from_slice(&(payload as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    // BITMAPINFOHEADER：高度写两倍，因为 ICO 里 XOR + AND 掩码是上下叠放的
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((size * size * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    // 像素自下而上，顺序 BGRA
    for y in (0..size).rev() {
        for x in 0..size {
            let index = (y * size + x) * 4;
            out.extend_from_slice(&[
                rgba[index + 2],
                rgba[index + 1],
                rgba[index],
                rgba[index + 3],
            ]);
        }
    }
    // AND 掩码全 0：透明度交给 alpha 通道
    out.extend(std::iter::repeat_n(0u8, size.div_ceil(8) * size));
    out
}

fn rect(pixels: &mut [u8], left: i32, top: i32, right: i32, bottom: i32, color: [u8; 4]) {
    for y in top.max(0)..bottom.min(SIZE as i32) {
        for x in left.max(0)..right.min(SIZE as i32) {
            let index = ((y as u32 * SIZE + x as u32) * 4) as usize;
            // 四角各削掉 1 像素，远看是圆角
            let corner = (x == left || x == right - 1) && (y == top || y == bottom - 1);
            if !corner {
                pixels[index..index + 4].copy_from_slice(&color);
            }
        }
    }
}

fn line(pixels: &mut [u8], from: (f32, f32), to: (f32, f32)) {
    let steps = ((to.0 - from.0).abs().max((to.1 - from.1).abs()) * 2.0) as i32;
    for step in 0..=steps.max(1) {
        let t = step as f32 / steps.max(1) as f32;
        let x = (from.0 + (to.0 - from.0) * t).round() as i32;
        let y = (from.1 + (to.1 - from.1) * t).round() as i32;
        // 两个像素粗，小尺寸下更清晰
        rect(pixels, x, y, x + 2, y + 2, LINK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ico_has_single_32px_entry() {
        let bytes = ico();
        assert_eq!(&bytes[0..4], &[0, 0, 1, 0]);
        assert_eq!(&bytes[4..6], &[1, 0]);
        assert_eq!(bytes[6], 32);
        assert_eq!(bytes[7], 32);
        assert_eq!(bytes[10], 1);
        assert_eq!(bytes[12], 32);
        assert_eq!(bytes.len(), 22 + 40 + 32 * 32 * 4 + 32 * 4);
    }
}
