//! A creation form and an assistant detail sheet share one avatar picker.
//! Only normalized image bytes travel with a bot. Paths never leave the picker.
use super::Action as BotAction;
use super::*;
use ::image::{DynamicImage, ImageDecoder, ImageFormat as Format, ImageReader, Limits};
use std::io::{Cursor, Read};
use std::sync::LazyLock;

#[derive(Clone)]
pub(in crate::ui) enum Action {
    Edit(i64),
    Select(Option<u8>),
    Import,
    Save,
}

#[derive(Default)]
pub(super) struct Draft {
    pub(super) value: Avatar,
    preview: Option<Arc<Image>>,
    error: Option<&'static str>,
    // Dropping a form or choosing another avatar cancels delivery of a pending image.
    pending: Option<Task<()>>,
}

impl Draft {
    pub(super) fn loading(&self) -> bool {
        self.pending.is_some()
    }
}

#[derive(Default)]
pub(super) struct State {
    images: HashMap<i64, Thumbnail>,
    panel: Option<(i64, Draft)>,
}

struct Thumbnail {
    source: Arc<[u8]>,
    image: Arc<Image>,
}

impl State {
    pub(super) fn dismiss(&mut self) {
        self.panel = None;
    }

    pub(super) fn open(&self) -> bool {
        self.panel.is_some()
    }

    fn image(&self, bot: i64) -> Option<&Arc<Image>> {
        self.images.get(&bot).map(|cached| &cached.image)
    }

    // GPUI hashes the whole file when constructing an Image. Do it once when
    // a snapshot changes, never in the sidebar or the scrolling list.
    pub(super) fn sync(&mut self, bots: &[Bot]) {
        if let Some((id, _)) = &self.panel
            && !bots.iter().any(|b| b.id == *id && !b.is_project())
        {
            self.dismiss();
        }
        let mut old = std::mem::take(&mut self.images);
        for bot in bots {
            if let Avatar::Custom(bytes) = &bot.avatar {
                let image = old
                    .remove(&bot.id)
                    .filter(|i| Arc::ptr_eq(&i.source, bytes))
                    .unwrap_or_else(|| Thumbnail {
                        source: bytes.clone(),
                        image: thumbnail(bytes),
                    });
                self.images.insert(bot.id, image);
            }
        }
    }
}

fn thumbnail(bytes: &[u8]) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
}

// Different silhouettes and expressions remain distinguishable at sidebar size.
static FACES: LazyLock<[Arc<Image>; Avatar::BUILTIN_COUNT as usize]> = LazyLock::new(|| {
    [
        ("65e2cf", "M32 22V9M27 9h10", "M23 33v5M41 33v5"),
        ("ffbc7a", "M16 24L14 10L27 20M48 24L50 10L37 20", "M19 37l4-4 4 4M37 37l4-4 4 4"),
        ("a5bfff", "M17 24L12 14M47 24L52 14", "M23 33v5M37 36h8"),
        ("e2a5ff", "M24 21L21 8M40 21L43 8", "M23 33v5M41 33v5M30 42q2 3 4 0"),
        ("ff97ae", "M32 20Q28 6 20 11M32 20Q36 6 44 11", "M19 35q4 5 8 0M37 35q4 5 8 0"),
        ("98df99", "M32 23V14L23 10M32 17L43 9", "M19 36h8M37 36h8"),
        ("f6d672", "M22 22L18 11L28 17L32 8L36 17L46 11L42 22", "M20 33l7 3M44 33l-7 3"),
        ("7cd8ff", "M22 22L13 18L9 23M42 22L51 18L55 23", "M19 34l5 3-5 3M38 39h7"),
    ].map(|(color, antenna, eyes)| {
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='128' height='128' viewBox='0 0 64 64'>
            <rect width='64' height='64' rx='15' fill='#192539'/>
            <g fill='#{color}'><rect width='64' height='64' rx='15' opacity='.16'/>
            <path d='{antenna}' stroke='#{color}' stroke-linecap='round' stroke-linejoin='round' stroke-width='4'/>
            <rect x='5' y='30' width='54' height='13' rx='5'/>
            <rect x='10' y='18' width='44' height='36' rx='14'/></g>
            <rect x='14' y='24' width='36' height='24' rx='11' fill='#172335'/>
            <path d='{eyes}' stroke='#{color}' stroke-width='4' stroke-linecap='round' stroke-linejoin='round' fill='none'/>
            </svg>");
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
    })
});

