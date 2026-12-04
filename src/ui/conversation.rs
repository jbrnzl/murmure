use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::Textarea;
use gpui_kit::component::message_scroller::MessageScroller;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, Context, Div, ExternalPaths,
    FontWeight, Hsla, MouseButton, Pixels, SharedString, Stateful, StyleRefinement, WeakEntity,
    Window, black, div, ease_out_quint, prelude::*, px, transparent_black,
};

use super::composer::{EmojiTarget, mention_token};
use super::files::file_chip;
use super::media::Media;
use super::message::{
    Compose, HOVER_GROUP, MessageAction, act, action_bar, deleted, edited_mark, is_actionable,
    message_menu, message_row, quote, reactions, rich_text,
};
use super::reading::{receipts, unread_divider};
use super::shell::{AppShell, ToggleInfo};
use super::thread::thread_chip;
use super::widgets::{hint, hint_for, icon_button};
use crate::model::{Member, Message, Room, Row};
use crate::theme::{HEADER_HEIGHT, Palette, SHEET_RADIUS};

impl AppShell {
    pub(super) fn render_conversation(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::of(cx);

        let sheet = v_flex()
            .flex_1()
            .min_w_0()
            .when(!self.prefs.sidebar_hidden, |this| {
                this.rounded_tl(SHEET_RADIUS).rounded_bl(SHEET_RADIUS)
            })
            .bg(palette.surface)
            .shadow(vec![
                BoxShadow::new(px(0.), px(0.), black().opacity(0.14)).blur_radius(px(18.)),
            ])
            .overflow_hidden();

        let invitation = self.invitation().cloned();
        let Some(room) = self.room().cloned().filter(|_| invitation.is_none()) else {
            let body = match &invitation {
                Some(invitation) => self
                    .render_invitation(invitation, &palette, cx)
                    .into_any_element(),
                None => empty_state(&palette).into_any_element(),
            };
            return sheet
                .child(
                    self.drag_region("sheet-top", cx)
                        .flex_shrink_0()
                        .h(HEADER_HEIGHT),
                )
                .child(body);
        };

        let rows = self.rows.clone();
        let shell = cx.weak_entity();
        let media = self.media.clone();
        let loading_older = self.loading_older;
        let reacting = self.reacting.clone();
        let found = self.found();
        let direct = room.direct;
        let timeline = if rows.is_empty() {
            let text = if self.thread.is_some() {
                "Loading the thread…"
            } else {
                "No messages yet"
            };
            placeholder(text, &palette).into_any_element()
        } else {
            MessageScroller::new("timeline", self.scroller.clone(), move |index, _, cx| {
                let palette = Palette::of(cx);
                match rows.get(index) {
                    Some(row) => {
                        let state = RowState {
                            loading_older,
                            direct,
                            reacting: reacting.as_ref(),
                            found: found.as_ref(),
                        };
                        render_row(row, state, &palette, &shell, &media)
                    }
                    None => div().into_any_element(),
                }
            })
            .with_list_style(StyleRefinement::default().pt_2().pb_4())
            .with_row_style(StyleRefinement::default().px_0().pb_0())
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };

        let info_open = self.info_open;
        let drop_tint = palette.accent.opacity(0.07);
        let find = self.render_find(&palette, cx);
        sheet
            .child(self.render_header(&room, &palette, cx))
            .children(find)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(drop_tint))
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                                this.stage_paths(paths.paths().to_vec(), cx);
                            }))
                            .child(timeline)
                            .child(self.render_composer(&palette, cx)),
                    )
                    .when(info_open, |this| {
                        this.child(
                            div()
                                .id("room-info-slot")
                                .flex()
                                .flex_shrink_0()
                                .justify_end()
                                .overflow_hidden()
                                .child(room_info(&room, &self.members, &self.media, &palette))
                                .with_animation(
                                    "room-info-in",
                                    Animation::new(Duration::from_millis(220))
                                        .with_easing(ease_out_quint()),
                                    |this, delta| this.w(INFO_WIDTH * delta).opacity(delta),
                                ),
                        )
                    }),
            )
    }

    fn render_header(
        &self,
        room: &Room,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let Palette {
            control, selected, ..
        } = *palette;
        let info_open = self.info_open;
        let threaded = self.thread.is_some();

        let members = (!room.direct && !threaded).then(|| match room.members {
            1 => "1 member".to_owned(),
            count => format!("{count} members"),
        });
        let title = h_flex()
            .id("room-title")
            .gap_2()
            .h(px(30.))
            .max_w(px(420.))
            .pl(px(5.))
            .pr_3()
            .rounded_full()
            .bg(control)
            .hover(|style| style.bg(selected))
            // Keeps a press on the title from starting a window drag.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if threaded {
                    this.close_thread(cx)
                } else {
                    this.toggle_info(cx)
                }
            }))
            .map(|this| {
                if threaded {
                    this.pl_2p5()
                        .child(
                            Icon::new(IconName::ArrowLeft)
                                .size_3p5()
                                .text_color(palette.text_muted),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Thread"),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.5))
                                .text_color(palette.text_muted)
                                .child(room.name.clone()),
                        )
                } else {
                    this.child(self.media.avatar(
                        room.avatar.as_ref(),
                        &room.name,
                        px(20.),
                        room.direct,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(room.name.clone()),
                    )
                }
            })
            .when_some(members, |this, members| {
                this.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.5))
                        .text_color(palette.text_muted)
                        .child(members),
                )
            })
            .when(room.encrypted && !threaded, |this| {
                this.child(
                    Icon::new(IconName::Lock)
                        .size_3()
                        .text_color(palette.text_faint),
                )
            });

        self.drag_region("sheet-top", cx)
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(HEADER_HEIGHT)
            .px_3()
            .child(div().flex_1())
            .child(title)
            .child(
                h_flex().flex_1().justify_end().child(
                    icon_button("room-info", IconName::PanelRight, palette)
                        .size(px(30.))
                        .rounded_full()
                        .bg(if info_open { selected } else { control })
                        .tooltip(hint_for("Room info", ToggleInfo))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_info(cx))),
                ),
            )
    }

    fn render_composer(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let can_send = !self.composer.read(cx).value().trim().is_empty() || !self.staged.is_empty();
        let shell = cx.weak_entity();
        let Palette { ink, control, .. } = *palette;
        let (send_icon, send_hint) = match self.compose {
            Compose::Edit(..) => (IconName::Check, "Save"),
            _ => (IconName::ArrowUp, "Send"),
        };

        let popover = self.render_composer_popover(palette, cx);
        let lane = v_flex()
            .relative()
            .w_full()
            .max_w(LANE - px(24.))
            .children(popover)
            .children(self.render_typing(palette));
        let capsule = v_flex()
            .rounded(px(24.))
            .bg(palette.card)
            .border_1()
            .border_color(palette.surface_border)
            .shadow(vec![
                BoxShadow::new(px(0.), px(4.), black().opacity(0.08)).blur_radius(px(16.)),
            ]);
        let frame = h_flex().flex_shrink_0().justify_center().px_4().pb_4();
        frame.child(
            lane.child(
                capsule
                    .children(self.render_compose_strip(palette, cx))
                    .children(self.render_staged(palette, cx))
                    .child(
                        h_flex()
                            .items_end()
                            .gap_1p5()
                            .p(px(7.))
                            .child(
                                icon_button("attach", IconName::Plus, palette)
                                    .size(px(32.))
                                    .rounded_full()
                                    .bg(control)
                                    .tooltip(hint("Attach a file"))
                                    .on_click(cx.listener(|this, _, _, cx| this.attach(cx))),
                            )
                            .child(
                                self.suggest_keys(div().flex_1().min_w_0(), cx).child(
                                    Textarea::new(&self.composer)
                                        .appearance(false)
                                        .token(mention_token(palette))
                                        .on_paste(move |item, _, cx| {
                                            shell
                                                .update(cx, |this, cx| this.paste(item, cx))
                                                .unwrap_or(false)
                                        }),
                                ),
                            )
                            .child(
                                icon_button("emoji", IconName::FaceSlightlySmiling, palette)
                                    .size(px(32.))
                                    .rounded_full()
                                    .tooltip(hint("Emoji"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_emoji(EmojiTarget::Composer, window, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .id("send")
                                    .flex()
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .size(px(32.))
                                    .rounded_full()
                                    .map(|this| {
                                        if can_send {
                                            this.bg(ink)
                                                .text_color(palette.on_ink)
                                                .hover(|style| style.bg(ink.opacity(0.85)))
                                        } else {
                                            this.bg(control).text_color(palette.text_faint)
                                        }
                                    })
                                    .tooltip(hint(send_hint))
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.send(window, cx)),
                                    )
                                    .child(Icon::new(send_icon).size_4()),
                            ),
                    ),
            ),
        )
    }
}

