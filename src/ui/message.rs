use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::input::Position;
use gpui_kit::component::menu::{ContextMenu, ContextMenuExt, PopupMenuItem};
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::component::{Icon, WindowExt as _, h_flex};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, BoxShadow, ClickEvent, ClipboardItem, Context,
    Div, FontWeight, Hsla, MouseButton, Pixels, SharedString, Stateful, WeakEntity, Window,
    actions, black, div, ease_out_quint, prelude::*, px, rems, transparent_black,
};

use super::composer::EmojiTarget;
use super::shell::AppShell;
use super::widgets::{hint, icon_button};
use crate::matrix::{Command, MessageId, Outgoing, is_user_link};
use crate::model::{Message, Quote, Row};
use crate::theme::Palette;

actions!(murmure, [CancelCompose]);

const QUICK_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🎉"];
pub(super) const HOVER_GROUP: &str = "message";
const STRIP_HEIGHT: Pixels = px(34.);

#[derive(Clone)]
pub(super) enum MessageAction {
    Reply,
    Thread,
    PickReaction,
    React(SharedString),
    Copy,
    Edit,
    Delete,
    View,
    Save,
}

pub(super) enum Compose {
    Message,
    Reply(MessageId, Quote),
    Edit(MessageId, SharedString),
}

impl AppShell {
    pub(super) fn run_message_action(
        &mut self,
        key: &SharedString,
        action: MessageAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = self
            .rows
            .iter()
            .flat_map(Row::messages)
            .find_map(|(held, message)| (held == key).then(|| message.clone()));
        let Some(message) = message else {
            return;
        };
        self.reacting = None;
        match action {
            MessageAction::Reply => {
                let quote = Quote {
                    sender: message.sender.clone(),
                    excerpt: message.excerpt(),
                };
                self.set_compose(Compose::Reply(message.id, quote), window, cx);
                self.composer
                    .update(cx, |state, cx| state.focus(window, cx));
            }
            MessageAction::Thread => self.open_thread(message.id, window, cx),
            MessageAction::PickReaction => self.reacting = Some(key.clone()),
            MessageAction::React(key) => self.matrix.send(Command::ToggleReaction {
                id: message.id,
                key,
            }),
            MessageAction::Copy => {
                cx.write_to_clipboard(ClipboardItem::new_string(message.body.to_string()));
                self.show_toast("Copied", false, cx);
            }
            MessageAction::Edit => {
                let end = Position::new(message.body.matches('\n').count() as u32, u32::MAX);
                let excerpt = message.excerpt();
                self.compose = Compose::Edit(message.id, excerpt);
                self.composer.update(cx, |state, cx| {
                    state.set_value(message.body.clone(), window, cx);
                    state.set_cursor_position(end, window, cx);
                });
            }
            MessageAction::Delete => self.confirm_delete(message.id, window, cx),
            MessageAction::View => self.open_viewer(&message, window, cx),
            MessageAction::Save => {
                if let Some(attachment) = &message.attachment {
                    self.save_attachment(attachment, cx);
                }
            }
        }
        cx.notify();
    }

    fn set_compose(&mut self, compose: Compose, window: &mut Window, cx: &mut Context<Self>) {
        let editing = matches!(self.compose, Compose::Edit(..));
        self.compose = compose;
        if editing {
            self.composer
                .update(cx, |state, cx| state.set_value("", window, cx));
        }
        cx.notify();
    }

