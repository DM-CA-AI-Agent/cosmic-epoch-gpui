// SPDX-License-Identifier: MPL-2.0

//! Icons from the user's icon theme, and images handed over as raw pixels.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, Pixels, RenderImage, Rgba, img, prelude::*, svg};

/// Finds `name` in the COSMIC icon theme and its parents. A name that is the path
/// of an existing file is returned as it is. This reads the disk, so callers
/// that draw often should keep the result.
pub fn lookup_icon(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Path::new(name).exists().then(|| PathBuf::from(name));
    }
    cosmic_freedesktop_icons::lookup(name)
        .with_theme("Cosmic")
        .with_size(64)
        .with_cache()
        .find()
}

/// Finds `name` in the icon theme of that folder name, to preview a theme.
/// This reads the disk.
pub fn lookup_themed_icon(name: &str, theme: &str) -> Option<PathBuf> {
    cosmic_freedesktop_icons::lookup(name)
        .with_theme(theme)
        .with_size(48)
        .find()
}

/// Draws an icon file. An SVG is tinted with `color`, as symbolic icons expect;
/// other formats are drawn as they are.
pub fn icon(path: PathBuf, size: Pixels, color: Rgba) -> AnyElement {
    if path.extension().is_some_and(|ext| ext == "svg") {
        svg()
            .external_path(path.to_string_lossy().into_owned())
            .size(size)
            .flex_none()
            .text_color(color)
            .into_any_element()
    } else {
        img(path).size(size).flex_none().into_any_element()
    }
}

/// An image from straight-alpha RGBA pixels, or `None` if `data` is not exactly
/// `width * height` of them.
pub fn rgba_image(width: u32, height: u32, data: &[u8]) -> Option<Arc<RenderImage>> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if expected == 0 || data.len() != expected {
        return None;
    }
    let mut pixels = image::RgbaImage::from_raw(width, height, data.to_vec())?;
    // GPUI's renderers take BGRA.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_become_bgra_and_wrong_sizes_are_refused() {
        let image = rgba_image(1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(image.as_bytes(0), Some(&[3, 2, 1, 4][..]));
        assert!(rgba_image(1, 1, &[1, 2, 3]).is_none());
        assert!(rgba_image(1, 1, &[1, 2, 3, 4, 5]).is_none());
        assert!(rgba_image(0, 0, &[]).is_none());
    }
}