const LANE: Pixels = px(724.);
const BUBBLE_MAX: Pixels = px(480.);
const AVATAR_SLOT: Pixels = px(36.);
const ALBUM_PAIR: Pixels = px(200.);
const ALBUM_TILE: Pixels = px(156.);
const ALBUM_GAP: Pixels = px(4.);
const SHOWN_MEMBERS: usize = 200;
const INFO_WIDTH: Pixels = px(264.);

fn room_info(
    room: &Room,
    members: &[Member],
    media: &Media,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let hidden = members.len().saturating_sub(SHOWN_MEMBERS);
    let Palette {
        card,
        surface_border,
        separator,
        text_muted,
        text_faint,
        ..
    } = *palette;
    let group = move || {
        v_flex()
            .rounded(px(12.))
            .bg(card)
            .border_1()
            .border_color(surface_border)
    };
    let label = move |text: String| {
        div()
            .pt_5()
            .pb_1p5()
            .pl_3()
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(text_faint)
            .child(text)
    };
    let shown = members.len().min(SHOWN_MEMBERS);

    v_flex()
        .id("room-info-panel")
        .w(INFO_WIDTH)
        .flex_shrink_0()
        .overflow_y_scroll()
        .bg(palette.panel)
        .border_l_1()
        .border_color(separator)
        .px_3()
        .pb_4()
        .child(
            v_flex()
                .items_center()
                .gap_1p5()
                .pt_4()
                .pb_1()
                .child(media.avatar(room.avatar.as_ref(), &room.name, px(56.), room.direct))
                .child(
                    div()
                        .pt_1()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(room.name.clone()),
                )
                .child(
                    div()
                        .px_2()
                        .text_center()
                        .text_color(text_muted)
                        .child(room.subtitle.clone()),
                ),
        )
        .child(label("Security".to_owned()))
        .child(
            group().child(
                h_flex()
                    .h(px(40.))
                    .px_3()
                    .gap_2()
                    .child(Icon::new(IconName::Lock).size_3p5().text_color(text_muted))
                    .child(div().flex_1().child("Encryption"))
                    .child(div().text_color(text_muted).child(if room.encrypted {
                        "End-to-end"
                    } else {
                        "Off"
                    })),
            ),
        )
        .child(label(if members.is_empty() {
            "Members".to_owned()
        } else {
            format!("Members · {}", members.len())
        }))
        .when(shown > 0, |this| {
            this.child(
                group().children(members.iter().take(SHOWN_MEMBERS).enumerate().map(
                    |(index, member)| {
                        h_flex()
                            .gap_2p5()
                            .h(px(46.))
                            .px_3()
                            .when(index > 0, |this| this.border_t_1().border_color(separator))
                            .child(media.avatar(
                                member.avatar.as_ref(),
                                &member.name,
                                px(24.),
                                true,
                            ))
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().truncate().child(member.name.clone()))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(px(11.))
                                            .text_color(text_faint)
                                            .child(member.user_id.clone()),
                                    ),
                            )
                    },
                )),
            )
        })
        .when(hidden > 0, |this| {
            this.child(
                div()
                    .pt_2()
                    .pl_3()
                    .text_color(text_faint)
                    .child(format!("and {hidden} more")),
            )
        })
}