fn badge(avatar: &Avatar, preview: Option<&Arc<Image>>, agent: Option<&str>, size: f32) -> Div {
    let tile = row()
        .size(px(size))
        .flex_none()
        .justify_center()
        .rounded(px(size * 0.24))
        .overflow_hidden()
        .bg(tint(NAV_ACCENT, 0.09));
    let image = match avatar {
        Avatar::Custom(_) => preview,
        Avatar::Builtin(index) => FACES.get(*index as usize),
        Avatar::Agent => None,
    };
    if let Some(image) = image {
        tile.child(
            img(image.clone())
                .size_full()
                .rounded(px(size * 0.24))
                .with_fallback(move || icon("bots", NAV_ACCENT, size * 0.7).into_any_element()),
        )
    } else if let Some(agent) = agent {
        tile.child(preset(agent).icon(size * 0.72))
    } else {
        tile.child(icon("bots", NAV_ACCENT, size * 0.7))
    }
}

impl Workspace {
    pub(in crate::ui) fn bot_avatar(&self, bot: &Bot, size: f32) -> Div {
        badge(
            &bot.avatar,
            self.bots.avatars.image(bot.id),
            Some(&bot.agent),
            size,
        )
    }

    pub(super) fn avatar_button(&self, bot: &Bot, size: f32, cx: &Cx) -> Stateful<Div> {
        self.plain_button(
            "bot-avatar-edit",
            Act::Bots(BotAction::Avatar(Action::Edit(bot.id))),
            cx,
        )
        .debug_selector(|| "bot-avatar-edit".into())
        .relative()
        .size(px(size))
        .px_0()
        .rounded(px(13.))
        .tooltip(layout::hint("更换头像".ui_text(), None))
        .hover(|s| s.bg(tint(NAV_ACCENT, 0.2)))
        .child(self.bot_avatar(bot, size))
        .child(
            row()
                .absolute()
                .right(px(-3.))
                .bottom(px(-3.))
                .justify_center()
                .size(px(22.))
                .rounded_full()
                .bg(rgb(SURFACE))
                .border_1()
                .border_color(rgb(LINE))
                .child(icon("edit-file", NAV_ACCENT, 13.)),
        )
    }

    pub(super) fn avatar_options(&self, draft: &Draft, agent: Option<&str>, cx: &Cx) -> Div {
        let mut buttons = row().flex_wrap().gap(px(6.));
        for index in std::iter::once(None).chain((0..Avatar::BUILTIN_COUNT).map(Some)) {
            let choice = index.map_or(Avatar::Agent, Avatar::Builtin);
            let selected = choice == draft.value;
            let selector =
                index.map_or_else(|| "bot-avatar-agent".into(), |i| format!("bot-avatar-{i}"));
            let hint = index.map_or_else(
                || "跟随 Agent".ui_text(),
                |i| tr!("内置头像 {0}", i + 1).into(),
            );
            let button = self
                .plain_button(
                    SharedString::from(selector.clone()),
                    Act::Bots(BotAction::Avatar(Action::Select(index))),
                    cx,
                )
                .debug_selector(move || selector.clone())
                .size(px(40.))
                .px_0()
                .justify_center()
                .rounded(px(10.))
                .border_2()
                .border_color(tint(NAV_ACCENT, if selected { 1. } else { 0. }))
                .hover(|s| s.bg(tint(NAV_ACCENT, 0.17)))
                .tooltip(layout::hint(hint, None))
                .child(badge(&choice, None, agent, 31.));
            buttons = buttons.child(button);
        }
        col()
            .flex_none()
            .gap(px(8.))
            .child(
                row()
                    .gap(px(9.))
                    .child(
                        badge(&draft.value, draft.preview.as_ref(), agent, 36.)
                            .debug_selector(|| "bot-avatar-preview".into()),
                    )
                    .child(
                        label("助手头像", SUB, Role::Emphasis)
                            .min_w_0()
                            .whitespace_normal(),
                    )
                    .child(grow())
                    .child(
                        self.bot_btn(
                            "bot-avatar-custom",
                            BotAction::Avatar(Action::Import),
                            if draft.loading() {
                                "读取中…"
                            } else {
                                "选择图片"
                            },
                            NAV_ACCENT,
                            cx,
                        )
                        .debug_selector(|| "bot-avatar-custom".into())
                        .tooltip(layout::hint(IMAGE_HINT.ui_text(), None)),
                    ),
            )
            .child(buttons)
            .when_some(draft.error, |d, error| {
                d.child(label(error, RED, Role::Hint).whitespace_normal())
            })
    }

