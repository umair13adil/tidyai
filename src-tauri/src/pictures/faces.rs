//! Finds faces in a photo with YuNet, a very small model that ships with TidyAI. It
//! says where a face is, never whose it is.

use super::edit;
use image::DynamicImage;
use rten::Model;
use rten_tensor::{NdTensor, prelude::*};
use serde::{Deserialize, Serialize};
use std::{io, path::Path, sync::OnceLock};

const MODEL: &[u8] = include_bytes!("../../faces/yunet.onnx");
/// The model looks at a square of this many pixels.
const SIDE: usize = 640;
/// Below this it is often a pattern, a statue or a drawing.
const SURE: f32 = 0.75;
/// Smaller faces are passers-by. As a share of the longest side.
const SMALLEST: f32 = 0.03;

/// A face as a part of the picture: 0 is the left or top, 1 the right or bottom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What Memories needs to know about a photo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Portrait {
    pub faces: Vec<Face>,
    pub measure: edit::Measure,
}

pub fn portrait(path: &Path) -> io::Result<Portrait> {
    let image = edit::open(path)?.image;
    Ok(Portrait {
        faces: find(&image)?,
        measure: edit::measure_image(&image),
    })
}

fn model() -> io::Result<&'static Model> {
    static LOADED: OnceLock<Option<Model>> = OnceLock::new();
    LOADED
        .get_or_init(|| Model::load_static_slice(MODEL).ok())
        .as_ref()
        .ok_or_else(|| io::Error::other("the face model didn't load"))
}

/// Largest face first.
pub fn find(image: &DynamicImage) -> io::Result<Vec<Face>> {
    let small = edit::shrink(image, SIDE as u32).to_rgb8();
    let mut input = NdTensor::<f32, 4>::zeros([1, 3, SIDE, SIDE]);
    for (x, y, p) in small.enumerate_pixels() {
        for c in 0..3 {
            // Blue first, as the model was trained.
            input[[0, c, y as usize, x as usize]] = f32::from(p.0[2 - c]);
        }
    }
    let model = model()?;
    let node = |name: &str| model.node_id(name).map_err(io::Error::other);
    // Each size of grid gives how likely a face is, how sure it is, and where.
    let mut wanted = Vec::new();
    for size in [8, 16, 32] {
        for part in ["cls", "obj", "bbox"] {
            wanted.push(node(&format!("{part}_{size}"))?);
        }
    }
    let out = model
        .run(vec![(node("input")?, input.view().into())], &wanted, None)
        .map_err(io::Error::other)?;
    let out: Vec<NdTensor<f32, 3>> = out
        .into_iter()
        .map(|v| v.try_into())
        .collect::<Result<_, _>>()
        .map_err(|_| io::Error::other("the face model gave an unexpected answer"))?;

    let (w, h) = (small.width() as f32, small.height() as f32);
    let mut boxes: Vec<(f32, Face)> = Vec::new();
    for (part, size) in out.chunks(3).zip([8.0f32, 16.0, 32.0]) {
        let [cls, obj, place] = part else { continue };
        let columns = SIDE / size as usize;
        for i in 0..columns * columns {
            let sure = (cls[[0, i, 0]].clamp(0.0, 1.0) * obj[[0, i, 0]].clamp(0.0, 1.0)).sqrt();
            if sure < SURE {
                continue;
            }
            let at = |n: usize| place[[0, i, n]];
            let (fw, fh) = (at(2).exp() * size, at(3).exp() * size);
            let x = ((i % columns) as f32 + at(0)) * size - fw / 2.0;
            let y = ((i / columns) as f32 + at(1)) * size - fh / 2.0;
            if fw.max(fh) >= SMALLEST * w.max(h) {
                let face = Face {
                    x: x / w,
                    y: y / h,
                    w: fw / w,
                    h: fh / h,
                };
                boxes.push((sure, face));
            }
        }
    }
    boxes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut faces: Vec<Face> = Vec::new();
    for (_, f) in boxes {
        if faces.iter().all(|k| overlap(k, &f) < 0.3) {
            faces.push(f);
        }
    }
    faces.sort_by(|a, b| (b.w * b.h).total_cmp(&(a.w * a.h)));
    Ok(faces)
}

/// The shared part of two boxes, from 0 to 1.
fn overlap(a: &Face, b: &Face) -> f32 {
    let side = |a0: f32, a1: f32, b0: f32, b1: f32| ((a0 + a1).min(b0 + b1) - a0.max(b0)).max(0.0);
    let both = side(a.x, a.w, b.x, b.w) * side(a.y, a.h, b.y, b.h);
    both / (a.w * a.h + b.w * b.h - both).max(f32::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// A face drawn from ellipses, so no photo of a real person is needed.
    fn drawn(w: u32, h: u32, (cx, cy): (f32, f32), size: f32) -> DynamicImage {
        let inside = |x: f32, y: f32, ox: f32, oy: f32, rx: f32, ry: f32| {
            ((x - cx - ox * size) / (rx * size)).powi(2)
                + ((y - cy - oy * size) / (ry * size)).powi(2)
                < 1.0
        };
        let mut img = RgbImage::from_fn(w, h, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let shade = ((x - cx) / size * 25.0) as i32;
            let skin = |v: i32| (v - shade.abs()).clamp(0, 255) as u8;
            if [-0.2, 0.2]
                .iter()
                .any(|e| inside(x, y, *e, -0.1, 0.035, 0.04))
            {
                Rgb([25, 15, 15])
            } else if [-0.2, 0.2]
                .iter()
                .any(|e| inside(x, y, *e, -0.1, 0.09, 0.045))
            {
                Rgb([240, 238, 235])
            } else if [-0.2, 0.2]
                .iter()
                .any(|e| inside(x, y, *e, -0.21, 0.11, 0.02))
            {
                Rgb([60, 40, 30])
            } else if inside(x, y, 0.0, 0.28, 0.15, 0.04) {
                Rgb([165, 65, 65])
            } else if inside(x, y, 0.0, 0.12, 0.06, 0.03) {
                Rgb([skin(180), skin(130), skin(105)])
            } else if inside(x, y, 0.0, 0.0, 0.38, 0.5) && !inside(x, y, 0.0, -0.55, 0.45, 0.24) {
                Rgb([skin(222), skin(172), skin(145)])
            } else if inside(x, y, 0.0, -0.12, 0.45, 0.5) {
                Rgb([50, 32, 24])
            } else {
                Rgb([110, 140, 160])
            }
        });
        img = image::imageops::blur(&img, size / 90.0);
        img.into()
    }

    #[test]
    fn finds_a_face_and_where_it_is() {
        let faces = find(&drawn(900, 600, (640.0, 250.0), 260.0)).unwrap();
        assert_eq!(faces.len(), 1, "{faces:?}");
        let f = faces[0];
        let middle = (f.x + f.w / 2.0, f.y + f.h / 2.0);
        assert!(
            (middle.0 - 0.71).abs() < 0.05 && (middle.1 - 0.43).abs() < 0.12,
            "{f:?}"
        );
    }

    #[test]
    fn finds_nothing_in_a_pattern() {
        let image = RgbImage::from_fn(500, 400, |x, y| {
            Rgb([(x ^ y) as u8, (x * 3) as u8, (y * 2) as u8])
        });
        assert_eq!(find(&image.into()).unwrap(), []);
    }
}