fn empty_state(palette: &Palette) -> impl IntoElement + use<> {
    let shortcut = if cfg!(target_os = "macos") {
        "⌘K"
    } else {
        "Ctrl K"
    };
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .pb(HEADER_HEIGHT)
        .child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::BOLD)
                .child("No conversation open"),
        )
        .child(
            div()
                .text_size(px(15.))
                .text_color(palette.text_muted)
                .child(format!(
                    "Press {shortcut} to find a conversation or start a new one."
                )),
        )
}

fn placeholder(text: &'static str, palette: &Palette) -> impl IntoElement + use<> {
    div()
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .text_color(palette.text_faint)
        .child(text)
}

fn lane(content: impl IntoElement) -> Div {
    marked_lane(content, None)
}

fn marked_lane(content: impl IntoElement, mark: Option<Hsla>) -> Div {
    let inner = div().w_full().max_w(LANE).px_3().child(content);
    h_flex()
        .justify_center()
        .px_3()
        .child(inner.when_some(mark, |this, mark| this.py(px(2.)).rounded(px(14.)).bg(mark)))
}

struct RowState<'a> {
    loading_older: bool,
    direct: bool,
    reacting: Option<&'a SharedString>,
    found: Option<&'a SharedString>,
}

fn render_row(
    row: &Row,
    state: RowState,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
    media: &Media,
) -> AnyElement {
    let RowState {
        loading_older,
        direct,
        reacting,
        found,
    } = state;
    match row {
        Row::LoadOlder => {
            let shell = shell.clone();
            let hover = palette.hover;
            h_flex()
                .justify_center()
                .py_2()
                .child(
                    div()
                        .id("load-older")
                        .px_3()
                        .py_1()
                        .rounded_full()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .hover(|style| style.bg(hover))
                        .on_click(move |_, _, cx: &mut App| {
                            let _ = shell.update(cx, |this, cx| this.load_older(cx));
                        })
                        .child(if loading_older {
                            "Loading…"
                        } else {
                            "Load earlier messages"
                        }),
                )
                .into_any_element()
        }
        Row::Day { label, .. } => h_flex()
            .justify_center()
            .pt_4()
            .pb_1()
            .child(
                h_flex()
                    .h(px(22.))
                    .px_2p5()
                    .rounded_full()
                    .bg(palette.hover)
                    .text_size(px(11.5))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(label.clone()),
            )
            .into_any_element(),
        Row::Unread => lane(unread_divider(palette)).into_any_element(),
        Row::Message {
            key,
            message,
            leads_group,
            ends_group,
        } => {
            let shape = Shape {
                leads_group: *leads_group,
                ends_group: *ends_group,
                direct,
                reacting: reacting == Some(key),
                found: found == Some(key),
            };
            let row = render_message(key, message, shape, palette, media, shell);
            if is_actionable(message) {
                message_menu(row, key, message, shell).into_any_element()
            } else {
                row.into_any_element()
            }
        }
        Row::Album {
            key,
            items,
            leads_group,
            ends_group,
        } => {
            let shape = Shape {
                leads_group: *leads_group,
                ends_group: *ends_group,
                direct,
                reacting: false,
                found: items.iter().any(|(key, _)| found == Some(key)),
            };
            render_album(key, items, shape, palette, media, shell).into_any_element()
        }
    }
}