    pub(super) fn avatar_picker(&self, cx: &Cx) -> Option<Stateful<Div>> {
        let (id, draft) = self.bots.avatars.panel.as_ref()?;
        let bot = self.bots.data.bot(*id)?;
        let panel = card()
            .debug_selector(|| "bot-avatar-picker".into())
            .w(px(466.))
            .max_w(relative(0.94))
            .max_h(relative(0.9))
            .p(px(20.))
            .gap(px(14.))
            .border_color(rgb(LINE))
            .shadow_lg()
            .child(title(format!("@{}", bot.name)))
            .child(self.avatar_options(draft, Some(&bot.agent), cx))
            .child(
                row()
                    .justify_end()
                    .gap(px(9.))
                    .child(
                        self.bot_btn("bot-avatar-cancel", BotAction::Cancel, "取消", SUB, cx)
                            .debug_selector(|| "bot-avatar-cancel".into()),
                    )
                    .child(
                        self.bot_main(
                            "bot-avatar-save",
                            BotAction::Avatar(Action::Save),
                            "保存",
                            cx,
                        )
                        .debug_selector(|| "bot-avatar-save".into())
                        .when(draft.loading(), |d| d.opacity(0.65)),
                    ),
            );
        Some(
            deck_overlay("bot-avatar-modal")
                .bg(black().opacity(if themes::is_light() { 0.25 } else { 0.52 }))
                .child(panel),
        )
    }

    pub(super) fn avatar_action(&mut self, action: Action, cx: &mut Cx) {
        if let Action::Edit(id) = action {
            if self.deck == Some(Deck::Bots)
                && self.bots.detail == Some(id)
                && let Some(bot) = self.bots.data.bot(id).filter(|b| !b.is_project())
            {
                self.bots.avatars.panel = Some((
                    id,
                    Draft {
                        value: bot.avatar.clone(),
                        preview: self.bots.avatars.image(id).cloned(),
                        ..Default::default()
                    },
                ));
            }
            return;
        }
        if let Action::Save = action {
            let detail = self.bots.detail;
            if let Some((id, draft)) = self
                .bots
                .avatars
                .panel
                .take_if(|(id, draft)| detail == Some(*id) && !draft.loading())
                && self
                    .bots
                    .data
                    .bot(id)
                    .is_some_and(|b| draft.value != b.avatar)
            {
                self.bot_submit(Change::Avatar(id, draft.value));
            }
            return;
        }
        let (target, draft) = if self.bot_editor_open()
            && self.bots.creator.editing.is_none()
            && !self.bot_editor_locked()
        {
            (None, &mut self.bots.creator.avatar)
        } else if let Some((id, draft)) = &mut self.bots.avatars.panel
            && self.bots.detail == Some(*id)
        {
            (Some(*id), draft)
        } else {
            return;
        };
        match action {
            Action::Select(index) => {
                *draft = Draft {
                    value: index.map_or(Avatar::Agent, Avatar::Builtin),
                    ..Default::default()
                }
            }
            Action::Import if !draft.loading() => {
                draft.error = None;
                draft.pending = Some(pick_file(target, cx));
            }
            _ => (),
        }
    }
}

const INVALID: &str = "助手头像无效";
const IMAGE_HINT: &str = "请选择不超过 10 MB 的 PNG、JPEG 或 WebP 图片";
const MAX_FILE: u64 = 10 * 1024 * 1024;

fn pick_file(target: Option<i64>, cx: &mut Cx) -> Task<()> {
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
                    Some(cx.background_spawn(async move { import(&path) }).await)
                } else {
                    None
                }
            }
            Ok(Err(_)) => Some(Err(INVALID)),
            _ => None,
        };
        let _ = weak.update(cx, |w, cx| {
            let draft = match (&mut w.bots.avatars.panel, target) {
                (Some((id, draft)), Some(target)) if *id == target => draft,
                (None, None) => &mut w.bots.creator.avatar,
                _ => return,
            };
            draft.pending = None;
            match result {
                Some(Ok(bytes)) => {
                    draft.preview = Some(thumbnail(&bytes));
                    draft.value = Avatar::Custom(bytes.into());
                }
                Some(Err(error)) => draft.error = Some(error),
                None => (),
            }
            cx.notify();
        });
    })
}

fn import(path: &Path) -> Result<Vec<u8>, &'static str> {
    let metadata = path.metadata().map_err(|_| INVALID)?;
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err(IMAGE_HINT);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|_| INVALID)?;
    normalize(&bytes)
}

