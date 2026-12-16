use super::style::*;
use gpui::{prelude::*, *};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub struct Artwork {
    pub images: HashMap<String, Arc<RenderImage>>,
}

pub fn render_image(mut pixels: image::RgbaImage) -> Arc<RenderImage> {
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}

impl Artwork {
    pub fn demo() -> Self {
        let sheet = image::load_from_memory(include_bytes!("../../assets/demo/records.webp"))
            .expect("built-in demo artwork");
        let side = sheet.width() / 3;
        let images = (0..9)
            .map(|i| {
                let square = sheet.crop_imm(i % 3 * side, i / 3 * side, side, side);
                (format!("demo:{i}"), render_image(square.to_rgba8()))
            })
            .collect();
        Self { images }
    }
    pub fn view(&self, key: &str, side: f32, p: Palette) -> Div {
        let cover = center()
            .size(px(side))
            .overflow_hidden()
            .flex_shrink_0()
            .rounded(px((side * 0.09).min(9.)))
            .bg(p.raised);
        if let Some(image) = self.images.get(key) {
            cover.child(img(image.clone()).size_full().object_fit(ObjectFit::Cover))
        } else {
            cover.child(icon("music", (side * 0.5).min(46.), p.faint))
        }
    }
}