#[derive(Clone, Copy)]
struct Shape {
    leads_group: bool,
    ends_group: bool,
    direct: bool,
    reacting: bool,
    found: bool,
}

fn bubble(message: &Message, palette: &Palette) -> Div {
    let accent = palette.accent;
    let plain = message.notice || message.redacted;
    div()
        .min_w_0()
        .max_w(BUBBLE_MAX)
        .px(px(12.))
        .py(px(7.))
        .rounded(px(18.))
        .border_1()
        .text_size(px(14.5))
        .line_height(px(21.))
        .map(|this| {
            if plain {
                this.border_color(palette.separator)
                    .text_color(palette.text_muted)
            } else if message.highlight {
                this.bg(accent.opacity(0.09))
                    .border_color(accent.opacity(0.45))
            } else if message.own {
                this.bg(palette.ink)
                    .border_color(transparent_black())
                    .text_color(palette.on_ink)
            } else {
                this.bg(palette.control).border_color(transparent_black())
            }
        })
}

fn message_content(
    key: &SharedString,
    message: &Message,
    palette: &Palette,
    media: &Media,
    shell: &WeakEntity<AppShell>,
) -> Div {
    let preview = message.preview.as_ref().and_then(|preview| {
        let captioned = preview.captioned;
        Some((media.preview(preview, palette)?, captioned))
    });
    let soft = if message.own && !message.highlight {
        palette.on_ink.opacity(0.6)
    } else {
        palette.text_muted
    };
    let reply = message.reply.as_ref();
    let column = v_flex()
        .min_w_0()
        .gap_0p5()
        .when(message.own, |this| this.items_end())
        .when(!message.own, |this| this.items_start());

    if message.redacted {
        return column.child(bubble(message, palette).child(deleted(palette)));
    }
    if let Some((preview, captioned)) = preview {
        return column
            .children(reply.map(|reply| quote(reply, palette.text_muted).px_1()))
            .child(
                div()
                    .id("preview")
                    .cursor_pointer()
                    .on_click(act(shell, key, MessageAction::View))
                    .child(preview),
            )
            .when(captioned, |this| {
                this.child(bubble(message, palette).child(message.body.clone()))
            });
    }
    if message.file {
        return column
            .children(reply.map(|reply| quote(reply, palette.text_muted).px_1()))
            .child(file_chip(key, message, palette, shell));
    }
    let text = bubble(message, palette)
        .when(message.notice, |this| this.italic())
        .children(reply.map(|reply| quote(reply, soft).pb_0p5()));
    column.child(if let Some(html) = &message.html {
        text.child(rich_text(html))
            .when(message.edited, |this| this.child(edited_mark(soft)))
    } else if message.edited {
        text.child(
            h_flex()
                .flex_wrap()
                .items_baseline()
                .gap_x_1p5()
                .child(div().min_w_0().child(message.body.clone()))
                .child(edited_mark(soft)),
        )
    } else {
        text.child(message.body.clone())
    })
}