fn normalize(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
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
    let mut square = DynamicImage::from_decoder(decoder)
        .map_err(|_| INVALID)?
        .crop_imm((w - side) / 2, (h - side) / 2, side, side)
        .resize_exact(target, target, ::image::imageops::FilterType::Triangle);
    square.apply_orientation(orientation);
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(square.into_rgba8())
        .write_to(&mut png, Format::Png)
        .map_err(|_| INVALID)?;
    if png.get_ref().len() > Avatar::MAX_BYTES {
        return Err(INVALID);
    }
    Ok(png.into_inner())
}

#[cfg(test)]
mod tests {
    use super::{
        Avatar, Cursor, DynamicImage, FACES, Format, IMAGE_HINT, MAX_FILE, import, normalize,
    };
    use gpui::TestAppContext;
    use std::collections::HashSet;

    #[gpui::test]
    fn builtin_portraits_are_distinct_and_render_in_gpui(cx: &mut TestAppContext) {
        let renderer = cx.update(|app| app.svg_renderer());
        let mut ids = HashSet::new();
        for face in FACES.iter() {
            assert!(ids.insert(face.id()));
            let rendered = face.to_image_data(renderer.clone()).unwrap();
            let pixels = rendered.as_bytes(0).unwrap().as_chunks::<4>().0;
            assert!(pixels.iter().any(|p| p[3] == 0));
            assert!(
                pixels
                    .iter()
                    .any(|p| p[3] == 255 && p[..3].iter().any(|&v| v > 160))
            );
        }
    }

    fn encode(input: DynamicImage, format: Format) -> Vec<u8> {
        let mut output = Cursor::new(Vec::new());
        input.write_to(&mut output, format).unwrap();
        output.into_inner()
    }

    #[test]
    fn local_photos_are_center_cropped_and_saved_as_bounded_png() {
        for (w, h, format) in [
            (480, 160, Format::Png),
            (160, 480, Format::Jpeg),
            (160, 160, Format::WebP),
        ] {
            let input = ::image::RgbImage::from_fn(w, h, |x, y| {
                if (x.abs_diff(w / 2)).max(y.abs_diff(h / 2)) <= 80 {
                    ::image::Rgb([0, 210, 0])
                } else {
                    ::image::Rgb([250, 0, 0])
                }
            });
            let png = normalize(&encode(input.into(), format)).unwrap();
            assert!(png.len() <= Avatar::MAX_BYTES);
            let decoded = ::image::load_from_memory_with_format(&png, Format::Png)
                .unwrap()
                .into_rgba8();
            assert_eq!(decoded.dimensions(), (128, 128));
            assert!(decoded.pixels().all(|p| p[1] > 180 && p[0] < 32));
        }
    }

    #[test]
    fn invalid_large_and_unsupported_images_are_rejected_before_saving() {
        assert!(normalize(b"<svg/>").is_err());
        assert!(normalize(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(normalize(&encode(DynamicImage::new_rgb8(8193, 1), Format::Png)).is_err());
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_len(MAX_FILE + 1).unwrap();
        assert_eq!(import(file.path()).unwrap_err(), IMAGE_HINT);
    }

    #[gpui::test]
    fn custom_avatars_survive_file_removal_and_refresh_with_the_assistant(cx: &mut TestAppContext) {
        let super::Event::Snapshot(mut data) = crate::ui::bots::tests::project_data() else {
            unreachable!()
        };
        let bot = &mut data.bots[0];
        let id = bot.id;
        let photo = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            photo.path(),
            encode(DynamicImage::new_rgb8(16, 32), Format::Jpeg),
        )
        .unwrap();
        bot.avatar = Avatar::Custom(import(photo.path()).unwrap().into());
        photo.close().unwrap();
        let mut state = super::State::default();
        state.sync(&data.bots);
        let cached = state.image(id).unwrap().clone();
        cached
            .to_image_data(cx.update(|app| app.svg_renderer()))
            .unwrap();
        state.sync(&data.bots);
        assert!(super::Arc::ptr_eq(&cached, state.image(id).unwrap()));
        data.bots[0].avatar =
            Avatar::Custom(encode(DynamicImage::new_rgba8(128, 128), Format::Png).into());
        state.sync(&data.bots);
        assert_ne!(cached.id(), state.image(id).unwrap().id());
        state.sync(&[]);
        assert!(state.image(id).is_none());
    }
}
