//! Turns any game icon into a small 16-bit style sprite, so every game in the
//! sidebar has the same look: a 24×24 grid, a 12-colour palette snapped to the
//! SNES's 15-bit colours, hard edges and a dark outline.

use image::{imageops, imageops::FilterType, RgbaImage};

/// Pixels per side of the sprite grid.
pub const GRID: u32 = 24;
/// Each sprite pixel becomes a SCALE×SCALE block in the PNG, so the window can
/// shrink it smoothly to any size without blurring single pixels together.
pub const SCALE: u32 = 8;
const COLORS: usize = 12;
/// Outline colour: a darker shade of Parsnip's navy background.
const OUTLINE: [u8; 3] = [0x0c, 0x18, 0x24];

/// Make a 16-bit style PNG from an icon in PNG or JPEG form.
pub fn pixelate(src: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(src).ok()?.to_rgba8();
    let sprite = sprite(&img)?;
    let big = imageops::resize(&sprite, GRID * SCALE, GRID * SCALE, FilterType::Nearest);
    let mut out = std::io::Cursor::new(Vec::new());
    big.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The sprite at its real size, GRID×GRID.
pub fn sprite(img: &RgbaImage) -> Option<RgbaImage> {
    // Crop to what's visible, then make it square so it isn't stretched.
    let (x0, y0, x1, y1) = bounds(img)?;
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    let side = w.max(h);
    let mut square = RgbaImage::new(side, side);
    imageops::overlay(&mut square, &imageops::crop_imm(img, x0, y0, w, h).to_image(), ((side - w) / 2) as i64, ((side - h) / 2) as i64);
    let opaque = square.pixels().filter(|p| p[3] > 200).count() as f32 / (side * side) as f32;

    // Shrink with alpha taken into account, so edges don't go dark.
    premultiply(&mut square);
    let inner = GRID - 2; // room for the outline
    let mut small = imageops::resize(&square, inner, inner, FilterType::Triangle);
    unpremultiply(&mut small);
    for p in small.pixels_mut() {
        p[3] = if p[3] >= 128 { 255 } else { 0 };
    }
    // Square art (like Steam's icons) gets rounded corners.
    if opaque > 0.9 {
        let n = inner - 1;
        for (x, y) in [(0, 0), (1, 0), (0, 1), (n, 0), (n - 1, 0), (n, 1), (0, n), (1, n), (0, n - 1), (n, n), (n - 1, n), (n, n - 1)] {
            small.get_pixel_mut(x, y)[3] = 0;
        }
    }

    // Fewer colours, each one a colour the SNES could show.
    let solid: Vec<[f32; 3]> = small.pixels().filter(|p| p[3] > 0).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if solid.is_empty() {
        return None;
    }
    let palette = kmeans(&solid, COLORS);
    for p in small.pixels_mut().filter(|p| p[3] > 0) {
        let c = nearest(&palette, [p[0] as f32, p[1] as f32, p[2] as f32]);
        for i in 0..3 {
            p[i] = snap5(c[i]);
        }
    }

    let mut out = RgbaImage::new(GRID, GRID);
    imageops::overlay(&mut out, &small, 1, 1);
    outline(&mut out);
    Some(out)
}

fn bounds(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 24 {
            b = Some(match b {
                None => (x, y, x, y),
                Some((a, c, d, e)) => (a.min(x), c.min(y), d.max(x), e.max(y)),
            });
        }
    }
    b
}

fn premultiply(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        for i in 0..3 {
            p[i] = (p[i] as u32 * a / 255) as u8;
        }
    }
}

fn unpremultiply(img: &mut RgbaImage) {
    for p in img.pixels_mut() {
        let a = p[3] as u32;
        if a > 0 {
            for i in 0..3 {
                p[i] = (p[i] as u32 * 255 / a).min(255) as u8;
            }
        }
    }
}

/// Round an 8-bit channel to 5 bits and back, like the SNES's 15-bit colour.
fn snap5(v: f32) -> u8 {
    let five = (v.clamp(0.0, 255.0) / 255.0 * 31.0).round() as u8;
    (five << 3) | (five >> 2)
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    // Weighted towards green, roughly how eyes see differences.
    2.0 * (a[0] - b[0]).powi(2) + 4.0 * (a[1] - b[1]).powi(2) + 3.0 * (a[2] - b[2]).powi(2)
}

fn nearest(palette: &[[f32; 3]], c: [f32; 3]) -> [f32; 3] {
    *palette.iter().min_by(|a, b| dist(**a, c).total_cmp(&dist(**b, c))).unwrap()
}

