use std::sync::Arc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    Animation, AnimationExt as _, BoxShadow, Context, Div, FontWeight, MouseButton, ObjectFit,
    Pixels, RenderImage, SharedString, Stateful, StyledImage as _, Window, black, div,
    ease_out_quint, img, prelude::*, px,
};

use super::decode::Fit;
use super::media::release;
use super::shell::AppShell;
use super::widgets::hint;
use crate::matrix::Command;
use crate::model::{Attachment, ImagePreview, Message};
use crate::theme::{HEADER_HEIGHT, Palette};

// Fills a 4K window, and its texture fits on any GPU.
pub(super) const FIT: Fit = Fit {
    side: 4096,
    bytes: 64 << 20,
};

const MARGIN: Pixels = px(28.);
const TRAFFIC_LIGHTS: Pixels = px(88.);

pub(super) struct Viewer {
    attachment: Attachment,
    preview: ImagePreview,
    sender: SharedString,
    image: Option<Arc<RenderImage>>,
}

impl AppShell {
    pub(super) fn open_viewer(
        &mut self,
        message: &Message,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(attachment), Some(preview)) = (&message.attachment, &message.preview) else {
            return;
        };
        self.close_viewer(cx);
        self.matrix
            .send(Command::FetchMedia(attachment.media.clone()));
        self.viewer = Some(Viewer {
            attachment: attachment.clone(),
            preview: preview.clone(),
            sender: message.sender.clone(),
            image: None,
        });
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    pub(super) fn close_viewer(&mut self, cx: &mut Context<Self>) {
        let Some(viewer) = self.viewer.take() else {
            return;
        };
        release(viewer.image, cx);
        cx.notify();
    }

    pub(super) fn dismiss_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_viewer(cx);
        self.composer
            .update(cx, |state, cx| state.focus(window, cx));
    }

    pub(super) fn viewer_loaded(
        &mut self,
        uri: &SharedString,
        image: Option<Arc<RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = self
            .viewer
            .as_mut()
            .filter(|viewer| viewer.attachment.media.uri == *uri && viewer.image.is_none())
        else {
            return;
        };
        if image.is_some() {
            viewer.image = image;
        } else {
            self.show_toast("Could not load the full image", true, cx);
        }
    }

    fn save_viewed(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = &self.viewer {
            let attachment = viewer.attachment.clone();
            self.save_attachment(&attachment, cx);
        }
    }

    pub(super) fn render_viewer(
        &self,
        viewer: &Viewer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let image = viewer
            .image
            .clone()
            .or_else(|| self.media.preview_image(&viewer.preview));
        let (width, height) = fitted(viewer, image.as_deref(), window);
        let palette = Palette::of(cx);
        let picture = div()
            .w(width)
            .h(height)
            .rounded(px(6.))
            .bg(palette.control)
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), black().opacity(0.35)).blur_radius(px(40.)),
            ])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .when_some(image, |this, image| {
                this.child(
                    img(image)
                        .size_full()
                        .rounded(px(6.))
                        .object_fit(ObjectFit::Contain),
                )
            });

        let bar = h_flex()
            .flex_shrink_0()
            .h(HEADER_HEIGHT)
            .gap_2()
            .pl(TRAFFIC_LIGHTS)
            .pr_3()
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(viewer.sender.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.text_muted)
                    .child(viewer.attachment.name.clone()),
            )
            .child(
                button("viewer-save", IconName::Download, &palette)
                    .tooltip(hint("Save…"))
                    .on_click(cx.listener(|this, _, _, cx| this.save_viewed(cx))),
            )
            .child(
                button("viewer-close", IconName::X, &palette)
                    .tooltip(hint("Close"))
                    .on_click(cx.listener(|this, _, window, cx| this.dismiss_viewer(window, cx))),
            );

        div()
            .id("viewer")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(palette.surface.opacity(0.96))
            .text_color(palette.text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.dismiss_viewer(window, cx)),
            )
            .child(bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .items_center()
                    .justify_center()
                    .pb(MARGIN)
                    .child(picture),
            )
            .with_animation(
                "viewer-in",
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta),
            )
    }
}

fn fitted(viewer: &Viewer, image: Option<&RenderImage>, window: &Window) -> (Pixels, Pixels) {
    let shown = |image: &RenderImage| {
        let size = image.size(0);
        (size.width.0 as f32, size.height.0 as f32)
    };
    // The preview stands in at the size the full image will take.
    let (width, height) = viewer
        .image
        .as_deref()
        .map(shown)
        .or(viewer.preview.size.map(|(width, height)| {
            let scale = (FIT.side as f32 / width.max(height) as f32).min(1.);
            (width as f32 * scale, height as f32 * scale)
        }))
        .or(image.map(shown))
        .filter(|(width, height)| *width > 0. && *height > 0.)
        .unwrap_or((640., 480.));
    let viewport = window.viewport_size();
    let room_x = f32::from(viewport.width - MARGIN * 2.).max(1.);
    let room_y = f32::from(viewport.height - HEADER_HEIGHT - MARGIN).max(1.);
    let density = window.scale_factor();
    let scale = (room_x * density / width)
        .min(room_y * density / height)
        .min(1.);
    (px(width * scale / density), px(height * scale / density))
}

fn button(id: &'static str, icon: IconName, palette: &Palette) -> Stateful<Div> {
    let (hover, text) = (palette.hover, palette.text);
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_full()
        .text_color(palette.text_muted)
        .hover(move |style| style.bg(hover).text_color(text))
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(Icon::new(icon).size_4())
}