    pub(super) fn cancel_compose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_compose(Compose::Message, window, cx);
    }

    pub(super) fn take_compose(&mut self, body: Outgoing) -> Command {
        match std::mem::replace(&mut self.compose, Compose::Message) {
            Compose::Message => Command::Send(body),
            Compose::Reply(to, _) => Command::Reply { to, body },
            Compose::Edit(id, _) => Command::Edit { id, body },
        }
    }

    // A room change has no window at hand to empty the composer with.
    pub(super) fn drop_compose(&mut self, cx: &mut Context<Self>) {
        self.reacting = None;
        if let Compose::Edit(..) = std::mem::replace(&mut self.compose, Compose::Message) {
            let (window, composer) = (self.window, self.composer.clone());
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                });
            });
        }
    }

    pub(super) fn cancel_compose_action(
        &mut self,
        _: &CancelCompose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.viewer.is_some() {
            self.dismiss_viewer(window, cx);
        } else if self.verify.is_some() {
            self.close_verify(window, cx);
        } else if self.settings_open {
            self.close_settings(window, cx);
        } else if self.close_popups(window, cx) || self.reacting.take().is_some() {
            cx.notify();
        } else if self.search.is_some() {
            self.close_search(cx);
            self.focus_conversation(window, cx);
        } else if !matches!(self.compose, Compose::Message) {
            self.cancel_compose(window, cx);
        } else if self.thread.is_some() {
            self.close_thread(cx);
        } else {
            cx.propagate();
        }
    }

    fn confirm_delete(&mut self, id: MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let matrix = self.matrix.clone();
        let surface = Palette::of(cx).surface;
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (matrix, id) = (matrix.clone(), id.clone());
            alert
                .bg(surface)
                .title("Delete this message?")
                .description("It is removed for everyone in the conversation.")
                .confirm()
                .ok_text("Delete")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, _| {
                    matrix.send(Command::Redact(id.clone()));
                    true
                })
        });
    }

    pub(super) fn render_compose_strip(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (icon, label, excerpt) = match &self.compose {
            Compose::Message => return None,
            Compose::Reply(_, quote) => (
                IconName::Reply,
                SharedString::from(format!("Replying to {}", quote.sender)),
                quote.excerpt.clone(),
            ),
            Compose::Edit(_, excerpt) => (IconName::Pencil, "Editing".into(), excerpt.clone()),
        };
        Some(
            div()
                .id("compose-strip")
                .overflow_hidden()
                .child(
                    h_flex()
                        .h(STRIP_HEIGHT)
                        .gap_2()
                        .pl_3()
                        .pr_1p5()
                        .border_b_1()
                        .border_color(palette.separator)
                        .text_size(px(12.))
                        .child(Icon::new(icon).size_3p5().text_color(palette.text_muted))
                        .child(
                            div()
                                .flex_shrink_0()
                                .font_weight(FontWeight::MEDIUM)
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(palette.text_muted)
                                .child(excerpt),
                        )
                        .child(
                            icon_button("cancel-compose", IconName::X, palette)
                                .size(px(22.))
                                .rounded_full()
                                .tooltip(hint("Cancel"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.cancel_compose(window, cx)
                                })),
                        ),
                )
                .with_animation(
                    "compose-strip-in",
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                    |this, delta| this.h(STRIP_HEIGHT * delta).opacity(delta),
                ),
        )
    }
}

pub(super) fn is_actionable(message: &Message) -> bool {
    !message.notice
}

fn more_reactions(
    shell: &WeakEntity<AppShell>,
    key: &SharedString,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (shell, key) = (shell.clone(), key.clone());
    move |event, window, cx| {
        cx.stop_propagation();
        let target = EmojiTarget::Reaction {
            key: key.clone(),
            at: event.position(),
        };
        let _ = shell.update(cx, |this, cx| this.open_emoji(target, window, cx));
    }
}

pub(super) fn act(
    shell: &WeakEntity<AppShell>,
    key: &SharedString,
    action: MessageAction,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (shell, key) = (shell.clone(), key.clone());
    move |_, window, cx| {
        cx.stop_propagation();
        let _ = shell.update(cx, |this, cx| {
            this.run_message_action(&key, action.clone(), window, cx)
        });
    }
}