fn render_message(
    key: &SharedString,
    message: &Message,
    shape: Shape,
    palette: &Palette,
    media: &Media,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let content = message_content(key, message, palette, media, shell)
        .when(message.pending, |this| this.opacity(0.55));
    let bar =
        is_actionable(message).then(|| action_bar(key, message, shape.reacting, palette, shell));
    let reactions =
        (!message.reactions.is_empty()).then(|| reactions(key, message, palette, shell));
    let parts = Parts {
        content,
        bar,
        reactions,
        thread: thread_chip(key, message, palette, shell),
    };
    frame(key, message, parts, shape, palette, media)
}

// The last picture stands for the album: its sender, its time, the receipts under it.
fn render_album(
    key: &SharedString,
    items: &[(SharedString, Message)],
    shape: Shape,
    palette: &Palette,
    media: &Media,
    shell: &WeakEntity<AppShell>,
) -> Stateful<Div> {
    let Some((_, last)) = items.last() else {
        return message_row(key);
    };
    let columns = if matches!(items.len(), 2 | 4) { 2 } else { 3 };
    let side = if columns == 2 { ALBUM_PAIR } else { ALBUM_TILE };
    let mut tiles: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(index, (key, message))| {
            let tile = div()
                .id(("tile", index))
                .cursor_pointer()
                .when(message.pending, |this| this.opacity(0.55))
                .on_click(act(shell, key, MessageAction::View))
                .children(
                    message
                        .preview
                        .as_ref()
                        .map(|preview| media.tile(preview, side, palette)),
                );
            message_menu(tile, key, message, shell)
        })
        .collect();
    // Explicit lines: a wrapping line is measured as one line by the list.
    let mut content = v_flex()
        .gap(ALBUM_GAP)
        .py_1()
        .when(last.own, |this| this.items_end());
    while !tiles.is_empty() {
        let rest = tiles.split_off(columns.min(tiles.len()));
        content = content.child(h_flex().gap(ALBUM_GAP).children(tiles));
        tiles = rest;
    }
    let parts = Parts {
        content,
        bar: None,
        reactions: None,
        thread: None,
    };
    frame(key, last, parts, shape, palette, media)
}