/// k-means with a fixed start, so the same icon always gives the same sprite.
fn kmeans(pixels: &[[f32; 3]], k: usize) -> Vec<[f32; 3]> {
    let mut sorted = pixels.to_vec();
    sorted.sort_by(|a, b| (a[0] * 0.3 + a[1] * 0.59 + a[2] * 0.11).total_cmp(&(b[0] * 0.3 + b[1] * 0.59 + b[2] * 0.11)));
    let k = k.min(sorted.len());
    let mut centers: Vec<[f32; 3]> = (0..k).map(|i| sorted[(i * 2 + 1) * sorted.len() / (2 * k)]).collect();
    for _ in 0..10 {
        let mut sums = vec![[0f32; 4]; k];
        for p in pixels {
            let i = (0..k).min_by(|&a, &b| dist(centers[a], *p).total_cmp(&dist(centers[b], *p))).unwrap();
            for c in 0..3 {
                sums[i][c] += p[c];
            }
            sums[i][3] += 1.0;
        }
        for (center, s) in centers.iter_mut().zip(&sums) {
            if s[3] > 0.0 {
                *center = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    centers
}

/// A one-pixel dark line around the sprite's shape.
fn outline(img: &mut RgbaImage) {
    let src = img.clone();
    let (w, h) = img.dimensions();
    for y in 0..h {
        for x in 0..w {
            if src.get_pixel(x, y)[3] > 0 {
                continue;
            }
            let touches = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                nx >= 0 && ny >= 0 && (nx as u32) < w && (ny as u32) < h && src.get_pixel(nx as u32, ny as u32)[3] > 0
            });
            if touches {
                img.put_pixel(x, y, image::Rgba([OUTLINE[0], OUTLINE[1], OUTLINE[2], 255]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(img: &RgbaImage) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn makes_a_grid_sized_sprite_with_few_colours() {
        // A smooth gradient circle on a transparent background.
        let mut img = RgbaImage::new(256, 256);
        for (x, y, p) in img.enumerate_pixels_mut() {
            let (dx, dy) = (x as f32 - 128.0, y as f32 - 128.0);
            if dx * dx + dy * dy < 100.0 * 100.0 {
                *p = image::Rgba([x as u8, y as u8, 200, 255]);
            }
        }
        let s = sprite(&img).unwrap();
        assert_eq!(s.dimensions(), (GRID, GRID));
        let mut colors: Vec<[u8; 4]> = s.pixels().map(|p| p.0).collect();
        colors.sort();
        colors.dedup();
        assert!(colors.len() <= COLORS + 2, "{} colours", colors.len()); // palette + outline + clear
        assert!(s.pixels().all(|p| p[3] == 0 || p[3] == 255), "hard edges only");
        assert_eq!(s.get_pixel(0, 0)[3], 0, "corner stays clear");

        let big = image::load_from_memory(&pixelate(&png_of(&img)).unwrap()).unwrap();
        assert_eq!(big.width(), GRID * SCALE);
    }

    #[test]
    fn colours_are_15_bit() {
        for v in [0.0, 13.0, 128.0, 200.0, 255.0] {
            let s = snap5(v);
            assert_eq!(snap5(s as f32), s);
        }
        assert_eq!(snap5(255.0), 255);
        assert_eq!(snap5(0.0), 0);
    }

    #[test]
    fn square_art_gets_round_corners() {
        let img = RgbaImage::from_pixel(32, 32, image::Rgba([200, 60, 20, 255]));
        let s = sprite(&img).unwrap();
        assert_eq!(s.get_pixel(1, 1)[3], 0);
        assert_eq!(s.get_pixel(12, 12)[3], 255);
    }
}

/// Writes sprites for every PNG/JPEG in $PIXEL_IN to $PIXEL_OUT, to look at by eye.
/// Run with: cargo test preview_sprites -- --ignored
#[cfg(test)]
#[test]
#[ignore]
fn preview_sprites() {
    let (Ok(input), Ok(output)) = (std::env::var("PIXEL_IN"), std::env::var("PIXEL_OUT")) else { return };
    std::fs::create_dir_all(&output).unwrap();
    for entry in std::fs::read_dir(input).unwrap().flatten() {
        let path = entry.path();
        if let Some(png) = std::fs::read(&path).ok().and_then(|b| pixelate(&b)) {
            std::fs::write(std::path::Path::new(&output).join(path.file_stem().unwrap()).with_extension("png"), png).unwrap();
        }
    }
}