pub(super) fn rich_text(html: &SharedString) -> TextView {
    TextView::html("body", html.clone())
        .style(TextViewStyle::default().paragraph_gap(rems(0.4)))
        .selectable(false)
        .on_link_click(|url, event, _, cx| {
            let secondary =
                matches!(event, ClickEvent::Mouse(click) if click.up.button == MouseButton::Right);
            if !secondary && !is_user_link(url) {
                cx.open_url(url);
            }
        })
}

pub(super) fn edited_mark(color: Hsla) -> Div {
    div()
        .flex_shrink_0()
        .text_size(px(11.))
        .text_color(color)
        .child("edited")
}

pub(super) fn deleted(palette: &Palette) -> Div {
    h_flex()
        .gap_1p5()
        .text_color(palette.text_faint)
        .child(Icon::new(IconName::Trash).size_3p5())
        .child("Message deleted")
}

pub(super) fn quote(quote: &Quote, color: Hsla) -> Div {
    h_flex()
        .gap_1p5()
        .max_w_full()
        .text_size(px(12.))
        .line_height(px(18.))
        .text_color(color)
        .child(
            div()
                .flex_shrink_0()
                .w(px(2.))
                .h(px(13.))
                .rounded_full()
                .bg(color.opacity(0.6)),
        )
        .when(!quote.sender.is_empty(), |this| {
            this.child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(quote.sender.clone()),
            )
        })
        .child(div().min_w_0().truncate().child(quote.excerpt.clone()))
}

pub(super) fn reactions(
    key: &SharedString,
    message: &Message,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
) -> Div {
    let Palette {
        accent,
        control,
        selected,
        text_muted,
        ..
    } = *palette;
    h_flex()
        .flex_wrap()
        .gap(px(5.))
        .pt_1()
        .when(message.own, |this| this.justify_end())
        .children(
            message
                .reactions
                .iter()
                .enumerate()
                .map(|(index, reaction)| {
                    h_flex()
                        .id(("reaction", index))
                        .gap_1()
                        .h(px(24.))
                        .px(px(9.))
                        .rounded_full()
                        .border_1()
                        .text_size(px(12.5))
                        .map(|this| {
                            if reaction.own {
                                this.bg(accent.opacity(0.1))
                                    .border_color(accent.opacity(0.35))
                                    .hover(|style| style.bg(accent.opacity(0.22)))
                            } else {
                                this.bg(control)
                                    .border_color(transparent_black())
                                    .hover(|style| style.bg(selected))
                            }
                        })
                        .on_click(act(shell, key, MessageAction::React(reaction.key.clone())))
                        .child(div().max_w(px(140.)).truncate().child(reaction.key.clone()))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if reaction.own { accent } else { text_muted })
                                .child(reaction.count.to_string()),
                        )
                }),
        )
}