struct Parts {
    content: Div,
    bar: Option<AnyElement>,
    reactions: Option<Div>,
    thread: Option<Stateful<Div>>,
}

fn frame(
    key: &SharedString,
    message: &Message,
    parts: Parts,
    shape: Shape,
    palette: &Palette,
    media: &Media,
) -> Stateful<Div> {
    let Shape {
        leads_group,
        ends_group,
        direct,
        ..
    } = shape;
    let own = message.own;
    let named = leads_group && !own && !direct;
    let stamped = ends_group && (own || direct);
    let inset = if own || direct { px(0.) } else { AVATAR_SLOT };

    let line = h_flex()
        .min_w_0()
        .gap_1p5()
        .when(own, |this| this.flex_row_reverse())
        .child(parts.content)
        .children(parts.bar)
        .when(!named && !stamped, |this| {
            this.child(
                div()
                    .flex_shrink_0()
                    .invisible()
                    .group_hover(HOVER_GROUP, |style| style.visible())
                    .text_size(px(11.))
                    .text_color(palette.text_faint)
                    .child(message.time.clone()),
            )
        });
    let line = if own || direct {
        line
    } else {
        h_flex()
            .min_w_0()
            .items_end()
            .gap_2()
            .child(div().flex_shrink_0().w(px(28.)).when(ends_group, |this| {
                this.child(media.avatar(
                    message.sender_avatar.as_ref(),
                    &message.sender,
                    px(28.),
                    true,
                ))
            }))
            .child(line)
    };

    let stamp = stamped.then(|| {
        if message.pending {
            "Sending…"
        } else {
            message.time.as_ref()
        }
    });
    let seen = own && !message.readers.is_empty();
    let label = match (stamp, seen) {
        (Some(stamp), true) => Some(format!("{stamp} · Seen")),
        (Some(stamp), false) => Some(stamp.to_owned()),
        (None, true) => Some("Seen".to_owned()),
        (None, false) => None,
    };
    let footer = (label.is_some() || !message.readers.is_empty()).then(|| {
        h_flex()
            .gap_1p5()
            .pt(px(3.))
            .pl(inset + px(4.))
            .pr_1()
            .children(label.map(|label| {
                div()
                    .text_size(px(11.5))
                    .text_color(palette.text_faint)
                    .child(label)
            }))
            .when(!message.readers.is_empty(), |this| {
                this.child(receipts(&message.readers, media, palette))
            })
    });

    let column = v_flex()
        .w_full()
        .min_w_0()
        .when(own, |this| this.items_end())
        .when(!own, |this| this.items_start())
        .when(named, |this| {
            this.child(
                h_flex()
                    .items_baseline()
                    .gap_1p5()
                    .pl(inset + px(13.))
                    .pb_0p5()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.text_muted)
                            .child(message.sender.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(palette.text_faint)
                            .child(message.time.clone()),
                    ),
            )
        })
        .child(line)
        .children(parts.reactions.map(|reactions| reactions.pl(inset)))
        .children(parts.thread.map(|thread| div().pl(inset).child(thread)))
        .children(footer);

    let mark = shape.found.then(|| palette.accent.opacity(0.12));
    message_row(key)
        .pt(if leads_group { px(10.) } else { px(3.) })
        .child(marked_lane(column, mark))
}
