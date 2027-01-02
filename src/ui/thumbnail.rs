//! Project logos and assistant avatars use the same bounded, local PNG format.
use super::*;
use crate::bots::Avatar;
use ::image::{DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader, Limits};
use std::io::{Cursor, Read};

pub(super) enum Purpose {
    Avatar,
    ProjectLogo,
}

pub(super) fn image(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

const INVALID: &str = "图片无效";
pub(super) const IMAGE_HINT: &str = "请选择不超过 10 MB 的 PNG、JPEG 或 WebP 图片";
pub(super) const MAX_FILE: u64 = 10 * 1024 * 1024;

pub(super) fn pick(
    purpose: Purpose,
    cx: &mut Cx,
    receive: impl FnOnce(&mut Workspace, Option<Result<Vec<u8>, &'static str>>) + 'static,
) -> Task<()> {
    let request = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("选择图片".ui_text()),
    });
    cx.spawn(async move |weak, cx| {
        let result = match request.await {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    Some(
                        cx.background_spawn(async move { import(&path, purpose) })
                            .await,
                    )
                } else {
                    None
                }
            }
            Ok(Err(_)) => Some(Err(INVALID)),
            _ => None,
        };
        let _ = weak.update(cx, |w, cx| {
            receive(w, result);
            cx.notify();
        });
    })
}

pub(super) fn import(path: &Path, purpose: Purpose) -> Result<Vec<u8>, &'static str> {
    let metadata = path.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err(IMAGE_HINT);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID)?;
    normalize(&bytes, purpose)
}

pub(super) fn normalize(bytes: &[u8], purpose: Purpose) -> Result<Vec<u8>, &'static str> {
    let format = ::image::guess_format(bytes).map_err(|_| IMAGE_HINT)?;
    if bytes.len() as u64 > MAX_FILE || !matches!(format, Format::Png | Format::Jpeg | Format::WebP)
    {
        return Err(IMAGE_HINT);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| INVALID)?;
    let (w, h) = decoder.dimensions();
    let side = w.min(h);
    if side == 0 || decoder.total_bytes() > 64 * 1024 * 1024 {
        return Err(INVALID);
    }
    let orientation = decoder.orientation().map_err(|_| INVALID)?;
    let target = Avatar::MAX_SIDE.min(128);
    let input = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    // Lettering and symbols at the edges of a project logo must stay visible.
    let source = match purpose {
        Purpose::Avatar => input.crop_imm((w - side) / 2, (h - side) / 2, side, side),
        Purpose::ProjectLogo => input,
    };
    let mut preview = source.resize(target, target, ::image::imageops::FilterType::Triangle);
    preview.apply_orientation(orientation);
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(preview.into_rgba8())
        .write_to(&mut png, Format::Png)
        .map_err(|_| INVALID)?;
    if png.get_ref().len() > Avatar::MAX_BYTES {
        return Err(INVALID);
    }
    Ok(png.into_inner())
}