pub(super) fn action_bar(
    key: &SharedString,
    message: &Message,
    reacting: bool,
    palette: &Palette,
    shell: &WeakEntity<AppShell>,
) -> AnyElement {
    let button = |id: &'static str, icon: IconName, label: &'static str, action| {
        icon_button(id, icon, palette)
            .size(px(22.))
            .rounded_full()
            .tooltip(hint(label))
            .on_click(act(shell, key, action))
    };
    let bar = h_flex()
        .id("actions")
        .flex_shrink_0()
        .gap_0p5()
        .p(px(1.))
        .rounded_full()
        .bg(palette.layer)
        .border_1()
        .border_color(palette.surface_border)
        .shadow(vec![
            BoxShadow::new(px(0.), px(2.), black().opacity(0.12)).blur_radius(px(8.)),
        ]);

    if reacting {
        let hover = palette.hover;
        let closing = shell.clone();
        return bar
            .occlude()
            .on_mouse_down_out(move |_, _, cx| {
                let _ = closing.update(cx, |this, cx| {
                    this.reacting = None;
                    cx.notify();
                });
            })
            .children(QUICK_REACTIONS.iter().enumerate().map(|(index, emoji)| {
                div()
                    .id(("quick-reaction", index))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(22.))
                    .rounded_full()
                    .text_size(px(14.))
                    .hover(|style| style.bg(hover))
                    .on_click(act(shell, key, MessageAction::React((*emoji).into())))
                    .child(*emoji)
            }))
            .child(
                icon_button("more-reactions", IconName::Ellipsis, palette)
                    .size(px(22.))
                    .rounded_full()
                    .tooltip(hint("More"))
                    .on_click(more_reactions(shell, key)),
            )
            .with_animation(
                "reactions-in",
                Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                |this, delta| this.opacity(delta),
            )
            .into_any_element();
    }

    bar.invisible()
        .group_hover(HOVER_GROUP, |style| style.visible())
        .when(message.can_reply, |this| {
            this.child(button(
                "reply",
                IconName::Reply,
                "Reply",
                MessageAction::Reply,
            ))
        })
        .when(message.can_thread, |this| {
            this.child(button(
                "thread",
                IconName::MessagesSquare,
                "Reply in thread",
                MessageAction::Thread,
            ))
        })
        .child(button(
            "react",
            IconName::FaceSlightlySmilingPlus,
            "React",
            MessageAction::PickReaction,
        ))
        .when(message.editable, |this| {
            this.child(button(
                "edit",
                IconName::Pencil,
                "Edit",
                MessageAction::Edit,
            ))
        })
        .when(message.own, |this| {
            this.child(button(
                "delete",
                IconName::Trash,
                "Delete",
                MessageAction::Delete,
            ))
        })
        .into_any_element()
}

pub(super) fn message_row(key: &SharedString) -> Stateful<Div> {
    div().id(key.clone()).group(HOVER_GROUP)
}

pub(super) fn message_menu(
    row: Stateful<Div>,
    key: &SharedString,
    message: &Message,
    shell: &WeakEntity<AppShell>,
) -> ContextMenu<Stateful<Div>> {
    let (shell, key) = (shell.clone(), key.clone());
    let (can_reply, can_thread, editable, own, copyable, saveable) = (
        message.can_reply,
        message.can_thread,
        message.editable,
        message.own,
        !message.file,
        message.attachment.is_some(),
    );
    row.context_menu(move |menu, window, cx| {
        let item = |label: &'static str, icon: IconName, action| {
            PopupMenuItem::new(label)
                .icon(icon)
                .on_click(act(&shell, &key, action))
        };
        let menu = if can_reply {
            menu.item(item("Reply", IconName::Reply, MessageAction::Reply))
        } else {
            menu
        };
        let menu = if can_thread {
            let thread = MessageAction::Thread;
            menu.item(item("Reply in thread", IconName::MessagesSquare, thread))
        } else {
            menu
        };
        let menu = menu.submenu_with_icon(
            Some(Icon::new(IconName::FaceSlightlySmilingPlus)),
            "React",
            window,
            cx,
            {
                let (shell, key) = (shell.clone(), key.clone());
                move |menu, _, _| {
                    QUICK_REACTIONS
                        .iter()
                        .fold(menu, |menu, emoji| {
                            let react = MessageAction::React((*emoji).into());
                            menu.item(PopupMenuItem::new(*emoji).on_click(act(&shell, &key, react)))
                        })
                        .item(PopupMenuItem::new("More…").on_click(more_reactions(&shell, &key)))
                }
            },
        );
        let menu = if copyable {
            menu.item(item("Copy text", IconName::Copy, MessageAction::Copy))
        } else {
            menu
        };
        let menu = if saveable {
            menu.item(item("Save…", IconName::Download, MessageAction::Save))
        } else {
            menu
        };
        let menu = if editable {
            menu.item(item("Edit", IconName::Pencil, MessageAction::Edit))
        } else {
            menu
        };
        if own {
            menu.separator()
                .item(item("Delete…", IconName::Trash, MessageAction::Delete).danger())
        } else {
            menu
        }
    })
}
